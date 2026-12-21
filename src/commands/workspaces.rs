use super::{print_json, ConnConfig};
use anyhow::{bail, Result};
use serde_json::{json, Value};

pub fn list(cfg: &ConnConfig) -> Result<()> {
    let data = cfg.run_js(
        r#"
        const win = getMainWindow();
        const activeWsId = win.gZenWorkspaces?.activeWorkspace || null;
        const tabs = listAllTabs();
        const counts = new Map();
        for (const t of tabs) {
          if (t.workspaceId) counts.set(t.workspaceId, (counts.get(t.workspaceId) || 0) + 1);
        }
        const folderCounts = new Map();
        for (const f of getWindowFolders(win)) {
          const wsId = f.getAttribute("zen-workspace-id") || null;
          if (wsId) folderCounts.set(wsId, (folderCounts.get(wsId) || 0) + 1);
        }
        return getWorkspaces(win).map(w => ({
          active: w.uuid === activeWsId,
          name: w.name || "",
          uuid: w.uuid,
          icon: w.icon || null,
          containerTabId: w.containerTabId ?? 0,
          tabCount: counts.get(w.uuid) || 0,
          folderCount: folderCounts.get(w.uuid) || 0,
        }));
        "#,
        &[],
    )?;

    if cfg.json {
        return print_json(&data);
    }

    let arr = data.as_array().map(Vec::as_slice).unwrap_or(&[]);
    if arr.is_empty() {
        println!("No workspaces found.");
        return Ok(());
    }
    for ws in arr {
        let marker = if ws.get("active").and_then(Value::as_bool).unwrap_or(false) {
            "*"
        } else {
            " "
        };
        let name = ws.get("name").and_then(Value::as_str).unwrap_or("");
        let display_name = if name.is_empty() { "(unnamed)" } else { name };
        let icon = ws
            .get("icon")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(|s| format!("{s} "))
            .unwrap_or_default();
        let tab_count = ws.get("tabCount").and_then(Value::as_u64).unwrap_or(0);
        let folder_count = ws.get("folderCount").and_then(Value::as_u64).unwrap_or(0);
        let container = ws.get("containerTabId").and_then(Value::as_i64).unwrap_or(0);
        let uuid = ws.get("uuid").and_then(Value::as_str).unwrap_or("");
        println!(
            "{marker} {icon}{display_name:<24} tabs={tab_count:<3} folders={folder_count:<2} container={container}  uuid={uuid}"
        );
    }
    Ok(())
}

pub fn switch(cfg: &ConnConfig, workspace: &str) -> Result<()> {
    let data = cfg.run_js(
        r#"
        const [query] = arguments;
        const win = getMainWindow();
        const target = resolveWorkspace(win, query);
        await win.gZenWorkspaces.changeWorkspaceWithID(target.uuid);
        return { uuid: target.uuid, name: target.name || "" };
        "#,
        &[json!(workspace)],
    )?;

    if cfg.json {
        return print_json(&data);
    }

    let uuid = data.get("uuid").and_then(Value::as_str).unwrap_or("");
    let name = data.get("name").and_then(Value::as_str).unwrap_or("");
    let label = if name.is_empty() { uuid } else { name };
    println!("Switched to workspace: {label} ({uuid})");
    Ok(())
}

pub fn unload(cfg: &ConnConfig, workspace: Option<&str>, other: bool) -> Result<()> {
    if !other && workspace.is_none() {
        bail!("Specify a <workspace> or pass --other.");
    }
    if other && workspace.is_some() {
        bail!("Do not combine <workspace> with --other.");
    }

    let data = cfg.run_js(
        r#"
        const [wsQuery, unloadOther] = arguments;
        const win = getMainWindow();
        const activeWsId = win.gZenWorkspaces?.activeWorkspace || null;
        const allWs = getWorkspaces(win);
        let targetWsIds = [];
        if (unloadOther) {
          targetWsIds = allWs.filter(w => w.uuid !== activeWsId).map(w => w.uuid);
        } else {
          const target = resolveWorkspace(win, wsQuery);
          targetWsIds = [target.uuid];
        }

        const targetSet = new Set(targetWsIds);
        const unloaded = [];
        const wsNameMap = makeWsNameMap(win);
        const wins = getBrowserWindows();
        for (let i = 0; i < wins.length; i++) {
          const w = wins[i];
          for (const tab of getWindowTabs(w)) {
            if (tab.hasAttribute("zen-empty-tab") || tab.closing || tab.selected) continue;
            const wsId = tab.getAttribute("zen-workspace-id") || null;
            if (!wsId || !targetSet.has(wsId)) continue;
            if (tab.hasAttribute("pending")) continue;
            try {
              w.gBrowser.discardBrowser(tab);
              unloaded.push(serializeTab(tab, i, wsNameMap));
            } catch (_) {}
          }
        }
        return {
          workspaceIds: targetWsIds,
          unloadedCount: unloaded.length,
          tabs: unloaded,
        };
        "#,
        &[json!(workspace), json!(other)],
    )?;

    if cfg.json {
        return print_json(&data);
    }

    let count = data.get("unloadedCount").and_then(Value::as_u64).unwrap_or(0);
    println!("Unloaded {count} tab(s).");
    Ok(())
}

pub fn create(
    cfg: &ConnConfig,
    name: &str,
    icon: Option<&str>,
    container: u32,
    bg: bool,
) -> Result<()> {
    let data = cfg.run_js(
        r#"
        const [name, icon, containerId, dontChange] = arguments;
        const win = getMainWindow();
        if (!win.gZenWorkspaces?.createAndSaveWorkspace) {
          throw new Error("gZenWorkspaces.createAndSaveWorkspace is unavailable.");
        }
        const beforeIds = new Set(getWorkspaces(win).map(w => w.uuid));
        await win.gZenWorkspaces.createAndSaveWorkspace(
          name,
          icon || undefined,
          Boolean(dontChange),
          Number(containerId) || 0
        );
        const created = getWorkspaces(win).find(w => !beforeIds.has(w.uuid))
          || getWorkspaces(win).slice(-1)[0]
          || null;
        return created ? {
          uuid: created.uuid,
          name: created.name || "",
          icon: created.icon || null,
          containerTabId: created.containerTabId ?? 0,
        } : null;
        "#,
        &[json!(name), json!(icon), json!(container), json!(bg)],
    )?;

    if cfg.json {
        return print_json(&data);
    }
    let uuid = data.get("uuid").and_then(Value::as_str).unwrap_or("");
    let created_name = data.get("name").and_then(Value::as_str).unwrap_or(name);
    println!("Created workspace: {created_name} ({uuid})");
    Ok(())
}

pub fn rename(cfg: &ConnConfig, workspace: &str, new_name: &str) -> Result<()> {
    let data = cfg.run_js(
        r#"
        const [query, newName] = arguments;
        const win = getMainWindow();
        const target = resolveWorkspace(win, query);
        target.name = newName;
        win.gZenWorkspaces.saveWorkspace(target);
        return { uuid: target.uuid, name: target.name || "" };
        "#,
        &[json!(workspace), json!(new_name)],
    )?;

    if cfg.json {
        return print_json(&data);
    }
    let uuid = data.get("uuid").and_then(Value::as_str).unwrap_or("");
    println!("Renamed workspace to: {new_name} ({uuid})");
    Ok(())
}

pub fn reorder(cfg: &ConnConfig, workspace: &str, position: usize) -> Result<()> {
    let data = cfg.run_js(
        r#"
        const [query, pos] = arguments;
        const win = getMainWindow();
        const target = resolveWorkspace(win, query);
        await win.gZenWorkspaces.reorderWorkspace(target.uuid, Number(pos));
        return { uuid: target.uuid, name: target.name || "", position: Number(pos) };
        "#,
        &[json!(workspace), json!(position)],
    )?;

    if cfg.json {
        return print_json(&data);
    }
    let name = data.get("name").and_then(Value::as_str).unwrap_or(workspace);
    println!("Moved workspace {name} to position {position}.");
    Ok(())
}

pub fn delete(cfg: &ConnConfig, workspace: &str) -> Result<()> {
    let data = cfg.run_js(
        r#"
        const [query] = arguments;
        const win = getMainWindow();
        const list = getWorkspaces(win);
        if (list.length <= 1) {
          throw new Error("Cannot delete the last remaining workspace.");
        }
        const target = resolveWorkspace(win, query);
        win.gZenWorkspaces.removeWorkspace(target.uuid);
        return { deleted: { uuid: target.uuid, name: target.name || "" } };
        "#,
        &[json!(workspace)],
    )?;

    if cfg.json {
        return print_json(&data);
    }
    let name = data
        .pointer("/deleted/name")
        .and_then(Value::as_str)
        .unwrap_or(workspace);
    println!("Deleted workspace: {name}");
    Ok(())
}
