use crate::commands::snapshots::{restore_snapshot_internal, save_snapshot_internal};
use crate::commands::ConnConfig;
use crate::js::icon_to_href;
use anyhow::Result;
use serde_json::{json, Value};
use std::io::{self, BufRead, BufReader, Write};

fn mcp_tools() -> Value {
    json!([
        {
            "name": "zen_status",
            "description": "Check Zen Browser connection and return version, window, workspace, folder, and tab counts.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "zen_list_workspaces",
            "description": "List all Zen workspaces with UUID, active flag, tab count, and folder count.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "zen_switch_workspace",
            "description": "Switch the active Zen workspace by UUID, name, or unique substring.",
            "inputSchema": {
                "type": "object",
                "properties": { "workspace": { "type": "string" } },
                "required": ["workspace"]
            }
        },
        {
            "name": "zen_list_tabs",
            "description": "List open tabs across all Zen workspaces (including unloaded inactive-workspace tabs).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "workspace": { "type": "string" },
                    "folder": { "type": "string" },
                    "search": { "type": "string" },
                    "pinned": { "type": "boolean" },
                    "unloaded": { "type": "boolean" }
                }
            }
        },
        {
            "name": "zen_read_tab",
            "description": "Read text content from a loaded tab by ID.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "tabId": { "type": "string" },
                    "maxChars": { "type": "integer", "default": 12000 }
                },
                "required": ["tabId"]
            }
        },
        {
            "name": "zen_search_content",
            "description": "Search text inside currently loaded tabs and return matching snippets.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "workspace": { "type": "string" },
                    "maxMatches": { "type": "integer", "default": 20 }
                },
                "required": ["query"]
            }
        },
        {
            "name": "zen_open_tabs",
            "description": "Open one or more URLs in a workspace and optionally inside a folder.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "urls": { "type": "array", "items": { "type": "string" } },
                    "workspace": { "type": "string" },
                    "folder": { "type": "string" },
                    "background": { "type": "boolean", "default": false },
                    "pin": { "type": "boolean", "default": false }
                },
                "required": ["urls"]
            }
        },
        {
            "name": "zen_close_tabs",
            "description": "Close tabs by IDs or substring match (never closes zen-empty-tab). Supports dryRun.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "tabIds": { "type": "array", "items": { "type": "string" } },
                    "match": { "type": "string" },
                    "workspace": { "type": "string" },
                    "dryRun": { "type": "boolean", "default": false }
                }
            }
        },
        {
            "name": "zen_move_tabs",
            "description": "Move tabs to another Zen workspace.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "tabIds": { "type": "array", "items": { "type": "string" } },
                    "toWorkspace": { "type": "string" }
                },
                "required": ["tabIds", "toWorkspace"]
            }
        },
        {
            "name": "zen_activate_tab",
            "description": "Activate a tab (switching workspace and revealing collapsed parent folders if needed).",
            "inputSchema": {
                "type": "object",
                "properties": { "tabId": { "type": "string" } },
                "required": ["tabId"]
            }
        },
        {
            "name": "zen_dedupe_tabs",
            "description": "Close duplicate tabs with identical URLs (skips pinned/essential unless includePinned is true).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "workspace": { "type": "string" },
                    "keep": { "type": "string", "enum": ["first", "last"], "default": "first" },
                    "includePinned": { "type": "boolean", "default": false },
                    "dryRun": { "type": "boolean", "default": false }
                }
            }
        },
        {
            "name": "zen_sort_tabs",
            "description": "Sort unpinned non-folder tabs in a workspace by domain, title, or url.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "workspace": { "type": "string" },
                    "by": { "type": "string", "enum": ["domain", "title", "url"], "default": "domain" },
                    "reverse": { "type": "boolean", "default": false }
                }
            }
        },
        {
            "name": "zen_split_tabs",
            "description": "Split 2 to 4 tabs side by side in Zen split view.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "tabIds": { "type": "array", "items": { "type": "string" } },
                    "layout": { "type": "string", "enum": ["vertical", "horizontal", "grid"], "default": "vertical" }
                },
                "required": ["tabIds"]
            }
        },
        {
            "name": "zen_list_folders",
            "description": "List all Zen tab folders across workspaces.",
            "inputSchema": {
                "type": "object",
                "properties": { "workspace": { "type": "string" } }
            }
        },
        {
            "name": "zen_manage_folder",
            "description": "Create, rename, add tabs, remove tabs, move, collapse/expand, or delete a Zen folder.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": ["create", "rename", "add", "remove", "move", "collapse", "expand", "delete"]
                    },
                    "folder": { "type": "string" },
                    "name": { "type": "string" },
                    "tabIds": { "type": "array", "items": { "type": "string" } },
                    "workspace": { "type": "string" },
                    "icon": { "type": "string" },
                    "keepTabs": { "type": "boolean", "default": true }
                },
                "required": ["action"]
            }
        },
        {
            "name": "zen_snapshot",
            "description": "Save or restore a non-destructive session snapshot for safe undo.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["save", "restore"] },
                    "name": { "type": "string" },
                    "workspace": { "type": "string" }
                },
                "required": ["action"]
            }
        },
        {
            "name": "zen_eval",
            "description": "Execute async JavaScript in Zen's privileged chrome context (win, gBrowser, gZenWorkspaces, gZenFolders, Services).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "js": { "type": "string" },
                    "args": { "type": "array", "items": {} }
                },
                "required": ["js"]
            }
        }
    ])
}

fn call_tool(cfg: &ConnConfig, name: &str, args: &Value) -> anyhow::Result<Value> {
    match name {
        "zen_status" => Ok(cfg.run_js(
            r#"
            const wins = getBrowserWindows();
            const win = getMainWindow();
            const workspaces = getWorkspaces(win);
            const activeWsId = win.gZenWorkspaces?.activeWorkspace || null;
            const activeWs = workspaces.find(w => w.uuid === activeWsId) || null;
            return {
              version: Services.appinfo.version,
              windows: wins.length,
              workspaces: workspaces.length,
              folders: wins.flatMap(w => getWindowFolders(w)).length,
              activeWorkspace: activeWs ? (activeWs.name || activeWs.uuid) : activeWsId,
              tabs: listAllTabs().length,
            };
            "#,
            &[],
        )?),
        "zen_list_workspaces" => Ok(cfg.run_js(
            r#"
            const win = getMainWindow();
            const activeWsId = win.gZenWorkspaces?.activeWorkspace || null;
            const tabs = listAllTabs();
            const counts = new Map();
            for (const t of tabs) if (t.workspaceId) counts.set(t.workspaceId, (counts.get(t.workspaceId) || 0) + 1);
            return getWorkspaces(win).map(w => ({
              active: w.uuid === activeWsId,
              name: w.name || "",
              uuid: w.uuid,
              tabCount: counts.get(w.uuid) || 0,
            }));
            "#,
            &[],
        )?),
        "zen_switch_workspace" => {
            let ws = args.get("workspace").and_then(Value::as_str).unwrap_or("");
            Ok(cfg.run_js(
                r#"
                const [q] = arguments;
                const win = getMainWindow();
                const target = resolveWorkspace(win, q);
                await win.gZenWorkspaces.changeWorkspaceWithID(target.uuid);
                return { uuid: target.uuid, name: target.name || "" };
                "#,
                &[json!(ws)],
            )?)
        }
        "zen_list_tabs" => Ok(cfg.run_js(
            r#"
            const [wsQ, fQ, search, pinned, unloaded] = arguments;
            const win = getMainWindow();
            const wsId = wsQ ? resolveWorkspace(win, wsQ).uuid : null;
            const fId = fQ ? findFolderByIdOrQuery(fQ, wsId).folder.id : null;
            const q = search ? String(search).toLowerCase() : null;
            return listAllTabs(wsId, null).filter(t => {
              if (fId && t.folderId !== fId) return false;
              if (pinned && !t.pinned) return false;
              if (unloaded && !t.unloaded) return false;
              if (q && !(`${t.title}\n${t.url}`.toLowerCase().includes(q))) return false;
              return true;
            });
            "#,
            &[
                args.get("workspace").cloned().unwrap_or(Value::Null),
                args.get("folder").cloned().unwrap_or(Value::Null),
                args.get("search").cloned().unwrap_or(Value::Null),
                json!(args.get("pinned").and_then(Value::as_bool).unwrap_or(false)),
                json!(args.get("unloaded").and_then(Value::as_bool).unwrap_or(false)),
            ],
        )?),
        "zen_read_tab" => {
            let tab_id = args.get("tabId").and_then(Value::as_str).unwrap_or("");
            let max_chars = args.get("maxChars").and_then(Value::as_u64).unwrap_or(12000);
            Ok(cfg.run_js(
                r#"
                const [tabId, maxChars] = arguments;
                const found = findTabById(tabId);
                if (!found) throw new Error(`Tab not found: ${tabId}`);
                const { win, tab } = found;
                if (tab.hasAttribute("pending")) throw new Error(`Tab ${tabId} is unloaded.`);
                const mm = tab.linkedBrowser?.messageManager;
                if (!mm) throw new Error("No messageManager.");
                const msgId = "zenctl-mcp-read-" + Date.now() + "-" + Math.random();
                return await new Promise((resolve, reject) => {
                  const timer = win.setTimeout(() => { mm.removeMessageListener(msgId, onMsg); reject(new Error("Read timed out")); }, 5000);
                  function onMsg(msg) { win.clearTimeout(timer); mm.removeMessageListener(msgId, onMsg); resolve(msg.data); }
                  mm.addMessageListener(msgId, onMsg);
                  const script = `const raw=(content.document.body?.innerText||content.document.documentElement?.textContent||"").trim();const m=${Number(maxChars)||12000};sendAsyncMessage(${JSON.stringify(msgId)},{title:content.document.title||"",url:content.location?.href||"",length:raw.length,truncated:raw.length>m,text:raw.slice(0,m)});`;
                  mm.loadFrameScript("data:application/javascript;charset=utf-8," + encodeURIComponent(script), false);
                });
                "#,
                &[json!(tab_id), json!(max_chars)],
            )?)
        }
        "zen_search_content" => {
            let query = args.get("query").and_then(Value::as_str).unwrap_or("");
            let ws = args.get("workspace").cloned().unwrap_or(Value::Null);
            let max_matches = args.get("maxMatches").and_then(Value::as_u64).unwrap_or(20);
            Ok(cfg.run_js(
                r#"
                const [qRaw, wsQ, maxMatches] = arguments;
                const win = getMainWindow();
                const wsId = wsQ ? resolveWorkspace(win, wsQ).uuid : null;
                const q = String(qRaw || "").toLowerCase();
                if (!q) throw new Error("Empty query.");
                const matches = [];
                for (const tab of getWindowTabs(win)) {
                  if (matches.length >= maxMatches) break;
                  if (tab.hasAttribute("zen-empty-tab") || tab.closing || tab.hasAttribute("pending")) continue;
                  if (wsId && tab.getAttribute("zen-workspace-id") !== wsId) continue;
                  const mm = tab.linkedBrowser?.messageManager;
                  if (!mm) continue;
                  const msgId = "zenctl-mcp-s-" + Date.now() + "-" + Math.random();
                  const hit = await new Promise((resolve) => {
                    const t = win.setTimeout(() => { mm.removeMessageListener(msgId, onMsg); resolve(null); }, 1500);
                    function onMsg(msg) { win.clearTimeout(t); mm.removeMessageListener(msgId, onMsg); resolve(msg.data); }
                    mm.addMessageListener(msgId, onMsg);
                    const script = `const txt=content.document.body?.innerText||"";const i=txt.toLowerCase().indexOf(${JSON.stringify(q)});sendAsyncMessage(${JSON.stringify(msgId)},i>=0?{matched:true,snippet:txt.slice(Math.max(0,i-60),i+120).replace(/\\s+/g," ").trim()}:{matched:false});`;
                    try { mm.loadFrameScript("data:application/javascript;charset=utf-8," + encodeURIComponent(script), false); } catch (_) { win.clearTimeout(t); mm.removeMessageListener(msgId, onMsg); resolve(null); }
                  });
                  if (hit?.matched) matches.push({ tab: serializeTab(tab, 0, makeWsNameMap(win)), snippet: hit.snippet });
                }
                return matches;
                "#,
                &[json!(query), ws, json!(max_matches)],
            )?)
        }
        "zen_open_tabs" => Ok(cfg.run_js(
            r#"
            const [urls, wsQ, fQ, bg, pin] = arguments;
            const win = getMainWindow();
            let folder = fQ ? findFolderByIdOrQuery(fQ, wsQ ? resolveWorkspace(win, wsQ).uuid : null).folder : null;
            const wsId = folder ? folder.getAttribute("zen-workspace-id") : (wsQ ? resolveWorkspace(win, wsQ).uuid : win.gZenWorkspaces?.activeWorkspace);
            const ws = getWorkspaces(win).find(w => w.uuid === wsId) || null;
            const activeWsId = win.gZenWorkspaces?.activeWorkspace || null;
            const created = [];
            for (const u of urls || []) {
              const t = win.gBrowser.addTrustedTab(u, { userContextId: ws?.containerTabId || 0 });
              if (ws && ws.uuid !== activeWsId) win.gZenWorkspaces.moveTabToWorkspace(t, ws.uuid);
              if (pin || folder) win.gBrowser.pinTab(t);
              if (folder) folder.addTabs([t]);
              created.push(t);
            }
            if (!bg && created.length) {
              if (ws && ws.uuid !== activeWsId) await win.gZenWorkspaces.changeWorkspaceWithID(ws.uuid);
              win.gBrowser.selectedTab = created[created.length - 1];
            }
            const map = makeWsNameMap(win);
            return created.map(t => serializeTab(t, 0, map));
            "#,
            &[
                args.get("urls").cloned().unwrap_or(json!([])),
                args.get("workspace").cloned().unwrap_or(Value::Null),
                args.get("folder").cloned().unwrap_or(Value::Null),
                json!(args.get("background").and_then(Value::as_bool).unwrap_or(false)),
                json!(args.get("pin").and_then(Value::as_bool).unwrap_or(false)),
            ],
        )?),
        "zen_close_tabs" => Ok(cfg.run_js(
            r#"
            const [tabIds, match, wsQ, dryRun] = arguments;
            const mainWin = getMainWindow();
            const wsId = wsQ ? resolveWorkspace(mainWin, wsQ).uuid : null;
            const toClose = [];
            const seen = new Set();
            for (const id of tabIds || []) {
              const f = findTabById(id);
              if (f && !f.tab.hasAttribute("zen-empty-tab") && !seen.has(f.tab)) {
                seen.add(f.tab); toClose.push(f);
              }
            }
            if (match) {
              const m = String(match).toLowerCase();
              for (const w of getBrowserWindows()) {
                for (const t of getWindowTabs(w)) {
                  if (t.hasAttribute("zen-empty-tab") || t.closing) continue;
                  if (wsId && t.getAttribute("zen-workspace-id") !== wsId) continue;
                  const hay = `${t.label || ""}\n${t.linkedBrowser?.currentURI?.spec || ""}`.toLowerCase();
                  if (hay.includes(m) && !seen.has(t)) { seen.add(t); toClose.push({ win: w, windowIndex: 0, tab: t }); }
                }
              }
            }
            const items = toClose.map(({ win, tab }) => serializeTab(tab, 0, makeWsNameMap(win)));
            if (!dryRun) for (const { win, tab } of toClose) win.gBrowser.removeTab(tab, { skipPermitUnload: true });
            return { dryRun: Boolean(dryRun), closed: items };
            "#,
            &[
                args.get("tabIds").cloned().unwrap_or(json!([])),
                args.get("match").cloned().unwrap_or(Value::Null),
                args.get("workspace").cloned().unwrap_or(Value::Null),
                json!(args.get("dryRun").and_then(Value::as_bool).unwrap_or(false)),
            ],
        )?),
        "zen_move_tabs" => Ok(cfg.run_js(
            r#"
            const [tabIds, toWs] = arguments;
            const win = getMainWindow();
            const target = resolveWorkspace(win, toWs);
            const moved = [];
            for (const id of tabIds || []) {
              const f = findTabById(id);
              if (!f || f.tab.hasAttribute("zen-essential")) continue;
              f.win.gZenWorkspaces.moveTabToWorkspace(f.tab, target.uuid);
              moved.push(serializeTab(f.tab, 0, makeWsNameMap(f.win)));
            }
            return { target: { uuid: target.uuid, name: target.name || "" }, moved };
            "#,
            &[
                args.get("tabIds").cloned().unwrap_or(json!([])),
                args.get("toWorkspace").cloned().unwrap_or(Value::Null),
            ],
        )?),
        "zen_activate_tab" => Ok(cfg.run_js(
            r#"
            const [tabId] = arguments;
            const found = findTabById(tabId);
            if (!found) throw new Error(`Tab not found: ${tabId}`);
            const { win, tab } = found;
            const wsId = tab.getAttribute("zen-workspace-id");
            if (wsId && wsId !== win.gZenWorkspaces?.activeWorkspace) await win.gZenWorkspaces.changeWorkspaceWithID(wsId);
            const folder = getTabFolder(tab);
            if (folder && folder.rootMostCollapsedFolder) await win.gZenFolders.revealFolder(folder);
            win.gBrowser.selectedTab = tab;
            win.focus();
            return serializeTab(tab, 0, makeWsNameMap(win));
            "#,
            &[args.get("tabId").cloned().unwrap_or(Value::Null)],
        )?),
        "zen_dedupe_tabs" => Ok(cfg.run_js(
            r#"
            const [wsQ, keepMode, includePinned, dryRun] = arguments;
            const mainWin = getMainWindow();
            const wsId = wsQ ? resolveWorkspace(mainWin, wsQ).uuid : null;
            const groups = new Map();
            for (const w of getBrowserWindows()) {
              for (const t of getWindowTabs(w)) {
                if (t.hasAttribute("zen-empty-tab") || t.closing || t.hasAttribute("zen-essential")) continue;
                if (!includePinned && t.pinned) continue;
                const tw = t.getAttribute("zen-workspace-id") || "";
                if (wsId && tw !== wsId) continue;
                const url = t.linkedBrowser?.currentURI?.spec || "";
                if (!url || url === "about:blank") continue;
                const key = `${tw}\n${url}`;
                if (!groups.has(key)) groups.set(key, []);
                groups.get(key).push({ win: w, tab: t });
              }
            }
            const toClose = [];
            for (const [, arr] of groups.entries()) {
              if (arr.length < 2) continue;
              const ord = keepMode === "last" ? [...arr].reverse() : arr;
              toClose.push(...ord.slice(1));
            }
            const closed = toClose.map(({ win, tab }) => serializeTab(tab, 0, makeWsNameMap(win)));
            if (!dryRun) for (const { win, tab } of toClose) win.gBrowser.removeTab(tab, { skipPermitUnload: true });
            return { dryRun: Boolean(dryRun), closed };
            "#,
            &[
                args.get("workspace").cloned().unwrap_or(Value::Null),
                args.get("keep").cloned().unwrap_or(json!("first")),
                json!(args.get("includePinned").and_then(Value::as_bool).unwrap_or(false)),
                json!(args.get("dryRun").and_then(Value::as_bool).unwrap_or(false)),
            ],
        )?),
        "zen_sort_tabs" => Ok(cfg.run_js(
            r#"
            const [wsQ, by, reverse] = arguments;
            const win = getMainWindow();
            const target = wsQ ? resolveWorkspace(win, wsQ) : getWorkspaces(win).find(w => w.uuid === win.gZenWorkspaces?.activeWorkspace);
            if (!target) throw new Error("No workspace found.");
            if (target.uuid !== win.gZenWorkspaces?.activeWorkspace) await win.gZenWorkspaces.changeWorkspaceWithID(target.uuid);
            const sortable = [...win.gBrowser.tabs].filter(t => !t.hasAttribute("zen-empty-tab") && !t.closing && !t.pinned && !t.hasAttribute("zen-essential") && !getTabFolder(t));
            if (sortable.length < 2) return { sortedCount: sortable.length };
            const start = Math.min(...sortable.map(t => t._tPos));
            const keyFn = (t) => {
              const u = t.linkedBrowser?.currentURI?.spec || "";
              if (by === "title") return (t.label || "").toLowerCase();
              if (by === "url") return u.toLowerCase();
              try { return (new URL(u).hostname.replace(/^www\./, "") + "\t" + (t.label || "")).toLowerCase(); } catch (_) { return u.toLowerCase(); }
            };
            const ordered = [...sortable].sort((a, b) => reverse ? keyFn(b).localeCompare(keyFn(a)) : keyFn(a).localeCompare(keyFn(b)));
            for (let i = 0; i < ordered.length; i++) win.gBrowser.moveTabTo(ordered[i], { elementIndex: start + i });
            return { sortedCount: ordered.length, workspace: target.name || target.uuid };
            "#,
            &[
                args.get("workspace").cloned().unwrap_or(Value::Null),
                args.get("by").cloned().unwrap_or(json!("domain")),
                json!(args.get("reverse").and_then(Value::as_bool).unwrap_or(false)),
            ],
        )?),
        "zen_split_tabs" => {
            let layout = match args.get("layout").and_then(Value::as_str).unwrap_or("vertical") {
                "horizontal" => "hsep",
                "grid" => "grid",
                _ => "vsep",
            };
            Ok(cfg.run_js(
                r#"
                const [tabIds, gridType] = arguments;
                const win = getMainWindow();
                const activeWs = win.gZenWorkspaces?.activeWorkspace;
                const tabs = [];
                for (const id of tabIds || []) {
                  const f = findTabById(id);
                  if (!f) throw new Error(`Tab not found: ${id}`);
                  if (activeWs && f.tab.getAttribute("zen-workspace-id") !== activeWs) win.gZenWorkspaces.moveTabToWorkspace(f.tab, activeWs);
                  tabs.push(f.tab);
                }
                win.gZenViewSplitter.splitTabs(tabs, gridType);
                return { splitCount: tabs.length, layout: gridType };
                "#,
                &[args.get("tabIds").cloned().unwrap_or(json!([])), json!(layout)],
            )?)
        }
        "zen_list_folders" => Ok(cfg.run_js(
            r#"
            const [wsQ] = arguments;
            const win = getMainWindow();
            const wsId = wsQ ? resolveWorkspace(win, wsQ).uuid : null;
            const map = makeWsNameMap(win);
            return getWindowFolders(win)
              .filter(f => !wsId || f.getAttribute("zen-workspace-id") === wsId)
              .map(f => serializeFolder(f, 0, map));
            "#,
            &[args.get("workspace").cloned().unwrap_or(Value::Null)],
        )?),
        "zen_manage_folder" => {
            let action = args.get("action").and_then(Value::as_str).unwrap_or("");
            let icon_href = args.get("icon").and_then(Value::as_str).map(icon_to_href);
            Ok(cfg.run_js(
                r#"
                const [action, folderQ, name, tabIds, wsQ, iconHref, keepTabs] = arguments;
                const win = getMainWindow();
                const wsMap = makeWsNameMap(win);
                if (action === "create") {
                  const wsId = wsQ ? resolveWorkspace(win, wsQ).uuid : win.gZenWorkspaces?.activeWorkspace;
                  const tabs = [];
                  for (const id of tabIds || []) {
                    const f = findTabById(id);
                    if (f && !f.tab.hasAttribute("zen-empty-tab")) {
                      if (wsId && f.tab.getAttribute("zen-workspace-id") !== wsId) f.win.gZenWorkspaces.moveTabToWorkspace(f.tab, wsId);
                      tabs.push(f.tab);
                    }
                  }
                  const folder = win.gZenFolders.createFolder(tabs, { label: name || "New Folder", workspaceId: wsId, renameFolder: false });
                  if (iconHref) win.gZenFolders.setFolderUserIcon(folder, iconHref);
                  return serializeFolder(folder, 0, wsMap);
                }
                const found = findFolderByIdOrQuery(folderQ);
                const folder = found.folder;
                if (action === "rename") { folder.label = name; return serializeFolder(folder, 0, wsMap); }
                if (action === "add") {
                  const spaceId = folder.getAttribute("zen-workspace-id");
                  for (const id of tabIds || []) {
                    const f = findTabById(id);
                    if (!f) continue;
                    if (spaceId && f.tab.getAttribute("zen-workspace-id") !== spaceId) win.gZenWorkspaces.moveTabToWorkspace(f.tab, spaceId);
                    win.gBrowser.pinTab(f.tab);
                    folder.addTabs([f.tab]);
                  }
                  return serializeFolder(folder, 0, wsMap);
                }
                if (action === "remove") {
                  for (const id of tabIds || []) {
                    const f = findTabById(id);
                    if (f) win.gBrowser.ungroupTab(f.tab);
                  }
                  return serializeFolder(folder, 0, wsMap);
                }
                if (action === "move") {
                  const target = resolveWorkspace(win, wsQ);
                  win.gZenFolders.changeFolderToSpace(folder, target.uuid, { hasDndSwitch: false });
                  return serializeFolder(folder, 0, wsMap);
                }
                if (action === "collapse") { folder.collapsed = true; return serializeFolder(folder, 0, wsMap); }
                if (action === "expand") { folder.collapsed = false; return serializeFolder(folder, 0, wsMap); }
                if (action === "delete") {
                  const snap = serializeFolder(folder, 0, wsMap);
                  if (keepTabs !== false) await folder.unpackTabs();
                  else await folder.delete();
                  return { deleted: snap, keepTabs: keepTabs !== false };
                }
                throw new Error(`Unknown folder action: ${action}`);
                "#,
                &[
                    json!(action),
                    args.get("folder").cloned().unwrap_or(Value::Null),
                    args.get("name").cloned().unwrap_or(Value::Null),
                    args.get("tabIds").cloned().unwrap_or(json!([])),
                    args.get("workspace").cloned().unwrap_or(Value::Null),
                    json!(icon_href),
                    json!(args.get("keepTabs").and_then(Value::as_bool).unwrap_or(true)),
                ],
            )?)
        }
        "zen_snapshot" => {
            let action = args.get("action").and_then(Value::as_str).unwrap_or("");
            let snap_name = args.get("name").and_then(Value::as_str);
            let ws = args.get("workspace").and_then(Value::as_str);
            match action {
                "save" => save_snapshot_internal(cfg, snap_name),
                "restore" => {
                    let name = snap_name.unwrap_or("auto-before-prompt");
                    restore_snapshot_internal(cfg, name, ws)
                }
                other => anyhow::bail!("Unknown snapshot action: {other}"),
            }
        }
        "zen_eval" => {
            let js = args.get("js").and_then(Value::as_str).unwrap_or("");
            let eval_args = args
                .get("args")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let body = format!(
                "const win = getMainWindow();\n\
                 const gBrowser = win.gBrowser;\n\
                 const gZenWorkspaces = win.gZenWorkspaces;\n\
                 const gZenFolders = win.gZenFolders;\n\
                 {js}"
            );
            Ok(cfg.run_js(&body, &eval_args)?)
        }
        other => anyhow::bail!("Unknown MCP tool: {other}"),
    }
}

/// Process a single JSON-RPC 2.0 MCP request. Returns `None` for notifications.
pub fn handle_mcp_request(cfg: &ConnConfig, req: &Value) -> Option<Value> {
    let method = req.get("method").and_then(Value::as_str).unwrap_or("");
    let id = req.get("id").cloned();

    // Notifications without an `id` produce no response.
    if id.is_none() || method.starts_with("notifications/") {
        return None;
    }

    let req_id = id.unwrap();
    let params = req.get("params").cloned().unwrap_or(json!({}));

    let result = match method {
        "initialize" => Ok(json!({
            "protocolVersion": "2024-11-05",
            "capabilities": { "tools": {} },
            "serverInfo": {
                "name": "zenctl",
                "version": env!("CARGO_PKG_VERSION"),
            }
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": mcp_tools() })),
        "tools/call" => {
            let tool_name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let tool_args = params.get("arguments").cloned().unwrap_or(json!({}));
            match call_tool(cfg, tool_name, &tool_args) {
                Ok(val) => Ok(json!({
                    "content": [{
                        "type": "text",
                        "text": serde_json::to_string_pretty(&val).unwrap_or_else(|_| val.to_string()),
                    }],
                    "isError": false,
                })),
                Err(err) => Ok(json!({
                    "content": [{
                        "type": "text",
                        "text": format!("Error: {err:#}"),
                    }],
                    "isError": true,
                })),
            }
        }
        _ => Err((-32601, format!("Method not found: {method}"))),
    };

    Some(match result {
        Ok(res) => json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": res,
        }),
        Err((code, message)) => json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "error": { "code": code, "message": message },
        }),
    })
}

pub fn run_mcp_server(cfg: &ConnConfig) -> Result<()> {
    let stdin = io::stdin();
    let reader = BufReader::new(stdin.lock());
    let mut stdout = io::stdout();

    for line_res in reader.lines() {
        let line = line_res?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(req) = serde_json::from_str::<Value>(trimmed) else {
            let err = json!({
                "jsonrpc": "2.0",
                "id": Value::Null,
                "error": { "code": -32700, "message": "Parse error" },
            });
            writeln!(stdout, "{}", serde_json::to_string(&err)?)?;
            stdout.flush()?;
            continue;
        };

        if let Some(resp) = handle_mcp_request(cfg, &req) {
            writeln!(stdout, "{}", serde_json::to_string(&resp)?)?;
            stdout.flush()?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_cfg() -> ConnConfig {
        ConnConfig {
            host: "127.0.0.1".into(),
            port: 2828,
            timeout: 5,
            json: true,
        }
    }

    #[test]
    fn mcp_initialize_and_tools_list() {
        let cfg = test_cfg();
        let init_resp = handle_mcp_request(
            &cfg,
            &json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}}),
        )
        .unwrap();
        assert_eq!(init_resp["result"]["serverInfo"]["name"], "zenctl");

        let list_resp = handle_mcp_request(
            &cfg,
            &json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}}),
        )
        .unwrap();
        let tools = list_resp["result"]["tools"].as_array().unwrap();
        assert!(tools.len() >= 16);
        assert!(tools.iter().any(|t| t["name"] == "zen_read_tab"));
        assert!(tools.iter().any(|t| t["name"] == "zen_snapshot"));
    }

    #[test]
    fn mcp_unknown_method_returns_32601() {
        let cfg = test_cfg();
        let resp = handle_mcp_request(
            &cfg,
            &json!({"jsonrpc": "2.0", "id": 9, "method": "nope/unknown"}),
        )
        .unwrap();
        assert_eq!(resp["error"]["code"], -32601);
    }
}
