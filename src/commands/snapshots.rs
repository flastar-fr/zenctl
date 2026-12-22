use super::{print_json, ConnConfig};
use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

fn data_subdir(subdir: &str) -> Result<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .ok_or_else(|| anyhow!("LOCALAPPDATA environment variable is not set"))?;
        return Ok(base.join("zenctl").join(subdir));
    }
    #[cfg(not(target_os = "windows"))]
    {
        let base = std::env::var_os("XDG_DATA_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
            .ok_or_else(|| anyhow!("HOME environment variable is not set"))?;
        Ok(base.join("zenctl").join(subdir))
    }
}

pub fn snapshots_dir() -> Result<PathBuf> {
    data_subdir("snapshots")
}

pub fn sessions_dir() -> Result<PathBuf> {
    data_subdir("sessions")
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

fn item_path_in(dir: PathBuf, name: &str) -> Result<(String, PathBuf)> {
    let clean = sanitize_snapshot_name(name)?;
    Ok((clean.clone(), dir.join(format!("{clean}.json"))))
}

fn snapshot_path(name: &str) -> Result<(String, PathBuf)> {
    item_path_in(snapshots_dir()?, name)
}

fn unix_timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn save_snapshot_internal(cfg: &ConnConfig, name: Option<&str>) -> Result<Value> {
    save_in_dir(cfg, snapshots_dir()?, name)
}

fn save_in_dir(cfg: &ConnConfig, dir: PathBuf, name: Option<&str>) -> Result<Value> {
    let default_name = format!("snap-{}", unix_timestamp());
    let (clean_name, path) = item_path_in(dir, name.unwrap_or(&default_name))?;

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
    let items = list_in_dir(snapshots_dir()?)?;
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

fn list_in_dir(dir: PathBuf) -> Result<Vec<Value>> {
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
    Ok(items)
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
    restore_in_dir(cfg, snapshots_dir()?, name, ws_filter, "Snapshot")
}

fn restore_in_dir(
    cfg: &ConnConfig,
    dir: PathBuf,
    name: &str,
    ws_filter: Option<&str>,
    kind: &str,
) -> Result<Value> {
    let (clean_name, path) = item_path_in(dir, name)?;
    if !path.exists() {
        bail!("{kind} not found: {clean_name}");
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

pub(crate) fn session_save_json(cfg: &ConnConfig, name: &str) -> Result<Value> {
    save_in_dir(cfg, sessions_dir()?, Some(name))
}

pub(crate) fn session_list_json() -> Result<Value> {
    Ok(json!(list_in_dir(sessions_dir()?)?))
}

pub(crate) fn session_show_json(name: &str) -> Result<Value> {
    let (clean_name, path) = item_path_in(sessions_dir()?, name)?;
    if !path.exists() {
        bail!("Session not found: {clean_name}");
    }
    Ok(serde_json::from_str(&std::fs::read_to_string(&path)?)?)
}

pub(crate) fn session_switch_json(
    cfg: &ConnConfig,
    name: &str,
    keep_current: bool,
) -> Result<Value> {
    let (clean_name, path) = item_path_in(sessions_dir()?, name)?;
    if !path.exists() {
        bail!("Session not found: {clean_name}");
    }
    let _ = save_snapshot_internal(cfg, Some("auto-before-session-switch"));

    let mut closed_count = 0u64;
    if !keep_current {
        let close_res = cfg.run_js(
            r#"
            const win = getMainWindow();
            const activeWsId = win.gZenWorkspaces?.activeWorkspace || null;
            const toClose = [...win.gBrowser.tabs].filter(t =>
              !t.hasAttribute("zen-empty-tab") &&
              !t.closing &&
              !t.pinned &&
              !t.hasAttribute("zen-essential") &&
              (!activeWsId || (t.getAttribute("zen-workspace-id") || null) === activeWsId)
            );
            for (const t of toClose) {
              if (!t.closing) win.gBrowser.removeTab(t, { skipPermitUnload: true });
            }
            return { closedCount: toClose.length };
            "#,
            &[],
        )?;
        closed_count = close_res["closedCount"].as_u64().unwrap_or(0);
    }

    let restored = restore_in_dir(cfg, sessions_dir()?, &clean_name, None, "Session")?;
    Ok(json!({
        "session": clean_name,
        "keepCurrent": keep_current,
        "closedCount": closed_count,
        "restoredCount": restored["restoredCount"],
        "restored": restored["restored"],
    }))
}

pub(crate) fn session_delete_json(name: &str) -> Result<Value> {
    let (clean_name, path) = item_path_in(sessions_dir()?, name)?;
    if !path.exists() {
        bail!("Session not found: {clean_name}");
    }
    std::fs::remove_file(&path)?;
    Ok(json!({ "deleted": clean_name }))
}

pub fn session_save(cfg: &ConnConfig, name: &str) -> Result<()> {
    let summary = session_save_json(cfg, name)?;
    if cfg.json {
        return print_json(&summary);
    }
    println!(
        "Saved session '{}' ({} tabs, {} folders) -> {}",
        summary["name"].as_str().unwrap_or(""),
        summary["tabCount"].as_u64().unwrap_or(0),
        summary["folderCount"].as_u64().unwrap_or(0),
        summary["path"].as_str().unwrap_or("")
    );
    Ok(())
}

pub fn session_list(cfg: &ConnConfig) -> Result<()> {
    let items_val = session_list_json()?;
    if cfg.json {
        return print_json(&items_val);
    }
    let items = items_val.as_array().map(Vec::as_slice).unwrap_or(&[]);
    if items.is_empty() {
        println!("No named sessions saved.");
        return Ok(());
    }
    for item in items {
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

pub fn session_show(cfg: &ConnConfig, name: &str) -> Result<()> {
    let doc = session_show_json(name)?;
    if cfg.json {
        return print_json(&doc);
    }
    println!(
        "Session '{}' (createdAt={}): {} tabs, {} folders",
        doc["name"].as_str().unwrap_or(name),
        doc["createdAt"].as_u64().unwrap_or(0),
        doc["tabs"].as_array().map(Vec::len).unwrap_or(0),
        doc["folders"].as_array().map(Vec::len).unwrap_or(0)
    );
    Ok(())
}

pub fn session_switch(cfg: &ConnConfig, name: &str, keep_current: bool) -> Result<()> {
    let res = session_switch_json(cfg, name, keep_current)?;
    if cfg.json {
        return print_json(&res);
    }
    println!(
        "Switched to session '{}' (closed {} unpinned tab(s), restored {} tab(s)).",
        res["session"].as_str().unwrap_or(name),
        res["closedCount"].as_u64().unwrap_or(0),
        res["restoredCount"].as_u64().unwrap_or(0)
    );
    Ok(())
}

pub fn session_delete(cfg: &ConnConfig, name: &str) -> Result<()> {
    let res = session_delete_json(name)?;
    if cfg.json {
        return print_json(&res);
    }
    println!(
        "Deleted session '{}'.",
        res["deleted"].as_str().unwrap_or(name)
    );
    Ok(())
}

pub fn ws_export(cfg: &ConnConfig, ws_query: Option<&str>, out_path: &str) -> Result<()> {
    let data = cfg.run_js(
        r#"
        const [wsQuery] = arguments;
        const win = getMainWindow();
        const targetWs = wsQuery ? resolveWorkspace(win, wsQuery) : (() => {
          const id = win.gZenWorkspaces?.activeWorkspace;
          const all = getWorkspaces(win);
          return all.find(w => w.uuid === id) || all[0];
        })();
        if (!targetWs) throw new Error("No target workspace found.");
        const wsMap = makeWsNameMap(win);
        const folders = getWorkspaceFolders(win, targetWs.uuid).map(f => ({
          id: f.id,
          name: f.label || "",
          icon: f.icon || "",
          collapsed: !!f.collapsed,
          parentId: f.parentGroupId || null,
        }));
        const tabs = listAllTabs(targetWs.uuid, null)
          .filter(t => /^https?:\/\//i.test(t.url || ""))
          .map(t => ({
            url: t.url,
            title: t.title || "",
            pinned: !!t.pinned,
            essential: !!t.essential,
            folderName: t.folderName || null,
            splitGroup: t.splitGroup || null,
          }));
        const splitMap = new Map();
        for (let i = 0; i < tabs.length; i++) {
          const sg = tabs[i].splitGroup;
          if (sg) {
            if (!splitMap.has(sg)) splitMap.set(sg, []);
            splitMap.get(sg).push(i);
          }
        }
        return {
          format: "zenctl-workspace-v1",
          exportedAt: Math.floor(Date.now() / 1000),
          workspace: {
            name: targetWs.name || "Workspace",
            icon: targetWs.icon || null,
            containerTabId: targetWs.containerTabId ?? 0,
          },
          folders,
          tabs,
          splitGroups: Array.from(splitMap.values()).filter(g => g.length >= 2),
        };
        "#,
        &[json!(ws_query)],
    )?;

    let serialized = serde_json::to_string_pretty(&data)?;
    if out_path.trim() == "-" {
        println!("{serialized}");
        return Ok(());
    }
    let path = std::path::Path::new(out_path);
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    std::fs::write(path, &serialized)?;
    if cfg.json {
        return print_json(&json!({
            "ok": true,
            "path": path.display().to_string(),
            "workspace": data["workspace"]["name"],
            "tabCount": data["tabs"].as_array().map(|a| a.len()).unwrap_or(0),
            "folderCount": data["folders"].as_array().map(|a| a.len()).unwrap_or(0),
        }));
    }
    println!(
        "Exported workspace '{}' ({} tab(s), {} folder(s)) to {}",
        data["workspace"]["name"].as_str().unwrap_or(""),
        data["tabs"].as_array().map(|a| a.len()).unwrap_or(0),
        data["folders"].as_array().map(|a| a.len()).unwrap_or(0),
        path.display()
    );
    Ok(())
}

pub fn ws_import(cfg: &ConnConfig, in_path: &str, name_override: Option<&str>) -> Result<()> {
    let raw = std::fs::read_to_string(in_path)
        .with_context(|| format!("failed to read workspace file '{in_path}'"))?;
    let payload: Value = serde_json::from_str(&raw)
        .with_context(|| format!("invalid JSON in '{in_path}'"))?;
    if let Some(arr) = payload["tabs"].as_array() {
        for t in arr {
            if let Some(u) = t["url"].as_str() {
                crate::js::validate_open_url(u)?;
            }
        }
    }

    let res = cfg.run_js(
        r#"
        const [payload, nameOverride] = arguments;
        const win = getMainWindow();
        const wsMeta = payload.workspace || {};
        const wsName = (nameOverride && nameOverride.trim()) ? nameOverride.trim() : (wsMeta.name || "Imported Workspace");
        const createdWs = await win.gZenWorkspaces.createAndSaveWorkspace(
          wsName,
          wsMeta.icon || undefined,
          false,
          Number(wsMeta.containerTabId || 0)
        );
        const wsId = createdWs.uuid;
        const folderMap = new Map();
        for (const f of (payload.folders || [])) {
          if (!f.name || folderMap.has(f.name)) continue;
          const folder = win.gZenFolders.createFolder([], {
            name: f.name,
            workspaceId: wsId,
            icon: f.icon || undefined,
            collapsed: !!f.collapsed,
          });
          if (folder) folderMap.set(f.name, folder);
        }

        const openedTabs = [];
        for (const t of (payload.tabs || [])) {
          if (!t.url || !/^https?:\/\//i.test(t.url)) continue;
          const opts = {
            triggeringPrincipal: Services.scriptSecurityManager.getSystemPrincipal(),
            inBackground: true,
            workspaceId: wsId,
          };
          const tab = win.gBrowser.addTab(t.url, opts);
          if (tab.getAttribute("zen-workspace-id") !== wsId) {
            tab.setAttribute("zen-workspace-id", wsId);
          }
          if (t.pinned) {
            try { win.gBrowser.pinTab(tab); } catch (_) {}
          }
          if (t.folderName && folderMap.has(t.folderName)) {
            const fObj = folderMap.get(t.folderName);
            try {
              if (typeof fObj.addTabs === "function") fObj.addTabs([tab]);
              else win.gZenFolders.addTabsToFolder(fObj, [tab]);
            } catch (_) {}
          }
          openedTabs.push(tab);
        }

        for (const grp of (payload.splitGroups || [])) {
          const groupTabs = grp.map(idx => openedTabs[idx]).filter(Boolean);
          if (groupTabs.length >= 2 && win.gZenViewSplitter?.splitTabs) {
            try { win.gZenViewSplitter.splitTabs(groupTabs); } catch (_) {}
          }
        }

        return {
          ok: true,
          workspaceId: wsId,
          workspace: wsName,
          importedTabs: openedTabs.length,
          importedFolders: folderMap.size,
        };
        "#,
        &[payload, json!(name_override)],
    )?;

    if cfg.json {
        return print_json(&res);
    }
    println!(
        "Imported workspace '{}' ({} tab(s), {} folder(s)).",
        res["workspace"].as_str().unwrap_or(""),
        res["importedTabs"].as_u64().unwrap_or(0),
        res["importedFolders"].as_u64().unwrap_or(0),
    );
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
