use super::{format_tab_line, print_json, ConnConfig};
use anyhow::{bail, Result};
use serde_json::{json, Value};

#[derive(Debug, Clone)]
pub struct TabFilter<'a> {
    pub ws: Option<&'a str>,
    pub folder: Option<&'a str>,
    pub pinned: bool,
    pub unloaded: bool,
    pub active: bool,
    pub search: Option<&'a str>,
}

pub fn list(cfg: &ConnConfig, filter: TabFilter<'_>) -> Result<()> {
    let data = cfg.run_js(
        r#"
        const [wsQuery, folderQuery, onlyPinned, onlyUnloaded, onlyActive, search] = arguments;
        const win = getMainWindow();
        let wsId = null;
        if (wsQuery) {
          wsId = resolveWorkspace(win, wsQuery).uuid;
        }
        let folderId = null;
        if (folderQuery) {
          folderId = findFolderByIdOrQuery(folderQuery, wsId).folder.id;
        }

        const q = search ? String(search).toLowerCase() : null;
        const wins = getBrowserWindows();
        const out = [];
        for (let i = 0; i < wins.length; i++) {
          const w = wins[i];
          const wsNameMap = makeWsNameMap(w);
          for (const tab of getWindowTabs(w)) {
            if (tab.hasAttribute("zen-empty-tab") || tab.closing) continue;
            const tabWsId = tab.getAttribute("zen-workspace-id") || null;
            if (wsId !== null && tabWsId !== wsId) continue;
            if (folderId !== null && !tabBelongsToFolderRecursive(tab, folderId)) continue;
            const item = serializeTab(tab, i, wsNameMap);
            if (onlyPinned && !item.pinned) continue;
            if (onlyUnloaded && !item.unloaded) continue;
            if (onlyActive && !item.active) continue;
            if (q) {
              const hay = `${item.title}\n${item.url}`.toLowerCase();
              if (!hay.includes(q)) continue;
            }
            out.push(item);
          }
        }
        return out;
        "#,
        &[
            json!(filter.ws),
            json!(filter.folder),
            json!(filter.pinned),
            json!(filter.unloaded),
            json!(filter.active),
            json!(filter.search),
        ],
    )?;

    if cfg.json {
        return print_json(&data);
    }

    let arr = data.as_array().map(Vec::as_slice).unwrap_or(&[]);
    if arr.is_empty() {
        println!("No tabs found.");
        return Ok(());
    }
    for tab in arr {
        println!("{}", format_tab_line(tab));
    }
    Ok(())
}

pub fn open(
    cfg: &ConnConfig,
    urls: &[String],
    ws: Option<&str>,
    folder: Option<&str>,
    bg: bool,
    pin: bool,
) -> Result<()> {
    let data = cfg.run_js(
        r#"
        const [urls, wsQuery, folderQuery, bg, pin] = arguments;
        const mainWin = getMainWindow();
        let targetFolder = null;
        let targetWin = mainWin;
        let targetWsId = null;

        if (folderQuery) {
          const found = findFolderByIdOrQuery(folderQuery, wsQuery ? resolveWorkspace(mainWin, wsQuery).uuid : null);
          targetFolder = found.folder;
          targetWin = found.win;
          targetWsId = targetFolder.getAttribute("zen-workspace-id") || null;
        }

        const ws = targetWsId
          ? getWorkspaces(targetWin).find(w => w.uuid === targetWsId) || null
          : wsQuery
            ? resolveWorkspace(targetWin, wsQuery)
            : getWorkspaces(targetWin).find(w => w.uuid === targetWin.gZenWorkspaces?.activeWorkspace) || null;

        const activeWsId = targetWin.gZenWorkspaces?.activeWorkspace || null;
        const created = [];

        for (const url of urls) {
          const tab = targetWin.gBrowser.addTrustedTab(url, {
            userContextId: ws?.containerTabId || 0,
          });
          if (ws && ws.uuid !== activeWsId) {
            targetWin.gZenWorkspaces.moveTabToWorkspace(tab, ws.uuid);
          }
          if (pin || targetFolder) {
            targetWin.gBrowser.pinTab(tab);
          }
          if (targetFolder) {
            targetFolder.addTabs([tab]);
          }
          created.push(tab);
        }

        if (!bg && created.length) {
          if (ws && ws.uuid !== activeWsId) {
            await targetWin.gZenWorkspaces.changeWorkspaceWithID(ws.uuid);
          }
          if (targetFolder?.collapsed && targetWin.gZenFolders?.revealFolder) {
            await targetWin.gZenFolders.revealFolder(targetFolder);
          }
          targetWin.gBrowser.selectedTab = created[created.length - 1];
        }

        const wsNameMap = makeWsNameMap(targetWin);
        const winIdx = getBrowserWindows().indexOf(targetWin);
        return created.map(t => serializeTab(t, winIdx, wsNameMap));
        "#,
        &[json!(urls), json!(ws), json!(folder), json!(bg), json!(pin)],
    )?;

    if cfg.json {
        return print_json(&data);
    }

    for tab in data.as_array().map(Vec::as_slice).unwrap_or(&[]) {
        println!("{}", format_tab_line(tab));
    }
    Ok(())
}

pub fn close(
    cfg: &ConnConfig,
    tab_ids: &[String],
    match_str: Option<&str>,
    ws: Option<&str>,
    folder: Option<&str>,
    dry_run: bool,
) -> Result<()> {
    if tab_ids.is_empty() && match_str.is_none() {
        bail!("Specify at least one <tab_id> or --match <substring>.");
    }

    let data = cfg.run_js(
        r#"
        const [tabIds, match, wsQuery, folderQuery, dryRun] = arguments;
        const mainWin = getMainWindow();
        let wsId = null;
        if (wsQuery) {
          wsId = resolveWorkspace(mainWin, wsQuery).uuid;
        }
        let folderId = null;
        if (folderQuery) {
          folderId = findFolderByIdOrQuery(folderQuery, wsId).folder.id;
        }

        const toClose = [];
        const seen = new Set();
        const notFound = [];

        for (const id of tabIds) {
          const found = findTabById(id);
          if (!found) {
            notFound.push(id);
            continue;
          }
          if (found.tab.hasAttribute("zen-empty-tab")) continue;
          if (wsId && found.tab.getAttribute("zen-workspace-id") !== wsId) continue;
          if (folderId && !tabBelongsToFolderRecursive(found.tab, folderId)) continue;
          if (!seen.has(found.tab)) {
            seen.add(found.tab);
            toClose.push(found);
          }
        }

        if (match) {
          const m = String(match).toLowerCase();
          const wins = getBrowserWindows();
          for (let i = 0; i < wins.length; i++) {
            const win = wins[i];
            for (const tab of getWindowTabs(win)) {
              if (tab.hasAttribute("zen-empty-tab") || tab.closing) continue;
              if (wsId && tab.getAttribute("zen-workspace-id") !== wsId) continue;
              if (folderId && !tabBelongsToFolderRecursive(tab, folderId)) continue;
              const title = (tab.label || "").toLowerCase();
              let url = "";
              try { url = (tab.linkedBrowser?.currentURI?.spec || "").toLowerCase(); } catch (_) {}
              if ((title.includes(m) || url.includes(m)) && !seen.has(tab)) {
                seen.add(tab);
                toClose.push({ win, windowIndex: i, tab });
              }
            }
          }
        }

        const items = toClose.map(({ win, windowIndex, tab }) =>
          serializeTab(tab, windowIndex, makeWsNameMap(win))
        );
        if (!dryRun) {
          for (const { win, tab } of toClose) {
            if (!tab.closing && !tab.hasAttribute("zen-empty-tab")) {
              win.gBrowser.removeTab(tab, { skipPermitUnload: true });
            }
          }
        }
        return { dryRun, closed: items, notFound };
        "#,
        &[json!(tab_ids), json!(match_str), json!(ws), json!(folder), json!(dry_run)],
    )?;

    if cfg.json {
        return print_json(&data);
    }

    let prefix = if dry_run { "Would close" } else { "Closed" };
    let closed = data
        .get("closed")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    for tab in closed {
        println!("{prefix}: {}", format_tab_line(tab));
    }
    if closed.is_empty() {
        println!("No matching tabs.");
    }
    for missing in data
        .get("notFound")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
    {
        if let Some(id) = missing.as_str() {
            eprintln!("Warning: tab not found: {id}");
        }
    }
    Ok(())
}

pub fn activate(cfg: &ConnConfig, tab_id: &str) -> Result<()> {
    let data = cfg.run_js(
        r#"
        const [tabId] = arguments;
        const found = findTabById(tabId);
        if (!found) throw new Error(`Tab not found: ${tabId}`);
        const { win, windowIndex, tab } = found;
        const tabWsId = tab.getAttribute("zen-workspace-id") || null;
        const activeWsId = win.gZenWorkspaces?.activeWorkspace || null;
        if (tabWsId && tabWsId !== activeWsId) {
          await win.gZenWorkspaces.changeWorkspaceWithID(tabWsId);
        }
        const folder = getTabFolder(tab);
        if (folder && folder.rootMostCollapsedFolder && win.gZenFolders?.revealFolder) {
          await win.gZenFolders.revealFolder(folder);
        }
        win.gBrowser.selectedTab = tab;
        win.focus();
        return serializeTab(tab, windowIndex, makeWsNameMap(win));
        "#,
        &[json!(tab_id)],
    )?;

    if cfg.json {
        return print_json(&data);
    }
    println!("Activated: {}", format_tab_line(&data));
    Ok(())
}

pub fn move_tabs(cfg: &ConnConfig, tab_ids: &[String], to_workspace: &str) -> Result<()> {
    let data = cfg.run_js(
        r#"
        const [tabIds, targetQuery] = arguments;
        const mainWin = getMainWindow();
        const target = resolveWorkspace(mainWin, targetQuery);
        const byWin = new Map();
        const skippedEssential = [];
        const notFound = [];

        for (const id of tabIds) {
          const found = findTabById(id);
          if (!found) {
            notFound.push(id);
            continue;
          }
          if (found.tab.hasAttribute("zen-essential")) {
            skippedEssential.push(id);
            continue;
          }
          if (!byWin.has(found.win)) byWin.set(found.win, []);
          byWin.get(found.win).push(found.tab);
        }

        const moved = [];
        const wins = getBrowserWindows();
        for (const [win, tabs] of byWin.entries()) {
          win.gZenWorkspaces.moveTabsToWorkspace(tabs, target.uuid);
          const winIdx = wins.indexOf(win);
          const wsNameMap = makeWsNameMap(win);
          for (const tab of tabs) {
            moved.push(serializeTab(tab, winIdx, wsNameMap));
          }
        }
        return {
          target: { uuid: target.uuid, name: target.name || "" },
          moved,
          skippedEssential,
          notFound,
        };
        "#,
        &[json!(tab_ids), json!(to_workspace)],
    )?;

    if cfg.json {
        return print_json(&data);
    }

    let target_name = data
        .pointer("/target/name")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| data.pointer("/target/uuid").and_then(Value::as_str))
        .unwrap_or(to_workspace);

    for tab in data
        .get("moved")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
    {
        println!("Moved to {target_name}: {}", format_tab_line(tab));
    }
    for id in data
        .get("skippedEssential")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
    {
        if let Some(s) = id.as_str() {
            eprintln!("Warning: skipped essential tab (cannot move across workspaces): {s}");
        }
    }
    for id in data
        .get("notFound")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
    {
        if let Some(s) = id.as_str() {
            eprintln!("Warning: tab not found: {s}");
        }
    }
    Ok(())
}

pub fn pin(cfg: &ConnConfig, tab_ids: &[String]) -> Result<()> {
    tab_action(cfg, tab_ids, "win.gBrowser.pinTab(tab);", "Pinned")
}

pub fn unpin(cfg: &ConnConfig, tab_ids: &[String]) -> Result<()> {
    tab_action(cfg, tab_ids, "win.gBrowser.unpinTab(tab);", "Unpinned")
}

pub fn reload(cfg: &ConnConfig, tab_ids: &[String], bypass_cache: bool) -> Result<()> {
    let action_js = if bypass_cache {
        "win.gBrowser.reloadTabWithFlags(tab, Ci.nsIWebNavigation.LOAD_FLAGS_BYPASS_CACHE);"
    } else {
        "win.gBrowser.reloadTab(tab);"
    };
    tab_action(cfg, tab_ids, action_js, "Reloaded")
}

pub fn unload(cfg: &ConnConfig, tab_ids: &[String]) -> Result<()> {
    tab_action(cfg, tab_ids, "win.gBrowser.discardBrowser(tab);", "Unloaded")
}

fn tab_action(cfg: &ConnConfig, tab_ids: &[String], action_js: &str, verb: &str) -> Result<()> {
    let body = format!(
        r#"
        const [tabIds] = arguments;
        const done = [];
        const notFound = [];
        for (const id of tabIds) {{
          const found = findTabById(id);
          if (!found) {{
            notFound.push(id);
            continue;
          }}
          const {{ win, windowIndex, tab }} = found;
          {action_js}
          done.push(serializeTab(tab, windowIndex, makeWsNameMap(win)));
        }}
        return {{ done, notFound }};
        "#
    );
    let data = cfg.run_js(&body, &[json!(tab_ids)])?;

    if cfg.json {
        return print_json(&data);
    }

    for tab in data
        .get("done")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
    {
        println!("{verb}: {}", format_tab_line(tab));
    }
    for missing in data
        .get("notFound")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
    {
        if let Some(id) = missing.as_str() {
            eprintln!("Warning: tab not found: {id}");
        }
    }
    Ok(())
}
