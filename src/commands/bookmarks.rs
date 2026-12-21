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
        let skippedCount = 0;
        for (const bm of bookmarks) {
          if (!/^https?:\/\//i.test(String(bm.uri || "").trim())) {
            skippedCount += 1;
            continue;
          }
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
        const winIdx = getBrowserWindows().indexOf(win);

        return {
          bookmarkFolderTitle: match.title,
          importedCount: opened.length,
          skippedCount,
          folder: serializeFolder(folder, winIdx, makeWsNameMap(win)),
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

pub fn search(cfg: &ConnConfig, query: Option<&str>, limit: usize) -> Result<()> {
    let data = search_json(cfg, query, limit)?;

    if cfg.json {
        return print_json(&data);
    }

    let arr = data.as_array().map(Vec::as_slice).unwrap_or(&[]);
    if arr.is_empty() {
        println!("No bookmarks found.");
        return Ok(());
    }
    for bm in arr {
        let title = bm.get("title").and_then(Value::as_str).unwrap_or("");
        let url = bm.get("url").and_then(Value::as_str).unwrap_or("");
        println!("{title}  <{url}>");
    }
    Ok(())
}

pub(crate) fn search_json(cfg: &ConnConfig, query: Option<&str>, limit: usize) -> Result<Value> {
    Ok(cfg.run_js(
        r#"
        const [query, limit] = arguments;
        const win = getMainWindow();
        const PlacesUtils = win.PlacesUtils;
        if (!PlacesUtils || !PlacesUtils.bookmarks) {
          throw new Error("PlacesUtils.bookmarks is unavailable.");
        }
        const maxItems = Math.max(1, Number(limit) || 30);
        const q = query ? String(query).trim() : "";

        if (q) {
          const results = await PlacesUtils.bookmarks.search({ query: q });
          const out = [];
          for (const b of results) {
            if (b.type !== PlacesUtils.bookmarks.TYPE_BOOKMARK || !b.url) continue;
            out.push({
              guid: b.guid,
              title: b.title || "",
              url: b.url,
              parentGuid: b.parentGuid || null,
            });
            if (out.length >= maxItems) break;
          }
          return out;
        }

        const tree = await PlacesUtils.promiseBookmarksTree(PlacesUtils.bookmarks.rootGuid);
        const out = [];
        function walk(node, parentTitle) {
          if (!node || out.length >= maxItems) return;
          if (node.typeCode === 1 && node.uri) {
            out.push({
              guid: node.guid,
              title: node.title || "",
              url: node.uri,
              parentTitle: parentTitle || null,
            });
            return;
          }
          for (const child of node.children || []) {
            if (out.length >= maxItems) break;
            walk(child, node.title || parentTitle);
          }
        }
        walk(tree, "");
        return out;
        "#,
        &[json!(query), json!(limit)],
    )?)
}

pub fn add(cfg: &ConnConfig, url: &str, title: Option<&str>, folder: Option<&str>) -> Result<()> {
    let data = add_json(cfg, url, title, folder)?;

    if cfg.json {
        return print_json(&data);
    }
    let bm_title = data.get("title").and_then(Value::as_str).unwrap_or("");
    let bm_url = data.get("url").and_then(Value::as_str).unwrap_or("");
    println!("Bookmarked: {bm_title} <{bm_url}>");
    Ok(())
}

pub(crate) fn add_json(
    cfg: &ConnConfig,
    url: &str,
    title: Option<&str>,
    folder: Option<&str>,
) -> Result<Value> {
    crate::js::validate_open_url(url)?;
    Ok(cfg.run_js(
        r#"
        const [url, titleOpt, folderOpt] = arguments;
        const win = getMainWindow();
        const PlacesUtils = win.PlacesUtils;
        if (!PlacesUtils || !PlacesUtils.bookmarks) {
          throw new Error("PlacesUtils.bookmarks is unavailable.");
        }

        let parentGuid = PlacesUtils.bookmarks.unfiledGuid;
        if (folderOpt && String(folderOpt).trim()) {
          const fQuery = String(folderOpt).trim().toLowerCase();
          const tree = await PlacesUtils.promiseBookmarksTree(PlacesUtils.bookmarks.rootGuid);
          function findFolder(node) {
            if (!node) return null;
            if (node.typeCode === 2 && String(node.title || "").trim().toLowerCase() === fQuery) {
              return node;
            }
            for (const c of node.children || []) {
              const found = findFolder(c);
              if (found) return found;
            }
            return null;
          }
          const existing = findFolder(tree);
          if (existing) {
            parentGuid = existing.guid;
          } else {
            const created = await PlacesUtils.bookmarks.insert({
              parentGuid,
              type: PlacesUtils.bookmarks.TYPE_FOLDER,
              title: String(folderOpt).trim(),
            });
            parentGuid = created.guid;
          }
        }

        const bmTitle = (titleOpt && String(titleOpt).trim()) ? String(titleOpt).trim() : url;
        const inserted = await PlacesUtils.bookmarks.insert({
          parentGuid,
          type: PlacesUtils.bookmarks.TYPE_BOOKMARK,
          url,
          title: bmTitle,
        });

        return {
          guid: inserted.guid,
          title: inserted.title || bmTitle,
          url: inserted.url?.href || url,
          parentGuid: inserted.parentGuid,
        };
        "#,
        &[json!(url.trim()), json!(title), json!(folder)],
    )?)
}
