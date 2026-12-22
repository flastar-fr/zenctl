use crate::commands::{print_json, ConnConfig};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_AUDIT_BYTES: u64 = 2 * 1024 * 1024;
const KEEP_LAST_LINES: usize = 1000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditEntry {
    pub ts: u64,
    pub source: String,
    pub tool: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    pub ok: bool,
    pub duration_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

pub fn audit_path() -> Option<PathBuf> {
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
        let trimmed = xdg.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed).join("zenctl").join("audit.jsonl"));
        }
    }
    std::env::var_os("HOME").map(|h| {
        PathBuf::from(h)
            .join(".local")
            .join("share")
            .join("zenctl")
            .join("audit.jsonl")
    })
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(unix)]
fn secure_dir(dir: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
}

#[cfg(not(unix))]
fn secure_dir(_dir: &Path) -> std::io::Result<()> {
    Ok(())
}

#[cfg(unix)]
fn secure_file(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))
}

#[cfg(not(unix))]
fn secure_file(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

pub fn record(
    source: &str,
    tool: &str,
    target: Option<&str>,
    ok: bool,
    duration_ms: u64,
    error: Option<&str>,
) {
    let Some(path) = audit_path() else {
        return;
    };
    record_to_path(&path, source, tool, target, ok, duration_ms, error);
}

pub fn record_to_path(
    path: &Path,
    source: &str,
    tool: &str,
    target: Option<&str>,
    ok: bool,
    duration_ms: u64,
    error: Option<&str>,
) {
    let Some(parent) = path.parent() else {
        return;
    };
    if fs::create_dir_all(parent).is_err() {
        return;
    }
    let _ = secure_dir(parent);

    if let Ok(meta) = fs::metadata(path) {
        if meta.len() > MAX_AUDIT_BYTES {
            let _ = truncate_audit_file(path, KEEP_LAST_LINES);
        }
    }

    let entry = AuditEntry {
        ts: now_epoch_ms(),
        source: source.to_string(),
        tool: tool.to_string(),
        target: target.map(|s| s.chars().take(200).collect()),
        ok,
        duration_ms,
        error: error.map(|s| s.chars().take(300).collect()),
    };
    let Ok(line) = serde_json::to_string(&entry) else {
        return;
    };
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{line}");
        let _ = secure_file(path);
    }
}

fn truncate_audit_file(path: &Path, keep: usize) -> std::io::Result<()> {
    let file = fs::File::open(path)?;
    let lines: Vec<String> = BufReader::new(file)
        .lines()
        .map_while(std::result::Result::ok)
        .collect();
    let start = lines.len().saturating_sub(keep);
    let mut out = lines[start..].join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    fs::write(path, out)?;
    let _ = secure_file(path);
    Ok(())
}

pub fn read_entries(path: &Path, limit: usize, tool_filter: Option<&str>) -> Result<Vec<AuditEntry>> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let file = fs::File::open(path).with_context(|| format!("failed to open {}", path.display()))?;
    let filter = tool_filter.map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty());
    let mut entries = Vec::new();
    for line in BufReader::new(file).lines().map_while(std::result::Result::ok) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(entry) = serde_json::from_str::<AuditEntry>(trimmed) {
            if let Some(ref f) = filter {
                if !entry.tool.to_lowercase().contains(f) {
                    continue;
                }
            }
            entries.push(entry);
        }
    }
    if limit > 0 && entries.len() > limit {
        let start = entries.len() - limit;
        entries.drain(..start);
    }
    Ok(entries)
}

pub fn clear_entries(path: &Path) -> Result<()> {
    if path.exists() {
        fs::write(path, "")?;
        let _ = secure_file(path);
    }
    Ok(())
}

pub fn show_logs(cfg: &ConnConfig, limit: usize, tool_filter: Option<&str>, clear: bool) -> Result<()> {
    let path = audit_path().context("cannot determine audit log path")?;
    if clear {
        clear_entries(&path)?;
        if cfg.json {
            return print_json(&json!({ "ok": true, "cleared": true, "path": path.display().to_string() }));
        }
        println!("Cleared audit log: {}", path.display());
        return Ok(());
    }

    let entries = read_entries(&path, limit, tool_filter)?;
    if cfg.json {
        return print_json(&json!({ "path": path.display().to_string(), "count": entries.len(), "entries": entries }));
    }

    if entries.is_empty() {
        println!("No audit entries found ({}).", path.display());
        return Ok(());
    }

    for e in &entries {
        let status = if e.ok { "OK" } else { "ERR" };
        let target = e.target.as_deref().unwrap_or("-");
        let err_part = e
            .error
            .as_deref()
            .map(|s| format!(" | {s}"))
            .unwrap_or_default();
        println!(
            "{}  [{}]  {:<3}  {:<20}  {}ms  {}{}",
            e.ts, e.source, status, e.tool, e.duration_ms, target, err_part
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_read_and_filter_entries() {
        let dir = std::env::temp_dir().join(format!("zenctl-audit-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("audit.jsonl");

        record_to_path(&path, "mcp", "zen_list_tabs", Some("ws-1"), true, 12, None);
        record_to_path(
            &path,
            "mcp",
            "zen_page_click",
            Some("tabpanel-1"),
            false,
            45,
            Some("not found"),
        );
        record_to_path(&path, "cli", "zen_read_tab", Some("tabpanel-2"), true, 30, None);

        let all = read_entries(&path, 10, None).unwrap();
        assert_eq!(all.len(), 3);
        assert!(!all[1].ok);
        assert_eq!(all[1].error.as_deref(), Some("not found"));

        let filtered = read_entries(&path, 10, Some("page")).unwrap();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].tool, "zen_page_click");

        let limited = read_entries(&path, 2, None).unwrap();
        assert_eq!(limited.len(), 2);
        assert_eq!(limited[0].tool, "zen_page_click");

        clear_entries(&path).unwrap();
        let after_clear = read_entries(&path, 10, None).unwrap();
        assert!(after_clear.is_empty());

        let _ = fs::remove_dir_all(&dir);
    }
}
