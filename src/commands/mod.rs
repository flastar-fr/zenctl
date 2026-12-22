pub mod bookmarks;
pub mod eval;
pub mod extras;
pub mod folders;
pub mod media_history;
pub mod page;
pub mod rules;
pub mod self_update;
pub mod snapshots;
pub mod status;
pub mod tabs;
pub mod workflows;
pub mod workspaces;

use crate::js::JS_HELPERS;
use crate::marionette::MarionetteClient;
use anyhow::Result;
use serde_json::Value;

pub struct ConnConfig {
    pub host: String,
    pub port: u16,
    pub timeout: u64,
    pub json: bool,
}

impl ConnConfig {
    pub fn run_js(&self, body: &str, args: &[Value]) -> std::result::Result<Value, crate::marionette::MarionetteError> {
        let mut client = MarionetteClient::connect(&self.host, self.port, self.timeout)?;
        let script = format!("{JS_HELPERS}\n{body}");
        client.exec_chrome_js(&script, args)
    }
}

pub fn print_json(value: &Value) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}

pub fn format_tab_line(tab: &Value) -> String {
    let mut flags = String::new();
    if tab.get("active").and_then(Value::as_bool).unwrap_or(false) {
        flags.push('*');
    }
    if tab.get("essential").and_then(Value::as_bool).unwrap_or(false) {
        flags.push('E');
    }
    if tab.get("pinned").and_then(Value::as_bool).unwrap_or(false) {
        flags.push('P');
    }
    if tab.get("unloaded").and_then(Value::as_bool).unwrap_or(false) {
        flags.push('z');
    }
    if tab.get("audible").and_then(Value::as_bool).unwrap_or(false) {
        flags.push('A');
    }
    if flags.is_empty() {
        flags.push('-');
    }

    let id = tab.get("id").and_then(Value::as_str).unwrap_or("");
    let ws = tab
        .get("workspaceName")
        .and_then(Value::as_str)
        .or_else(|| tab.get("workspaceId").and_then(Value::as_str))
        .unwrap_or_else(|| {
            if tab.get("essential").and_then(Value::as_bool).unwrap_or(false) {
                "(essential)"
            } else {
                "-"
            }
        });
    let folder = tab
        .get("folderName")
        .and_then(Value::as_str)
        .map(|n| format!("  [{n}]"))
        .unwrap_or_default();

    let raw_title = tab
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("")
        .replace('\n', " ");
    let trimmed = raw_title.trim();
    let title = truncate_chars(trimmed, 60);
    let url = tab.get("url").and_then(Value::as_str).unwrap_or("");

    format!("{id}  [{flags:<4}]  [{ws}]{folder}  {title}  <{url}>")
}

pub fn format_folder_line(folder: &Value) -> String {
    let id = folder.get("id").and_then(Value::as_str).unwrap_or("");
    let name = folder.get("name").and_then(Value::as_str).unwrap_or("(unnamed)");
    let ws = folder
        .get("workspaceName")
        .and_then(Value::as_str)
        .or_else(|| folder.get("workspaceId").and_then(Value::as_str))
        .unwrap_or("-");
    let collapsed = folder.get("collapsed").and_then(Value::as_bool).unwrap_or(false);
    let state = if collapsed { ">" } else { "v" };
    let tab_count = folder.get("tabCount").and_then(Value::as_u64).unwrap_or(0);
    let total_count = folder.get("totalTabCount").and_then(Value::as_u64).unwrap_or(0);
    let subfolders = folder.get("subfolderCount").and_then(Value::as_u64).unwrap_or(0);
    let parent = folder
        .get("parentFolderId")
        .and_then(Value::as_str)
        .map(|p| format!("  parent={p}"))
        .unwrap_or_default();

    format!(
        "{state} {name:<24}  [{ws}]  tabs={tab_count} (total={total_count})  subfolders={subfolders}  id={id}{parent}"
    )
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max_chars.saturating_sub(3)).collect();
    out.push_str("...");
    out
}
