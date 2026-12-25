use crate::marionette::{is_reachable, MarionetteClient, MarionetteError};
use anyhow::{anyhow, bail, Context, Result};
use serde::Serialize;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

pub const NATIVE_HOST_NAME: &str = "io.zenctl.host";
pub const EXTENSION_ID: &str = "zenctl@flastar.dev";

const CSS_START_MARKER: &str = "/* zenctl:start */";
const CSS_END_MARKER: &str = "/* zenctl:end */";
const CSS_BLOCK_BODY: &str = r#"#remote-control-box {
  display: none !important;
}
#zen-tabbox-wrapper #sidebar-splitter {
  width: 6px !important;
  min-width: 6px !important;
  margin: 0 -2px !important;
  opacity: 0 !important;
  background: var(--zen-accent-button-background, rgba(128, 128, 128, 0.45)) !important;
  border-radius: 999px !important;
  cursor: ew-resize !important;
  z-index: 5 !important;
  transition: opacity 0.15s ease !important;
}
#zen-tabbox-wrapper #sidebar-splitter:hover,
#zen-tabbox-wrapper #sidebar-splitter[state="dragging"] {
  opacity: 0.75 !important;
}
#zen-tabbox-wrapper #sidebar-box {
  min-width: 240px !important;
  max-width: 75vw !important;
}"#;

const USERJS_START_MARKER: &str = "// zenctl:start";
const USERJS_END_MARKER: &str = "// zenctl:end";
const USERJS_BLOCK_BODY: &str =
    r#"user_pref("toolkit.legacyUserProfileCustomizations.stylesheets", true);"#;

#[derive(Debug, Clone, Copy)]
pub struct InitOptions {
    pub check: bool,
    pub dry_run: bool,
    pub uninstall: bool,
    pub launch: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InitReport {
    pub platform: &'static str,
    pub action: &'static str,
    pub configured: bool,
    pub native_host_configured: bool,
    pub native_host_path: Option<String>,
    pub profile_tweaks_configured: bool,
    pub profiles_patched: Vec<String>,
    pub marionette_reachable: bool,
    pub endpoint: String,
    pub target_path: Option<String>,
    pub source_path: Option<String>,
    pub changes: usize,
    pub messages: Vec<String>,
    pub launched: bool,
}

pub fn build_native_host_manifest(wrapper_path: &Path) -> serde_json::Value {
    json!({
        "name": NATIVE_HOST_NAME,
        "description": "Zenctl AI Native Messaging Host (bridges Zen Browser extension with agy/claude and zenctl)",
        "path": wrapper_path.display().to_string(),
        "type": "stdio",
        "allowed_extensions": [EXTENSION_ID]
    })
}

pub fn run_init(opts: InitOptions, host: &str, port: u16) -> Result<InitReport> {
    let reachable = is_reachable(host, port, 400);
    let mut report = platform_init(opts, host, port, reachable)?;

    match platform_native_host(opts) {
        Ok((configured, path, changes, mut msgs)) => {
            report.native_host_configured = configured;
            report.native_host_path = path.map(|p| p.display().to_string());
            report.changes += changes;
            report.messages.append(&mut msgs);
        }
        Err(err) => {
            report
                .messages
                .push(format!("Native messaging host setup failed: {err:#}"));
        }
    }

    match apply_profile_tweaks(opts) {
        Ok((configured, profiles, changes, mut msgs)) => {
            report.profile_tweaks_configured = configured;
            report.profiles_patched = profiles;
            report.changes += changes;
            report.messages.append(&mut msgs);
        }
        Err(err) => {
            report
                .messages
                .push(format!("Zen profile tweaks setup failed: {err:#}"));
        }
    }

    if !opts.check && !opts.dry_run && !opts.uninstall {
        let exe_str = std::env::current_exe()
            .and_then(std::fs::canonicalize)
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| "zenctl".to_string());
        if crate::native_host::ensure_agy_mcp_registered(&exe_str) {
            report
                .messages
                .push("Registered `zenctl mcp` server in agy.".to_string());
        }
        if crate::native_host::ensure_claude_mcp_registered(&exe_str) {
            report
                .messages
                .push("Registered `zenctl mcp` server in claude.".to_string());
        }
    }

    if opts.launch && !opts.check && !opts.dry_run && !opts.uninstall {
        launch_zen(None, host, port, Some(15))?;
        report.launched = true;
        report.marionette_reachable = is_reachable(host, port, 400);
        report.messages.push(format!(
            "Launched Zen Browser and verified Marionette at {host}:{port}."
        ));
    }

    Ok(report)
}

pub fn print_init_report(report: &InitReport) {
    println!("Platform:             {}", report.platform);
    println!("Action:               {}", report.action);
    println!("Configured:           {}", if report.configured { "yes" } else { "no" });
    println!(
        "Native host:          {}",
        if report.native_host_configured { "yes" } else { "no" }
    );
    if let Some(ref nh) = report.native_host_path {
        println!("Native host manifest: {nh}");
    }
    println!(
        "Profile tweaks:       {} ({} profile(s))",
        if report.profile_tweaks_configured { "yes" } else { "no" },
        report.profiles_patched.len()
    );
    println!(
        "Marionette reachable: {} ({})",
        if report.marionette_reachable { "yes" } else { "no" },
        report.endpoint
    );
    if let Some(ref src) = report.source_path {
        println!("Source:               {src}");
    }
    if let Some(ref tgt) = report.target_path {
        println!("Target:               {tgt}");
    }
    if report.changes > 0 {
        println!("Changes:              {}", report.changes);
    }
    for msg in &report.messages {
        println!("  - {msg}");
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RestartReport {
    pub restarted: bool,
    pub marionette: bool,
    pub was_running: bool,
    pub shutdown_method: String,
    pub command: String,
    pub endpoint: String,
    pub marionette_reachable: bool,
}

pub fn launch_zen(
    bin_override: Option<&str>,
    host: &str,
    port: u16,
    wait_secs: Option<u64>,
) -> Result<String> {
    launch_zen_with_mode(bin_override, true, host, port, wait_secs)
}

pub fn launch_zen_with_mode(
    bin_override: Option<&str>,
    marionette: bool,
    host: &str,
    port: u16,
    wait_secs: Option<u64>,
) -> Result<String> {
    let mut cmd = build_launch_command(bin_override, marionette)?;
    cmd.env_remove("MOZ_LAUNCHED_CHILD")
        .env_remove("MOZ_APP_SILENT_START");
    if marionette {
        cmd.env("MOZ_REMOTE_ALLOW_SYSTEM_ACCESS", "1")
            .arg("--marionette");
    } else {
        cmd.env_remove("MOZ_REMOTE_ALLOW_SYSTEM_ACCESS")
            .env_remove("MOZ_MARIONETTE");
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    let description = format!("{cmd:?}");

    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // Detach into its own session so closing the caller shell does not kill Zen.
        unsafe {
            cmd.pre_exec(|| {
                let _ = libc_setsid();
                Ok(())
            });
        }
    }

    cmd.spawn()
        .with_context(|| format!("failed to launch Zen Browser ({description})"))?;

    if marionette {
        if let Some(secs) = wait_secs {
            let deadline = Instant::now() + Duration::from_secs(secs);
            while Instant::now() < deadline {
                if is_reachable(host, port, 300) {
                    return Ok(description);
                }
                thread::sleep(Duration::from_millis(250));
            }
            bail!(
                "Zen Browser was launched ({description}), but Marionette did not become reachable at {host}:{port} within {secs}s."
            );
        }
    }

    Ok(description)
}

pub fn is_zen_main_process(comm: &str, args: &[&str]) -> bool {
    if args.contains(&"-contentproc") {
        return false;
    }
    let exe_name = args
        .first()
        .and_then(|a| Path::new(a).file_name())
        .and_then(|n| n.to_str())
        .unwrap_or(comm);
    matches!(exe_name, "zen-bin" | "zen" | "zen-browser")
        || matches!(comm.trim(), "zen-bin" | "zen" | "zen-browser")
}

#[cfg(target_os = "linux")]
fn find_zen_main_pids() -> Vec<i32> {
    let self_pid = std::process::id() as i32;
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    let mut pids = Vec::new();
    for entry in entries.flatten() {
        let Some(name) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        let Ok(pid) = name.parse::<i32>() else {
            continue;
        };
        if pid <= 0 || pid == self_pid {
            continue;
        }
        let proc_dir = entry.path();
        let Ok(cmdline_bytes) = std::fs::read(proc_dir.join("cmdline")) else {
            continue;
        };
        if cmdline_bytes.is_empty() {
            continue;
        }
        let raw_args: Vec<String> = cmdline_bytes
            .split(|b| *b == 0)
            .filter(|s| !s.is_empty())
            .map(|s| String::from_utf8_lossy(s).into_owned())
            .collect();
        let arg_refs: Vec<&str> = raw_args.iter().map(String::as_str).collect();
        let comm = std::fs::read_to_string(proc_dir.join("comm")).unwrap_or_default();
        if is_zen_main_process(&comm, &arg_refs) {
            pids.push(pid);
        }
    }
    pids
}

#[cfg(target_os = "linux")]
fn send_sigterm(pid: i32) -> bool {
    extern "C" {
        fn kill(pid: i32, sig: i32) -> i32;
    }
    unsafe { kill(pid, 15) == 0 }
}

#[cfg(target_os = "macos")]
fn find_zen_running_macos() -> bool {
    Command::new("pgrep")
        .args(["-x", "zen-bin"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[cfg(target_os = "windows")]
fn find_zen_running_windows() -> bool {
    Command::new("tasklist")
        .args(["/FI", "IMAGENAME eq zen.exe", "/NH"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_ascii_lowercase().contains("zen.exe"))
        .unwrap_or(false)
}

fn is_zen_process_running() -> bool {
    #[cfg(target_os = "linux")]
    {
        !find_zen_main_pids().is_empty()
    }
    #[cfg(target_os = "macos")]
    {
        find_zen_running_macos()
    }
    #[cfg(target_os = "windows")]
    {
        find_zen_running_windows()
    }
}

pub fn restart_zen(
    bin_override: Option<&str>,
    marionette: bool,
    host: &str,
    port: u16,
    wait_secs: u64,
) -> Result<RestartReport> {
    let mut was_running = false;
    let mut shutdown_method = "none".to_string();

    if is_reachable(host, port, 300) {
        if let Ok(mut client) = MarionetteClient::connect(host, port, 5) {
            // Ignore IO/EOF errors because Zen closes the Marionette socket during shutdown.
            // If Marionette rejects system access (Remote error), fall through to OS shutdown.
            match client.exec_chrome_js(
                "Services.startup.quit(Services.startup.eAttemptQuit); return true;",
                &[],
            ) {
                Ok(_) | Err(MarionetteError::Io(_)) => {
                    was_running = true;
                    shutdown_method = "marionette".to_string();
                }
                Err(_) => {}
            }
        }
    }

    if !was_running {
        #[cfg(target_os = "linux")]
        {
            let pids = find_zen_main_pids();
            if !pids.is_empty() {
                let mut sent = false;
                for pid in pids {
                    if send_sigterm(pid) {
                        sent = true;
                    }
                }
                if sent {
                    was_running = true;
                    shutdown_method = "sigterm".to_string();
                }
            }
        }
        #[cfg(target_os = "macos")]
        {
            if find_zen_running_macos() {
                let apple_ok = Command::new("osascript")
                    .args(["-e", "tell application \"Zen\" to quit"])
                    .status()
                    .map(|s| s.success())
                    .unwrap_or(false);
                if !apple_ok {
                    let _ = Command::new("pkill").args(["-TERM", "-x", "zen-bin"]).status();
                }
                was_running = true;
                shutdown_method = "sigterm".to_string();
            }
        }
        #[cfg(target_os = "windows")]
        {
            if find_zen_running_windows() {
                let _ = Command::new("taskkill").args(["/IM", "zen.exe"]).status();
                was_running = true;
                shutdown_method = "wm_close".to_string();
            }
        }
    }

    if was_running {
        let exit_timeout = wait_secs.max(5);
        let deadline = Instant::now() + Duration::from_secs(exit_timeout);
        loop {
            if !is_reachable(host, port, 150) && !is_zen_process_running() {
                break;
            }
            if Instant::now() >= deadline {
                bail!(
                    "Timed out after {exit_timeout}s waiting for Zen Browser to exit cleanly. Close any confirmation dialogs and retry."
                );
            }
            thread::sleep(Duration::from_millis(200));
        }
        // Give the OS/filesystem a moment to release .parentlock before relaunching.
        thread::sleep(Duration::from_millis(350));
    }

    let command = launch_zen_with_mode(
        bin_override,
        marionette,
        host,
        port,
        if marionette { Some(wait_secs) } else { None },
    )?;

    Ok(RestartReport {
        restarted: true,
        marionette,
        was_running,
        shutdown_method,
        command,
        endpoint: format!("{host}:{port}"),
        marionette_reachable: is_reachable(host, port, 300),
    })
}

#[cfg(unix)]
unsafe fn libc_setsid() -> i32 {
    extern "C" {
        fn setsid() -> i32;
    }
    setsid()
}

// ---------------------------------------------------------------------------
// Desktop entry patching helpers (Linux, unit-tested on all platforms)
// ---------------------------------------------------------------------------

/// Return true if every non-profile-manager `Exec=` line already includes
/// both `MOZ_REMOTE_ALLOW_SYSTEM_ACCESS=1` and `--marionette`.
#[allow(dead_code)]
pub fn is_desktop_patched(content: &str) -> bool {
    let mut saw_target = false;
    for line in content.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("Exec=") {
            if is_profile_manager_exec(rest) {
                continue;
            }
            saw_target = true;
            if !rest.contains("MOZ_REMOTE_ALLOW_SYSTEM_ACCESS=1") || !rest.contains("--marionette") {
                return false;
            }
        }
    }
    saw_target
}

fn is_profile_manager_exec(exec_value: &str) -> bool {
    exec_value
        .split_whitespace()
        .any(|tok| tok.eq_ignore_ascii_case("--profilemanager") || tok == "-P")
}

/// Patch a `.desktop` file's `Exec=` lines so Zen Browser starts with
/// `MOZ_REMOTE_ALLOW_SYSTEM_ACCESS=1` and `--marionette`.
///
/// Idempotent: re-running on already-patched content produces 0 changes.
/// Leaves `--ProfileManager` / `-P` actions untouched.
/// Supports both native binaries and `flatpak run ...`.
#[allow(dead_code)]
pub fn patch_desktop_content(content: &str) -> (String, usize) {
    let ends_with_newline = content.ends_with('\n');
    let mut changes = 0usize;
    let mut out_lines: Vec<String> = Vec::new();

    for line in content.lines() {
        let trimmed = line.trim();
        if let Some(exec_val) = trimmed.strip_prefix("Exec=") {
            if is_profile_manager_exec(exec_val) {
                out_lines.push(line.to_string());
                continue;
            }
            let patched_val = patch_exec_value(exec_val);
            if patched_val != exec_val {
                changes += 1;
                out_lines.push(format!("Exec={patched_val}"));
            } else {
                out_lines.push(line.to_string());
            }
        } else {
            out_lines.push(line.to_string());
        }
    }

    let mut out = out_lines.join("\n");
    if ends_with_newline {
        out.push('\n');
    }
    (out, changes)
}

fn patch_exec_value(exec_val: &str) -> String {
    let mut val = exec_val.trim().to_string();
    let is_flatpak = val.contains("flatpak ") && val.contains(" run ");

    if is_flatpak {
        if !val.contains("MOZ_REMOTE_ALLOW_SYSTEM_ACCESS=1") {
            if let Some(pos) = val.find(" run ") {
                let insert_at = pos + " run ".len();
                val.insert_str(insert_at, "--env=MOZ_REMOTE_ALLOW_SYSTEM_ACCESS=1 ");
            }
        }
        if !val.contains("--marionette") {
            val = insert_before_field_code(&val, "--marionette");
        }
        return val;
    }

    if !val.contains("MOZ_REMOTE_ALLOW_SYSTEM_ACCESS=1") {
        if let Some(rest) = val.strip_prefix("env ") {
            val = format!("env MOZ_REMOTE_ALLOW_SYSTEM_ACCESS=1 {rest}");
        } else {
            val = format!("env MOZ_REMOTE_ALLOW_SYSTEM_ACCESS=1 {val}");
        }
    }

    if !val.contains("--marionette") {
        val = insert_before_field_code(&val, "--marionette");
    }

    val
}

fn insert_before_field_code(exec_val: &str, flag: &str) -> String {
    let parts: Vec<&str> = exec_val.split_whitespace().collect();
    if let Some(idx) = parts.iter().position(|p| p.starts_with('%')) {
        let mut new_parts = Vec::with_capacity(parts.len() + 1);
        new_parts.extend_from_slice(&parts[..idx]);
        new_parts.push(flag);
        new_parts.extend_from_slice(&parts[idx..]);
        new_parts.join(" ")
    } else {
        format!("{exec_val} {flag}")
    }
}

// ---------------------------------------------------------------------------
// Linux implementation
// ---------------------------------------------------------------------------

#[cfg(target_os = "linux")]
fn linux_home() -> Result<PathBuf> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| anyhow!("HOME environment variable is not set"))
}

#[cfg(target_os = "linux")]
fn linux_applications_dir() -> Result<PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") {
        if !xdg.is_empty() {
            return Ok(PathBuf::from(xdg).join("applications"));
        }
    }
    Ok(linux_home()?.join(".local/share/applications"))
}

#[cfg(target_os = "linux")]
fn linux_candidate_sources() -> Vec<PathBuf> {
    let mut candidates = vec![
        PathBuf::from("/usr/share/applications/zen.desktop"),
        PathBuf::from("/usr/share/applications/zen-browser.desktop"),
        PathBuf::from("/usr/local/share/applications/zen.desktop"),
        PathBuf::from("/var/lib/flatpak/exports/share/applications/app.zen_browser.zen.desktop"),
    ];
    if let Ok(home) = linux_home() {
        candidates.push(home.join(".local/share/flatpak/exports/share/applications/app.zen_browser.zen.desktop"));
    }
    candidates
}

#[cfg(target_os = "linux")]
fn linux_find_desktop_files() -> Result<(Option<PathBuf>, Option<PathBuf>)> {
    let user_apps = linux_applications_dir()?;
    let sources = linux_candidate_sources();

    // Prefer an existing source file paired with its corresponding user override path.
    for src in &sources {
        if src.exists() {
            let file_name = src.file_name().unwrap();
            return Ok((Some(src.clone()), Some(user_apps.join(file_name))));
        }
    }

    // Fall back to checking whether a user override already exists on its own.
    for name in ["zen.desktop", "zen-browser.desktop", "app.zen_browser.zen.desktop"] {
        let user_path = user_apps.join(name);
        if user_path.exists() {
            return Ok((None, Some(user_path)));
        }
    }

    Ok((None, None))
}

#[cfg(target_os = "linux")]
fn linux_refresh_desktop_caches(apps_dir: &Path, messages: &mut Vec<String>) {
    if let Ok(status) = Command::new("update-desktop-database")
        .arg(apps_dir)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
    {
        if status.success() {
            messages.push("Refreshed desktop database (update-desktop-database).".to_string());
        }
    }

    if let Ok(status) = Command::new("kbuildsycoca6")
        .arg("--noincremental")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
    {
        if status.success() {
            messages.push("Refreshed KDE cache (kbuildsycoca6).".to_string());
        }
    }
}

#[cfg(target_os = "linux")]
fn platform_init(opts: InitOptions, host: &str, port: u16, reachable: bool) -> Result<InitReport> {
    let endpoint = format!("{host}:{port}");
    let (source_opt, target_opt) = linux_find_desktop_files()?;

    let mut report = InitReport {
        platform: "linux",
        action: if opts.uninstall {
            "uninstall"
        } else if opts.check {
            "check"
        } else if opts.dry_run {
            "dry-run"
        } else {
            "install"
        },
        configured: false,
        native_host_configured: false,
        native_host_path: None,
        profile_tweaks_configured: false,
        profiles_patched: Vec::new(),
        marionette_reachable: reachable,
        endpoint,
        target_path: target_opt.as_ref().map(|p| p.display().to_string()),
        source_path: source_opt.as_ref().map(|p| p.display().to_string()),
        changes: 0,
        messages: Vec::new(),
        launched: false,
    };

    let target_path = match target_opt {
        Some(p) => p,
        None => {
            report.messages.push(
                "No Zen Browser .desktop file found. You can still launch Zen with `zenctl launch`."
                    .to_string(),
            );
            return Ok(report);
        }
    };

    if opts.check {
        let check_path = if target_path.exists() {
            &target_path
        } else if let Some(ref src) = source_opt {
            src
        } else {
            return Ok(report);
        };
        let content = std::fs::read_to_string(check_path)
            .with_context(|| format!("failed to read {}", check_path.display()))?;
        report.configured = is_desktop_patched(&content);
        if report.configured {
            report.messages.push(format!(
                "Desktop launcher is configured: {}",
                check_path.display()
            ));
        } else {
            report.messages.push(format!(
                "Desktop launcher is NOT configured: {} (run `zenctl init`).",
                check_path.display()
            ));
        }
        return Ok(report);
    }

    if opts.uninstall {
        if target_path.exists() {
            if source_opt.is_some() {
                if opts.dry_run {
                    report.messages.push(format!(
                        "Would remove user override: {}",
                        target_path.display()
                    ));
                } else {
                    std::fs::remove_file(&target_path)
                        .with_context(|| format!("failed to remove {}", target_path.display()))?;
                    report.messages.push(format!(
                        "Removed user override: {}",
                        target_path.display()
                    ));
                    if let Some(parent) = target_path.parent() {
                        linux_refresh_desktop_caches(parent, &mut report.messages);
                    }
                }
                report.changes = 1;
            } else {
                report.messages.push(format!(
                    "Kept {} because no system source desktop file exists.",
                    target_path.display()
                ));
            }
        } else {
            report
                .messages
                .push("No user desktop override to remove.".to_string());
        }
        return Ok(report);
    }

    // Install / update override
    let read_from = if let Some(ref src) = source_opt {
        if target_path.exists() {
            let existing = std::fs::read_to_string(&target_path).unwrap_or_default();
            if is_desktop_patched(&existing) {
                target_path.as_path()
            } else {
                src.as_path()
            }
        } else {
            src.as_path()
        }
    } else {
        target_path.as_path()
    };

    let original = std::fs::read_to_string(read_from)
        .with_context(|| format!("failed to read {}", read_from.display()))?;
    let (patched, changes) = patch_desktop_content(&original);
    let already_installed = target_path.exists()
        && std::fs::read_to_string(&target_path)
            .map(|s| s == patched)
            .unwrap_or(false);

    if already_installed {
        report.configured = true;
        report.changes = 0;
        report.messages.push(format!(
            "Desktop launcher already up to date: {}",
            target_path.display()
        ));
        return Ok(report);
    }

    report.changes = changes.max(1);
    if opts.dry_run {
        report.configured = is_desktop_patched(&patched);
        report.messages.push(format!(
            "Would write {} ({} Exec= line(s) patched).",
            target_path.display(),
            changes
        ));
        return Ok(report);
    }

    if let Some(parent) = target_path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("failed to create {}", parent.display()))?;
    }
    std::fs::write(&target_path, &patched)
        .with_context(|| format!("failed to write {}", target_path.display()))?;
    report.configured = is_desktop_patched(&patched);
    report.messages.push(format!(
        "Wrote {} ({} Exec= line(s) patched).",
        target_path.display(),
        changes
    ));
    if let Some(parent) = target_path.parent() {
        linux_refresh_desktop_caches(parent, &mut report.messages);
    }
    if !reachable {
        report.messages.push(
            "Restart Zen Browser (or run `zenctl launch --wait 10`) to activate Marionette."
                .to_string(),
        );
    }
    Ok(report)
}

#[cfg(target_os = "linux")]
fn build_launch_command(bin_override: Option<&str>, marionette: bool) -> Result<Command> {
    if let Some(bin) = bin_override {
        return Ok(Command::new(bin));
    }
    for candidate in [
        "/opt/zen-browser-bin/zen-bin",
        "/usr/bin/zen-browser",
        "/usr/bin/zen",
    ] {
        if Path::new(candidate).exists() {
            return Ok(Command::new(candidate));
        }
    }
    // Check Flatpak fallback
    if let Ok(status) = Command::new("flatpak")
        .args(["info", "app.zen_browser.zen"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
    {
        if status.success() {
            let mut cmd = Command::new("flatpak");
            if marionette {
                cmd.args(["run", "--env=MOZ_REMOTE_ALLOW_SYSTEM_ACCESS=1", "app.zen_browser.zen"]);
            } else {
                cmd.args(["run", "app.zen_browser.zen"]);
            }
            return Ok(cmd);
        }
    }
    Err(anyhow!(
        "Could not locate Zen Browser executable. Pass --bin <PATH> to `zenctl launch`."
    ))
}

// ---------------------------------------------------------------------------
// Windows implementation
// ---------------------------------------------------------------------------

#[cfg(target_os = "windows")]
fn windows_find_zen_exe() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    for var in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
        if let Some(base) = std::env::var_os(var) {
            let base = PathBuf::from(base);
            candidates.push(base.join("Zen Browser").join("zen.exe"));
            candidates.push(base.join("zen").join("zen.exe"));
        }
    }
    candidates.into_iter().find(|p| p.exists())
}

#[cfg(target_os = "windows")]
fn platform_init(opts: InitOptions, host: &str, port: u16, reachable: bool) -> Result<InitReport> {
    let endpoint = format!("{host}:{port}");
    let exe = windows_find_zen_exe();
    let mut report = InitReport {
        platform: "windows",
        action: if opts.uninstall {
            "uninstall"
        } else if opts.check {
            "check"
        } else if opts.dry_run {
            "dry-run"
        } else {
            "install"
        },
        configured: false,
        native_host_configured: false,
        native_host_path: None,
        profile_tweaks_configured: false,
        profiles_patched: Vec::new(),
        marionette_reachable: reachable,
        endpoint,
        target_path: None,
        source_path: exe.as_ref().map(|p| p.display().to_string()),
        changes: 0,
        messages: Vec::new(),
        launched: false,
    };

    if opts.check {
        let env_set = std::env::var("MOZ_REMOTE_ALLOW_SYSTEM_ACCESS")
            .map(|v| v == "1")
            .unwrap_or(false);
        let out = Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                "[Environment]::GetEnvironmentVariable('MOZ_REMOTE_ALLOW_SYSTEM_ACCESS','User')",
            ])
            .output();
        let user_env_set = out
            .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "1")
            .unwrap_or(false);
        report.configured = env_set || user_env_set;
        report.messages.push(format!(
            "User env MOZ_REMOTE_ALLOW_SYSTEM_ACCESS=1: {}",
            if user_env_set { "set" } else { "not set" }
        ));
        return Ok(report);
    }

    if opts.dry_run {
        report.messages.push(if opts.uninstall {
            "Would remove user env MOZ_REMOTE_ALLOW_SYSTEM_ACCESS and strip --marionette from Zen shortcuts.".to_string()
        } else {
            "Would set user env MOZ_REMOTE_ALLOW_SYSTEM_ACCESS=1 and add --marionette to Zen shortcuts.".to_string()
        });
        return Ok(report);
    }

    let ps_script = if opts.uninstall {
        r#"
[Environment]::SetEnvironmentVariable('MOZ_REMOTE_ALLOW_SYSTEM_ACCESS', $null, 'User')
$ws = New-Object -ComObject WScript.Shell
$dirs = @(
  "$env:APPDATA\Microsoft\Windows\Start Menu\Programs",
  "$env:USERPROFILE\Desktop",
  "$env:APPDATA\Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar"
)
$count = 0
foreach ($d in $dirs) {
  if (Test-Path $d) {
    Get-ChildItem -Path $d -Filter '*.lnk' -Recurse -ErrorAction SilentlyContinue | ForEach-Object {
      $sc = $ws.CreateShortcut($_.FullName)
      if ($sc.TargetPath -match 'zen\.exe$' -and $sc.Arguments -match '--marionette') {
        $sc.Arguments = ($sc.Arguments -replace '\s*--marionette\s*', ' ').Trim()
        $sc.Save()
        $count++
      }
    }
  }
}
Write-Output "SHORTCUTS=$count"
"#
    } else {
        r#"
[Environment]::SetEnvironmentVariable('MOZ_REMOTE_ALLOW_SYSTEM_ACCESS', '1', 'User')
$ws = New-Object -ComObject WScript.Shell
$dirs = @(
  "$env:APPDATA\Microsoft\Windows\Start Menu\Programs",
  "$env:USERPROFILE\Desktop",
  "$env:APPDATA\Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar"
)
$count = 0
foreach ($d in $dirs) {
  if (Test-Path $d) {
    Get-ChildItem -Path $d -Filter '*.lnk' -Recurse -ErrorAction SilentlyContinue | ForEach-Object {
      $sc = $ws.CreateShortcut($_.FullName)
      if ($sc.TargetPath -match 'zen\.exe$' -and $sc.Arguments -notmatch '--marionette') {
        $sc.Arguments = ("--marionette " + $sc.Arguments).Trim()
        $sc.Save()
        $count++
      }
    }
  }
}
Write-Output "SHORTCUTS=$count"
"#
    };

    let output = Command::new("powershell")
        .args(["-NoProfile", "-Command", ps_script])
        .output()
        .context("failed to run PowerShell to configure Windows environment/shortcuts")?;

    if !output.status.success() {
        bail!(
            "PowerShell setup failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let updated = stdout
        .lines()
        .find_map(|l| l.strip_prefix("SHORTCUTS="))
        .and_then(|v| v.trim().parse::<usize>().ok())
        .unwrap_or(0);
    report.changes = updated + 1;
    report.configured = !opts.uninstall;
    report.messages.push(if opts.uninstall {
        format!("Removed MOZ_REMOTE_ALLOW_SYSTEM_ACCESS and updated {updated} shortcut(s).")
    } else {
        format!("Set MOZ_REMOTE_ALLOW_SYSTEM_ACCESS=1 (User) and updated {updated} shortcut(s).")
    });
    if !opts.uninstall && !reachable {
        report
            .messages
            .push("Restart Zen Browser to activate Marionette.".to_string());
    }
    Ok(report)
}

#[cfg(target_os = "windows")]
fn build_launch_command(bin_override: Option<&str>, _marionette: bool) -> Result<Command> {
    if let Some(bin) = bin_override {
        return Ok(Command::new(bin));
    }
    if let Some(exe) = windows_find_zen_exe() {
        return Ok(Command::new(exe));
    }
    Err(anyhow!(
        "Could not locate zen.exe. Pass --bin <PATH> to `zenctl launch`."
    ))
}

// ---------------------------------------------------------------------------
// macOS implementation
// ---------------------------------------------------------------------------

#[cfg(target_os = "macos")]
fn macos_find_zen_bin() -> Option<PathBuf> {
    let mut roots = vec![PathBuf::from("/Applications")];
    if let Some(home) = std::env::var_os("HOME") {
        roots.push(PathBuf::from(home).join("Applications"));
    }
    for root in roots {
        for app in ["Zen Browser.app", "Zen.app"] {
            let bin = root.join(app).join("Contents/MacOS/zen");
            if bin.exists() {
                return Some(bin);
            }
        }
    }
    None
}

#[cfg(target_os = "macos")]
fn macos_launch_agent_path() -> Result<PathBuf> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| anyhow!("HOME environment variable is not set"))?;
    Ok(home.join("Library/LaunchAgents/io.zenctl.marionette-env.plist"))
}

#[cfg(target_os = "macos")]
fn macos_wrapper_path() -> Result<PathBuf> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| anyhow!("HOME environment variable is not set"))?;
    Ok(home.join(".local/bin/zen-marionette"))
}

#[cfg(target_os = "macos")]
fn platform_init(opts: InitOptions, host: &str, port: u16, reachable: bool) -> Result<InitReport> {
    let endpoint = format!("{host}:{port}");
    let plist_path = macos_launch_agent_path()?;
    let wrapper_path = macos_wrapper_path()?;
    let zen_bin = macos_find_zen_bin();

    let mut report = InitReport {
        platform: "macos",
        action: if opts.uninstall {
            "uninstall"
        } else if opts.check {
            "check"
        } else if opts.dry_run {
            "dry-run"
        } else {
            "install"
        },
        configured: false,
        native_host_configured: false,
        native_host_path: None,
        profile_tweaks_configured: false,
        profiles_patched: Vec::new(),
        marionette_reachable: reachable,
        endpoint,
        target_path: Some(plist_path.display().to_string()),
        source_path: zen_bin.as_ref().map(|p| p.display().to_string()),
        changes: 0,
        messages: Vec::new(),
        launched: false,
    };

    if opts.check {
        report.configured = plist_path.exists() && wrapper_path.exists();
        report.messages.push(format!(
            "LaunchAgent: {} ({})",
            plist_path.display(),
            if plist_path.exists() { "present" } else { "missing" }
        ));
        report.messages.push(format!(
            "Wrapper: {} ({})",
            wrapper_path.display(),
            if wrapper_path.exists() { "present" } else { "missing" }
        ));
        return Ok(report);
    }

    if opts.uninstall {
        if opts.dry_run {
            report.messages.push(format!(
                "Would remove {} and {}.",
                plist_path.display(),
                wrapper_path.display()
            ));
            return Ok(report);
        }
        let _ = Command::new("launchctl")
            .args(["unsetenv", "MOZ_REMOTE_ALLOW_SYSTEM_ACCESS"])
            .status();
        if plist_path.exists() {
            std::fs::remove_file(&plist_path)?;
            report.changes += 1;
        }
        if wrapper_path.exists() {
            std::fs::remove_file(&wrapper_path)?;
            report.changes += 1;
        }
        report
            .messages
            .push("Removed LaunchAgent and wrapper script.".to_string());
        return Ok(report);
    }

    let plist_content = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>io.zenctl.marionette-env</string>
  <key>ProgramArguments</key>
  <array>
    <string>/bin/launchctl</string>
    <string>setenv</string>
    <string>MOZ_REMOTE_ALLOW_SYSTEM_ACCESS</string>
    <string>1</string>
  </array>
  <key>RunAtLoad</key>
  <true/>
</dict>
</plist>
"#;

    let bin_str = zen_bin
        .as_ref()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "/Applications/Zen Browser.app/Contents/MacOS/zen".to_string());
    let wrapper_content = format!(
        "#!/bin/sh\nexport MOZ_REMOTE_ALLOW_SYSTEM_ACCESS=1\nexec {} --marionette \"$@\"\n",
        posix_single_quote(&bin_str)
    );

    if opts.dry_run {
        report.configured = true;
        report.changes = 2;
        report.messages.push(format!(
            "Would write {} and {}.",
            plist_path.display(),
            wrapper_path.display()
        ));
        return Ok(report);
    }

    if let Some(parent) = plist_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&plist_path, plist_content)?;
    if let Some(parent) = wrapper_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&wrapper_path, wrapper_content)?;
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(&wrapper_path)?.permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&wrapper_path, perms)?;
    }
    let _ = Command::new("launchctl")
        .args(["setenv", "MOZ_REMOTE_ALLOW_SYSTEM_ACCESS", "1"])
        .status();

    report.configured = true;
    report.changes = 2;
    report.messages.push(format!(
        "Installed LaunchAgent ({}) and wrapper ({}).",
        plist_path.display(),
        wrapper_path.display()
    ));
    report.messages.push(
        "Use `zenctl launch` or `~/.local/bin/zen-marionette` to start Zen with Marionette."
            .to_string(),
    );
    Ok(report)
}

#[cfg(target_os = "macos")]
fn build_launch_command(bin_override: Option<&str>, _marionette: bool) -> Result<Command> {
    if let Some(bin) = bin_override {
        return Ok(Command::new(bin));
    }
    if let Some(bin) = macos_find_zen_bin() {
        return Ok(Command::new(bin));
    }
    Err(anyhow!(
        "Could not locate Zen Browser.app. Pass --bin <PATH> to `zenctl launch`."
    ))
}

#[cfg(target_os = "linux")]
fn linux_native_host_paths() -> Result<(PathBuf, PathBuf)> {
    let home = linux_home()?;
    let data_home = std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".local/share"));
    let wrapper = data_home.join("zenctl").join("native-host.sh");
    let manifest = home
        .join(".mozilla/native-messaging-hosts")
        .join(format!("{NATIVE_HOST_NAME}.json"));
    Ok((wrapper, manifest))
}

#[cfg(target_os = "linux")]
fn platform_native_host(opts: InitOptions) -> Result<(bool, Option<PathBuf>, usize, Vec<String>)> {
    unix_native_host(opts, linux_native_host_paths()?)
}

#[cfg(target_os = "macos")]
fn macos_native_host_paths() -> Result<(PathBuf, PathBuf)> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| anyhow!("HOME environment variable is not set"))?;
    let wrapper = home.join(".local/share/zenctl/native-host.sh");
    let manifest = home
        .join("Library/Application Support/Mozilla/NativeMessagingHosts")
        .join(format!("{NATIVE_HOST_NAME}.json"));
    Ok((wrapper, manifest))
}

#[cfg(target_os = "macos")]
fn platform_native_host(opts: InitOptions) -> Result<(bool, Option<PathBuf>, usize, Vec<String>)> {
    unix_native_host(opts, macos_native_host_paths()?)
}

#[cfg(any(unix, test))]
fn posix_single_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

#[cfg(unix)]
fn unix_native_host(
    opts: InitOptions,
    (wrapper, manifest): (PathBuf, PathBuf),
) -> Result<(bool, Option<PathBuf>, usize, Vec<String>)> {
    use std::os::unix::fs::PermissionsExt;
    let mut msgs = Vec::new();
    let exe_path = std::env::current_exe()
        .and_then(std::fs::canonicalize)
        .unwrap_or_else(|_| PathBuf::from("zenctl"));
    let exe_quoted = posix_single_quote(&exe_path.display().to_string());
    let wrapper_content = format!("#!/bin/sh\nexec {exe_quoted} native-host\n");
    let manifest_json = serde_json::to_string_pretty(&build_native_host_manifest(&wrapper))? + "\n";

    if opts.check {
        let configured = wrapper.exists() && manifest.exists();
        msgs.push(if configured {
            format!("Native host manifest is configured: {}", manifest.display())
        } else {
            format!(
                "Native host manifest is NOT configured: {} (run `zenctl init`).",
                manifest.display()
            )
        });
        return Ok((configured, Some(manifest), 0, msgs));
    }

    if opts.uninstall {
        let mut changes = 0;
        for path in [&manifest, &wrapper] {
            if path.exists() {
                if opts.dry_run {
                    msgs.push(format!("Would remove {}.", path.display()));
                } else {
                    std::fs::remove_file(path)
                        .with_context(|| format!("failed to remove {}", path.display()))?;
                    msgs.push(format!("Removed {}.", path.display()));
                }
                changes += 1;
            }
        }
        return Ok((false, Some(manifest), changes, msgs));
    }

    let wrapper_ok = std::fs::read_to_string(&wrapper)
        .map(|s| s == wrapper_content)
        .unwrap_or(false);
    let manifest_ok = std::fs::read_to_string(&manifest)
        .map(|s| s == manifest_json)
        .unwrap_or(false);
    if wrapper_ok && manifest_ok {
        msgs.push(format!(
            "Native host already up to date: {}",
            manifest.display()
        ));
        return Ok((true, Some(manifest), 0, msgs));
    }

    let mut changes = 0;
    if !wrapper_ok {
        changes += 1;
        if opts.dry_run {
            msgs.push(format!("Would write wrapper: {}", wrapper.display()));
        } else {
            if let Some(parent) = wrapper.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&wrapper, &wrapper_content)?;
            let mut perms = std::fs::metadata(&wrapper)?.permissions();
            perms.set_mode(0o755);
            std::fs::set_permissions(&wrapper, perms)?;
            msgs.push(format!("Wrote native host wrapper: {}", wrapper.display()));
        }
    }
    if !manifest_ok {
        changes += 1;
        if opts.dry_run {
            msgs.push(format!("Would write manifest: {}", manifest.display()));
        } else {
            if let Some(parent) = manifest.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&manifest, &manifest_json)?;
            msgs.push(format!("Wrote native host manifest: {}", manifest.display()));
        }
    }
    Ok((true, Some(manifest), changes, msgs))
}

#[cfg(target_os = "windows")]
fn platform_native_host(opts: InitOptions) -> Result<(bool, Option<PathBuf>, usize, Vec<String>)> {
    let mut msgs = Vec::new();
    let local_app_data = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .ok_or_else(|| anyhow!("LOCALAPPDATA environment variable is not set"))?;
    let base_dir = local_app_data.join("zenctl");
    let wrapper = base_dir.join("native-host.cmd");
    let manifest = base_dir.join(format!("{NATIVE_HOST_NAME}.json"));
    let reg_key = format!(r"HKCU\Software\Mozilla\NativeMessagingHosts\{NATIVE_HOST_NAME}");

    let exe_path = std::env::current_exe()
        .and_then(|p| std::fs::canonicalize(p))
        .unwrap_or_else(|_| PathBuf::from("zenctl.exe"));
    let wrapper_content = format!("@echo off\r\n\"{}\" native-host\r\n", exe_path.display());
    let manifest_json = serde_json::to_string_pretty(&build_native_host_manifest(&wrapper))? + "\r\n";

    if opts.check {
        let configured = wrapper.exists() && manifest.exists();
        msgs.push(if configured {
            format!("Native host manifest is configured: {}", manifest.display())
        } else {
            format!(
                "Native host manifest is NOT configured: {} (run `zenctl init`).",
                manifest.display()
            )
        });
        return Ok((configured, Some(manifest), 0, msgs));
    }

    if opts.uninstall {
        if opts.dry_run {
            msgs.push(format!(
                "Would remove {}, {}, and registry key {}.",
                manifest.display(),
                wrapper.display(),
                reg_key
            ));
            return Ok((false, Some(manifest), 1, msgs));
        }
        let _ = Command::new("reg").args(["delete", &reg_key, "/f"]).status();
        let mut changes = 0;
        for path in [&manifest, &wrapper] {
            if path.exists() {
                std::fs::remove_file(path)?;
                changes += 1;
            }
        }
        msgs.push("Removed native host manifest, wrapper, and registry key.".to_string());
        return Ok((false, Some(manifest), changes, msgs));
    }

    if opts.dry_run {
        msgs.push(format!(
            "Would write {}, {}, and register {}.",
            wrapper.display(),
            manifest.display(),
            reg_key
        ));
        return Ok((true, Some(manifest), 3, msgs));
    }

    std::fs::create_dir_all(&base_dir)?;
    std::fs::write(&wrapper, wrapper_content)?;
    std::fs::write(&manifest, manifest_json)?;
    let status = Command::new("reg")
        .args([
            "add",
            &reg_key,
            "/ve",
            "/t",
            "REG_SZ",
            "/d",
            &manifest.display().to_string(),
            "/f",
        ])
        .status()
        .context("failed to run reg.exe for Native Messaging host")?;
    if !status.success() {
        bail!("failed to register Native Messaging host key {reg_key}");
    }
    msgs.push(format!("Registered native host manifest: {}", manifest.display()));
    Ok((true, Some(manifest), 3, msgs))
}

// ---------------------------------------------------------------------------
// Zen profile discovery and idempotent userChrome.css / user.js tweaks
// ---------------------------------------------------------------------------

/// Insert or replace a marker-delimited block inside a text file.
/// Returns `(updated_content, changed)`.
pub fn upsert_managed_block(
    existing: &str,
    start_marker: &str,
    end_marker: &str,
    block_body: &str,
) -> (String, bool) {
    let block = format!("{start_marker}\n{block_body}\n{end_marker}");
    if let (Some(start), Some(end_rel)) = (existing.find(start_marker), existing.find(end_marker)) {
        if end_rel >= start {
            let end = end_rel + end_marker.len();
            let mut updated = String::with_capacity(existing.len() + block.len());
            updated.push_str(&existing[..start]);
            updated.push_str(&block);
            updated.push_str(&existing[end..]);
            let changed = updated != existing;
            return (updated, changed);
        }
    }

    let mut updated = existing.to_string();
    if !updated.is_empty() && !updated.ends_with('\n') {
        updated.push('\n');
    }
    if !updated.is_empty() {
        updated.push('\n');
    }
    updated.push_str(&block);
    updated.push('\n');
    (updated, true)
}

/// Remove a marker-delimited block from a text file if present.
/// Returns `(updated_content, changed)`.
pub fn remove_managed_block(
    existing: &str,
    start_marker: &str,
    end_marker: &str,
) -> (String, bool) {
    let (Some(start), Some(end_rel)) = (existing.find(start_marker), existing.find(end_marker))
    else {
        return (existing.to_string(), false);
    };
    if end_rel < start {
        return (existing.to_string(), false);
    }

    let mut end = end_rel + end_marker.len();
    if existing[end..].starts_with("\r\n") {
        end += 2;
    } else if existing[end..].starts_with('\n') {
        end += 1;
    }

    let before = existing[..start].trim_end_matches(&['\r', '\n'][..]);
    let after = existing[end..].trim_start_matches(&['\r', '\n'][..]);
    let mut updated = String::new();
    if !before.is_empty() {
        updated.push_str(before);
        updated.push('\n');
        if !after.is_empty() {
            updated.push('\n');
        }
    }
    if !after.is_empty() {
        updated.push_str(after);
        if !updated.ends_with('\n') {
            updated.push('\n');
        }
    }
    (updated, true)
}

/// Parse profile paths from a Firefox/Zen `profiles.ini` file relative to `base_dir`.
pub fn parse_profiles_ini(content: &str, base_dir: &Path) -> Vec<PathBuf> {
    let mut profiles = Vec::new();
    let mut in_profile_section = false;
    let mut is_relative = true;
    let mut path_val: Option<String> = None;

    let flush = |profiles: &mut Vec<PathBuf>, is_rel: bool, path: &mut Option<String>| {
        if let Some(raw) = path.take() {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                let resolved = if is_rel {
                    base_dir.join(trimmed)
                } else {
                    PathBuf::from(trimmed)
                };
                profiles.push(resolved);
            }
        }
    };

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            if in_profile_section {
                flush(&mut profiles, is_relative, &mut path_val);
            }
            let section = &trimmed[1..trimmed.len() - 1];
            in_profile_section = section.starts_with("Profile");
            is_relative = true;
            path_val = None;
            continue;
        }
        if !in_profile_section {
            continue;
        }
        if let Some(v) = trimmed.strip_prefix("IsRelative=") {
            is_relative = v.trim() != "0";
        } else if let Some(v) = trimmed.strip_prefix("Path=") {
            path_val = Some(v.to_string());
        }
    }
    if in_profile_section {
        flush(&mut profiles, is_relative, &mut path_val);
    }

    profiles
}

fn candidate_zen_profile_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    #[cfg(target_os = "linux")]
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        roots.push(home.join(".config/zen"));
        roots.push(home.join(".zen"));
        roots.push(home.join(".var/app/app.zen_browser.zen/.zen"));
    }
    #[cfg(target_os = "macos")]
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        roots.push(home.join("Library/Application Support/zen"));
    }
    #[cfg(target_os = "windows")]
    if let Some(appdata) = std::env::var_os("APPDATA").map(PathBuf::from) {
        roots.push(appdata.join("zen"));
    }
    roots
}

fn discover_zen_profiles() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for root in candidate_zen_profile_roots() {
        let ini = root.join("profiles.ini");
        if !ini.exists() {
            continue;
        }
        let Ok(content) = std::fs::read_to_string(&ini) else {
            continue;
        };
        for p in parse_profiles_ini(&content, &root) {
            if !p.exists() {
                continue;
            }
            let canon = std::fs::canonicalize(&p).unwrap_or_else(|_| p.clone());
            if !out
                .iter()
                .any(|existing| std::fs::canonicalize(existing).unwrap_or_else(|_| existing.clone()) == canon)
            {
                out.push(p);
            }
        }
    }
    out
}

fn apply_profile_tweaks(opts: InitOptions) -> Result<(bool, Vec<String>, usize, Vec<String>)> {
    let profiles = discover_zen_profiles();
    let mut msgs = Vec::new();
    if profiles.is_empty() {
        msgs.push("No Zen Browser profiles found for userChrome.css / user.js tweaks.".to_string());
        return Ok((false, Vec::new(), 0, msgs));
    }

    let mut all_configured = true;
    let mut patched_paths = Vec::new();
    let mut total_changes = 0usize;

    for profile in profiles {
        let css_path = profile.join("chrome").join("userChrome.css");
        let userjs_path = profile.join("user.js");

        let css_existing = std::fs::read_to_string(&css_path).unwrap_or_default();
        let userjs_existing = std::fs::read_to_string(&userjs_path).unwrap_or_default();

        if opts.check {
            let css_ok = css_existing.contains(CSS_START_MARKER) && css_existing.contains(CSS_END_MARKER);
            let js_ok = userjs_existing.contains(USERJS_START_MARKER)
                && userjs_existing.contains(USERJS_END_MARKER);
            if css_ok && js_ok {
                patched_paths.push(profile.display().to_string());
                msgs.push(format!(
                    "Profile tweaks configured (hide robot + resizable sidebar): {}",
                    profile.display()
                ));
            } else {
                all_configured = false;
                msgs.push(format!(
                    "Profile tweaks NOT configured: {} (run `zenctl init`).",
                    profile.display()
                ));
            }
            continue;
        }

        if opts.uninstall {
            let (css_new, css_changed) =
                remove_managed_block(&css_existing, CSS_START_MARKER, CSS_END_MARKER);
            let (js_new, js_changed) =
                remove_managed_block(&userjs_existing, USERJS_START_MARKER, USERJS_END_MARKER);
            if css_changed {
                total_changes += 1;
                if opts.dry_run {
                    msgs.push(format!("Would remove zenctl block from {}", css_path.display()));
                } else if css_new.trim().is_empty() {
                    let _ = std::fs::remove_file(&css_path);
                    msgs.push(format!("Removed {}", css_path.display()));
                } else {
                    std::fs::write(&css_path, &css_new)?;
                    msgs.push(format!("Removed zenctl block from {}", css_path.display()));
                }
            }
            if js_changed {
                total_changes += 1;
                if opts.dry_run {
                    msgs.push(format!("Would remove zenctl block from {}", userjs_path.display()));
                } else if js_new.trim().is_empty() {
                    let _ = std::fs::remove_file(&userjs_path);
                    msgs.push(format!("Removed {}", userjs_path.display()));
                } else {
                    std::fs::write(&userjs_path, &js_new)?;
                    msgs.push(format!("Removed zenctl block from {}", userjs_path.display()));
                }
            }
            all_configured = false;
            continue;
        }

        let (css_new, css_changed) = upsert_managed_block(
            &css_existing,
            CSS_START_MARKER,
            CSS_END_MARKER,
            CSS_BLOCK_BODY,
        );
        let (js_new, js_changed) = upsert_managed_block(
            &userjs_existing,
            USERJS_START_MARKER,
            USERJS_END_MARKER,
            USERJS_BLOCK_BODY,
        );

        if css_changed {
            total_changes += 1;
            if opts.dry_run {
                msgs.push(format!("Would update {}", css_path.display()));
            } else {
                if let Some(parent) = css_path.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::write(&css_path, &css_new)
                    .with_context(|| format!("failed to write {}", css_path.display()))?;
                msgs.push(format!("Updated {} (hide robot + resizable sidebar).", css_path.display()));
            }
        }
        if js_changed {
            total_changes += 1;
            if opts.dry_run {
                msgs.push(format!("Would update {}", userjs_path.display()));
            } else {
                std::fs::write(&userjs_path, &js_new)
                    .with_context(|| format!("failed to write {}", userjs_path.display()))?;
                msgs.push(format!(
                    "Updated {} (enabled userChrome.css stylesheets).",
                    userjs_path.display()
                ));
            }
        }
        if !css_changed && !js_changed {
            msgs.push(format!(
                "Profile tweaks already up to date: {}",
                profile.display()
            ));
        }
        patched_paths.push(profile.display().to_string());
    }

    Ok((all_configured, patched_paths, total_changes, msgs))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patches_native_desktop_and_skips_profile_manager() {
        let sample = "\
[Desktop Entry]
Name=Zen Browser
Exec=/opt/zen-browser-bin/zen-bin %u
Actions=new-window;new-blank-window;new-private-window;profilemanager;

[Desktop Action new-window]
Exec=/opt/zen-browser-bin/zen-bin %u

[Desktop Action new-blank-window]
Exec=/opt/zen-browser-bin/zen-bin --blank-window %u

[Desktop Action new-private-window]
Exec=/opt/zen-browser-bin/zen-bin --private-window %u

[Desktop Action profilemanager]
Exec=/opt/zen-browser-bin/zen-bin --ProfileManager %u
";
        assert!(!is_desktop_patched(sample));
        let (patched, changes) = patch_desktop_content(sample);
        assert_eq!(changes, 4);
        assert!(is_desktop_patched(&patched));
        assert!(patched.contains(
            "Exec=env MOZ_REMOTE_ALLOW_SYSTEM_ACCESS=1 /opt/zen-browser-bin/zen-bin --marionette %u"
        ));
        assert!(patched.contains(
            "Exec=env MOZ_REMOTE_ALLOW_SYSTEM_ACCESS=1 /opt/zen-browser-bin/zen-bin --blank-window --marionette %u"
        ));
        assert!(patched.contains(
            "Exec=env MOZ_REMOTE_ALLOW_SYSTEM_ACCESS=1 /opt/zen-browser-bin/zen-bin --private-window --marionette %u"
        ));
        assert!(patched.contains("Exec=/opt/zen-browser-bin/zen-bin --ProfileManager %u"));

        // Idempotency check
        let (patched2, changes2) = patch_desktop_content(&patched);
        assert_eq!(changes2, 0);
        assert_eq!(patched2, patched);
    }

    #[test]
    fn detects_existing_marionette_flag_without_duplicating() {
        let already = "\
[Desktop Entry]
Exec=env MOZ_REMOTE_ALLOW_SYSTEM_ACCESS=1 /opt/zen-browser-bin/zen-bin --marionette %u
";
        assert!(is_desktop_patched(already));
        let (out, changes) = patch_desktop_content(already);
        assert_eq!(changes, 0);
        assert_eq!(out, already);
    }

    #[test]
    fn patches_flatpak_exec_entry() {
        let sample = "\
[Desktop Entry]
Exec=/usr/bin/flatpak run --branch=stable --command=zen app.zen_browser.zen @@u %u @@
";
        let (patched, changes) = patch_desktop_content(sample);
        assert_eq!(changes, 1);
        assert!(is_desktop_patched(&patched));
        assert!(patched.contains("--env=MOZ_REMOTE_ALLOW_SYSTEM_ACCESS=1"));
        assert!(patched.contains("--marionette"));

        let (patched2, changes2) = patch_desktop_content(&patched);
        assert_eq!(changes2, 0);
        assert_eq!(patched2, patched);
    }

    #[test]
    fn patches_old_marionette_only_entry_by_adding_env() {
        let sample = "\
[Desktop Entry]
Exec=/opt/zen-browser-bin/zen-bin --marionette %u
";
        assert!(!is_desktop_patched(sample));
        let (patched, changes) = patch_desktop_content(sample);
        assert_eq!(changes, 1);
        assert!(is_desktop_patched(&patched));
        assert_eq!(patched.matches("--marionette").count(), 1);
        assert!(patched.contains("env MOZ_REMOTE_ALLOW_SYSTEM_ACCESS=1"));
    }

    #[test]
    fn builds_valid_native_host_manifest() {
        let path = Path::new("/home/user/.local/share/zenctl/native-host.sh");
        let manifest = build_native_host_manifest(path);
        assert_eq!(manifest["name"], NATIVE_HOST_NAME);
        assert_eq!(manifest["type"], "stdio");
        assert_eq!(manifest["path"], "/home/user/.local/share/zenctl/native-host.sh");
        assert_eq!(manifest["allowed_extensions"], json!([EXTENSION_ID]));
    }

    #[test]
    fn parses_profiles_ini_relative_and_absolute() {
        let sample = "\
[Profile1]
Name=Default Profile
IsRelative=1
Path=abc123.Default Profile
Default=1

[Profile0]
Name=Custom
IsRelative=0
Path=/tmp/custom-profile

[General]
StartWithLastProfile=1
";
        let base = Path::new("/home/user/.config/zen");
        let found = parse_profiles_ini(sample, base);
        assert_eq!(
            found,
            vec![
                PathBuf::from("/home/user/.config/zen/abc123.Default Profile"),
                PathBuf::from("/tmp/custom-profile"),
            ]
        );
    }

    #[test]
    fn upsert_and_remove_managed_block_is_idempotent() {
        let initial = "/* user rule */\n.foo { color: red; }\n";
        let (inserted, changed1) = upsert_managed_block(
            initial,
            CSS_START_MARKER,
            CSS_END_MARKER,
            "#remote-control-box { display: none; }",
        );
        assert!(changed1);
        assert!(inserted.contains(".foo { color: red; }"));
        assert!(inserted.contains("#remote-control-box { display: none; }"));

        // Re-running identical content is a no-op.
        let (again, changed2) = upsert_managed_block(
            &inserted,
            CSS_START_MARKER,
            CSS_END_MARKER,
            "#remote-control-box { display: none; }",
        );
        assert!(!changed2);
        assert_eq!(again, inserted);

        // Updating body replaces only the delimited block.
        let (updated, changed3) = upsert_managed_block(
            &again,
            CSS_START_MARKER,
            CSS_END_MARKER,
            "#remote-control-box { display: none !important; }",
        );
        assert!(changed3);
        assert!(updated.contains(".foo { color: red; }"));
        assert_eq!(updated.matches(CSS_START_MARKER).count(), 1);
        assert!(updated.contains("display: none !important;"));

        // Removing block preserves user rules cleanly.
        let (removed, changed4) =
            remove_managed_block(&updated, CSS_START_MARKER, CSS_END_MARKER);
        assert!(changed4);
        assert_eq!(removed.trim(), initial.trim());

        let (removed_again, changed5) =
            remove_managed_block(&removed, CSS_START_MARKER, CSS_END_MARKER);
        assert!(!changed5);
        assert_eq!(removed_again, removed);
    }

    #[test]
    fn posix_single_quote_escapes_quotes_and_metacharacters() {
        assert_eq!(
            posix_single_quote("/home/user/bin/zenctl"),
            "'/home/user/bin/zenctl'"
        );
        assert_eq!(
            posix_single_quote("/tmp/a'b$(id)`whoami`/zenctl"),
            "'/tmp/a'\\''b$(id)`whoami`/zenctl'"
        );
    }

    #[test]
    fn identifies_only_main_zen_processes() {
        assert!(is_zen_main_process(
            "zen-bin",
            &["/opt/zen-browser-bin/zen-bin", "--marionette"]
        ));
        assert!(is_zen_main_process(
            "zen-browser",
            &["/usr/bin/zen-browser"]
        ));
        assert!(!is_zen_main_process(
            "Web Content",
            &["/opt/zen-browser-bin/zen-bin", "-contentproc", "-isForBrowser"]
        ));
        assert!(!is_zen_main_process(
            "forkserver",
            &["/opt/zen-browser-bin/zen-bin", "-contentproc", "-ipcHandle", "0"]
        ));
        assert!(!is_zen_main_process(
            "zenctl",
            &["/home/user/progs/zenctl", "native-host"]
        ));
    }
}
