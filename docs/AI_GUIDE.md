# `zenctl` — AI Agent Reference Guide

`zenctl` controls a running Zen Browser instance over Marionette v3 in Gecko's privileged `chrome` context.
It sees and manipulates **all workspaces**, **all tabs** (including unloaded tabs in inactive workspaces), **tab folders** (including nested subfolders), and exposes an async JavaScript `eval` escape hatch.

Always prefer `--json` when calling `zenctl` from an AI agent or script.

---

## 1. Global Flags & Exit Codes

Global flags can appear before or after the subcommand:

| Flag | Env var | Default | Description |
| --- | --- | --- | --- |
| `--json` | — | `false` | Emit structured JSON output |
| `--host <HOST>` | `ZEN_MARIONETTE_HOST` | `127.0.0.1` | Marionette TCP host |
| `--port <PORT>` | `ZEN_MARIONETTE_PORT` | `2828` | Marionette TCP port |
| `--timeout <SECS>` | `ZEN_MARIONETTE_TIMEOUT` | `20` | Socket timeout in seconds |

Exit codes:

- `0` — Success
- `1` — Error (invalid arguments, target not found, ambiguous query, remote JS error, etc.)
- `2` — Marionette is unreachable (Zen Browser is not running with `--marionette` and `MOZ_REMOTE_ALLOW_SYSTEM_ACCESS=1`)

---

## 2. Connectivity & Setup

Always start a session by checking status if connectivity is not guaranteed:

```bash
zenctl --json init --check
zenctl --json status
```

If exit code is `2`:

1. Configure the OS launcher (idempotent, safe to run repeatedly):
   ```bash
   zenctl init
   ```
   - **Linux**: writes a user `.desktop` override (e.g. `~/.local/share/applications/zen.desktop`) with `env MOZ_REMOTE_ALLOW_SYSTEM_ACCESS=1 ... --marionette` and refreshes desktop caches. Supports native and Flatpak installs.
   - **Windows**: sets user env var `MOZ_REMOTE_ALLOW_SYSTEM_ACCESS=1` and adds `--marionette` to Start Menu, Desktop, and Taskbar `.lnk` shortcuts pointing to `zen.exe`.
   - **macOS**: installs LaunchAgent `~/Library/LaunchAgents/io.zenctl.marionette-env.plist` and wrapper `~/.local/bin/zen-marionette`.
2. Restart Zen Browser, or launch a configured instance directly:
   ```bash
   zenctl launch --wait 10
   ```
   (Do not kill an existing Zen Browser session without user permission.)

Other `init` flags:

- `--dry-run`: preview changes without writing files
- `--uninstall`: remove configuration created by `zenctl init`
- `--launch`: launch Zen Browser immediately after configuring and wait for Marionette

---

## 3. Identifier & Matching Rules

`zenctl` resolves identifiers in order:

- **Workspace (`<WS>`)**: exact `uuid` -> exact case-insensitive `name` -> unique case-insensitive substring of `name`.
- **Folder (`<FOLDER>`)**: exact `id` -> exact case-insensitive `label` -> unique case-insensitive substring of `label`.
- **Tab (`<TAB_ID>`)**: exact persistent DOM `id` (recommended; works even for unloaded tabs in inactive workspaces) or `linkedPanel` fallback.

If a name/substring matches multiple workspaces or folders, `zenctl` returns an error listing the matching IDs. Re-run with the exact ID/UUID.

---

## 4. Data Shapes (`--json`)

### `status`

```json
{
  "version": "1.27b",
  "appName": "Zen",
  "windows": 1,
  "workspaces": 2,
  "folders": 1,
  "activeWorkspace": "Space",
  "activeWorkspaceId": "{260439fa-2138-4b1d-86c4-d1e740a1680f}",
  "tabs": 44
}
```

### `workspaces` element

```json
{
  "active": true,
  "name": "Space",
  "uuid": "{260439fa-2138-4b1d-86c4-d1e740a1680f}",
  "icon": null,
  "containerTabId": 0,
  "tabCount": 37,
  "folderCount": 1
}
```

### Tab object (returned by `tabs`, `open`, `activate`, etc.)

```json
{
  "id": "1797806631866-5680439e-1114-4a76-bef5-3262607c6284",
  "linkedPanel": "tabpanel-3",
  "windowIndex": 0,
  "workspaceId": "{260439fa-2138-4b1d-86c4-d1e740a1680f}",
  "workspaceName": "Space",
  "folderId": null,
  "folderName": null,
  "title": "Example",
  "url": "https://example.com/",
  "active": true,
  "pinned": false,
  "essential": false,
  "unloaded": false,
  "audible": false
}
```

### Folder object (returned by `folders`, `folder list`, `folder rename`, etc.)

```json
{
  "id": "1797807000000-42",
  "name": "Research",
  "windowIndex": 0,
  "workspaceId": "{260439fa-2138-4b1d-86c4-d1e740a1680f}",
  "workspaceName": "Space",
  "parentFolderId": null,
  "collapsed": false,
  "icon": "data:image/svg+xml;charset=utf-8,...",
  "tabCount": 3,
  "totalTabCount": 3,
  "subfolderCount": 0
}
```

- `tabCount`: direct non-empty tabs in the folder.
- `totalTabCount`: recursive non-empty tabs including nested subfolders.

---

## 5. Complete Command Reference

### Setup & Self-Update
- `zenctl init [--check | --dry-run | --uninstall | --launch]`
- `zenctl launch [--bin PATH] [--wait SECS]`
- `zenctl self-update [--check] [--force]` — check for or atomically install the latest GitHub Release binary (and restart `native-host`).

### Docs
- `zenctl docs` — print this full guide.
- `zenctl docs --short` — print a compact cheat sheet.

### Status & Workspaces
- `zenctl status` — connection test + counts.
- `zenctl workspaces` (alias `ws`) — list all workspaces.
- `zenctl switch-ws <WS>` — switch the active workspace.
- `zenctl unload-ws <WS>` — discard non-selected loaded tabs in `<WS>`.
- `zenctl unload-ws --other` — discard loaded tabs in all workspaces except the active one.
- `zenctl ws-create <NAME> [--icon <ICON>] [--container <ID>] [--bg]` — create a new workspace.
- `zenctl ws-rename <WS> <NEW_NAME>` / `zenctl ws-reorder <WS> <INDEX>` / `zenctl ws-delete <WS>`.

### Tabs
- `zenctl tabs [--ws <WS>] [--folder <FOLDER>] [--pinned] [--unloaded] [--active] [--search <TEXT>]`
  - Lists tabs across all workspaces, including unloaded (`pending`) tabs in inactive workspaces.
  - `--folder` includes tabs inside nested subfolders.
  - `--search` performs case-insensitive substring matching on title and URL.
- `zenctl read <TAB_ID> [--max-chars 12000]` — extract text content from a loaded tab.
- `zenctl search-content <QUERY> [--ws <WS>] [--max-matches 20]` — search text inside loaded tabs.
- `zenctl open <URL...> [--ws <WS>] [--folder <FOLDER>] [--bg] [--pin]`
  - Opens one or more URLs.
  - When `--folder` is passed, tabs are placed in the folder's workspace, pinned, and added to the folder.
  - Without `--bg`, switches to the target workspace (and reveals the folder if collapsed) and selects the last opened tab.
- `zenctl close [<TAB_ID...>] [--match <TEXT>] [--ws <WS>] [--folder <FOLDER>] [--dry-run]`
  - Requires at least one `<TAB_ID>` or `--match`.
  - Never closes Zen's internal empty placeholder tabs (`zen-empty-tab`).
  - Returns `{ "dryRun": bool, "closed": [...], "notFound": [...] }`.
- `zenctl activate <TAB_ID>`
  - Switches workspace if needed, reveals collapsed parent folders if needed, selects the tab, and focuses the window.
- `zenctl move <TAB_ID...> --to <WS>`
  - Moves tabs to `<WS>`. Skips and warns on `zen-essential` tabs (which cannot be moved across workspaces).
- `zenctl dedupe [--ws <WS>] [--keep first|last] [--include-pinned] [--dry-run]` — close duplicate URLs.
- `zenctl sort [--ws <WS>] [--by domain|title|url] [--reverse]` — sort unpinned non-folder tabs.
- `zenctl split <TAB_ID_1> <TAB_ID_2...> [--layout vertical|horizontal|grid]` / `zenctl unsplit [<TAB_ID>]` — manage Zen split views.
- `zenctl essential-add <TAB_ID...>` / `zenctl essential-remove <TAB_ID...> [--keep-pinned]` — manage Zen Essentials.
- `zenctl pin <TAB_ID...>` / `zenctl unpin <TAB_ID...>`
- `zenctl reload <TAB_ID...> [--bypass-cache]`
- `zenctl unload <TAB_ID...>` — discards tabs from memory.

### Folders (`zenctl folders` is a shortcut for `zenctl folder list`)
- `zenctl folder list [--ws <WS>]`
- `zenctl folder create <NAME> [TAB_ID...] [--ws <WS>] [--parent <FOLDER>] [--icon <EMOJI|URL>] [--collapsed]`
  - Creates a folder (or subfolder when `--parent` is specified) without opening the interactive rename input.
  - Included tabs are moved to the folder's workspace if necessary and pinned automatically.
  - `--icon` accepts an emoji/short text (rendered as a centered SVG `data:` URI) or a URL (`http://`, `https://`, `chrome://`, `data:`, `moz-`).
- `zenctl folder add <FOLDER> <TAB_ID...>`
  - Moves tabs to the folder's workspace if needed, pins them, and adds them to `<FOLDER>`.
- `zenctl folder remove <TAB_ID...> [--unpin]`
  - Ungroups tabs from their folder. Pass `--unpin` to also unpin them.
- `zenctl folder rename <FOLDER> <NEW_NAME>`
- `zenctl folder icon <FOLDER> [<EMOJI|URL> | --clear]`
- `zenctl folder move <FOLDER> --to <WS>`
  - Moves the folder and all of its tabs/subfolders to `<WS>`.
- `zenctl folder collapse [<FOLDER> | --all]`
- `zenctl folder expand [<FOLDER> | --all]`
  - `--all` operates on all folders in the active workspace.
- `zenctl folder unload <FOLDER>`
  - Discards non-selected tabs inside the folder and collapses it.
- `zenctl folder delete <FOLDER> [--keep-tabs]`
  - **Warning**: without `--keep-tabs`, deleting a folder **closes all tabs inside it**. Pass `--keep-tabs` to unpack the tabs first.
- `zenctl folder export-bookmarks <FOLDER> [--parent-title <TITLE>]` — export a Zen folder into a Firefox/Zen bookmark folder.
- `zenctl folder import-bookmarks <BOOKMARK_FOLDER> [--ws <WS>] [--name <NAME>]` — open a bookmark folder into a new Zen tab folder.

### Snapshots & Undo
- `zenctl snapshot save [<NAME>]` — save a snapshot of all workspaces, folders, and tabs.
- `zenctl snapshot list` / `show <NAME>` / `delete <NAME>`.
- `zenctl snapshot restore <NAME> [--ws <WS>]` — non-destructively reopen missing tabs and folders from a snapshot.

### MCP Server
- `zenctl mcp` — run as a stdio Model Context Protocol (MCP) server exposing 24 Zen tools (`zen_status`, `zen_read_tab`, `zen_search_content`, `zen_dedupe_tabs`, `zen_sort_tabs`, `zen_split_tabs`, `zen_snapshot`, `zen_audio`, `zen_history`, `zen_reopen`, `zen_screenshot`, `zen_containers`, `zen_compact`, `zen_export_md`, etc.).

### Audio, Media, History, Screenshots, Containers, Compact Mode & Markdown
- `zenctl audio` — list audible/muted tabs.
- `zenctl mute [<TAB_ID...>] [--all] [--except <TAB_ID>] [--unmute]` — mute or unmute tabs.
- `zenctl media <play|pause|stop|toggle> [<TAB_ID>]` — control media playback.
- `zenctl history [<QUERY>] [--limit 25]` — search browsing history.
- `zenctl downloads [--limit 20] [--query <TEXT>]` — list recent downloads with their local file paths.
- `zenctl bookmarks search [<QUERY>] [--limit 30]` / `zenctl bookmarks add <URL> [--title <T>] [--folder <F>]` — search or add bookmarks.
- `zenctl closed [--limit 20]` / `zenctl reopen [--count 1] [--index <N>]` — inspect and reopen recently closed tabs.
- `zenctl screenshot [<TAB_ID>] --out <PATH> [--scale 1.0]` — capture a PNG screenshot of a loaded tab.
- `zenctl containers` / `zenctl container-create <NAME> [--color blue] [--icon circle]` — list/create Multi-Account Containers (also pass `--container <NAME|ID>` to `zenctl open`).
- `zenctl compact [on|off|toggle]` — query or toggle Zen Compact Mode.
- `zenctl export-md [--ws <WS>] [--folder <FOLDER>] [--out <PATH>]` — export tabs grouped by workspace/folder as Markdown.

### Page DOM Interaction (`zenctl page`)
Works on loaded `http://` and `https://` tabs (privileged schemes like `about:`, `chrome:`, `moz-extension:`, `file:` are rejected). Traverses open Shadow DOM (`ytd-*`, etc.) and accessible same-origin iframes:
- `zenctl page inspect <TAB_ID> [--filter <TEXT>] [--limit 80]` — list visible interactive elements with numeric refs `[1]`, `[2]`, … (wrapped in `<untrusted_browser_data>`).
- `zenctl page click <TAB_ID> <REF_OR_SELECTOR>` — scroll into view and click an element (`1`, `[1]`, `@1`, or CSS selector).
- `zenctl page type <TAB_ID> <REF_OR_SELECTOR> <TEXT> [--clear] [--enter]` — type into `input`, `textarea`, or `contenteditable` (triggers `input`/`change` events for React/Polymer).
- `zenctl page wait <TAB_ID> [--text <TEXT>] [--selector <SEL>] [--timeout 10]` — wait for dynamic text or selector to appear.
- `zenctl page scroll <TAB_ID> <up|down|top|bottom|REF_OR_SELECTOR>` — scroll viewport or element into view.
- `zenctl page press <TAB_ID> <KEY>` — dispatch key events (`Enter`, `Escape`, `Space`, `Tab`, `ArrowDown`, etc.) to the active element.
- `zenctl page upload <TAB_ID> <REF_OR_SELECTOR> <FILE...>` — upload one or more local files to an `<input type="file">` (including hidden inputs) or HTML5 drag-and-drop zone.
- `zenctl page navigate <TAB_ID> <URL>` / `back <TAB_ID>` / `forward <TAB_ID>` — navigate an existing tab in the background.
- `zenctl page select <TAB_ID> <REF_OR_SELECTOR> <OPTION>` — select an option in a `<select>` element by value, label, or unique substring.
- `zenctl page extract <TAB_ID> [--links] [--tables] [--selector <SEL>] [--limit 50]` — extract links, tables, or selector text from the deep DOM.
- `zenctl page screenshot <TAB_ID> [--selector <SEL>] --out <PATH> [--scale 1.0]` — capture a PNG screenshot of a loaded tab or specific element (works in background).
- `zenctl session save <NAME>` / `list` / `show <NAME>` / `switch <NAME> [--keep-current]` / `delete <NAME>` — manage named project sessions.

### Privileged JavaScript Escape Hatch
- `zenctl eval '<JS body>' [--arg <JSON>...]`
  - Runs an async-capable JavaScript function body in Zen's privileged `chrome` context and prints the returned JSON value.
  - In scope: `win`, `gBrowser`, `gZenWorkspaces`, `gZenFolders`, `Services`, `arguments` (parsed from `--arg`), plus all built-in helpers:
    - `getBrowserWindows()`, `getMainWindow()`
    - `getWorkspaces(win)`, `resolveWorkspace(win, query)`
    - `getWindowTabs(win)`, `getWindowFolders(win)`, `resolveFolder(win, query, wsId)`, `findFolderByIdOrQuery(query, wsId)`
    - `getTabFolder(tab)`, `tabBelongsToFolderRecursive(tab, folderId)`
    - `findTabById(tabId)`, `listAllTabs(wsId, folderId)`
    - `serializeTab(tab, windowIndex, wsNameMap)`, `serializeFolder(folder, windowIndex, wsNameMap)`
  - Always use an explicit `return` statement to emit JSON-serializable data (do not return raw DOM/XUL nodes).

Example:

```bash
zenctl eval 'return getWindowTabs(win).filter(t => t.pinned).length;'
zenctl eval 'const [prefix] = arguments; return listAllTabs().filter(t => t.url.startsWith(prefix)).length;' --arg '"https://github.com/"'
```

---

## 6. Recommended AI Workflows

### Triage tabs into a folder
1. `zenctl --json tabs --ws "Space"`
2. Group tab IDs logically by title/URL.
3. `zenctl --json folder create "Docs" <id1> <id2> --ws "Space" --icon "📚"`

### Safely close matching or duplicate tabs
1. Inspect first with `zenctl --json close --match "example.com" --dry-run`.
2. Confirm the exact list of tabs in `.closed`.
3. Re-run without `--dry-run` (or pass explicit `<TAB_ID...>`).

### Move a set of tabs to another workspace
1. `zenctl --json tabs --search "youtube"`
2. `zenctl --json move <id1> <id2> --to "In video"`

### Reorganize a folder into another workspace
1. `zenctl --json folders`
2. `zenctl --json folder move "Research" --to "In video"`

---

## 7. Safety Guidelines

- Always use `--json` to parse exact IDs and avoid mistakes.
- Always preview bulk closures with `close --dry-run` first.
- Remember that `folder delete <FOLDER>` **closes its tabs** unless `--keep-tabs` is passed.
- Essential tabs (`"essential": true`) cannot be moved across workspaces; `move` skips them with a warning.
- Never close, move, unload, or unpin pinned (`"pinned": true`) or essential (`"essential": true`) tabs unless the user explicitly asks to include them or names that specific tab.
- Do not call `eval` with destructive actions without inspecting affected tabs first.

---

## 8. Native Messaging Host & Zen Extension

`zenctl` also embeds a WebExtensions Native Messaging host (`zenctl native-host`, host name `io.zenctl.host`, allowed extension ID `zenctl@flastar.dev`) used by the companion **Zenctl AI** extension (`extension/`).

- `zenctl init` registers both the OS launcher flags (`--marionette` + `MOZ_REMOTE_ALLOW_SYSTEM_ACCESS=1`) and the Native Messaging manifest/wrapper:
  - Linux: `~/.local/share/zenctl/native-host.sh` + `~/.mozilla/native-messaging-hosts/io.zenctl.host.json`
  - macOS: `~/.local/share/zenctl/native-host.sh` + `~/Library/Application Support/Mozilla/NativeMessagingHosts/io.zenctl.host.json`
  - Windows: `%LOCALAPPDATA%\zenctl\native-host.cmd` + `%LOCALAPPDATA%\zenctl\io.zenctl.host.json` + `HKCU\Software\Mozilla\NativeMessagingHosts\io.zenctl.host`
- The extension provides both a **quick popup** (`Alt+Shift+Z`) and a **persistent sidebar** (`Alt+Shift+S`).
- By default it invokes `agy` with `--model gemini-helium-medium --mode auto --output-format stream-json`, and also supports **Claude CLI** (`claude` with `-p --output-format stream-json --verbose --include-partial-messages`); provider (`agy` / `claude`), model, and mode (`auto`, `accept-edits`, `plan`) are changeable from the UI and persisted in `browser.storage.sync` / `browser.storage.local`.
- Reusable user scripts placed in the `zenctl` data directory (`~/.local/share/zenctl`, or `~/.local/share/zenctl/scripts`) are automatically discovered (with their top docstring/comment summary) and injected into the prompt so the agent reuses them automatically when relevant.
