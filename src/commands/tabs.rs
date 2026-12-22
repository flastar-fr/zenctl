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
    pub stale_secs: Option<u64>,
}

pub fn parse_duration_secs(raw: &str) -> Result<u64> {
    let s = raw.trim().to_ascii_lowercase();
    if s.is_empty() {
        bail!("duration cannot be empty");
    }
    let (num_part, mult) = if let Some(n) = s.strip_suffix('w') {
        (n, 7 * 86400)
    } else if let Some(n) = s.strip_suffix('d') {
        (n, 86400)
    } else if let Some(n) = s.strip_suffix('h') {
        (n, 3600)
    } else if let Some(n) = s.strip_suffix('m') {
        (n, 60)
    } else if let Some(n) = s.strip_suffix('s') {
        (n, 1)
    } else {
        (s.as_str(), 1)
    };
    let val: u64 = num_part
        .trim()
        .parse()
        .map_err(|_| anyhow::anyhow!("invalid duration '{raw}' (expected e.g. 30m, 6h, 2d, 1w)"))?;
    Ok(val.saturating_mul(mult))
}

pub fn list(cfg: &ConnConfig, filter: TabFilter<'_>) -> Result<()> {
    let stale_ms = filter.stale_secs.map(|s| s.saturating_mul(1000));
    let data = cfg.run_js(
        r#"
        const [wsQuery, folderQuery, onlyPinned, onlyUnloaded, onlyActive, search, staleMs] = arguments;
        const win = getMainWindow();
        let wsId = null;
        if (wsQuery) {
          wsId = resolveWorkspace(win, wsQuery).uuid;
        }
        let folderId = null;
        if (folderQuery) {
          folderId = findFolderByIdOrQuery(folderQuery, wsId).folder.id;
        }

        const now = Date.now();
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
            const lastAccessed = Number(tab.lastAccessed || 0);
            item.lastAccessed = lastAccessed;
            item.idleSeconds = lastAccessed > 0 ? Math.max(0, Math.floor((now - lastAccessed) / 1000)) : null;
            if (onlyPinned && !item.pinned) continue;
            if (onlyUnloaded && !item.unloaded) continue;
            if (onlyActive && !item.active) continue;
            if (staleMs !== null) {
              if (item.active || lastAccessed <= 0 || (now - lastAccessed) < staleMs) continue;
            }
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
            json!(stale_ms),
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
    container: Option<&str>,
    bg: bool,
    pin: bool,
) -> Result<()> {
    for url in urls {
        crate::js::validate_open_url(url)?;
    }
    let data = cfg.run_js(
        r#"
        const [urls, wsQuery, folderQuery, containerQuery, bg, pin] = arguments;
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

        let userContextId = ws?.containerTabId || 0;
        if (containerQuery !== null && containerQuery !== undefined && String(containerQuery).trim() !== "") {
          const cq = String(containerQuery).trim();
          if (/^\d+$/.test(cq)) {
            userContextId = parseInt(cq, 10);
          } else {
            const cis = targetWin.ContextualIdentityService;
            if (!cis) throw new Error("ContextualIdentityService is unavailable.");
            const identities = cis.getPublicIdentities();
            const qLower = cq.toLowerCase();
            const match = identities.find(c =>
              String(c.name || cis.getUserContextLabel(c.userContextId) || "").toLowerCase() === qLower
            ) || identities.find(c =>
              String(c.name || cis.getUserContextLabel(c.userContextId) || "").toLowerCase().includes(qLower)
            );
            if (!match) {
              throw new Error(`Container not found: "${cq}"`);
            }
            userContextId = match.userContextId;
          }
        }

        const activeWsId = targetWin.gZenWorkspaces?.activeWorkspace || null;
        const created = [];

        for (const url of urls) {
          const tab = targetWin.gBrowser.addTrustedTab(url, {
            userContextId,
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
        &[json!(urls), json!(ws), json!(folder), json!(container), json!(bg), json!(pin)],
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

pub fn read(
    cfg: &ConnConfig,
    tab_id: &str,
    max_chars: usize,
    outline: bool,
    section: Option<&str>,
) -> Result<()> {
    let data = read_json(cfg, tab_id, max_chars, outline, section)?;

    if cfg.json {
        return print_json(&data);
    }

    let title = data.get("title").and_then(Value::as_str).unwrap_or("");
    let url = data.get("url").and_then(Value::as_str).unwrap_or("");

    if outline {
        let items = data["outline"].as_array().cloned().unwrap_or_default();
        let mut lines = vec![format!("# {title} <{url}>")];
        if items.is_empty() {
            lines.push("(no h1/h2/h3 headings found)".to_string());
        } else {
            for item in items {
                let idx = item["index"].as_u64().unwrap_or(0);
                let lvl = item["level"].as_u64().unwrap_or(1);
                let htxt = item["text"].as_str().unwrap_or("");
                let chars = item["chars"].as_u64().unwrap_or(0);
                let indent = "  ".repeat((lvl as usize).saturating_sub(1));
                lines.push(format!("{indent}[{idx}] h{lvl}: {htxt} (~{chars} chars)"));
            }
        }
        println!("{}", crate::commands::page::wrap_untrusted(&lines.join("\n")));
        return Ok(());
    }

    let text = data.get("text").and_then(Value::as_str).unwrap_or("");
    let truncated = data.get("truncated").and_then(Value::as_bool).unwrap_or(false);
    let sec_title = data.get("sectionTitle").and_then(Value::as_str);
    let mut out = if let Some(st) = sec_title {
        format!("# {title} <{url}>\n## {st}\n{text}")
    } else {
        format!("# {title} <{url}>\n{text}")
    };
    if truncated {
        let len = data.get("length").and_then(Value::as_u64).unwrap_or(0);
        out.push_str(&format!("\n\n[truncated; total {len} chars]"));
    }
    println!("{}", crate::commands::page::wrap_untrusted(&out));
    Ok(())
}

pub(crate) fn read_json(
    cfg: &ConnConfig,
    tab_id: &str,
    max_chars: usize,
    outline: bool,
    section: Option<&str>,
) -> Result<Value> {
    let sec_str = section.unwrap_or("").trim().to_string();
    let data = cfg.run_js(
        r#"
        const [tabId, maxChars, outlineMode, sectionQuery] = arguments;
        const found = findTabById(tabId);
        if (!found) throw new Error(`Tab not found: ${tabId}`);
        const { win, tab } = found;
        if (tab.hasAttribute("pending")) {
          throw new Error(`Tab ${tabId} is unloaded (pending). Run \`zenctl reload ${tabId}\` to load it in the background (or \`zenctl activate ${tabId}\`).`);
        }
        const tabUrl = tab.linkedBrowser?.currentURI?.spec || "";
        if (!/^https?:\/\//i.test(tabUrl)) {
          throw new Error(`Refusing to read privileged or non-HTTP(S) tab URL: ${tabUrl || "(empty)"}`);
        }
        const mm = tab.linkedBrowser?.messageManager;
        if (!mm) throw new Error(`Tab ${tabId} has no messageManager.`);
        const msgId = "zenctl-read-" + Date.now() + "-" + Math.random();
        const result = await new Promise((resolve, reject) => {
          const timer = win.setTimeout(() => {
            mm.removeMessageListener(msgId, onMsg);
            reject(new Error(`Timed out reading content from tab ${tabId}`));
          }, 5000);
          function onMsg(msg) {
            win.clearTimeout(timer);
            mm.removeMessageListener(msgId, onMsg);
            resolve(msg.data);
          }
          mm.addMessageListener(msgId, onMsg);
          const script = `
            const doc = content.document;
            const title = doc.title || "";
            const url = content.location?.href || "";
            const max = ${Number(maxChars) || 12000};
            const wantOutline = ${outlineMode ? "true" : "false"};
            const secQ = ${JSON.stringify(sec_str)};

            if (wantOutline || secQ) {
              const headings = Array.from(doc.querySelectorAll("h1, h2, h3"))
                .map((h, i) => ({
                  el: h,
                  index: i + 1,
                  level: Number((h.tagName || "H1").slice(1)) || 1,
                  text: String(h.innerText || h.textContent || "").replace(/\\s+/g, " ").trim(),
                }))
                .filter(h => h.text.length > 0);

              function sectionText(idx) {
                const startH = headings[idx];
                let endH = null;
                for (let j = idx + 1; j < headings.length; j++) {
                  if (headings[j].level <= startH.level) {
                    endH = headings[j].el;
                    break;
                  }
                }
                const range = doc.createRange();
                range.setStartAfter(startH.el);
                if (endH) {
                  range.setEndBefore(endH);
                } else if (doc.body) {
                  range.setEndAfter(doc.body.lastChild || doc.body);
                }
                return String(range.toString() || "").trim();
              }

              if (wantOutline) {
                const outline = headings.map((h, i) => ({
                  index: h.index,
                  level: h.level,
                  text: h.text.slice(0, 140),
                  chars: sectionText(i).length,
                }));
                sendAsyncMessage(${JSON.stringify(msgId)}, { title, url, outline });
              } else {
                let targetIdx = -1;
                if (/^\\d+$/.test(secQ)) {
                  const n = Number(secQ);
                  targetIdx = headings.findIndex(h => h.index === n);
                }
                if (targetIdx < 0) {
                  const q = secQ.toLowerCase();
                  targetIdx = headings.findIndex(h => h.text.toLowerCase().includes(q));
                }
                if (targetIdx < 0) {
                  sendAsyncMessage(${JSON.stringify(msgId)}, {
                    title,
                    url,
                    sectionNotFound: secQ,
                    length: 0,
                    truncated: false,
                    text: "",
                  });
                } else {
                  const raw = sectionText(targetIdx);
                  const truncated = raw.length > max;
                  sendAsyncMessage(${JSON.stringify(msgId)}, {
                    title,
                    url,
                    sectionIndex: headings[targetIdx].index,
                    sectionTitle: headings[targetIdx].text,
                    length: raw.length,
                    truncated,
                    text: truncated ? raw.slice(0, max) : raw,
                  });
                }
              }
            } else {
              const raw = (doc.body?.innerText || doc.documentElement?.textContent || "").trim();
              const truncated = raw.length > max;
              sendAsyncMessage(${JSON.stringify(msgId)}, {
                title,
                url,
                length: raw.length,
                truncated,
                text: truncated ? raw.slice(0, max) : raw,
              });
            }
          `;
          mm.loadFrameScript("data:application/javascript;charset=utf-8," + encodeURIComponent(script), false);
        });
        return {
          id: tab.id || tab.linkedPanel || tabId,
          ...result,
        };
        "#,
        &[json!(tab_id), json!(max_chars), json!(outline), json!(sec_str)],
    )?;
    if let Some(missing) = data.get("sectionNotFound").and_then(Value::as_str) {
        anyhow::bail!("Section '{missing}' not found in tab {tab_id}. Run with --outline first.");
    }
    Ok(data)
}

pub fn search_content(
    cfg: &ConnConfig,
    query: &str,
    ws: Option<&str>,
    max_matches: usize,
) -> Result<()> {
    let data = cfg.run_js(
        r#"
        const [query, wsQuery, maxMatches] = arguments;
        const mainWin = getMainWindow();
        const wsId = wsQuery ? resolveWorkspace(mainWin, wsQuery).uuid : null;
        const q = String(query || "").trim();
        if (!q) throw new Error("Empty search query.");
        const qLower = q.toLowerCase();

        const wins = getBrowserWindows();
        const matches = [];
        let scanned = 0;

        for (let i = 0; i < wins.length; i++) {
          const win = wins[i];
          const wsMap = makeWsNameMap(win);
          for (const tab of getWindowTabs(win)) {
            if (matches.length >= maxMatches) break;
            if (tab.hasAttribute("zen-empty-tab") || tab.closing) continue;
            if (tab.hasAttribute("pending")) continue;
            const tabWsId = tab.getAttribute("zen-workspace-id") || null;
            if (wsId && tabWsId !== wsId) continue;
            const url = tab.linkedBrowser?.currentURI?.spec || "";
            if (/^(about:|chrome:|moz-extension:)/.test(url)) continue;
            const mm = tab.linkedBrowser?.messageManager;
            if (!mm) continue;
            scanned += 1;

            const msgId = "zenctl-search-" + Date.now() + "-" + Math.random();
            const found = await new Promise((resolve) => {
              const timer = win.setTimeout(() => {
                mm.removeMessageListener(msgId, onMsg);
                resolve(null);
              }, 1500);
              function onMsg(msg) {
                win.clearTimeout(timer);
                mm.removeMessageListener(msgId, onMsg);
                resolve(msg.data);
              }
              mm.addMessageListener(msgId, onMsg);
              const script = `
                const text = (content.document.body?.innerText || content.document.documentElement?.textContent || "");
                const idx = text.toLowerCase().indexOf(${JSON.stringify(qLower)});
                if (idx >= 0) {
                  const start = Math.max(0, idx - 60);
                  const end = Math.min(text.length, idx + ${qLower.length} + 100);
                  sendAsyncMessage(${JSON.stringify(msgId)}, {
                    matched: true,
                    snippet: text.slice(start, end).replace(/\\s+/g, " ").trim(),
                  });
                } else {
                  sendAsyncMessage(${JSON.stringify(msgId)}, { matched: false });
                }
              `;
              try {
                mm.loadFrameScript("data:application/javascript;charset=utf-8," + encodeURIComponent(script), false);
              } catch (_) {
                win.clearTimeout(timer);
                mm.removeMessageListener(msgId, onMsg);
                resolve(null);
              }
            });
            if (found && found.matched) {
              matches.push({
                tab: serializeTab(tab, i, wsMap),
                snippet: found.snippet,
              });
            }
          }
        }
        return { query: q, scannedTabs: scanned, matches };
        "#,
        &[json!(query), json!(ws), json!(max_matches)],
    )?;

    if cfg.json {
        return print_json(&data);
    }

    let matches = data
        .get("matches")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let scanned = data.get("scannedTabs").and_then(Value::as_u64).unwrap_or(0);
    if matches.is_empty() {
        println!("No content matches found (scanned {scanned} loaded tab(s)).");
        return Ok(());
    }
    let mut lines = vec![format!(
        "Found {} match(es) across {scanned} loaded tab(s):",
        matches.len()
    )];
    for m in matches {
        if let Some(tab) = m.get("tab") {
            lines.push(format_tab_line(tab));
        }
        if let Some(snippet) = m.get("snippet").and_then(Value::as_str) {
            lines.push(format!("   … {snippet} …"));
        }
    }
    println!("{}", crate::commands::page::wrap_untrusted(&lines.join("\n")));
    Ok(())
}

pub fn dedupe(
    cfg: &ConnConfig,
    ws: Option<&str>,
    keep: &str,
    include_pinned: bool,
    dry_run: bool,
) -> Result<()> {
    let data = cfg.run_js(
        r#"
        const [wsQuery, keepMode, includePinned, dryRun] = arguments;
        const mainWin = getMainWindow();
        const wsId = wsQuery ? resolveWorkspace(mainWin, wsQuery).uuid : null;
        const groups = new Map();
        const wins = getBrowserWindows();

        for (let i = 0; i < wins.length; i++) {
          const win = wins[i];
          for (const tab of getWindowTabs(win)) {
            if (tab.hasAttribute("zen-empty-tab") || tab.closing) continue;
            if (tab.hasAttribute("zen-essential")) continue;
            if (!includePinned && tab.pinned) continue;
            const tabWsId = tab.getAttribute("zen-workspace-id") || "";
            if (wsId && tabWsId !== wsId) continue;
            let url = "";
            try { url = tab.linkedBrowser?.currentURI?.spec || ""; } catch (_) {}
            if (!url || url === "about:blank") continue;
            const key = `${tabWsId}\n${url}`;
            if (!groups.has(key)) groups.set(key, []);
            groups.get(key).push({ win, windowIndex: i, tab, url });
          }
        }

        const toClose = [];
        const duplicateGroups = [];
        for (const [, entries] of groups.entries()) {
          if (entries.length < 2) continue;
          const ordered = keepMode === "last" ? [...entries].reverse() : entries;
          const kept = ordered[0];
          const dups = ordered.slice(1);
          duplicateGroups.push({
            url: kept.url,
            keptId: kept.tab.id || kept.tab.linkedPanel,
            closedIds: dups.map(d => d.tab.id || d.tab.linkedPanel),
          });
          for (const d of dups) {
            toClose.push(d);
          }
        }

        const closed = toClose.map(({ win, windowIndex, tab }) =>
          serializeTab(tab, windowIndex, makeWsNameMap(win))
        );
        if (!dryRun) {
          for (const { win, tab } of toClose) {
            if (!tab.closing && !tab.hasAttribute("zen-empty-tab")) {
              win.gBrowser.removeTab(tab, { skipPermitUnload: true });
            }
          }
        }
        return { dryRun, duplicateGroups, closed };
        "#,
        &[json!(ws), json!(keep), json!(include_pinned), json!(dry_run)],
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
        println!("No duplicate tabs found.");
    }
    Ok(())
}

pub fn sort(cfg: &ConnConfig, ws: Option<&str>, by: &str, reverse: bool) -> Result<()> {
    let data = cfg.run_js(
        r#"
        const [wsQuery, sortBy, reverse] = arguments;
        const win = getMainWindow();
        const targetWs = wsQuery
          ? resolveWorkspace(win, wsQuery)
          : getWorkspaces(win).find(w => w.uuid === win.gZenWorkspaces?.activeWorkspace) || null;
        if (!targetWs) throw new Error("No target workspace found.");

        const activeWsId = win.gZenWorkspaces?.activeWorkspace || null;
        if (targetWs.uuid !== activeWsId) {
          await win.gZenWorkspaces.changeWorkspaceWithID(targetWs.uuid);
        }

        const sortable = [...win.gBrowser.tabs].filter(t =>
          !t.hasAttribute("zen-empty-tab") &&
          !t.closing &&
          !t.pinned &&
          !t.hasAttribute("zen-essential") &&
          !getTabFolder(t) &&
          (t.getAttribute("zen-workspace-id") || null) === targetWs.uuid
        );
        if (sortable.length < 2) {
          return { workspace: targetWs.name || targetWs.uuid, sortedCount: sortable.length };
        }

        const startIndex = Math.min(...sortable.map(t => t._tPos));
        function sortKey(tab) {
          let url = "";
          try { url = tab.linkedBrowser?.currentURI?.spec || ""; } catch (_) {}
          if (sortBy === "title") return (tab.label || "").toLowerCase();
          if (sortBy === "url") return url.toLowerCase();
          try {
            return (new URL(url).hostname.replace(/^www\./, "") + "\t" + (tab.label || "")).toLowerCase();
          } catch (_) {
            return url.toLowerCase();
          }
        }

        const ordered = [...sortable].sort((a, b) => {
          const cmp = sortKey(a).localeCompare(sortKey(b));
          return reverse ? -cmp : cmp;
        });
        for (let idx = 0; idx < ordered.length; idx++) {
          win.gBrowser.moveTabTo(ordered[idx], { elementIndex: startIndex + idx });
        }
        return {
          workspace: targetWs.name || targetWs.uuid,
          sortedCount: ordered.length,
          by: sortBy,
          reverse,
        };
        "#,
        &[json!(ws), json!(by), json!(reverse)],
    )?;

    if cfg.json {
        return print_json(&data);
    }

    let ws_name = data.get("workspace").and_then(Value::as_str).unwrap_or("");
    let count = data.get("sortedCount").and_then(Value::as_u64).unwrap_or(0);
    println!("Sorted {count} tab(s) in {ws_name} by {by}.");
    Ok(())
}

pub fn split(cfg: &ConnConfig, tab_ids: &[String], layout: &str) -> Result<()> {
    if tab_ids.len() < 2 || tab_ids.len() > 4 {
        bail!("Split view requires 2 to 4 tab IDs (got {}).", tab_ids.len());
    }
    let grid_type = match layout {
        "horizontal" => "hsep",
        "grid" => "grid",
        _ => "vsep",
    };

    let data = cfg.run_js(
        r#"
        const [tabIds, gridType] = arguments;
        const win = getMainWindow();
        if (!win.gZenViewSplitter) throw new Error("gZenViewSplitter is unavailable.");
        const activeWsId = win.gZenWorkspaces?.activeWorkspace || null;
        const tabs = [];
        for (const id of tabIds) {
          const found = findTabById(id);
          if (!found) throw new Error(`Tab not found: ${id}`);
          if (activeWsId && found.tab.getAttribute("zen-workspace-id") !== activeWsId) {
            win.gZenWorkspaces.moveTabToWorkspace(found.tab, activeWsId);
          }
          tabs.push(found.tab);
        }
        win.gZenViewSplitter.splitTabs(tabs, gridType);
        const wsMap = makeWsNameMap(win);
        return {
          layout: gridType,
          tabs: tabs.map(t => serializeTab(t, 0, wsMap)),
        };
        "#,
        &[json!(tab_ids), json!(grid_type)],
    )?;

    if cfg.json {
        return print_json(&data);
    }
    println!("Split {} tabs ({layout}).", tab_ids.len());
    Ok(())
}

pub fn unsplit(cfg: &ConnConfig, tab_id: Option<&str>) -> Result<()> {
    let data = cfg.run_js(
        r#"
        const [tabId] = arguments;
        const win = getMainWindow();
        if (!win.gZenViewSplitter) throw new Error("gZenViewSplitter is unavailable.");
        let targetTab = null;
        if (tabId) {
          const found = findTabById(tabId);
          if (!found) throw new Error(`Tab not found: ${tabId}`);
          targetTab = found.tab;
        } else {
          targetTab = win.gBrowser.selectedTab;
        }
        if (!targetTab) throw new Error("No target tab found.");
        win.gZenViewSplitter.removeTabFromGroup(targetTab);
        return serializeTab(targetTab, 0, makeWsNameMap(win));
        "#,
        &[json!(tab_id)],
    )?;

    if cfg.json {
        return print_json(&data);
    }
    println!("Unsplit: {}", format_tab_line(&data));
    Ok(())
}

pub fn essential_add(cfg: &ConnConfig, tab_ids: &[String]) -> Result<()> {
    tab_action(
        cfg,
        tab_ids,
        "win.gZenPinnedTabManager.addToEssentials(tab);",
        "Added to Essentials",
    )
}

pub fn essential_remove(cfg: &ConnConfig, tab_ids: &[String], keep_pinned: bool) -> Result<()> {
    let unpin_js = if keep_pinned { "false" } else { "true" };
    let action_js = format!("win.gZenPinnedTabManager.removeEssentials(tab, {unpin_js});");
    tab_action(cfg, tab_ids, &action_js, "Removed from Essentials")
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

pub fn sleep_stale(cfg: &ConnConfig, stale_raw: &str, ws: Option<&str>, dry_run: bool) -> Result<()> {
    let stale_secs = parse_duration_secs(stale_raw)?;
    let stale_ms = stale_secs.saturating_mul(1000);
    let data = cfg.run_js(
        r#"
        const [wsQuery, staleMs, dryRun] = arguments;
        const win = getMainWindow();
        const wsId = wsQuery ? resolveWorkspace(win, wsQuery).uuid : null;
        const now = Date.now();
        const wins = getBrowserWindows();
        const unloaded = [];
        for (let i = 0; i < wins.length; i++) {
          const w = wins[i];
          const wsMap = makeWsNameMap(w);
          for (const tab of getWindowTabs(w)) {
            if (tab.hasAttribute("zen-empty-tab") || tab.closing) continue;
            const tabWsId = tab.getAttribute("zen-workspace-id") || null;
            if (wsId !== null && tabWsId !== wsId) continue;
            const item = serializeTab(tab, i, wsMap);
            const lastAccessed = Number(tab.lastAccessed || 0);
            if (item.pinned || item.essential || item.active || item.unloaded || item.audible) continue;
            if (lastAccessed <= 0 || (now - lastAccessed) < staleMs) continue;
            if (!dryRun) {
              try { w.gBrowser.discardBrowser(tab); } catch (_) {}
            }
            item.idleSeconds = Math.floor((now - lastAccessed) / 1000);
            unloaded.push(item);
          }
        }
        return { ok: true, dryRun, count: unloaded.length, tabs: unloaded };
        "#,
        &[json!(ws), json!(stale_ms), json!(dry_run)],
    )?;

    if cfg.json {
        return print_json(&data);
    }
    let count = data["count"].as_u64().unwrap_or(0);
    if dry_run {
        println!("Dry-run: {count} stale tab(s) would be unloaded.");
    } else {
        println!("Unloaded {count} stale tab(s).");
    }
    if let Some(arr) = data["tabs"].as_array() {
        for t in arr {
            println!("  {}", format_tab_line(t));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_stale_durations() {
        assert_eq!(parse_duration_secs("30m").unwrap(), 1800);
        assert_eq!(parse_duration_secs("6h").unwrap(), 21600);
        assert_eq!(parse_duration_secs("2d").unwrap(), 172800);
        assert_eq!(parse_duration_secs("1w").unwrap(), 604800);
        assert_eq!(parse_duration_secs("120").unwrap(), 120);
        assert!(parse_duration_secs("").is_err());
        assert!(parse_duration_secs("abc").is_err());
    }
}
