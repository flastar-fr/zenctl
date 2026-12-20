use super::{format_folder_line, format_tab_line, print_json, ConnConfig};
use crate::js::icon_to_href;
use anyhow::{bail, Result};
use serde_json::{json, Value};

pub fn list(cfg: &ConnConfig, ws: Option<&str>) -> Result<()> {
    let data = cfg.run_js(
        r#"
        const [wsQuery] = arguments;
        const mainWin = getMainWindow();
        let wsId = null;
        if (wsQuery) {
          wsId = resolveWorkspace(mainWin, wsQuery).uuid;
        }
        const wins = getBrowserWindows();
        const out = [];
        for (let i = 0; i < wins.length; i++) {
          const win = wins[i];
          const wsNameMap = makeWsNameMap(win);
          for (const folder of getWindowFolders(win)) {
            const fWsId = folder.getAttribute("zen-workspace-id") || null;
            if (wsId !== null && fWsId !== wsId) continue;
            out.push(serializeFolder(folder, i, wsNameMap));
          }
        }
        return out;
        "#,
        &[json!(ws)],
    )?;

    if cfg.json {
        return print_json(&data);
    }

    let arr = data.as_array().map(Vec::as_slice).unwrap_or(&[]);
    if arr.is_empty() {
        println!("No folders found.");
        return Ok(());
    }
    for folder in arr {
        println!("{}", format_folder_line(folder));
    }
    Ok(())
}

pub fn create(
    cfg: &ConnConfig,
    name: &str,
    tab_ids: &[String],
    ws: Option<&str>,
    parent: Option<&str>,
    icon: Option<&str>,
    collapsed: bool,
) -> Result<()> {
    let icon_href = icon.map(icon_to_href);
    let data = cfg.run_js(
        r#"
        const [name, tabIds, wsQuery, parentQuery, iconHref, collapsed] = arguments;
        const mainWin = getMainWindow();
        let targetWin = mainWin;
        let parentFolder = null;
        let wsId = wsQuery ? resolveWorkspace(mainWin, wsQuery).uuid : null;

        if (parentQuery) {
          const foundParent = findFolderByIdOrQuery(parentQuery, wsId);
          targetWin = foundParent.win;
          parentFolder = foundParent.folder;
          wsId = parentFolder.getAttribute("zen-workspace-id") || wsId;
          // Ensure parent chain is expanded before inserting a subfolder.
          let cur = parentFolder;
          while (cur) {
            cur.collapsed = false;
            cur = cur.group?.isZenFolder ? cur.group : null;
          }
        }

        if (!wsId) {
          wsId = targetWin.gZenWorkspaces?.activeWorkspace || null;
        }

        const tabs = [];
        const notFound = [];
        for (const id of tabIds) {
          const found = findTabById(id);
          if (!found) {
            notFound.push(id);
            continue;
          }
          if (found.tab.hasAttribute("zen-empty-tab")) continue;
          if (wsId && found.tab.getAttribute("zen-workspace-id") !== wsId) {
            found.win.gZenWorkspaces.moveTabToWorkspace(found.tab, wsId);
          }
          tabs.push(found.tab);
        }

        const options = {
          label: name,
          workspaceId: wsId,
          renameFolder: false,
          collapsed: false,
        };
        if (parentFolder && parentFolder.groupContainer?.lastElementChild) {
          options.insertAfter = parentFolder.groupContainer.lastElementChild;
        }

        const folder = targetWin.gZenFolders.createFolder(tabs, options);
        if (iconHref !== null && iconHref !== undefined && targetWin.gZenFolders?.setFolderUserIcon) {
          targetWin.gZenFolders.setFolderUserIcon(folder, iconHref);
        }
        if (collapsed) {
          folder.collapsed = true;
        }

        const winIdx = getBrowserWindows().indexOf(targetWin);
        return {
          folder: serializeFolder(folder, winIdx, makeWsNameMap(targetWin)),
          notFound,
        };
        "#,
        &[
            json!(name),
            json!(tab_ids),
            json!(ws),
            json!(parent),
            json!(icon_href),
            json!(collapsed),
        ],
    )?;

    if cfg.json {
        return print_json(&data);
    }

    if let Some(folder) = data.get("folder") {
        println!("Created: {}", format_folder_line(folder));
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

pub fn add_tabs(cfg: &ConnConfig, folder_query: &str, tab_ids: &[String]) -> Result<()> {
    let data = cfg.run_js(
        r#"
        const [folderQuery, tabIds] = arguments;
        const { win, windowIndex, folder } = findFolderByIdOrQuery(folderQuery);
        const spaceId = folder.getAttribute("zen-workspace-id") || null;
        const added = [];
        const notFound = [];

        for (const id of tabIds) {
          const found = findTabById(id);
          if (!found) {
            notFound.push(id);
            continue;
          }
          const tab = found.tab;
          if (tab.hasAttribute("zen-empty-tab")) continue;
          if (tab.hasAttribute("zen-essential") && win.gZenPinnedTabManager?.removeEssentials) {
            win.gZenPinnedTabManager.removeEssentials(tab, false);
          }
          if (spaceId && tab.getAttribute("zen-workspace-id") !== spaceId) {
            win.gZenWorkspaces.moveTabToWorkspace(tab, spaceId);
          }
          win.gBrowser.pinTab(tab);
          const item = tab.group?.hasAttribute?.("split-view-group") ? tab.group : tab;
          folder.addTabs([item]);
          added.push(tab);
        }

        const wsNameMap = makeWsNameMap(win);
        return {
          folder: serializeFolder(folder, windowIndex, wsNameMap),
          added: added.map(t => serializeTab(t, windowIndex, wsNameMap)),
          notFound,
        };
        "#,
        &[json!(folder_query), json!(tab_ids)],
    )?;

    if cfg.json {
        return print_json(&data);
    }

    let folder_name = data
        .pointer("/folder/name")
        .and_then(Value::as_str)
        .unwrap_or(folder_query);
    for tab in data
        .get("added")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
    {
        println!("Added to {folder_name}: {}", format_tab_line(tab));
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

pub fn remove_tabs(cfg: &ConnConfig, tab_ids: &[String], unpin: bool) -> Result<()> {
    let data = cfg.run_js(
        r#"
        const [tabIds, shouldUnpin] = arguments;
        const removed = [];
        const notFound = [];

        for (const id of tabIds) {
          const found = findTabById(id);
          if (!found) {
            notFound.push(id);
            continue;
          }
          const { win, windowIndex, tab } = found;
          const item = tab.group?.hasAttribute?.("split-view-group") ? tab.group : tab;
          win.gBrowser.ungroupTab(item);
          if (shouldUnpin) {
            win.gBrowser.unpinTab(tab);
          }
          removed.push(serializeTab(tab, windowIndex, makeWsNameMap(win)));
        }
        return { removed, notFound };
        "#,
        &[json!(tab_ids), json!(unpin)],
    )?;

    if cfg.json {
        return print_json(&data);
    }

    for tab in data
        .get("removed")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
    {
        println!("Removed from folder: {}", format_tab_line(tab));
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

pub fn rename(cfg: &ConnConfig, folder_query: &str, new_name: &str) -> Result<()> {
    let data = cfg.run_js(
        r#"
        const [folderQuery, newName] = arguments;
        const { win, windowIndex, folder } = findFolderByIdOrQuery(folderQuery);
        folder.label = newName;
        return serializeFolder(folder, windowIndex, makeWsNameMap(win));
        "#,
        &[json!(folder_query), json!(new_name)],
    )?;

    if cfg.json {
        return print_json(&data);
    }
    println!("Renamed: {}", format_folder_line(&data));
    Ok(())
}

pub fn set_icon(
    cfg: &ConnConfig,
    folder_query: &str,
    icon: Option<&str>,
    clear: bool,
) -> Result<()> {
    let href = if clear {
        String::new()
    } else if let Some(raw) = icon {
        icon_to_href(raw)
    } else {
        bail!("Specify an <icon> or pass --clear.");
    };

    let data = cfg.run_js(
        r#"
        const [folderQuery, href] = arguments;
        const { win, windowIndex, folder } = findFolderByIdOrQuery(folderQuery);
        win.gZenFolders.setFolderUserIcon(folder, href);
        return serializeFolder(folder, windowIndex, makeWsNameMap(win));
        "#,
        &[json!(folder_query), json!(href)],
    )?;

    if cfg.json {
        return print_json(&data);
    }
    let action = if clear { "Cleared icon" } else { "Updated icon" };
    println!("{action}: {}", format_folder_line(&data));
    Ok(())
}

pub fn move_folder(cfg: &ConnConfig, folder_query: &str, to_workspace: &str) -> Result<()> {
    let data = cfg.run_js(
        r#"
        const [folderQuery, targetQuery] = arguments;
        const { win, windowIndex, folder } = findFolderByIdOrQuery(folderQuery);
        const target = resolveWorkspace(win, targetQuery);
        win.gZenFolders.changeFolderToSpace(folder, target.uuid, { hasDndSwitch: false });
        return {
          target: { uuid: target.uuid, name: target.name || "" },
          folder: serializeFolder(folder, windowIndex, makeWsNameMap(win)),
        };
        "#,
        &[json!(folder_query), json!(to_workspace)],
    )?;

    if cfg.json {
        return print_json(&data);
    }
    if let Some(folder) = data.get("folder") {
        println!("Moved: {}", format_folder_line(folder));
    }
    Ok(())
}

pub fn set_collapsed(
    cfg: &ConnConfig,
    folder_query: Option<&str>,
    all: bool,
    collapsed: bool,
) -> Result<()> {
    if !all && folder_query.is_none() {
        bail!("Specify a <folder> or pass --all.");
    }
    if all && folder_query.is_some() {
        bail!("Do not combine <folder> with --all.");
    }

    let data = cfg.run_js(
        r#"
        const [folderQuery, doAll, collapsed] = arguments;
        if (doAll) {
          const win = getMainWindow();
          if (collapsed) {
            await win.gZenFolders.collapseAllFolders();
          } else {
            await win.gZenFolders.expandAllFolders();
          }
          const wsNameMap = makeWsNameMap(win);
          return {
            all: true,
            collapsed,
            folders: win.gZenFolders.activeSpaceFolders.map(f => serializeFolder(f, 0, wsNameMap)),
          };
        }
        const { win, windowIndex, folder } = findFolderByIdOrQuery(folderQuery);
        folder.collapsed = collapsed;
        return {
          all: false,
          collapsed,
          folder: serializeFolder(folder, windowIndex, makeWsNameMap(win)),
        };
        "#,
        &[json!(folder_query), json!(all), json!(collapsed)],
    )?;

    if cfg.json {
        return print_json(&data);
    }

    let verb = if collapsed { "Collapsed" } else { "Expanded" };
    if all {
        let count = data
            .get("folders")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);
        println!("{verb} {count} folder(s) in active workspace.");
    } else if let Some(folder) = data.get("folder") {
        println!("{verb}: {}", format_folder_line(folder));
    }
    Ok(())
}

pub fn unload(cfg: &ConnConfig, folder_query: &str) -> Result<()> {
    let data = cfg.run_js(
        r#"
        const [folderQuery] = arguments;
        const { win, windowIndex, folder } = findFolderByIdOrQuery(folderQuery);
        const tabs = (folder.tabs || []).filter(isRealTab);
        let unloadedCount = 0;
        for (const tab of tabs) {
          if (tab.selected) continue;
          if (!tab.hasAttribute("pending")) {
            try {
              win.gBrowser.discardBrowser(tab);
              unloadedCount += 1;
            } catch (_) {}
          }
        }
        folder.activeTabs = [];
        folder.collapsed = true;
        return {
          unloadedCount,
          folder: serializeFolder(folder, windowIndex, makeWsNameMap(win)),
        };
        "#,
        &[json!(folder_query)],
    )?;

    if cfg.json {
        return print_json(&data);
    }

    let count = data.get("unloadedCount").and_then(Value::as_u64).unwrap_or(0);
    println!("Unloaded {count} tab(s).");
    if let Some(folder) = data.get("folder") {
        println!("Folder: {}", format_folder_line(folder));
    }
    Ok(())
}

pub fn delete(cfg: &ConnConfig, folder_query: &str, keep_tabs: bool) -> Result<()> {
    let data = cfg.run_js(
        r#"
        const [folderQuery, keepTabs] = arguments;
        const { win, windowIndex, folder } = findFolderByIdOrQuery(folderQuery);
        const snapshot = serializeFolder(folder, windowIndex, makeWsNameMap(win));
        if (keepTabs) {
          await folder.unpackTabs();
        } else {
          await folder.delete();
        }
        return { deleted: snapshot, keepTabs };
        "#,
        &[json!(folder_query), json!(keep_tabs)],
    )?;

    if cfg.json {
        return print_json(&data);
    }

    let name = data
        .pointer("/deleted/name")
        .and_then(Value::as_str)
        .unwrap_or(folder_query);
    let id = data
        .pointer("/deleted/id")
        .and_then(Value::as_str)
        .unwrap_or("");
    if keep_tabs {
        println!("Deleted folder (tabs unpacked and kept): {name} ({id})");
    } else {
        println!("Deleted folder and closed its tabs: {name} ({id})");
    }
    Ok(())
}
