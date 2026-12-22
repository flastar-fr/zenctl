use crate::commands::bookmarks::{add_json as bm_add_json, search_json as bm_search_json};
use crate::commands::extras::decode_base64;
use crate::commands::media_history::downloads_json;
use crate::commands::page;
use crate::commands::snapshots::{
    restore_snapshot_internal, save_snapshot_internal, session_delete_json, session_list_json,
    session_save_json, session_show_json, session_switch_json,
};
use crate::commands::ConnConfig;
use crate::js::{icon_to_href, validate_open_url};
use anyhow::{bail, Result};
use serde_json::{json, Value};
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Component, Path, PathBuf};

fn mcp_tools(allow_eval: bool) -> Value {
    let mut tools = json!([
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
                    "unloaded": { "type": "boolean" },
                    "stale": { "type": "string", "description": "Filter non-active tabs idle for at least e.g. 30m, 6h, 2d" }
                }
            }
        },
        {
            "name": "zen_read_tab",
            "description": "Read text content, heading outline (--outline), or a specific section from a loaded tab by ID.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "tabId": { "type": "string" },
                    "maxChars": { "type": "integer", "default": 12000 },
                    "outline": { "type": "boolean", "default": false },
                    "section": { "type": "string" }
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
            "name": "zen_audio",
            "description": "List audible/muted tabs, mute/unmute tabs, or control media playback (play|pause|stop|toggle).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["list", "mute", "unmute", "play", "pause", "stop", "toggle"] },
                    "tabIds": { "type": "array", "items": { "type": "string" } },
                    "all": { "type": "boolean", "default": false },
                    "except": { "type": "string" }
                },
                "required": ["action"]
            }
        },
        {
            "name": "zen_history",
            "description": "Search Zen Browser navigation history.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "limit": { "type": "integer", "default": 25 }
                }
            }
        },
        {
            "name": "zen_reopen",
            "description": "List or reopen recently closed tabs.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["list", "reopen"], "default": "reopen" },
                    "count": { "type": "integer", "default": 1 },
                    "index": { "type": "integer" }
                }
            }
        },
        {
            "name": "zen_screenshot",
            "description": "Capture a PNG screenshot of a loaded tab and write it to outPath.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "tabId": { "type": "string" },
                    "outPath": { "type": "string" },
                    "scale": { "type": "number", "default": 1.0 }
                },
                "required": ["outPath"]
            }
        },
        {
            "name": "zen_containers",
            "description": "List or create Multi-Account Containers.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["list", "create"], "default": "list" },
                    "name": { "type": "string" },
                    "color": { "type": "string", "default": "blue" },
                    "icon": { "type": "string", "default": "circle" }
                }
            }
        },
        {
            "name": "zen_compact",
            "description": "Query or toggle Zen Compact Mode (query|on|off|toggle).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "mode": { "type": "string", "enum": ["query", "on", "off", "toggle"], "default": "query" }
                }
            }
        },
        {
            "name": "zen_export_md",
            "description": "Export tabs grouped by workspace and folder as Markdown.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "workspace": { "type": "string" },
                    "folder": { "type": "string" }
                }
            }
        },
        {
            "name": "zen_page_inspect",
            "description": "List visible interactive DOM elements (including Shadow DOM) with numeric refs [1], [2], ... in a loaded HTTP(S) tab.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "tabId": { "type": "string" },
                    "filter": { "type": "string" },
                    "limit": { "type": "integer", "default": 80 }
                },
                "required": ["tabId"]
            }
        },
        {
            "name": "zen_page_click",
            "description": "Click an element by numeric ref (from zen_page_inspect) or CSS selector.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "tabId": { "type": "string" },
                    "target": { "type": "string" }
                },
                "required": ["tabId", "target"]
            }
        },
        {
            "name": "zen_page_type",
            "description": "Type text into an input, textarea, or contenteditable element.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "tabId": { "type": "string" },
                    "target": { "type": "string" },
                    "text": { "type": "string" },
                    "clear": { "type": "boolean", "default": false },
                    "enter": { "type": "boolean", "default": false }
                },
                "required": ["tabId", "target", "text"]
            }
        },
        {
            "name": "zen_page_wait",
            "description": "Wait until text, a CSS selector, or URL condition matches (or disappears with hidden=true) in the page DOM.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "tabId": { "type": "string" },
                    "text": { "type": "string" },
                    "selector": { "type": "string" },
                    "hidden": { "type": "boolean", "default": false },
                    "urlContains": { "type": "string" },
                    "timeout": { "type": "integer", "default": 10 }
                },
                "required": ["tabId"]
            }
        },
        {
            "name": "zen_page_fill",
            "description": "Fill multiple form fields (inputs, textareas, selects, contenteditable) in a single batch call.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "tabId": { "type": "string" },
                    "fields": { "description": "Object mapping target->value or array of {target, value}" },
                    "clear": { "type": "boolean", "default": true },
                    "submit": { "type": "boolean", "default": false }
                },
                "required": ["tabId", "fields"]
            }
        },
        {
            "name": "zen_page_console",
            "description": "Capture and inspect JS console messages (errors, warnings, logs) on a loaded HTTP(S) tab.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "tabId": { "type": "string" },
                    "level": { "type": "string", "enum": ["all", "error", "warn", "log"], "default": "all" },
                    "clear": { "type": "boolean", "default": false },
                    "limit": { "type": "integer", "default": 50 }
                },
                "required": ["tabId"]
            }
        },
        {
            "name": "zen_page_network",
            "description": "Capture and inspect XHR/fetch/resource network activity (including failed requests) on a loaded HTTP(S) tab.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "tabId": { "type": "string" },
                    "failedOnly": { "type": "boolean", "default": false },
                    "clear": { "type": "boolean", "default": false },
                    "limit": { "type": "integer", "default": 50 }
                },
                "required": ["tabId"]
            }
        },
        {
            "name": "zen_page_storage",
            "description": "Inspect or clear localStorage/sessionStorage entries on a loaded HTTP(S) tab.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "tabId": { "type": "string" },
                    "kind": { "type": "string", "enum": ["local", "session", "all"], "default": "local" },
                    "filter": { "type": "string" },
                    "remove": { "type": "string" },
                    "clear": { "type": "boolean", "default": false },
                    "limit": { "type": "integer", "default": 50 }
                },
                "required": ["tabId"]
            }
        },
        {
            "name": "zen_tidy_tabs",
            "description": "Apply configured routing rules (~/.config/zenctl/rules.json) to move/organize unpinned tabs.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "workspace": { "type": "string" },
                    "dryRun": { "type": "boolean", "default": false }
                }
            }
        },
        {
            "name": "zen_run_workflow",
            "description": "Execute a declarative workflow from ~/.config/zenctl/workflows/*.json.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "workflow": { "type": "string" },
                    "tabId": { "type": "string" },
                    "vars": { "type": "object", "additionalProperties": { "type": "string" } }
                },
                "required": ["workflow"]
            }
        },
        {
            "name": "zen_page_scroll",
            "description": "Scroll a page (up|down|top|bottom) or scroll an element into view.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "tabId": { "type": "string" },
                    "target": { "type": "string" }
                },
                "required": ["tabId", "target"]
            }
        },
        {
            "name": "zen_page_press",
            "description": "Dispatch a keyboard key event (Enter, Escape, Space, Tab, etc.) on the active element.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "tabId": { "type": "string" },
                    "key": { "type": "string" }
                },
                "required": ["tabId", "key"]
            }
        },
        {
            "name": "zen_page_upload",
            "description": "Upload local files to an <input type=\"file\"> or HTML5 drag-and-drop zone.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "tabId": { "type": "string" },
                    "target": { "type": "string" },
                    "files": { "type": "array", "items": { "type": "string" } }
                },
                "required": ["tabId", "target", "files"]
            }
        },
        {
            "name": "zen_page_navigate",
            "description": "Navigate an existing tab to a new HTTP(S) URL without switching active tab.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "tabId": { "type": "string" },
                    "url": { "type": "string" }
                },
                "required": ["tabId", "url"]
            }
        },
        {
            "name": "zen_page_back",
            "description": "Navigate back in tab history.",
            "inputSchema": {
                "type": "object",
                "properties": { "tabId": { "type": "string" } },
                "required": ["tabId"]
            }
        },
        {
            "name": "zen_page_forward",
            "description": "Navigate forward in tab history.",
            "inputSchema": {
                "type": "object",
                "properties": { "tabId": { "type": "string" } },
                "required": ["tabId"]
            }
        },
        {
            "name": "zen_page_select",
            "description": "Select an option in a <select> element by value, label, or substring.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "tabId": { "type": "string" },
                    "target": { "type": "string" },
                    "option": { "type": "string" }
                },
                "required": ["tabId", "target", "option"]
            }
        },
        {
            "name": "zen_page_extract",
            "description": "Extract links, tables, or selector text from the deep DOM.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "tabId": { "type": "string" },
                    "selector": { "type": "string" },
                    "links": { "type": "boolean", "default": false },
                    "tables": { "type": "boolean", "default": false },
                    "limit": { "type": "integer", "default": 50 }
                },
                "required": ["tabId"]
            }
        },
        {
            "name": "zen_downloads",
            "description": "List recent downloads with their local file paths.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "limit": { "type": "integer", "default": 20 },
                    "query": { "type": "string" }
                }
            }
        },
        {
            "name": "zen_bookmarks_search",
            "description": "Search Firefox/Zen bookmarks by title or URL.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "limit": { "type": "integer", "default": 30 }
                }
            }
        },
        {
            "name": "zen_bookmarks_add",
            "description": "Add a bookmark (optionally inside a folder).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "url": { "type": "string" },
                    "title": { "type": "string" },
                    "folder": { "type": "string" }
                },
                "required": ["url"]
            }
        },
        {
            "name": "zen_page_screenshot",
            "description": "Capture a PNG screenshot of a loaded HTTP(S) tab (or a specific CSS/ref element) into a safe temp or zenctl screenshots path.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "tabId": { "type": "string" },
                    "selector": { "type": "string" },
                    "outPath": { "type": "string" },
                    "scale": { "type": "number", "default": 1.0 }
                },
                "required": ["tabId", "outPath"]
            }
        },
        {
            "name": "zen_session",
            "description": "Save, list, show, switch, or delete named project sessions.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["save", "list", "show", "switch", "delete"] },
                    "name": { "type": "string" },
                    "keepCurrent": { "type": "boolean", "default": false }
                },
                "required": ["action"]
            }
        }
    ]);
    if allow_eval {
        if let Value::Array(ref mut arr) = tools {
            arr.push(json!({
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
            }));
        }
    }
    tools
}

fn screenshots_dir() -> Result<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .ok_or_else(|| anyhow::anyhow!("LOCALAPPDATA environment variable is not set"))?;
        return Ok(base.join("zenctl").join("screenshots"));
    }
    #[cfg(not(target_os = "windows"))]
    {
        let base = std::env::var_os("XDG_DATA_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
            .ok_or_else(|| anyhow::anyhow!("HOME environment variable is not set"))?;
        Ok(base.join("zenctl").join("screenshots"))
    }
}

fn resolve_safe_screenshot_path(raw: &str) -> Result<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        bail!("outPath cannot be empty");
    }
    if !trimmed.to_ascii_lowercase().ends_with(".png") {
        bail!("outPath must end with .png");
    }
    let p = Path::new(trimmed);
    if p.components().any(|c| matches!(c, Component::ParentDir)) {
        bail!("outPath cannot contain '..' path traversal components");
    }

    let allowed_screenshots = screenshots_dir()?;
    if !p.is_absolute() {
        return Ok(allowed_screenshots.join(p));
    }

    let temp_dir = std::env::temp_dir();
    let canon_temp = std::fs::canonicalize(&temp_dir).unwrap_or_else(|_| temp_dir.clone());
    let canon_shots =
        std::fs::canonicalize(&allowed_screenshots).unwrap_or_else(|_| allowed_screenshots.clone());

    let parent = p
        .parent()
        .ok_or_else(|| anyhow::anyhow!("Invalid screenshot path"))?;
    let file_name = p
        .file_name()
        .ok_or_else(|| anyhow::anyhow!("Invalid screenshot file name"))?;
    let resolved_parent = if parent.exists() {
        std::fs::canonicalize(parent)?
    } else {
        parent.to_path_buf()
    };
    let candidate = resolved_parent.join(file_name);

    if candidate.starts_with(&temp_dir)
        || candidate.starts_with(&canon_temp)
        || candidate.starts_with(&allowed_screenshots)
        || candidate.starts_with(&canon_shots)
    {
        return Ok(candidate);
    }

    bail!(
        "Refusing to write screenshot outside {} or {}: {}",
        temp_dir.display(),
        allowed_screenshots.display(),
        p.display()
    )
}

fn call_tool(cfg: &ConnConfig, name: &str, args: &Value, allow_eval: bool) -> anyhow::Result<Value> {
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
        "zen_list_tabs" => {
            let stale_ms = args
                .get("stale")
                .and_then(Value::as_str)
                .map(crate::commands::tabs::parse_duration_secs)
                .transpose()?
                .map(|s| s.saturating_mul(1000));
            Ok(cfg.run_js(
                r#"
                const [wsQ, fQ, search, pinned, unloaded, staleMs] = arguments;
                const win = getMainWindow();
                const wsId = wsQ ? resolveWorkspace(win, wsQ).uuid : null;
                const fId = fQ ? findFolderByIdOrQuery(fQ, wsId).folder.id : null;
                const q = search ? String(search).toLowerCase() : null;
                const now = Date.now();
                const wins = getBrowserWindows();
                const out = [];
                for (let i = 0; i < wins.length; i++) {
                  const w = wins[i];
                  const wsMap = makeWsNameMap(w);
                  for (const tab of getWindowTabs(w)) {
                    if (tab.hasAttribute("zen-empty-tab") || tab.closing) continue;
                    const tabWsId = tab.getAttribute("zen-workspace-id") || null;
                    if (wsId !== null && tabWsId !== wsId) continue;
                    if (fId !== null && !tabBelongsToFolderRecursive(tab, fId)) continue;
                    const t = serializeTab(tab, i, wsMap);
                    if (pinned && !t.pinned) continue;
                    if (unloaded && !t.unloaded) continue;
                    if (q && !(`${t.title}\n${t.url}`.toLowerCase().includes(q))) continue;
                    if (staleMs !== null) {
                      const la = Number(tab.lastAccessed || 0);
                      if (t.active || la <= 0 || (now - la) < staleMs) continue;
                    }
                    out.push(t);
                  }
                }
                return out;
                "#,
                &[
                    args.get("workspace").cloned().unwrap_or(Value::Null),
                    args.get("folder").cloned().unwrap_or(Value::Null),
                    args.get("search").cloned().unwrap_or(Value::Null),
                    json!(args.get("pinned").and_then(Value::as_bool).unwrap_or(false)),
                    json!(args.get("unloaded").and_then(Value::as_bool).unwrap_or(false)),
                    json!(stale_ms),
                ],
            )?)
        }
        "zen_read_tab" => {
            let tab_id = args.get("tabId").and_then(Value::as_str).unwrap_or("");
            let max_chars = args.get("maxChars").and_then(Value::as_u64).unwrap_or(12000) as usize;
            let outline = args.get("outline").and_then(Value::as_bool).unwrap_or(false);
            let section = args.get("section").and_then(Value::as_str);
            crate::commands::tabs::read_json(cfg, tab_id, max_chars, outline, section)
        }
        "zen_search_content" => {
            let query = args.get("query").and_then(Value::as_str).unwrap_or("");
            let ws = args.get("workspace").cloned().unwrap_or(Value::Null);
            let max_matches = args.get("maxMatches").and_then(Value::as_u64).unwrap_or(20);
            Ok(cfg.run_js(
                r#"
                const [qRaw, wsQ, maxMatches] = arguments;
                const mainWin = getMainWindow();
                const wsId = wsQ ? resolveWorkspace(mainWin, wsQ).uuid : null;
                const q = String(qRaw || "").toLowerCase();
                if (!q) throw new Error("Empty query.");
                const wins = getBrowserWindows();
                const matches = [];
                for (let i = 0; i < wins.length; i++) {
                  const win = wins[i];
                  const wsMap = makeWsNameMap(win);
                  for (const tab of getWindowTabs(win)) {
                    if (matches.length >= maxMatches) break;
                    if (tab.hasAttribute("zen-empty-tab") || tab.closing || tab.hasAttribute("pending")) continue;
                    if (wsId && tab.getAttribute("zen-workspace-id") !== wsId) continue;
                    const url = tab.linkedBrowser?.currentURI?.spec || "";
                    if (/^(about:|chrome:|moz-extension:|file:)/.test(url)) continue;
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
                    if (hit?.matched) matches.push({ tab: serializeTab(tab, i, wsMap), snippet: hit.snippet });
                  }
                  if (matches.length >= maxMatches) break;
                }
                return matches;
                "#,
                &[json!(query), ws, json!(max_matches)],
            )?)
        }
        "zen_open_tabs" => {
            if let Some(urls) = args.get("urls").and_then(Value::as_array) {
                for u in urls {
                    if let Some(s) = u.as_str() {
                        validate_open_url(s)?;
                    }
                }
            }
            Ok(cfg.run_js(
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
        )?)
        }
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
        "zen_audio" => {
            let action = args.get("action").and_then(Value::as_str).unwrap_or("list");
            Ok(cfg.run_js(
                r#"
                const [action, tabIds, doAll, exceptId] = arguments;
                const win = getMainWindow();
                if (action === "list") {
                  return listAllTabs().filter(t => t.audible).concat(
                    getWindowTabs(win).filter(t => t.muted && !t.hasAttribute("soundplaying")).map(t => ({
                      ...serializeTab(t, 0, makeWsNameMap(win)), muted: true
                    }))
                  );
                }
                if (action === "mute" || action === "unmute") {
                  const wantMuted = action === "mute";
                  const changed = [];
                  const targets = doAll
                    ? getWindowTabs(win).filter(t => !t.hasAttribute("zen-empty-tab") && !t.closing && (!exceptId || (t.id !== exceptId && t.linkedPanel !== exceptId)) && (wantMuted ? (t.hasAttribute("soundplaying") && !t.muted) : !!t.muted))
                    : (tabIds || []).map(id => findTabById(id)?.tab).filter(Boolean);
                  for (const t of targets) {
                    if (Boolean(t.muted) !== wantMuted) t.toggleMuteAudio();
                    changed.push(t.id || t.linkedPanel);
                  }
                  return { action, changed };
                }
                const mediaTargets = (tabIds && tabIds.length)
                  ? tabIds.map(id => findTabById(id)?.tab).filter(Boolean)
                  : getWindowTabs(win).filter(t => !t.hasAttribute("pending") && t.linkedBrowser?.browsingContext?.mediaController?.isActive);
                for (const t of mediaTargets) {
                  const mc = t.linkedBrowser?.browsingContext?.mediaController;
                  if (!mc) continue;
                  if (action === "play") mc.play();
                  else if (action === "pause") mc.pause();
                  else if (action === "stop") mc.stop();
                  else if (action === "toggle") { if (mc.isPlaying) mc.pause(); else mc.play(); }
                }
                return { action, count: mediaTargets.length };
                "#,
                &[
                    json!(action),
                    args.get("tabIds").cloned().unwrap_or(json!([])),
                    json!(args.get("all").and_then(Value::as_bool).unwrap_or(false)),
                    args.get("except").cloned().unwrap_or(Value::Null),
                ],
            )?)
        }
        "zen_history" => Ok(cfg.run_js(
            r#"
            const [query, limit] = arguments;
            const win = getMainWindow();
            const conn = await win.PlacesUtils.promiseDBConnection();
            const q = query ? `%${String(query).trim().toLowerCase()}%` : null;
            const sql = q
              ? `SELECT url, title, visit_count, last_visit_date FROM moz_places WHERE (LOWER(url) LIKE :q OR LOWER(COALESCE(title,'')) LIKE :q) AND hidden = 0 ORDER BY last_visit_date DESC LIMIT :limit`
              : `SELECT url, title, visit_count, last_visit_date FROM moz_places WHERE hidden = 0 AND last_visit_date IS NOT NULL ORDER BY last_visit_date DESC LIMIT :limit`;
            const rows = await conn.executeCached(sql, q ? { q, limit: Number(limit) || 25 } : { limit: Number(limit) || 25 });
            return rows.map(r => ({
              url: r.getResultByName("url") || "",
              title: r.getResultByName("title") || "",
              visitCount: r.getResultByName("visit_count") || 0,
            }));
            "#,
            &[
                args.get("query").cloned().unwrap_or(Value::Null),
                json!(args.get("limit").and_then(Value::as_u64).unwrap_or(25)),
            ],
        )?),
        "zen_reopen" => Ok(cfg.run_js(
            r#"
            const [action, count, idx] = arguments;
            const win = getMainWindow();
            if (action === "list") {
              return (win.SessionStore.getClosedTabDataForWindow(win) || []).slice(0, 20).map((it, i) => {
                const st = it.state || {};
                const entries = st.entries || [];
                const e = entries[Math.max(0, (st.index || entries.length) - 1)] || {};
                return { index: i, title: it.title || e.title || "", url: e.url || "" };
              });
            }
            const reopened = [];
            const map = makeWsNameMap(win);
            if (idx !== null && idx !== undefined) {
              const t = win.SessionStore.undoCloseTab(win, Number(idx));
              if (t) reopened.push(serializeTab(t, 0, map));
            } else {
              for (let i = 0; i < Math.max(1, Number(count) || 1); i++) {
                if (win.SessionStore.getClosedTabCountForWindow(win) <= 0) break;
                const t = win.SessionStore.undoCloseTab(win, 0);
                if (t) reopened.push(serializeTab(t, 0, map));
              }
            }
            return { reopenedCount: reopened.length, tabs: reopened };
            "#,
            &[
                json!(args.get("action").and_then(Value::as_str).unwrap_or("reopen")),
                json!(args.get("count").and_then(Value::as_u64).unwrap_or(1)),
                args.get("index").cloned().unwrap_or(Value::Null),
            ],
        )?),
        "zen_screenshot" => {
            let tab_id = args.get("tabId").cloned().unwrap_or(Value::Null);
            let out_path = args.get("outPath").and_then(Value::as_str).unwrap_or("");
            let safe_path = resolve_safe_screenshot_path(out_path)?;
            let scale = args.get("scale").and_then(Value::as_f64).unwrap_or(1.0);
            let data = cfg.run_js(
                r#"
                const [tabId, scale] = arguments;
                const f = tabId ? findTabById(tabId) : null;
                if (tabId && !f) throw new Error(`Tab not found: ${tabId}`);
                const win = f ? f.win : getMainWindow();
                const tab = f ? f.tab : win.gBrowser.selectedTab;
                if (!tab || tab.hasAttribute("pending")) throw new Error("Tab unavailable or unloaded.");
                const wg = tab.linkedBrowser?.browsingContext?.currentWindowGlobal;
                const bmp = await wg.drawSnapshot(null, Math.max(0.25, Math.min(2.0, Number(scale) || 1.0)), "white");
                const c = win.document.createElementNS("http://www.w3.org/1999/xhtml", "canvas");
                c.width = bmp.width; c.height = bmp.height;
                c.getContext("2d").drawImage(bmp, 0, 0);
                bmp.close();
                return { width: c.width, height: c.height, base64: (c.toDataURL("image/png").split(",")[1] || "") };
                "#,
                &[tab_id, json!(scale)],
            )?;
            let bytes = decode_base64(data["base64"].as_str().unwrap_or(""))?;
            if let Some(parent) = safe_path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&safe_path, &bytes)?;
            Ok(json!({ "path": safe_path.display().to_string(), "width": data["width"], "height": data["height"], "bytes": bytes.len() }))
        }
        "zen_containers" => Ok(cfg.run_js(
            r#"
            const [action, name, color, icon] = arguments;
            const win = getMainWindow();
            const cis = win.ContextualIdentityService;
            if (action === "create") {
              const c = cis.create(name, icon || "circle", color || "blue");
              return { id: c.userContextId, name: c.name || name, color: c.color, icon: c.icon };
            }
            return cis.getPublicIdentities().map(c => ({
              id: c.userContextId,
              name: c.name || cis.getUserContextLabel(c.userContextId),
              color: c.color,
              icon: c.icon,
            }));
            "#,
            &[
                json!(args.get("action").and_then(Value::as_str).unwrap_or("list")),
                args.get("name").cloned().unwrap_or(Value::Null),
                json!(args.get("color").and_then(Value::as_str).unwrap_or("blue")),
                json!(args.get("icon").and_then(Value::as_str).unwrap_or("circle")),
            ],
        )?),
        "zen_compact" => Ok(cfg.run_js(
            r#"
            const [mode] = arguments;
            const win = getMainWindow();
            const mgr = win.gZenCompactModeManager;
            const key = "zen.view.compact.enable-at-startup";
            const cur = mgr && "preference" in mgr ? !!mgr.preference : Services.prefs.getBoolPref(key, false);
            if (!mode || mode === "query") return { enabled: cur };
            const next = mode === "toggle" ? !cur : mode === "on";
            if (mgr && "preference" in mgr) mgr.preference = next; else Services.prefs.setBoolPref(key, next);
            return { enabled: next };
            "#,
            &[json!(args.get("mode").and_then(Value::as_str).unwrap_or("query"))],
        )?),
        "zen_export_md" => Ok(cfg.run_js(
            r#"
            const [wsQ, fQ] = arguments;
            const win = getMainWindow();
            const wsId = wsQ ? resolveWorkspace(win, wsQ).uuid : null;
            const fId = fQ ? findFolderByIdOrQuery(fQ, wsId).folder.id : null;
            const tabs = listAllTabs(wsId, null).filter(t => !fId || t.folderId === fId);
            const lines = tabs.map(t => `- [${(t.title || t.url).replace(/[\[\]]/g, "")}](${t.url})`);
            return { tabCount: tabs.length, markdown: lines.join("\n") };
            "#,
            &[
                args.get("workspace").cloned().unwrap_or(Value::Null),
                args.get("folder").cloned().unwrap_or(Value::Null),
            ],
        )?),
        "zen_page_inspect" => {
            let tab_id = args.get("tabId").and_then(Value::as_str).unwrap_or("");
            let filter = args.get("filter").and_then(Value::as_str);
            let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(80) as usize;
            page::inspect_json(cfg, tab_id, filter, limit)
        }
        "zen_page_click" => {
            let tab_id = args.get("tabId").and_then(Value::as_str).unwrap_or("");
            let target = args.get("target").and_then(Value::as_str).unwrap_or("");
            page::click_json(cfg, tab_id, target)
        }
        "zen_page_type" => {
            let tab_id = args.get("tabId").and_then(Value::as_str).unwrap_or("");
            let target = args.get("target").and_then(Value::as_str).unwrap_or("");
            let text = args.get("text").and_then(Value::as_str).unwrap_or("");
            let clear = args.get("clear").and_then(Value::as_bool).unwrap_or(false);
            let enter = args.get("enter").and_then(Value::as_bool).unwrap_or(false);
            page::type_json(cfg, tab_id, target, text, clear, enter)
        }
        "zen_page_wait" => {
            let tab_id = args.get("tabId").and_then(Value::as_str).unwrap_or("");
            let text = args.get("text").and_then(Value::as_str);
            let selector = args.get("selector").and_then(Value::as_str);
            let hidden = args.get("hidden").and_then(Value::as_bool).unwrap_or(false);
            let url_contains = args.get("urlContains").and_then(Value::as_str);
            let timeout = args.get("timeout").and_then(Value::as_u64).unwrap_or(10);
            page::wait_json(cfg, tab_id, text, selector, hidden, url_contains, timeout)
        }
        "zen_page_fill" => {
            let tab_id = args.get("tabId").and_then(Value::as_str).unwrap_or("");
            let fields_val = args.get("fields").cloned().unwrap_or(Value::Null);
            let fields_str = serde_json::to_string(&fields_val)?;
            let pairs = page::parse_fill_specs(Some(&fields_str), &[])?;
            let clear = args.get("clear").and_then(Value::as_bool).unwrap_or(true);
            let submit = args.get("submit").and_then(Value::as_bool).unwrap_or(false);
            page::fill_json(cfg, tab_id, &pairs, clear, submit)
        }
        "zen_page_console" => {
            let tab_id = args.get("tabId").and_then(Value::as_str).unwrap_or("");
            let level = args.get("level").and_then(Value::as_str).unwrap_or("all");
            let clear = args.get("clear").and_then(Value::as_bool).unwrap_or(false);
            let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(50) as usize;
            page::console_json(cfg, tab_id, level, clear, limit)
        }
        "zen_page_network" => {
            let tab_id = args.get("tabId").and_then(Value::as_str).unwrap_or("");
            let failed_only = args.get("failedOnly").and_then(Value::as_bool).unwrap_or(false);
            let clear = args.get("clear").and_then(Value::as_bool).unwrap_or(false);
            let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(50) as usize;
            page::network_json(cfg, tab_id, failed_only, clear, limit)
        }
        "zen_page_storage" => {
            let tab_id = args.get("tabId").and_then(Value::as_str).unwrap_or("");
            let kind = args.get("kind").and_then(Value::as_str).unwrap_or("local");
            let filter = args.get("filter").and_then(Value::as_str);
            let remove = args.get("remove").and_then(Value::as_str);
            let clear = args.get("clear").and_then(Value::as_bool).unwrap_or(false);
            let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(50) as usize;
            page::storage_json(cfg, tab_id, kind, filter, remove, clear, limit)
        }
        "zen_tidy_tabs" => {
            let ws = args.get("workspace").and_then(Value::as_str);
            let dry_run = args.get("dryRun").and_then(Value::as_bool).unwrap_or(false);
            crate::commands::rules::tidy_json(cfg, ws, dry_run)
        }
        "zen_run_workflow" => {
            let wf = args.get("workflow").and_then(Value::as_str).unwrap_or("");
            let tab_id = args.get("tabId").and_then(Value::as_str);
            let mut vars = std::collections::HashMap::new();
            if let Some(obj) = args.get("vars").and_then(Value::as_object) {
                for (k, v) in obj {
                    let s = match v {
                        Value::String(s) => s.clone(),
                        other => other.to_string(),
                    };
                    vars.insert(k.clone(), s);
                }
            }
            crate::commands::workflows::run_json(cfg, wf, tab_id, &vars)
        }
        "zen_page_scroll" => {
            let tab_id = args.get("tabId").and_then(Value::as_str).unwrap_or("");
            let target = args.get("target").and_then(Value::as_str).unwrap_or("");
            page::scroll_json(cfg, tab_id, target)
        }
        "zen_page_press" => {
            let tab_id = args.get("tabId").and_then(Value::as_str).unwrap_or("");
            let key = args.get("key").and_then(Value::as_str).unwrap_or("");
            page::press_json(cfg, tab_id, key)
        }
        "zen_page_upload" => {
            let tab_id = args.get("tabId").and_then(Value::as_str).unwrap_or("");
            let target = args.get("target").and_then(Value::as_str).unwrap_or("");
            let files: Vec<String> = args
                .get("files")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            page::upload_json(cfg, tab_id, target, &files)
        }
        "zen_page_navigate" => {
            let tab_id = args.get("tabId").and_then(Value::as_str).unwrap_or("");
            let url = args.get("url").and_then(Value::as_str).unwrap_or("");
            page::navigate_json(cfg, tab_id, url)
        }
        "zen_page_back" => {
            let tab_id = args.get("tabId").and_then(Value::as_str).unwrap_or("");
            page::go_history_json(cfg, tab_id, false)
        }
        "zen_page_forward" => {
            let tab_id = args.get("tabId").and_then(Value::as_str).unwrap_or("");
            page::go_history_json(cfg, tab_id, true)
        }
        "zen_page_select" => {
            let tab_id = args.get("tabId").and_then(Value::as_str).unwrap_or("");
            let target = args.get("target").and_then(Value::as_str).unwrap_or("");
            let option = args.get("option").and_then(Value::as_str).unwrap_or("");
            page::select_option_json(cfg, tab_id, target, option)
        }
        "zen_page_extract" => {
            let tab_id = args.get("tabId").and_then(Value::as_str).unwrap_or("");
            let selector = args.get("selector").and_then(Value::as_str);
            let links = args.get("links").and_then(Value::as_bool).unwrap_or(false);
            let tables = args.get("tables").and_then(Value::as_bool).unwrap_or(false);
            let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(50) as usize;
            page::extract_json(cfg, tab_id, selector, links, tables, limit)
        }
        "zen_downloads" => {
            let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(20) as usize;
            let query = args.get("query").and_then(Value::as_str);
            downloads_json(cfg, limit, query)
        }
        "zen_bookmarks_search" => {
            let query = args.get("query").and_then(Value::as_str);
            let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(30) as usize;
            bm_search_json(cfg, query, limit)
        }
        "zen_bookmarks_add" => {
            let url = args.get("url").and_then(Value::as_str).unwrap_or("");
            let title = args.get("title").and_then(Value::as_str);
            let folder = args.get("folder").and_then(Value::as_str);
            bm_add_json(cfg, url, title, folder)
        }
        "zen_page_screenshot" => {
            let tab_id = args.get("tabId").and_then(Value::as_str).unwrap_or("");
            let selector = args.get("selector").and_then(Value::as_str);
            let raw_out = args.get("outPath").and_then(Value::as_str).unwrap_or("");
            let safe_out = resolve_safe_screenshot_path(raw_out)?;
            let scale = args.get("scale").and_then(Value::as_f64).unwrap_or(1.0);
            page::screenshot_json(cfg, tab_id, selector, &safe_out.display().to_string(), scale)
        }
        "zen_session" => {
            let action = args.get("action").and_then(Value::as_str).unwrap_or("");
            let name = args.get("name").and_then(Value::as_str).unwrap_or("");
            let keep_current = args.get("keepCurrent").and_then(Value::as_bool).unwrap_or(false);
            match action {
                "save" => session_save_json(cfg, name),
                "list" => session_list_json(),
                "show" => session_show_json(name),
                "switch" => session_switch_json(cfg, name, keep_current),
                "delete" => session_delete_json(name),
                other => bail!("Unknown zen_session action: {other}"),
            }
        }
        "zen_eval" => {
            if !allow_eval {
                bail!("zen_eval is disabled by default; start `zenctl mcp --allow-eval` to enable it");
            }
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
pub fn handle_mcp_request(cfg: &ConnConfig, req: &Value, allow_eval: bool) -> Option<Value> {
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
        "tools/list" => Ok(json!({ "tools": mcp_tools(allow_eval) })),
        "tools/call" => {
            let tool_name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let tool_args = params.get("arguments").cloned().unwrap_or(json!({}));
            let started = std::time::Instant::now();
            let target_hint = tool_args
                .get("tabId")
                .or_else(|| tool_args.get("workspace"))
                .or_else(|| tool_args.get("url"))
                .or_else(|| tool_args.get("folder"))
                .and_then(Value::as_str)
                .map(str::to_string);
            match call_tool(cfg, tool_name, &tool_args, allow_eval) {
                Ok(val) => {
                    crate::audit::record(
                        "mcp",
                        tool_name,
                        target_hint.as_deref(),
                        true,
                        started.elapsed().as_millis() as u64,
                        None,
                    );
                    Ok(json!({
                        "content": [{
                            "type": "text",
                            "text": serde_json::to_string_pretty(&val).unwrap_or_else(|_| val.to_string()),
                        }],
                        "isError": false,
                    }))
                }
                Err(err) => {
                    let msg = format!("{err:#}");
                    crate::audit::record(
                        "mcp",
                        tool_name,
                        target_hint.as_deref(),
                        false,
                        started.elapsed().as_millis() as u64,
                        Some(&msg),
                    );
                    Ok(json!({
                        "content": [{
                            "type": "text",
                            "text": format!("Error: {msg}"),
                        }],
                        "isError": true,
                    }))
                }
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

pub fn run_mcp_server(cfg: &ConnConfig, allow_eval: bool) -> Result<()> {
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

        if let Some(resp) = handle_mcp_request(cfg, &req, allow_eval) {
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
            false,
        )
        .unwrap();
        assert_eq!(init_resp["result"]["serverInfo"]["name"], "zenctl");

        let list_resp = handle_mcp_request(
            &cfg,
            &json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}}),
            false,
        )
        .unwrap();
        let tools = list_resp["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 46);
        assert!(tools.iter().any(|t| t["name"] == "zen_read_tab"));
        assert!(tools.iter().any(|t| t["name"] == "zen_snapshot"));
        assert!(tools.iter().any(|t| t["name"] == "zen_page_inspect"));
        assert!(tools.iter().any(|t| t["name"] == "zen_page_screenshot"));
        assert!(tools.iter().any(|t| t["name"] == "zen_session"));
        assert!(tools.iter().any(|t| t["name"] == "zen_downloads"));
        assert!(tools.iter().any(|t| t["name"] == "zen_bookmarks_search"));
        assert!(!tools.iter().any(|t| t["name"] == "zen_eval"));
    }

    #[test]
    fn mcp_eval_requires_allow_eval_flag() {
        let cfg = test_cfg();
        let call_resp = handle_mcp_request(
            &cfg,
            &json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": { "name": "zen_eval", "arguments": { "js": "return 1;" } }
            }),
            false,
        )
        .unwrap();
        assert_eq!(call_resp["result"]["isError"], true);

        let list_enabled = handle_mcp_request(
            &cfg,
            &json!({"jsonrpc": "2.0", "id": 4, "method": "tools/list", "params": {}}),
            true,
        )
        .unwrap();
        let tools = list_enabled["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 47);
        assert!(tools.iter().any(|t| t["name"] == "zen_eval"));
    }

    #[test]
    fn resolve_safe_screenshot_path_rejects_traversal_and_system_paths() {
        assert!(resolve_safe_screenshot_path("").is_err());
        assert!(resolve_safe_screenshot_path("../evil.png").is_err());
        assert!(resolve_safe_screenshot_path("/etc/passwd.png").is_err());
        assert!(resolve_safe_screenshot_path("shot.jpg").is_err());

        let tmp = std::env::temp_dir().join("zenctl-test.png");
        assert!(resolve_safe_screenshot_path(&tmp.display().to_string()).is_ok());
        assert!(resolve_safe_screenshot_path("capture.png").is_ok());
    }

    #[test]
    fn mcp_unknown_method_returns_32601() {
        let cfg = test_cfg();
        let resp = handle_mcp_request(
            &cfg,
            &json!({"jsonrpc": "2.0", "id": 9, "method": "nope/unknown"}),
            false,
        )
        .unwrap();
        assert_eq!(resp["error"]["code"], -32601);
    }
}
