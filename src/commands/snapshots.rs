use super::{print_json, ConnConfig};
use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn snapshots_dir() -> Result<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .ok_or_else(|| anyhow!("LOCALAPPDATA environment variable is not set"))?;
        return Ok(base.join("zenctl").join("snapshots"));
    }
    #[cfg(not(target_os = "windows"))]
    {
        let base = std::env::var_os("XDG_DATA_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
            .ok_or_else(|| anyhow!("HOME environment variable is not set"))?;
        Ok(base.join("zenctl").join("snapshots"))
    }
}

pub fn sanitize_snapshot_name(raw: &str) -> Result<String> {
    let sanitized: String = raw
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = sanitized.trim_matches(|c| c == '.' || c == '-');
    if trimmed.is_empty() {
        bail!("Invalid snapshot name: '{raw}'");
    }
    Ok(trimmed.to_string())
}

fn snapshot_path(name: &str) -> Result<(String, PathBuf)> {
    let clean = sanitize_snapshot_name(name)?;
    let dir = snapshots_dir()?;
    Ok((clean.clone(), dir.join(format!("{clean}.json"))))
}

fn unix_timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn save_snapshot_internal(cfg: &ConnConfig, name: Option<&str>) -> Result<Value> {
    let default_name = format!("snap-{}", unix_timestamp());
    let (clean_name, path) = snapshot_path(name.unwrap_or(&default_name))?;

    let state = cfg.run_js(
        r#"
        const wins = getBrowserWindows();
        const win = getMainWindow();
        const workspaces = getWorkspaces(win).map(w => ({
          uuid: w.uuid,
          name: w.name || "",
          icon: w.icon || null,
          containerTabId: w.containerTabId ?? 0,
        }));
        const folders = [];
        for (let i = 0; i < wins.length; i++) {
          const wsMap = makeWsNameMap(wins[i]);
          for (const f of getWindowFolders(wins[i])) {
            folders.push(serializeFolder(f, i, wsMap));
          }
        }
        const tabs = listAllTabs();
        return { workspaces, folders, tabs };
        "#,
        &[],
    )?;

    let created_at = unix_timestamp();
    let doc = json!({
        "name": clean_name,
        "createdAt": created_at,
        "workspaces": state.get("workspaces").cloned().unwrap_or(json!([])),
        "folders": state.get("folders").cloned().unwrap_or(json!([])),
        "tabs": state.get("tabs").cloned().unwrap_or(json!([])),
    });

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
        }
    }
    std::fs::write(&path, serde_json::to_string_pretty(&doc)? + "\n")
        .with_context(|| format!("failed to write snapshot {}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
            .with_context(|| format!("failed to set permissions on {}", path.display()))?;
    }

    let tab_count = doc["tabs"].as_array().map(Vec::len).unwrap_or(0);
    let folder_count = doc["folders"].as_array().map(Vec::len).unwrap_or(0);
    Ok(json!({
        "name": clean_name,
        "createdAt": created_at,
        "path": path.display().to_string(),
        "tabCount": tab_count,
        "folderCount": folder_count,
    }))
}

pub fn save(cfg: &ConnConfig, name: Option<&str>) -> Result<()> {
    let summary = save_snapshot_internal(cfg, name)?;
    if cfg.json {
        return print_json(&summary);
    }
    println!(
        "Saved snapshot '{}' ({} tabs, {} folders) -> {}",
        summary["name"].as_str().unwrap_or(""),
        summary["tabCount"].as_u64().unwrap_or(0),
        summary["folderCount"].as_u64().unwrap_or(0),
        summary["path"].as_str().unwrap_or("")
    );
    Ok(())
}

pub fn list(cfg: &ConnConfig) -> Result<()> {
    let dir = snapshots_dir()?;
    let mut items: Vec<Value> = Vec::new();
    if dir.exists() {
        for entry in std::fs::read_dir(&dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("json") {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let Ok(doc) = serde_json::from_str::<Value>(&text) else {
                continue;
            };
            items.push(json!({
                "name": doc.get("name").and_then(Value::as_str).unwrap_or(""),
                "createdAt": doc.get("createdAt").and_then(Value::as_u64).unwrap_or(0),
                "tabCount": doc.get("tabs").and_then(Value::as_array).map(Vec::len).unwrap_or(0),
                "folderCount": doc.get("folders").and_then(Value::as_array).map(Vec::len).unwrap_or(0),
                "path": path.display().to_string(),
            }));
        }
    }
    items.sort_by(|a, b| {
        b["createdAt"]
            .as_u64()
            .unwrap_or(0)
            .cmp(&a["createdAt"].as_u64().unwrap_or(0))
    });

    if cfg.json {
        return print_json(&json!(items));
    }
    if items.is_empty() {
        println!("No snapshots saved.");
        return Ok(());
    }
    for item in &items {
        println!(
            "{:<26}  tabs={:<3}  folders={:<2}  ts={}",
            item["name"].as_str().unwrap_or(""),
            item["tabCount"].as_u64().unwrap_or(0),
            item["folderCount"].as_u64().unwrap_or(0),
            item["createdAt"].as_u64().unwrap_or(0)
        );
    }
    Ok(())
}

pub fn show(cfg: &ConnConfig, name: &str) -> Result<()> {
    let (_, path) = snapshot_path(name)?;
    if !path.exists() {
        bail!("Snapshot not found: {name}");
    }
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(&path)?)?;
    if cfg.json {
        return print_json(&doc);
    }
    println!(
        "Snapshot '{}' (createdAt={}): {} tabs, {} folders",
        doc["name"].as_str().unwrap_or(name),
        doc["createdAt"].as_u64().unwrap_or(0),
        doc["tabs"].as_array().map(Vec::len).unwrap_or(0),
        doc["folders"].as_array().map(Vec::len).unwrap_or(0)
    );
    Ok(())
}

pub fn plan_missing_tabs<'a>(
    snapshot_tabs: &'a [Value],
    current_tabs: &[Value],
    ws_filter: Option<&str>,
) -> Vec<&'a Value> {
    let mut existing: HashSet<(String, String)> = HashSet::new();
    for t in current_tabs {
        let ws = t
            .get("workspaceName")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_lowercase();
        let url = t.get("url").and_then(Value::as_str).unwrap_or("").to_string();
        if !url.is_empty() {
            existing.insert((ws, url));
        }
    }

    let filter_lower = ws_filter.map(|s| s.trim().to_lowercase());
    let mut to_restore = Vec::new();
    for t in snapshot_tabs {
        let url = t.get("url").and_then(Value::as_str).unwrap_or("");
        let lower = url.to_ascii_lowercase();
        if !lower.starts_with("http://") && !lower.starts_with("https://") {
            continue;
        }
        let ws_name = t.get("workspaceName").and_then(Value::as_str).unwrap_or("");
        if let Some(ref f) = filter_lower {
            let ws_id = t.get("workspaceId").and_then(Value::as_str).unwrap_or("");
            if !ws_name.to_lowercase().contains(f) && ws_id != f {
                continue;
            }
        }
        let key = (ws_name.to_lowercase(), url.to_string());
        if !existing.contains(&key) {
            existing.insert(key);
            to_restore.push(t);
        }
    }
    to_restore
}

pub fn restore_snapshot_internal(
    cfg: &ConnConfig,
    name: &str,
    ws_filter: Option<&str>,
) -> Result<Value> {
    let (clean_name, path) = snapshot_path(name)?;
    if !path.exists() {
        bail!("Snapshot not found: {clean_name}");
    }
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(&path)?)?;
    let snap_tabs = doc
        .get("tabs")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    let current_tabs = cfg.run_js("return listAllTabs();", &[])?;
    let current_arr = current_tabs.as_array().map(Vec::as_slice).unwrap_or(&[]);
    let missing: Vec<Value> = plan_missing_tabs(snap_tabs, current_arr, ws_filter)
        .into_iter()
        .cloned()
        .collect();

    if missing.is_empty() {
        return Ok(json!({
            "name": clean_name,
            "restoredCount": 0,
            "restored": [],
        }));
    }

    let result = cfg.run_js(
        r#"
        const [tabsToRestore] = arguments;
        const win = getMainWindow();
        const activeWsId = win.gZenWorkspaces?.activeWorkspace || null;
        const workspaces = getWorkspaces(win);
        const foldersByKey = new Map();
        for (const f of getWindowFolders(win)) {
          const wsId = f.getAttribute("zen-workspace-id") || "";
          foldersByKey.set(`${wsId}\n${String(f.label || "").toLowerCase()}`, f);
        }

        const restored = [];
        const wsNameMap = makeWsNameMap(win);
        for (const item of tabsToRestore) {
          let targetWs = workspaces.find(w => w.uuid === item.workspaceId)
            || workspaces.find(w => item.workspaceName && String(w.name || "").toLowerCase() === String(item.workspaceName).toLowerCase())
            || workspaces.find(w => w.uuid === activeWsId)
            || workspaces[0]
            || null;
          const wsId = targetWs ? targetWs.uuid : activeWsId;

          const tab = win.gBrowser.addTrustedTab(item.url, {
            userContextId: targetWs?.containerTabId || 0,
          });
          if (wsId && wsId !== activeWsId) {
            win.gZenWorkspaces.moveTabToWorkspace(tab, wsId);
          }
          if (item.pinned || item.folderName) {
            win.gBrowser.pinTab(tab);
          }
          if (item.folderName) {
            const key = `${wsId || ""}\n${String(item.folderName).toLowerCase()}`;
            let folder = foldersByKey.get(key);
            if (!folder) {
              folder = win.gZenFolders.createFolder([tab], {
                label: item.folderName,
                workspaceId: wsId,
                renameFolder: false,
                collapsed: false,
              });
              foldersByKey.set(key, folder);
            } else {
              folder.addTabs([tab]);
            }
          }
          restored.push(serializeTab(tab, 0, wsNameMap));
        }

        return {
          restoredCount: restored.length,
          restored,
        };
        "#,
        &[json!(missing)],
    )?;

    Ok(json!({
        "name": clean_name,
        "restoredCount": result["restoredCount"],
        "restored": result["restored"],
    }))
}

pub fn restore(cfg: &ConnConfig, name: &str, ws: Option<&str>) -> Result<()> {
    let res = restore_snapshot_internal(cfg, name, ws)?;
    if cfg.json {
        return print_json(&res);
    }
    let count = res["restoredCount"].as_u64().unwrap_or(0);
    println!("Restored {count} missing tab(s) from snapshot '{name}'.");
    Ok(())
}

pub fn delete(cfg: &ConnConfig, name: &str) -> Result<()> {
    let (clean, path) = snapshot_path(name)?;
    if !path.exists() {
        bail!("Snapshot not found: {clean}");
    }
    std::fs::remove_file(&path)?;
    if cfg.json {
        return print_json(&json!({ "deleted": clean }));
    }
    println!("Deleted snapshot '{clean}'.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_snapshot_names() {
        assert_eq!(sanitize_snapshot_name("auto-before-prompt").unwrap(), "auto-before-prompt");
        assert_eq!(sanitize_snapshot_name("  my snap/2026  ").unwrap(), "my-snap-2026");
        assert!(sanitize_snapshot_name("...").is_err());
    }

    #[test]
    fn plans_only_missing_tabs() {
        let snap = vec![
            json!({"workspaceName": "Space", "url": "https://a.com"}),
            json!({"workspaceName": "Space", "url": "https://b.com"}),
            json!({"workspaceName": "In video", "url": "https://c.com"}),
        ];
        let current = vec![
            json!({"workspaceName": "Space", "url": "https://a.com"}),
        ];
        let missing = plan_missing_tabs(&snap, &current, None);
        assert_eq!(missing.len(), 2);
        assert_eq!(missing[0]["url"], "https://b.com");
        assert_eq!(missing[1]["url"], "https://c.com");

        let only_space = plan_missing_tabs(&snap, &current, Some("Space"));
        assert_eq!(only_space.len(), 1);
        assert_eq!(only_space[0]["url"], "https://b.com");
    }

    #[test]
    fn plans_skip_privileged_schemes() {
        let snap = vec![
            json!({"workspaceName": "Space", "url": "file:///etc/passwd"}),
            json!({"workspaceName": "Space", "url": "chrome://browser/content/browser.xhtml"}),
            json!({"workspaceName": "Space", "url": "javascript:alert(1)"}),
            json!({"workspaceName": "Space", "url": "https://safe.example/"}),
        ];
        let missing = plan_missing_tabs(&snap, &[], None);
        assert_eq!(missing.len(), 1);
        assert_eq!(missing[0]["url"], "https://safe.example/");
    }
}
