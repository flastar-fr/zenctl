use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(
    name = "zenctl",
    version,
    about = "Control Zen Browser tabs, workspaces, and folders via Marionette v3",
    long_about = "Control a running Zen Browser instance (tabs, workspaces, folders, and privileged chrome JS)\n\
                  over Marionette v3. Run `zenctl init` once to enable remote control on your launcher.\n\
                  Run `zenctl docs` for the full AI-agent reference guide (or `zenctl docs --short`)."
)]
pub struct Cli {
    /// Marionette host
    #[arg(long, global = true, env = "ZEN_MARIONETTE_HOST", default_value = "127.0.0.1")]
    pub host: String,

    /// Marionette TCP port
    #[arg(long, global = true, env = "ZEN_MARIONETTE_PORT", default_value_t = 2828)]
    pub port: u16,

    /// Socket timeout in seconds
    #[arg(long, global = true, env = "ZEN_MARIONETTE_TIMEOUT", default_value_t = 20)]
    pub timeout: u64,

    /// Emit structured JSON output (recommended for scripts and AI agents)
    #[arg(long, global = true)]
    pub json: bool,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Configure Zen Browser to launch with Marionette and system access enabled
    Init {
        /// Check current configuration and live Marionette reachability without modifying anything
        #[arg(long)]
        check: bool,
        /// Show what would be changed without writing files
        #[arg(long)]
        dry_run: bool,
        /// Remove configuration created by `zenctl init`
        #[arg(long)]
        uninstall: bool,
        /// Launch Zen Browser immediately after configuring and wait for Marionette
        #[arg(long)]
        launch: bool,
    },

    /// Launch Zen Browser detached (with Marionette by default, or clean mode with --no-marionette)
    Launch {
        /// Launch Zen Browser without --marionette (clean browsing mode, navigator.webdriver = false)
        #[arg(long)]
        no_marionette: bool,
        /// Explicit path to Zen Browser executable
        #[arg(long)]
        bin: Option<String>,
        /// Wait up to N seconds for Marionette TCP port to become reachable
        #[arg(long)]
        wait: Option<u64>,
    },

    /// Cleanly restart Zen Browser with or without Marionette enabled
    Restart {
        /// Restart Zen Browser without --marionette (clean browsing mode, navigator.webdriver = false)
        #[arg(long, conflicts_with = "marionette")]
        no_marionette: bool,
        /// Restart Zen Browser with --marionette enabled (default unless --no-marionette is passed)
        #[arg(long, conflicts_with = "no_marionette")]
        marionette: bool,
        /// Explicit path to Zen Browser executable
        #[arg(long)]
        bin: Option<String>,
        /// Wait up to N seconds for Zen to exit and (when Marionette is enabled) become reachable again
        #[arg(long, default_value_t = 15)]
        wait: u64,
    },

    /// Print embedded documentation designed for AI agents and automation
    #[command(aliases = ["doc", "guide", "manual"])]
    Docs {
        /// Print a compact cheat sheet instead of the full reference guide
        #[arg(long)]
        short: bool,
    },

    /// Check Marionette connection and show a summary of windows, workspaces, folders, and tabs
    Status,

    /// List all Zen workspaces
    #[command(alias = "ws")]
    Workspaces,

    /// Switch the active workspace
    SwitchWs {
        /// Workspace UUID, exact name, or unique case-insensitive substring
        workspace: String,
    },

    /// Unload (discard) tabs in a workspace (or all other workspaces with --other)
    UnloadWs {
        /// Target workspace (UUID, name, or unique substring). Required unless --other is set.
        workspace: Option<String>,
        /// Unload all workspaces except the active one
        #[arg(long)]
        other: bool,
    },

    /// Create a new Zen workspace
    WsCreate {
        /// Workspace name
        name: String,
        /// Optional emoji or icon string
        #[arg(long)]
        icon: Option<String>,
        /// Optional container tab ID (userContextId)
        #[arg(long, default_value_t = 0)]
        container: u32,
        /// Create without switching to the new workspace
        #[arg(long)]
        bg: bool,
    },

    /// Rename a Zen workspace
    WsRename {
        /// Workspace UUID, name, or unique substring
        workspace: String,
        /// New workspace name
        new_name: String,
    },

    /// Reorder a Zen workspace to a 0-based index
    WsReorder {
        /// Workspace UUID, name, or unique substring
        workspace: String,
        /// 0-based target index
        position: usize,
    },

    /// Delete a Zen workspace
    WsDelete {
        /// Workspace UUID, name, or unique substring
        workspace: String,
    },

    /// List tabs across all workspaces (including unloaded inactive-workspace tabs)
    Tabs {
        /// Filter to a specific workspace
        #[arg(long)]
        ws: Option<String>,
        /// Filter to a specific folder (includes nested subfolder tabs)
        #[arg(long)]
        folder: Option<String>,
        /// Only show pinned tabs
        #[arg(long)]
        pinned: bool,
        /// Only show unloaded (pending/discarded) tabs
        #[arg(long)]
        unloaded: bool,
        /// Only show active/selected tabs
        #[arg(long)]
        active: bool,
        /// Case-insensitive substring filter on title or URL
        #[arg(long)]
        search: Option<String>,
        /// Only show non-active tabs not accessed for at least this duration (e.g. 30m, 6h, 2d, 1w)
        #[arg(long)]
        stale: Option<String>,
    },

    /// Open one or more URLs in a workspace (and optionally inside a folder)
    Open {
        /// One or more URLs to open
        #[arg(required = true)]
        urls: Vec<String>,
        /// Target workspace (defaults to active workspace)
        #[arg(long)]
        ws: Option<String>,
        /// Place newly opened tab(s) into this folder (automatically pins them)
        #[arg(long)]
        folder: Option<String>,
        /// Container name or numeric ID (e.g. "Work" or "2")
        #[arg(long)]
        container: Option<String>,
        /// Open in background without switching workspace or focusing the tab
        #[arg(long)]
        bg: bool,
        /// Pin the newly opened tab(s)
        #[arg(long)]
        pin: bool,
    },

    /// Close tabs by ID or case-insensitive title/URL substring match
    Close {
        /// Tab IDs (from `zenctl tabs`)
        tab_ids: Vec<String>,
        /// Close tabs whose title or URL contains this substring (case-insensitive)
        #[arg(long = "match")]
        match_str: Option<String>,
        /// Restrict closing to a specific workspace
        #[arg(long)]
        ws: Option<String>,
        /// Restrict closing to a specific folder (recursive)
        #[arg(long)]
        folder: Option<String>,
        /// Show which tabs would be closed without actually closing them
        #[arg(long)]
        dry_run: bool,
    },

    /// Activate a tab (switching workspace and revealing collapsed parent folders if needed)
    Activate {
        /// Tab ID (from `zenctl tabs`)
        tab_id: String,
    },

    /// Move one or more tabs to another workspace
    Move {
        /// Tab IDs (from `zenctl tabs`)
        #[arg(required = true)]
        tab_ids: Vec<String>,
        /// Destination workspace (UUID, name, or unique substring)
        #[arg(long)]
        to: String,
    },

    /// Pin one or more tabs
    Pin {
        #[arg(required = true)]
        tab_ids: Vec<String>,
    },

    /// Unpin one or more tabs
    Unpin {
        #[arg(required = true)]
        tab_ids: Vec<String>,
    },

    /// Reload one or more tabs
    Reload {
        #[arg(required = true)]
        tab_ids: Vec<String>,
        /// Bypass cache when reloading
        #[arg(long)]
        bypass_cache: bool,
    },

    /// Unload (discard) one or more tabs from memory
    Unload {
        #[arg(required = true)]
        tab_ids: Vec<String>,
    },

    /// Read text content from a loaded tab
    Read {
        /// Tab ID (from `zenctl tabs`)
        tab_id: String,
        /// Maximum number of characters to return
        #[arg(long, default_value_t = 12000)]
        max_chars: usize,
        /// Return only the heading outline (h1/h2/h3) with section sizes
        #[arg(long)]
        outline: bool,
        /// Extract a single section by 1-based outline index or heading substring
        #[arg(long)]
        section: Option<String>,
    },

    /// Search text content across all currently loaded tabs
    SearchContent {
        /// Case-insensitive text query
        query: String,
        /// Restrict search to a specific workspace
        #[arg(long)]
        ws: Option<String>,
        /// Maximum number of matching tabs to return
        #[arg(long, default_value_t = 20)]
        max_matches: usize,
    },

    /// Close duplicate tabs (matching URL)
    Dedupe {
        /// Restrict deduplication to a specific workspace
        #[arg(long)]
        ws: Option<String>,
        /// Which occurrence to keep ("first" or "last")
        #[arg(long, default_value = "first", value_parser = ["first", "last"])]
        keep: String,
        /// Also consider pinned tabs as duplicates
        #[arg(long)]
        include_pinned: bool,
        /// Show which duplicates would be closed without closing them
        #[arg(long)]
        dry_run: bool,
    },

    /// Sort unpinned, non-folder tabs in a workspace
    Sort {
        /// Target workspace (defaults to active workspace)
        #[arg(long)]
        ws: Option<String>,
        /// Sort key ("domain", "title", or "url")
        #[arg(long, default_value = "domain", value_parser = ["domain", "title", "url"])]
        by: String,
        /// Reverse sort order
        #[arg(long)]
        reverse: bool,
    },

    /// Show 2 to 4 tabs side by side in a Zen split view
    Split {
        /// 2 to 4 tab IDs to split
        #[arg(required = true)]
        tab_ids: Vec<String>,
        /// Split layout ("vertical", "horizontal", or "grid")
        #[arg(long, default_value = "vertical", value_parser = ["vertical", "horizontal", "grid"])]
        layout: String,
    },

    /// Remove a tab (or the active tab's group) from a Zen split view
    Unsplit {
        /// Optional tab ID (defaults to active tab)
        tab_id: Option<String>,
    },

    /// Add one or more tabs to Zen Essentials
    EssentialAdd {
        #[arg(required = true)]
        tab_ids: Vec<String>,
    },

    /// Remove one or more tabs from Zen Essentials
    EssentialRemove {
        #[arg(required = true)]
        tab_ids: Vec<String>,
        /// Keep the tab pinned after removing from Essentials
        #[arg(long)]
        keep_pinned: bool,
    },

    /// List tabs currently playing audio or muted
    Audio,

    /// Mute or unmute tabs
    Mute {
        /// Tab IDs (optional when --all is used)
        tab_ids: Vec<String>,
        /// Target all audible tabs (or all muted tabs when --unmute is passed)
        #[arg(long)]
        all: bool,
        /// Exclude a tab ID when using --all
        #[arg(long)]
        except: Option<String>,
        /// Unmute instead of muting
        #[arg(long)]
        unmute: bool,
    },

    /// Control media playback on a tab or active media tabs (play|pause|stop|toggle)
    Media {
        /// Playback action
        #[arg(value_parser = ["play", "pause", "stop", "toggle"])]
        action: String,
        /// Optional tab ID (defaults to active media tabs)
        tab_id: Option<String>,
    },

    /// List recent downloads with their local file paths
    Downloads {
        /// Maximum number of entries to return
        #[arg(long, default_value_t = 20)]
        limit: usize,
        /// Optional case-insensitive substring filter on filename, path, or URL
        #[arg(long)]
        query: Option<String>,
    },

    /// Search or add Firefox/Zen bookmarks
    Bookmarks {
        #[command(subcommand)]
        command: BookmarkCommand,
    },

    /// Search browsing history
    History {
        /// Optional substring filter on URL or title
        query: Option<String>,
        /// Maximum number of entries to return
        #[arg(long, default_value_t = 25)]
        limit: usize,
    },

    /// List recently closed tabs
    Closed {
        /// Maximum number of closed tabs to show
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },

    /// Reopen recently closed tabs
    Reopen {
        /// Number of most recently closed tabs to reopen
        #[arg(long, default_value_t = 1)]
        count: usize,
        /// Specific 0-based index from `zenctl closed`
        #[arg(long)]
        index: Option<usize>,
    },

    /// Capture a PNG screenshot of a loaded tab
    Screenshot {
        /// Optional tab ID (defaults to active tab)
        tab_id: Option<String>,
        /// Output PNG file path
        #[arg(long)]
        out: String,
        /// Render scale (0.25 to 2.0)
        #[arg(long, default_value_t = 1.0)]
        scale: f64,
    },

    /// List Multi-Account Containers
    Containers,

    /// Create a Multi-Account Container
    ContainerCreate {
        /// Container name
        name: String,
        /// Container color (blue, turquoise, green, yellow, orange, red, pink, purple, toolbar)
        #[arg(long, default_value = "blue")]
        color: String,
        /// Container icon (fingerprint, briefcase, dollar, cart, circle, gift, vacation, food, fruit, pet, tree, chill)
        #[arg(long, default_value = "circle")]
        icon: String,
    },

    /// Query or toggle Zen Compact Mode (on|off|toggle)
    Compact {
        /// Optional mode ("on", "off", or "toggle"; omit to query current state)
        #[arg(value_parser = ["on", "off", "toggle"])]
        mode: Option<String>,
    },

    /// Export tabs as a Markdown list grouped by workspace and folder
    ExportMd {
        /// Filter to a specific workspace
        #[arg(long)]
        ws: Option<String>,
        /// Filter to a specific folder
        #[arg(long)]
        folder: Option<String>,
        /// Optional output file path (prints to stdout if omitted)
        #[arg(long)]
        out: Option<String>,
    },

    /// List all Zen tab folders (shortcut for `zenctl folder list`)
    Folders {
        /// Filter to a specific workspace
        #[arg(long)]
        ws: Option<String>,
    },

    /// Manage Zen tab folders (create, add/remove tabs, rename, icon, move, collapse/expand, unload, delete)
    Folder {
        #[command(subcommand)]
        command: FolderCommand,
    },

    /// Save, list, or restore session snapshots (non-destructive undo)
    Snapshot {
        #[command(subcommand)]
        command: SnapshotCommand,
    },

    /// Save, list, switch, or delete named project sessions
    Session {
        #[command(subcommand)]
        command: SessionCommand,
    },

    /// Interact with the DOM of a loaded HTTP(S) tab (inspect, click, type, wait, scroll, press)
    Page {
        #[command(subcommand)]
        command: PageCommand,
    },

    /// Execute arbitrary async-capable JavaScript in Zen's privileged chrome context
    Eval {
        /// JavaScript body (`win`, `gBrowser`, `gZenWorkspaces`, `gZenFolders`, `Services`, and helpers are in scope)
        js: String,
        /// Optional JSON arguments passed to the script as `arguments[0]`, `arguments[1]`, ...
        #[arg(long = "arg")]
        args: Vec<String>,
    },

    /// Run as a WebExtensions Native Messaging host (invoked automatically by Zen Browser)
    NativeHost,

    /// Run as a stdio MCP (Model Context Protocol) server exposing Zen tools
    Mcp {
        /// Expose the privileged `zen_eval` tool (disabled by default for security)
        #[arg(long)]
        allow_eval: bool,
    },

    /// Watch a loaded HTTP(S) tab for changes to a selector or text
    Watch {
        /// Tab ID (from `zenctl tabs`)
        tab_id: String,
        /// Optional CSS selector to monitor (defaults to body text)
        #[arg(long)]
        selector: Option<String>,
        /// Optional case-insensitive text substring to match
        #[arg(long)]
        text: Option<String>,
        /// Polling interval in seconds
        #[arg(long, default_value_t = 5)]
        interval: u64,
        /// Maximum watch duration in seconds (0 = unlimited)
        #[arg(long, default_value_t = 0)]
        timeout: u64,
        /// Exit after the first detected change
        #[arg(long)]
        once: bool,
        /// Send a desktop notification on change (best-effort via notify-send)
        #[arg(long)]
        notify: bool,
    },

    /// Unload (discard) non-pinned stale tabs not accessed for a given duration
    Sleep {
        /// Minimum idle duration (e.g. 30m, 6h, 2d, 1w)
        #[arg(long, default_value = "24h")]
        stale: String,
        /// Restrict to a specific workspace
        #[arg(long)]
        ws: Option<String>,
        /// Preview tabs that would be unloaded without discarding them
        #[arg(long)]
        dry_run: bool,
    },

    /// Manage automatic tab routing rules (~/.config/zenctl/rules.json)
    Rules {
        #[command(subcommand)]
        command: RuleCommand,
    },

    /// Apply automatic routing rules to unpinned tabs
    Tidy {
        /// Restrict tidying to a specific workspace
        #[arg(long)]
        ws: Option<String>,
        /// Preview planned moves without modifying tabs
        #[arg(long)]
        dry_run: bool,
    },

    /// Export a workspace (folders, tabs, split views) to a portable JSON file
    WsExport {
        /// Workspace UUID, name, or unique substring (defaults to active workspace)
        #[arg(long)]
        ws: Option<String>,
        /// Output JSON path (or "-" for stdout)
        #[arg(long)]
        out: String,
    },

    /// Import a portable workspace JSON file into a new workspace
    WsImport {
        /// Input JSON file path
        file: String,
        /// Optional override name for the created workspace
        #[arg(long)]
        name: Option<String>,
    },

    /// List declarative workflows (~/.config/zenctl/workflows/*.json)
    Workflows,

    /// Run a declarative workflow file or name without AI tokens
    Run {
        /// Workflow name (from `zenctl workflows`) or path to a JSON file
        workflow: String,
        /// Optional starting tab ID
        #[arg(long)]
        tab: Option<String>,
        /// Template variable `KEY=VALUE` (can be repeated)
        #[arg(long = "var")]
        var: Vec<String>,
    },

    /// Inspect or clear the local AI action audit log (~/.local/share/zenctl/audit.jsonl)
    Logs {
        /// Maximum number of recent entries to display
        #[arg(long, default_value_t = 50)]
        limit: usize,
        /// Filter entries by tool name substring
        #[arg(long)]
        tool: Option<String>,
        /// Clear the audit log file
        #[arg(long)]
        clear: bool,
    },

    /// Update zenctl binary in-place from the latest GitHub Release
    SelfUpdate {
        /// Only check whether a newer version is available
        #[arg(long)]
        check: bool,
        /// Reinstall even if already on the latest version
        #[arg(long)]
        force: bool,
        /// GitHub repository in owner/name format
        #[arg(long, default_value = "flastar-fr/zenctl")]
        repo: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum RuleCommand {
    /// List configured routing rules
    List,
    /// Add a routing rule (URL pattern -> workspace and optional folder)
    Add {
        /// URL substring or glob pattern (e.g. "*github.com*")
        pattern: String,
        /// Destination workspace (UUID, name, or substring)
        #[arg(long)]
        ws: String,
        /// Optional destination folder name
        #[arg(long)]
        folder: Option<String>,
    },
    /// Remove a routing rule by ID (e.g. rule-1) or exact pattern
    Remove {
        /// Rule ID or pattern
        id_or_pattern: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum BookmarkCommand {
    /// Search bookmarks by title or URL (lists recent/all if query is omitted)
    Search {
        /// Optional substring filter on title or URL
        query: Option<String>,
        /// Maximum number of bookmarks to return
        #[arg(long, default_value_t = 30)]
        limit: usize,
    },

    /// Add a bookmark
    Add {
        /// HTTP(S) URL to bookmark
        url: String,
        /// Optional bookmark title (defaults to URL)
        #[arg(long)]
        title: Option<String>,
        /// Optional bookmark folder title (created if missing; defaults to Other Bookmarks)
        #[arg(long)]
        folder: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum FolderCommand {
    /// List all folders across workspaces
    List {
        /// Filter to a specific workspace
        #[arg(long)]
        ws: Option<String>,
    },

    /// Create a new folder (or subfolder with --parent)
    Create {
        /// Folder label
        name: String,
        /// Optional tab IDs to include in the new folder (they will be pinned)
        tab_ids: Vec<String>,
        /// Target workspace (defaults to parent folder's workspace or active workspace)
        #[arg(long)]
        ws: Option<String>,
        /// Parent folder (ID, name, or unique substring) to create a subfolder inside
        #[arg(long)]
        parent: Option<String>,
        /// Custom icon: emoji/glyph (rendered as SVG) or URL (http/https/chrome/data/moz-)
        #[arg(long)]
        icon: Option<String>,
        /// Create the folder collapsed
        #[arg(long)]
        collapsed: bool,
    },

    /// Add one or more tabs into an existing folder (moves to folder's workspace and pins them)
    Add {
        /// Target folder (ID, name, or unique substring)
        folder: String,
        /// Tab IDs to add
        #[arg(required = true)]
        tab_ids: Vec<String>,
    },

    /// Remove one or more tabs from their folder (ungroup)
    Remove {
        /// Tab IDs to remove from their folder
        #[arg(required = true)]
        tab_ids: Vec<String>,
        /// Also unpin the tabs after removing them from the folder
        #[arg(long)]
        unpin: bool,
    },

    /// Rename a folder
    Rename {
        /// Folder (ID, name, or unique substring)
        folder: String,
        /// New label for the folder
        new_name: String,
    },

    /// Set or clear a folder's custom icon
    Icon {
        /// Folder (ID, name, or unique substring)
        folder: String,
        /// Emoji/glyph or icon URL (omit when using --clear)
        icon: Option<String>,
        /// Clear the custom icon
        #[arg(long)]
        clear: bool,
    },

    /// Move a folder and its tabs to another workspace
    Move {
        /// Folder (ID, name, or unique substring)
        folder: String,
        /// Destination workspace (UUID, name, or unique substring)
        #[arg(long)]
        to: String,
    },

    /// Collapse a folder (or all folders in the active workspace with --all)
    Collapse {
        /// Folder (ID, name, or unique substring). Required unless --all is set.
        folder: Option<String>,
        /// Collapse all folders in the active workspace
        #[arg(long)]
        all: bool,
    },

    /// Expand a folder (or all folders in the active workspace with --all)
    Expand {
        /// Folder (ID, name, or unique substring). Required unless --all is set.
        folder: Option<String>,
        /// Expand all folders in the active workspace
        #[arg(long)]
        all: bool,
    },

    /// Unload (discard) all tabs inside a folder and collapse it
    Unload {
        /// Folder (ID, name, or unique substring)
        folder: String,
    },

    /// Delete a folder (closes its tabs unless --keep-tabs is specified)
    Delete {
        /// Folder (ID, name, or unique substring)
        folder: String,
        /// Unpack tabs out of the folder instead of closing them
        #[arg(long)]
        keep_tabs: bool,
    },

    /// Export a Zen folder's tabs as a Firefox/Zen bookmark folder
    ExportBookmarks {
        /// Folder (ID, name, or unique substring)
        folder: String,
        /// Optional parent bookmark folder title (defaults to Other Bookmarks)
        #[arg(long)]
        parent_title: Option<String>,
    },

    /// Import a bookmark folder into a new Zen tab folder
    ImportBookmarks {
        /// Bookmark folder title (exact or unique substring)
        bookmark_folder: String,
        /// Target workspace (defaults to active workspace)
        #[arg(long)]
        ws: Option<String>,
        /// Override name for the created Zen folder
        #[arg(long)]
        name: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum SessionCommand {
    /// Save current workspaces, folders, and tabs as a named session
    Save {
        /// Session name (e.g. "work", "music", "research")
        name: String,
    },
    /// List saved named sessions
    List,
    /// Show details of a named session
    Show {
        /// Session name
        name: String,
    },
    /// Switch to a named session (saves a safety snapshot, closes unpinned tabs in active workspace unless --keep-current, and restores session tabs)
    Switch {
        /// Session name
        name: String,
        /// Keep currently open tabs instead of closing unpinned tabs in the active workspace
        #[arg(long)]
        keep_current: bool,
    },
    /// Delete a saved named session
    Delete {
        /// Session name
        name: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum SnapshotCommand {
    /// Save a snapshot of all workspaces, folders, and tabs
    Save {
        /// Optional snapshot name (defaults to snap-<timestamp>)
        name: Option<String>,
    },
    /// List saved snapshots
    List,
    /// Show details of a saved snapshot
    Show {
        /// Snapshot name
        name: String,
    },
    /// Restore tabs/folders from a snapshot that are not currently open
    Restore {
        /// Snapshot name
        name: String,
        /// Restrict restoration to a specific workspace
        #[arg(long)]
        ws: Option<String>,
    },
    /// Delete a saved snapshot
    Delete {
        /// Snapshot name
        name: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum PageCommand {
    /// List visible interactive elements (buttons, links, inputs, Shadow DOM) with numeric refs
    Inspect {
        /// Tab ID (from `zenctl tabs`)
        tab_id: String,
        /// Case-insensitive substring filter on element text, label, role, or href
        #[arg(long)]
        filter: Option<String>,
        /// Maximum number of elements to return
        #[arg(long, default_value_t = 80)]
        limit: usize,
    },

    /// Click an element by numeric ref (from `inspect`) or CSS selector
    Click {
        /// Tab ID (from `zenctl tabs`)
        tab_id: String,
        /// Element reference (e.g. "1", "[1]", "@1") or CSS selector
        target: String,
    },

    /// Type text into an input, textarea, or contenteditable element
    Type {
        /// Tab ID (from `zenctl tabs`)
        tab_id: String,
        /// Element reference (e.g. "1", "[1]", "@1") or CSS selector
        target: String,
        /// Text to enter
        text: String,
        /// Clear existing text before typing
        #[arg(long)]
        clear: bool,
        /// Press Enter after typing
        #[arg(long)]
        enter: bool,
    },

    /// Wait until text, a CSS selector, or URL condition matches in the page DOM
    Wait {
        /// Tab ID (from `zenctl tabs`)
        tab_id: String,
        /// Case-insensitive text substring to wait for
        #[arg(long)]
        text: Option<String>,
        /// CSS selector to wait for (traverses Shadow DOM)
        #[arg(long)]
        selector: Option<String>,
        /// Wait for the selector/text to disappear instead of appear
        #[arg(long)]
        hidden: bool,
        /// Case-insensitive substring expected in the tab URL
        #[arg(long)]
        url_contains: Option<String>,
        /// Maximum seconds to wait
        #[arg(long, default_value_t = 10)]
        timeout: u64,
    },

    /// Fill multiple form fields in a single batch call
    Fill {
        /// Tab ID (from `zenctl tabs`)
        tab_id: String,
        /// JSON object (`{"#email":"a@b.com"}`) or array (`[{"target":"#email","value":"a@b.com"}]`)
        #[arg(long = "fields")]
        fields_json: Option<String>,
        /// Individual `TARGET=VALUE` pair (can be repeated)
        #[arg(long = "field")]
        field: Vec<String>,
        /// Keep existing values instead of clearing before typing
        #[arg(long)]
        append: bool,
        /// Press Enter on the last filled field
        #[arg(long)]
        submit: bool,
    },

    /// Capture and inspect JS console messages (errors, warnings, logs) on a tab
    Console {
        /// Tab ID (from `zenctl tabs`)
        tab_id: String,
        /// Level filter (all|error|warn|log)
        #[arg(long, default_value = "all", value_parser = ["all", "error", "warn", "log"])]
        level: String,
        /// Clear captured console entries after reading
        #[arg(long)]
        clear: bool,
        /// Maximum entries to return
        #[arg(long, default_value_t = 50)]
        limit: usize,
    },

    /// Capture and inspect XHR/fetch/resource network activity on a tab
    Network {
        /// Tab ID (from `zenctl tabs`)
        tab_id: String,
        /// Only return failed requests (status >= 400 or network error)
        #[arg(long)]
        failed_only: bool,
        /// Clear captured network entries after reading
        #[arg(long)]
        clear: bool,
        /// Maximum entries to return
        #[arg(long, default_value_t = 50)]
        limit: usize,
    },

    /// Scroll the page (up|down|top|bottom) or scroll an element into view
    Scroll {
        /// Tab ID (from `zenctl tabs`)
        tab_id: String,
        /// Direction ("up", "down", "top", "bottom") or element ref/CSS selector
        target: String,
    },

    /// Press a keyboard key on the currently focused element (e.g. Enter, Escape, Space, Tab)
    Press {
        /// Tab ID (from `zenctl tabs`)
        tab_id: String,
        /// Key name (e.g. Enter, Escape, Space, Tab, ArrowDown, a)
        key: String,
    },

    /// Upload one or more local files to an <input type="file"> or drag-and-drop zone
    Upload {
        /// Tab ID (from `zenctl tabs`)
        tab_id: String,
        /// Element reference (e.g. "1", "[1]", "@1") or CSS selector
        target: String,
        /// One or more local file paths to upload
        #[arg(required = true)]
        files: Vec<String>,
    },

    /// Navigate an existing tab to a new HTTP(S) URL (without switching active tab)
    Navigate {
        /// Tab ID (from `zenctl tabs`)
        tab_id: String,
        /// Destination HTTP(S) URL
        url: String,
    },

    /// Go back in tab history
    Back {
        /// Tab ID (from `zenctl tabs`)
        tab_id: String,
    },

    /// Go forward in tab history
    Forward {
        /// Tab ID (from `zenctl tabs`)
        tab_id: String,
    },

    /// Select an option in a <select> element by value, label, or unique substring
    Select {
        /// Tab ID (from `zenctl tabs`)
        tab_id: String,
        /// Element reference (e.g. "1", "[1]", "@1") or CSS selector
        target: String,
        /// Option value, exact label, or unique case-insensitive substring
        option: String,
    },

    /// Extract structured links, tables, or selector text from a loaded tab
    Extract {
        /// Tab ID (from `zenctl tabs`)
        tab_id: String,
        /// CSS selector to extract text/HTML summary from
        #[arg(long)]
        selector: Option<String>,
        /// Extract links (text + href)
        #[arg(long)]
        links: bool,
        /// Extract tables (rows of cells)
        #[arg(long)]
        tables: bool,
        /// Maximum number of items to return
        #[arg(long, default_value_t = 50)]
        limit: usize,
    },

    /// Inspect or clear localStorage/sessionStorage on a loaded HTTP(S) tab
    Storage {
        /// Tab ID (from `zenctl tabs`)
        tab_id: String,
        /// Storage kind ("local", "session", or "all")
        #[arg(long, default_value = "local", value_parser = ["local", "session", "all"])]
        kind: String,
        /// Case-insensitive substring filter on key or value
        #[arg(long)]
        filter: Option<String>,
        /// Remove a specific key from the selected storage
        #[arg(long)]
        remove: Option<String>,
        /// Clear all keys from the selected storage
        #[arg(long)]
        clear: bool,
        /// Maximum number of entries to return
        #[arg(long, default_value_t = 50)]
        limit: usize,
    },

    /// Capture a PNG screenshot of a loaded HTTP(S) tab or a specific CSS/ref element
    Screenshot {
        /// Tab ID (from `zenctl tabs`)
        tab_id: String,
        /// Optional element ref or CSS selector to crop the screenshot to
        #[arg(long)]
        selector: Option<String>,
        /// Output PNG file path
        #[arg(long)]
        out: String,
        /// Render scale (0.25 to 2.0)
        #[arg(long, default_value_t = 1.0)]
        scale: f64,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_global_json_before_or_after_subcommand() {
        let a = Cli::try_parse_from(["zenctl", "--json", "tabs", "--ws", "Space"]).unwrap();
        assert!(a.json);
        assert!(matches!(a.command, Command::Tabs { .. }));

        let b = Cli::try_parse_from(["zenctl", "tabs", "--ws", "Space", "--json"]).unwrap();
        assert!(b.json);
        assert!(matches!(b.command, Command::Tabs { .. }));
    }

    #[test]
    fn parses_folder_create_with_options() {
        let cli = Cli::try_parse_from([
            "zenctl",
            "folder",
            "create",
            "Research",
            "id-1",
            "id-2",
            "--ws",
            "Space",
            "--icon",
            "🧪",
            "--collapsed",
        ])
        .unwrap();
        match cli.command {
            Command::Folder {
                command:
                    FolderCommand::Create {
                        name,
                        tab_ids,
                        ws,
                        icon,
                        collapsed,
                        ..
                    },
            } => {
                assert_eq!(name, "Research");
                assert_eq!(tab_ids, vec!["id-1", "id-2"]);
                assert_eq!(ws.as_deref(), Some("Space"));
                assert_eq!(icon.as_deref(), Some("🧪"));
                assert!(collapsed);
            }
            _ => panic!("unexpected command variant"),
        }
    }

    #[test]
    fn parses_close_with_match_and_dry_run() {
        let cli = Cli::try_parse_from(["zenctl", "close", "--match", "youtube", "--dry-run"]).unwrap();
        match cli.command {
            Command::Close {
                tab_ids,
                match_str,
                dry_run,
                ..
            } => {
                assert!(tab_ids.is_empty());
                assert_eq!(match_str.as_deref(), Some("youtube"));
                assert!(dry_run);
            }
            _ => panic!("unexpected command variant"),
        }
    }

    #[test]
    fn parses_eval_with_json_args() {
        let cli = Cli::try_parse_from([
            "zenctl",
            "eval",
            "return arguments[0] + 1;",
            "--arg",
            "41",
        ])
        .unwrap();
        match cli.command {
            Command::Eval { js, args } => {
                assert_eq!(js, "return arguments[0] + 1;");
                assert_eq!(args, vec!["41"]);
            }
            _ => panic!("unexpected command variant"),
        }
    }

    #[test]
    fn parses_page_subcommands() {
        let inspect = Cli::try_parse_from([
            "zenctl", "--json", "page", "inspect", "tab-1", "--filter", "Save", "--limit", "25",
        ])
        .unwrap();
        assert!(inspect.json);
        assert!(matches!(
            inspect.command,
            Command::Page {
                command: PageCommand::Inspect {
                    ref tab_id,
                    filter: Some(ref f),
                    limit: 25
                }
            } if tab_id == "tab-1" && f == "Save"
        ));

        let click = Cli::try_parse_from(["zenctl", "page", "click", "tab-1", "3"]).unwrap();
        assert!(matches!(
            click.command,
            Command::Page {
                command: PageCommand::Click { ref tab_id, ref target }
            } if tab_id == "tab-1" && target == "3"
        ));

        let typed = Cli::try_parse_from([
            "zenctl", "page", "type", "tab-1", "@2", "hello", "--clear", "--enter",
        ])
        .unwrap();
        assert!(matches!(
            typed.command,
            Command::Page {
                command: PageCommand::Type {
                    ref tab_id,
                    ref target,
                    ref text,
                    clear: true,
                    enter: true
                }
            } if tab_id == "tab-1" && target == "@2" && text == "hello"
        ));

        let wait = Cli::try_parse_from([
            "zenctl", "page", "wait", "tab-1", "--text", "Saved", "--timeout", "15",
        ])
        .unwrap();
        assert!(matches!(
            wait.command,
            Command::Page {
                command: PageCommand::Wait {
                    ref tab_id,
                    text: Some(ref t),
                    selector: None,
                    timeout: 15,
                    ..
                }
            } if tab_id == "tab-1" && t == "Saved"
        ));

        let scroll = Cli::try_parse_from(["zenctl", "page", "scroll", "tab-1", "down"]).unwrap();
        assert!(matches!(
            scroll.command,
            Command::Page {
                command: PageCommand::Scroll { ref tab_id, ref target }
            } if tab_id == "tab-1" && target == "down"
        ));

        let press = Cli::try_parse_from(["zenctl", "page", "press", "tab-1", "Escape"]).unwrap();
        assert!(matches!(
            press.command,
            Command::Page {
                command: PageCommand::Press { ref tab_id, ref key }
            } if tab_id == "tab-1" && key == "Escape"
        ));

        let upload = Cli::try_parse_from([
            "zenctl",
            "page",
            "upload",
            "tab-1",
            "input[type=file]",
            "/tmp/a.png",
            "/tmp/b.pdf",
        ])
        .unwrap();
        assert!(matches!(
            upload.command,
            Command::Page {
                command: PageCommand::Upload {
                    ref tab_id,
                    ref target,
                    ref files
                }
            } if tab_id == "tab-1" && target == "input[type=file]" && files == &vec!["/tmp/a.png", "/tmp/b.pdf"]
        ));

        let nav = Cli::try_parse_from([
            "zenctl", "page", "navigate", "tab-1", "https://example.com",
        ])
        .unwrap();
        assert!(matches!(
            nav.command,
            Command::Page {
                command: PageCommand::Navigate { ref tab_id, ref url }
            } if tab_id == "tab-1" && url == "https://example.com"
        ));

        let back = Cli::try_parse_from(["zenctl", "page", "back", "tab-1"]).unwrap();
        assert!(matches!(
            back.command,
            Command::Page {
                command: PageCommand::Back { ref tab_id }
            } if tab_id == "tab-1"
        ));

        let fwd = Cli::try_parse_from(["zenctl", "page", "forward", "tab-1"]).unwrap();
        assert!(matches!(
            fwd.command,
            Command::Page {
                command: PageCommand::Forward { ref tab_id }
            } if tab_id == "tab-1"
        ));

        let sel = Cli::try_parse_from(["zenctl", "page", "select", "tab-1", "3", "France"]).unwrap();
        assert!(matches!(
            sel.command,
            Command::Page {
                command: PageCommand::Select { ref tab_id, ref target, ref option }
            } if tab_id == "tab-1" && target == "3" && option == "France"
        ));

        let ext = Cli::try_parse_from([
            "zenctl", "page", "extract", "tab-1", "--links", "--limit", "20",
        ])
        .unwrap();
        assert!(matches!(
            ext.command,
            Command::Page {
                command: PageCommand::Extract { ref tab_id, links: true, tables: false, limit: 20, .. }
            } if tab_id == "tab-1"
        ));

        let dl = Cli::try_parse_from(["zenctl", "downloads", "--limit", "5", "--query", "pdf"]).unwrap();
        assert!(matches!(
            dl.command,
            Command::Downloads { limit: 5, query: Some(ref q) } if q == "pdf"
        ));

        let bm = Cli::try_parse_from(["zenctl", "bookmarks", "search", "rust", "--limit", "10"]).unwrap();
        assert!(matches!(
            bm.command,
            Command::Bookmarks {
                command: BookmarkCommand::Search { query: Some(ref q), limit: 10 }
            } if q == "rust"
        ));

        let shot = Cli::try_parse_from([
            "zenctl", "page", "screenshot", "tab-1", "--selector", "#main", "--out", "/tmp/a.png", "--scale", "1.5",
        ])
        .unwrap();
        assert!(matches!(
            shot.command,
            Command::Page {
                command: PageCommand::Screenshot { ref tab_id, selector: Some(ref s), ref out, scale }
            } if tab_id == "tab-1" && s == "#main" && out == "/tmp/a.png" && (scale - 1.5).abs() < 0.01
        ));

        let sess = Cli::try_parse_from(["zenctl", "session", "switch", "music", "--keep-current"]).unwrap();
        assert!(matches!(
            sess.command,
            Command::Session {
                command: SessionCommand::Switch { ref name, keep_current: true }
            } if name == "music"
        ));

        let launch_clean = Cli::try_parse_from(["zenctl", "launch", "--no-marionette"]).unwrap();
        assert!(matches!(
            launch_clean.command,
            Command::Launch { no_marionette: true, bin: None, wait: None }
        ));

        let restart_clean = Cli::try_parse_from(["zenctl", "restart", "--no-marionette", "--wait", "10"]).unwrap();
        assert!(matches!(
            restart_clean.command,
            Command::Restart { no_marionette: true, marionette: false, bin: None, wait: 10 }
        ));

        let restart_mar = Cli::try_parse_from(["zenctl", "restart", "--marionette"]).unwrap();
        assert!(matches!(
            restart_mar.command,
            Command::Restart { no_marionette: false, marionette: true, bin: None, wait: 15 }
        ));

        assert!(Cli::try_parse_from(["zenctl", "restart", "--marionette", "--no-marionette"]).is_err());
    }
}
