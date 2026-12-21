use super::{format_folder_line, print_json, ConnConfig};
use anyhow::Result;
use serde_json::{json, Value};

pub fn export_bookmarks(
    cfg: &ConnConfig,
    folder_query: &str,
    parent_title: Option<&str>,
) -> Result<()> {
    let data = cfg.run_js(
        r#"
        const [folderQuery, parentTitle] = arguments;
        const { win, folder } = findFolderByIdOrQuery(folderQuery);
        const PlacesUtils = win.PlacesUtils;
        if (!PlacesUtils || !PlacesUtils.bookmarks) {
          throw new Error("PlacesUtils.bookmarks is unavailable.");
        }

        let parentGuid = PlacesUtils.bookmarks.unfiledGuid;
        if (parentTitle) {
          const tree = await PlacesUtils.promiseBookmarksTree(PlacesUtils.bookmarks.rootGuid);
          const qLower = String(parentTitle).trim().toLowerCase();
          function findBmFolder(node) {
            if (!node) return null;
            if (node.typeCode === 2 && String(node.title || "").toLowerCase() === qLower) {
              return node;
            }
            for (const child of node.children || []) {
              const found = findBmFolder(child);
              if (found) return found;
            }
            return null;
          }
          const match = findBmFolder(tree);
          if (match) {
            parentGuid = match.guid;
          } else {
            const createdParent = await PlacesUtils.bookmarks.insert({
              parentGuid,
              type: PlacesUtils.bookmarks.TYPE_FOLDER,
              title: parentTitle,
            });
            parentGuid = createdParent.guid;
          }
        }

        const bmFolder = await PlacesUtils.bookmarks.insert({
          parentGuid,
          type: PlacesUtils.bookmarks.TYPE_FOLDER,
          title: folder.label || "Zen Folder",
        });

        const tabs = (folder.tabs || []).filter(isRealTab);
        const exported = [];
        for (const tab of tabs) {
          const url = tab.linkedBrowser?.currentURI?.spec || "";
          if (!url || url === "about:blank") continue;
          await PlacesUtils.bookmarks.insert({
            parentGuid: bmFolder.guid,
            type: PlacesUtils.bookmarks.TYPE_BOOKMARK,
            url,
            title: tab.label || url,
          });
          exported.push({ title: tab.label || url, url });
        }

        return {
          bookmarkFolderGuid: bmFolder.guid,
          bookmarkFolderTitle: bmFolder.title,
          exportedCount: exported.length,
          items: exported,
        };
        "#,
        &[json!(folder_query), json!(parent_title)],
    )?;

    if cfg.json {
        return print_json(&data);
    }

    let title = data
        .get("bookmarkFolderTitle")
        .and_then(Value::as_str)
        .unwrap_or("");
    let count = data
        .get("exportedCount")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    println!("Exported {count} tab(s) to bookmark folder \"{title}\".");
    Ok(())
}

pub fn import_bookmarks(
    cfg: &ConnConfig,
    bookmark_folder_name: &str,
    ws: Option<&str>,
    folder_name: Option<&str>,
) -> Result<()> {
    let data = cfg.run_js(
        r#"
        const [bmQuery, wsQuery, overrideName] = arguments;
        const win = getMainWindow();
        const PlacesUtils = win.PlacesUtils;
        if (!PlacesUtils || !PlacesUtils.bookmarks) {
          throw new Error("PlacesUtils.bookmarks is unavailable.");
        }

        const tree = await PlacesUtils.promiseBookmarksTree(PlacesUtils.bookmarks.rootGuid);
        const qLower = String(bmQuery || "").trim().toLowerCase();
        if (!qLower) throw new Error("Empty bookmark folder name.");

        const exact = [];
        const partial = [];
        function walk(node) {
          if (!node) return;
          if (node.typeCode === 2 && node.guid !== PlacesUtils.bookmarks.rootGuid) {
            const title = String(node.title || "").toLowerCase();
            if (title === qLower) exact.push(node);
            else if (title.includes(qLower)) partial.push(node);
          }
          for (const child of node.children || []) walk(child);
        }
        walk(tree);

        const match = exact.length === 1
          ? exact[0]
          : (exact.length === 0 && partial.length === 1 ? partial[0] : null);
        if (!match) {
          const allMatches = exact.length > 1 ? exact : partial;
          if (allMatches.length > 1) {
            throw new Error(`Ambiguous bookmark folder "${bmQuery}": ${allMatches.map(m => m.title).join(", ")}`);
          }
          throw new Error(`Bookmark folder not found: "${bmQuery}"`);
        }

        const bookmarks = (match.children || []).filter(c => c.typeCode === 1 && c.uri);
        if (!bookmarks.length) {
          throw new Error(`Bookmark folder "${match.title}" contains no bookmarks.`);
        }

        const targetWs = wsQuery
          ? resolveWorkspace(win, wsQuery)
          : getWorkspaces(win).find(w => w.uuid === win.gZenWorkspaces?.activeWorkspace) || null;
        const wsId = targetWs ? targetWs.uuid : (win.gZenWorkspaces?.activeWorkspace || null);
        const activeWsId = win.gZenWorkspaces?.activeWorkspace || null;

        const opened = [];
        for (const bm of bookmarks) {
          const tab = win.gBrowser.addTrustedTab(bm.uri, {
            userContextId: targetWs?.containerTabId || 0,
          });
          if (wsId && wsId !== activeWsId) {
            win.gZenWorkspaces.moveTabToWorkspace(tab, wsId);
          }
          opened.push(tab);
        }

        const label = (overrideName && overrideName.trim()) ? overrideName.trim() : (match.title || "Imported");
        const folder = win.gZenFolders.createFolder(opened, {
          label,
          workspaceId: wsId,
          renameFolder: false,
          collapsed: false,
        });

        return {
          bookmarkFolderTitle: match.title,
          importedCount: opened.length,
          folder: serializeFolder(folder, 0, makeWsNameMap(win)),
        };
        "#,
        &[json!(bookmark_folder_name), json!(ws), json!(folder_name)],
    )?;

    if cfg.json {
        return print_json(&data);
    }

    let count = data
        .get("importedCount")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    println!("Imported {count} bookmark(s) into folder:");
    if let Some(folder) = data.get("folder") {
        println!("{}", format_folder_line(folder));
    }
    Ok(())
}
