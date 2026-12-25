# zenctl

CLI tool written in Rust to control **Zen Browser** (tabs, workspaces, tab folders, and privileged `chrome` JS) over Marionette v3 — designed for scripting and AI agents.

## Features

- **Cross-platform `init` & `launch`**: configures Zen Browser to start with `--marionette` and `MOZ_REMOTE_ALLOW_SYSTEM_ACCESS=1` on Linux (native & Flatpak `.desktop`), Windows (user env + `.lnk` shortcuts), and macOS (LaunchAgent + wrapper), registers the Native Messaging host, and installs idempotent `userChrome.css` / `user.js` tweaks (hides the Marionette robot indicator and makes the extension sidebar smoothly resizable).
- **Full workspace visibility**: uses `gZenWorkspaces.allStoredTabs` and persistent tab IDs, so unloaded tabs in inactive workspaces are listed and controllable just like active tabs.
- **Tab folders & bookmarks**: list, create (including subfolders and custom emoji/URL icons), add/remove tabs, rename, move across workspaces, collapse/expand, unload, delete (with `--keep-tabs`), and export/import with Firefox/Zen bookmarks.
- **Content reading & page automation**: `read`, `search-content`, and `page` (`inspect`, `click`, `type`, `wait`, `scroll`, `press`, `upload`, `navigate`, `back`, `forward`, `select`, `extract`, `screenshot` with Shadow DOM support on HTTP/HTTPS tabs), plus `split`/`unsplit`, `essential-add`/`essential-remove`, `dedupe`, `sort`, `ws-create`/`ws-rename`/`ws-reorder`/`ws-delete`, named `session`s, and non-destructive `snapshot save/restore` (plus automatic pre-prompt undo in the extension).
- **Audio, history, downloads, bookmarks, screenshots, containers, compact mode & Markdown**: `audio`, `mute`, `media`, `history`, `downloads`, `bookmarks search/add`, `closed`/`reopen`, `screenshot`, `containers`/`container-create` (`--container` on `open`), `compact`, and `export-md`.
- **Stdio MCP Server**: `zenctl mcp` exposes 40 Zen tools over JSON-RPC 2.0 (automatically registered in `agy` and `claude` by `zenctl init` and `zenctl native-host`, so the extension runs 100% via MCP).
- **Right-click Context Menu**: the extension adds a **Zenctl AI** context menu on pages, selections, and links (summarize page, explain selection, organize into folder, open link in Split View).
- **AI-friendly**: global `--json` output, deterministic exit codes (`0` ok, `1` error, `2` Marionette unreachable), and full documentation embedded directly in the binary via `zenctl docs`.

## Quick Start

```bash
# 1. Configure your Zen Browser launcher once
zenctl init

# 2. Restart Zen Browser (or launch it directly)
zenctl launch --wait 10

# 3. Verify connection
zenctl status
zenctl --json workspaces
zenctl --json tabs
```

## Documentation

The full AI-agent reference guide is embedded inside the binary:

```bash
zenctl docs          # Full reference guide (docs/AI_GUIDE.md)
zenctl docs --short  # Compact cheat sheet
zenctl --help        # Command overview
```

## Common Commands

```bash
# Inspect
zenctl status
zenctl workspaces
zenctl tabs --ws "Space" --search "github"
zenctl folders

# Workspaces
zenctl switch-ws "In video"
zenctl unload-ws --other

# Tabs
zenctl open https://example.com --ws "Space" --bg
zenctl move <TAB_ID> --to "In video"
zenctl activate <TAB_ID>
zenctl close --match "example.com" --dry-run

# Folders
zenctl folder create "Research" <TAB_ID_1> <TAB_ID_2> --icon "🧪"
zenctl folder add "Research" <TAB_ID_3>
zenctl folder rename "Research" "Deep Dive"
zenctl folder collapse "Deep Dive"
zenctl folder delete "Deep Dive" --keep-tabs

# Page DOM interaction (HTTP/HTTPS tabs, Shadow DOM supported)
zenctl page inspect <TAB_ID> --filter "Save"
zenctl page click <TAB_ID> 1
zenctl page type <TAB_ID> "input[name=q]" "lofi beats" --clear --enter
zenctl page wait <TAB_ID> --text "Saved" --timeout 10
zenctl page upload <TAB_ID> "input[type=file]" /path/to/file.png
zenctl page extract <TAB_ID> --links
zenctl page screenshot <TAB_ID> --selector "main" --out /tmp/main.png
zenctl session save "work"
zenctl session switch "music"
zenctl downloads --limit 10
zenctl bookmarks search "rust"

# Privileged chrome JS escape hatch
zenctl eval 'return getWindowTabs(win).length;'
```

## Zen Browser Extension (Popup + Sidebar with `agy` & `claude`)

The repo includes the **Zenctl AI** WebExtension under `extension/` that talks to `zenctl native-host` and streams `agy` or **Claude CLI** (`claude`) directly inside Zen Browser:

- **Quick popup**: `Alt+Shift+Z`
- **Persistent sidebar**: `Alt+Shift+S`
- **Providers & Defaults**: switch between `agy` (default `gemini-helium-medium`) and `claude` (Claude CLI, default `sonnet:medium`) in the settings bar or quick-model menu. Split **Model / Effort** selectors (e.g. `Gemini · Helium` / `Medium` or `Claude · Sonnet` / `Medium`), a **★** button to set and sync the default provider/model/mode across devices via `browser.storage.sync` (with `local` fallback), mode selector (`auto`/`accept-edits`/`plan`), and active-tab context toggle.
- **Quick actions**: workspace switching pills and one-click unload of inactive workspaces without invoking the LLM.
- **Attachments & Export**: drag & drop, file picker (`📎`), and image paste in the composer (forwarded to `agy` as local temp files), plus one-click Markdown conversation export (`Export`).
- **AMO-ready**: declares `data_collection_permissions`, uses static script injection (`selection.js`), and keeps `manifest.json` version synced in CI. Checked with `addons-linter`.

`zenctl init` automatically installs the Native Messaging manifest (`io.zenctl.host`) on Linux, macOS, and Windows.

To package the extension locally:

```bash
mkdir -p dist && (cd extension && zip -r ../dist/zenctl-extension.xpi .)
```

Install it in Zen Browser:
- **Temporary**: open `about:debugging#/runtime/this-firefox` → *Load Temporary Add-on* → select `extension/manifest.json`.
- **Permanent** (Zen allows unsigned add-ons): set `xpinstall.signatures.required` to `false` in `about:config`, then drag-and-drop `dist/zenctl-extension.xpi` (or load it from `about:addons` → *Install Add-on From File…*).

## Build from Source

```bash
cargo test
cargo build --release
```

The release binary is output to `target/release/zenctl` (or `target/release/zenctl.exe` on Windows).

## Security Note

Marionette listens only on `127.0.0.1:2828` (local loopback) by default. Enabling `MOZ_REMOTE_ALLOW_SYSTEM_ACCESS=1` grants local clients full privileged control over Zen Browser while `--marionette` is active. Run `zenctl init --uninstall` to revert launcher and native-host configuration at any time.

### Pour les mises à jour / Self-Update

```bash
zenctl self-update --check   # Check for a newer GitHub Release
zenctl self-update           # Download and atomically replace the binary
```

## Releases & Automatic Extension Updates

Pushes to `master` trigger `.github/workflows/release.yml`, which builds binaries for Linux (`zenctl-linux-x64`) and Windows (`zenctl-windows-x64.exe`), publishes a GitHub Release, and bumps the patch version in `Cargo.toml`, `Cargo.lock`, and `extension/manifest.json`.

The extension declares a self-hosted `update_url` pointing to `https://github.com/flastar-fr/zenctl/releases/latest/download/updates.json`. To enable automatic **AMO Unlisted signing** and `updates.json` generation in CI:

1. Create API credentials at `https://addons.mozilla.org/developers/addon/api/key/`.
2. Add them as repository secrets under **Settings → Secrets and variables → Actions**:
   - `AMO_JWT_ISSUER` (JWT issuer / API key)
   - `AMO_JWT_SECRET` (JWT secret / API secret)

Without those secrets, CI still succeeds and publishes an unsigned `zenctl-extension.xpi` (with a warning and no `updates.json`). AMO signing runs in a separate non-blocking job (5-minute approval timeout) only when `extension/` changes since the last tag (or when manually triggered with `force_extension: true`). If signing is skipped or times out while pending review, the previous `updates.json` is carried forward so the Rust binaries still release cleanly and `releases/latest/download/updates.json` stays valid.
