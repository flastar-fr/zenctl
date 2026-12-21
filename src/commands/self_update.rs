use super::{print_json, ConnConfig};
use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim().strip_prefix('v').unwrap_or(raw.trim());
    let core = trimmed.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

pub fn is_newer_version(latest: &str, current: &str) -> bool {
    match (parse_semver(latest), parse_semver(current)) {
        (Some(l), Some(c)) => l > c,
        _ => latest.trim_start_matches('v') != current.trim_start_matches('v'),
    }
}

pub fn expected_asset_name() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "zenctl-windows-x64.exe"
    }
    #[cfg(target_os = "macos")]
    {
        "zenctl-macos-arm64"
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        "zenctl-linux-x64"
    }
}

pub fn verify_binary_magic(bytes: &[u8]) -> Result<()> {
    if bytes.len() < 4 {
        bail!("Downloaded file is too small ({} bytes)", bytes.len());
    }
    #[cfg(target_os = "linux")]
    if &bytes[..4] != b"\x7fELF" {
        bail!("Downloaded file is not a valid Linux ELF binary");
    }
    #[cfg(target_os = "windows")]
    if &bytes[..2] != b"MZ" {
        bail!("Downloaded file is not a valid Windows PE executable");
    }
    #[cfg(target_os = "macos")]
    {
        let magic = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        if !matches!(
            magic,
            0xfeedface | 0xfeedfacf | 0xcafebabe | 0xcefaedfe | 0xcffaedfe
        ) {
            bail!("Downloaded file is not a valid macOS Mach-O binary");
        }
    }
    Ok(())
}

fn fetch_json_text(url: &str) -> Result<String> {
    #[cfg(not(target_os = "windows"))]
    let output = Command::new("curl")
        .args([
            "-fsSL",
            "-H",
            "User-Agent: zenctl",
            "-H",
            "Accept: application/vnd.github+json",
            url,
        ])
        .output()
        .context("failed to execute `curl`")?;

    #[cfg(target_os = "windows")]
    let output = match Command::new("curl.exe")
        .args([
            "-fsSL",
            "-H",
            "User-Agent: zenctl",
            "-H",
            "Accept: application/vnd.github+json",
            url,
        ])
        .output()
    {
        Ok(o) => o,
        Err(_) => Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                &format!(
                    "(Invoke-WebRequest -UseBasicParsing -Headers @{{'User-Agent'='zenctl';'Accept'='application/vnd.github+json'}} -Uri '{url}').Content"
                ),
            ])
            .output()
            .context("failed to execute curl.exe or PowerShell Invoke-WebRequest")?,
    };

    if !output.status.success() {
        bail!(
            "HTTP request to {url} failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn download_to_file(url: &str, dest: &Path) -> Result<()> {
    #[cfg(not(target_os = "windows"))]
    let status = Command::new("curl")
        .args(["-fsSL", "-H", "User-Agent: zenctl", "-o"])
        .arg(dest)
        .arg(url)
        .status()
        .context("failed to execute `curl` to download release binary")?;

    #[cfg(target_os = "windows")]
    let status = match Command::new("curl.exe")
        .args(["-fsSL", "-H", "User-Agent: zenctl", "-o"])
        .arg(dest)
        .arg(url)
        .status()
    {
        Ok(s) => s,
        Err(_) => Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                &format!(
                    "Invoke-WebRequest -UseBasicParsing -Headers @{{'User-Agent'='zenctl'}} -Uri '{url}' -OutFile '{}'",
                    dest.display()
                ),
            ])
            .status()
            .context("failed to download release binary")?,
    };

    if !status.success() {
        bail!("Failed to download {url}");
    }
    Ok(())
}

fn install_atomically(tmp_path: &Path, exe_path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(tmp_path)?.permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(tmp_path, perms)?;
        std::fs::rename(tmp_path, exe_path).with_context(|| {
            format!(
                "failed to replace {} with {}",
                exe_path.display(),
                tmp_path.display()
            )
        })?;
        // Restart any running native-host so the Zen extension picks up the new binary.
        let _ = Command::new("pkill")
            .args(["-f", "[z]enctl native-host"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        Ok(())
    }
    #[cfg(windows)]
    {
        let old_path = exe_path.with_extension("exe.old");
        let _ = std::fs::remove_file(&old_path);
        std::fs::rename(exe_path, &old_path)
            .with_context(|| format!("failed to move current binary to {}", old_path.display()))?;
        if let Err(err) = std::fs::rename(tmp_path, exe_path) {
            let _ = std::fs::rename(&old_path, exe_path);
            return Err(err).context("failed to move updated binary into place");
        }
        Ok(())
    }
}

pub fn run(cfg: &ConnConfig, check: bool, force: bool, repo: &str) -> Result<()> {
    let current = env!("CARGO_PKG_VERSION");
    let api_url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let release_json: Value = serde_json::from_str(&fetch_json_text(&api_url)?)
        .context("failed to parse GitHub Releases API JSON")?;

    let tag = release_json
        .get("tag_name")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("GitHub release response missing tag_name"))?;
    let latest = tag.trim_start_matches('v');
    let update_available = is_newer_version(latest, current);

    let asset_name = expected_asset_name();
    let download_url = release_json
        .get("assets")
        .and_then(Value::as_array)
        .and_then(|arr| {
            arr.iter()
                .find(|a| a.get("name").and_then(Value::as_str) == Some(asset_name))
        })
        .and_then(|a| a.get("browser_download_url").and_then(Value::as_str))
        .ok_or_else(|| anyhow!("Release {tag} does not contain asset '{asset_name}'"))?
        .to_string();

    if check || (!update_available && !force) {
        let out = json!({
            "repo": repo,
            "currentVersion": current,
            "latestVersion": latest,
            "tag": tag,
            "asset": asset_name,
            "downloadUrl": download_url,
            "updateAvailable": update_available,
            "updated": false,
        });
        if cfg.json {
            return print_json(&out);
        }
        if update_available {
            println!("Update available: v{current} -> v{latest} ({asset_name})");
            println!("Run `zenctl self-update` to install.");
        } else {
            println!("zenctl is already up to date (v{current}, latest is v{latest}).");
        }
        return Ok(());
    }

    let exe_path = std::env::current_exe()
        .and_then(std::fs::canonicalize)
        .context("failed to resolve current zenctl executable path")?;
    let parent = exe_path
        .parent()
        .ok_or_else(|| anyhow!("executable has no parent directory"))?;
    let tmp_path: PathBuf = parent.join(format!(".zenctl-update-{}.tmp", std::process::id()));

    if let Err(err) = (|| -> Result<()> {
        download_to_file(&download_url, &tmp_path)?;
        let bytes = std::fs::read(&tmp_path)?;
        verify_binary_magic(&bytes)?;
        install_atomically(&tmp_path, &exe_path)?;
        Ok(())
    })() {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err);
    }

    let out = json!({
        "repo": repo,
        "previousVersion": current,
        "installedVersion": latest,
        "tag": tag,
        "asset": asset_name,
        "path": exe_path.display().to_string(),
        "updated": true,
    });
    if cfg.json {
        return print_json(&out);
    }
    println!(
        "Updated zenctl: v{current} -> v{latest} ({})",
        exe_path.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_compares_semver() {
        assert_eq!(parse_semver("v0.1.6"), Some((0, 1, 6)));
        assert_eq!(parse_semver("1.2.3-beta.1"), Some((1, 2, 3)));
        assert_eq!(parse_semver("invalid"), None);

        assert!(is_newer_version("v0.1.7", "0.1.6"));
        assert!(is_newer_version("0.2.0", "0.1.9"));
        assert!(!is_newer_version("v0.1.6", "0.1.6"));
        assert!(!is_newer_version("0.1.5", "0.1.6"));
    }

    #[test]
    fn verifies_platform_binary_magic() {
        assert!(verify_binary_magic(b"<html>").is_err());
        #[cfg(target_os = "linux")]
        assert!(verify_binary_magic(b"\x7fELF\x02\x01\x01\x00").is_ok());
        #[cfg(target_os = "windows")]
        assert!(verify_binary_magic(b"MZ\x90\x00").is_ok());
    }
}
