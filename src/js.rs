/// Shared JavaScript helper functions injected into Zen Browser's chrome context.
pub const JS_HELPERS: &str = r#"
function getBrowserWindows() {
  const wins = [];
  const e = Services.wm.getEnumerator("navigator:browser");
  while (e.hasMoreElements()) {
    wins.push(e.getNext());
  }
  return wins;
}

function getMainWindow() {
  const w = Services.wm.getMostRecentWindow("navigator:browser");
  if (!w) throw new Error("No navigator:browser window found.");
  return w;
}

function getWorkspaces(win) {
  const ws = win.gZenWorkspaces;
  if (!ws || typeof ws.getWorkspaces !== "function") return [];
  return ws.getWorkspaces() || [];
}

function resolveWorkspace(win, query) {
  const list = getWorkspaces(win);
  if (!list.length) {
    throw new Error("No Zen workspaces found in this window.");
  }
  const q = String(query || "").trim();
  if (!q) throw new Error("Empty workspace identifier.");
  const qLower = q.toLowerCase();

  let match = list.find(w => w.uuid === q);
  if (match) return match;

  const exactName = list.filter(w => String(w.name || "").toLowerCase() === qLower);
  if (exactName.length === 1) return exactName[0];
  if (exactName.length > 1) {
    throw new Error(
      `Ambiguous workspace name "${q}": matches ${exactName.map(w => w.uuid).join(", ")}`
    );
  }

  const partial = list.filter(w => String(w.name || "").toLowerCase().includes(qLower));
  if (partial.length === 1) return partial[0];
  if (partial.length > 1) {
    throw new Error(
      `Ambiguous workspace "${q}": matches ${partial.map(w => `${w.name} (${w.uuid})`).join(", ")}`
    );
  }
  throw new Error(
    `Workspace not found: "${q}". Available: ${list.map(w => w.name || w.uuid).join(", ")}`
  );
}

function getWindowTabs(win) {
  const raw = win.gZenWorkspaces?.allStoredTabs;
  if (raw && raw.length) return [...raw];
  return [...win.gBrowser.tabs];
}

function getWindowFolders(win) {
  return [...win.document.querySelectorAll("zen-folder")];
}

function getTabFolder(tab) {
  if (!tab) return null;
  if (tab.group?.isZenFolder) return tab.group;
  if (tab.group?.group?.isZenFolder) return tab.group.group;
  return null;
}

function makeWsNameMap(win) {
  const map = new Map();
  for (const ws of getWorkspaces(win)) {
    map.set(ws.uuid, ws.name || ws.uuid);
  }
  return map;
}

function resolveFolder(win, query, wsId = null) {
  const all = getWindowFolders(win);
  const candidates = wsId
    ? all.filter(f => (f.getAttribute("zen-workspace-id") || null) === wsId)
    : all;

  if (!candidates.length) {
    throw new Error(wsId ? `No folders found in workspace ${wsId}.` : "No Zen folders found.");
  }

  const q = String(query || "").trim();
  if (!q) throw new Error("Empty folder identifier.");
  const qLower = q.toLowerCase();

  let exactId = candidates.find(f => f.id === q);
  if (exactId) return exactId;

  const exactLabel = candidates.filter(f => String(f.label || "").toLowerCase() === qLower);
  if (exactLabel.length === 1) return exactLabel[0];
  if (exactLabel.length > 1) {
    throw new Error(
      `Ambiguous folder name "${q}": matches ${exactLabel.map(f => f.id).join(", ")}`
    );
  }

  const partial = candidates.filter(f => String(f.label || "").toLowerCase().includes(qLower));
  if (partial.length === 1) return partial[0];
  if (partial.length > 1) {
    throw new Error(
      `Ambiguous folder "${q}": matches ${partial.map(f => `${f.label} (${f.id})`).join(", ")}`
    );
  }

  throw new Error(
    `Folder not found: "${q}". Available: ${candidates.map(f => f.label || f.id).join(", ")}`
  );
}

function findFolderByIdOrQuery(query, wsId = null) {
  const wins = getBrowserWindows();
  const q = String(query || "").trim();
  if (!q) throw new Error("Empty folder identifier.");

  for (let i = 0; i < wins.length; i++) {
    const win = wins[i];
    const candidates = wsId
      ? getWindowFolders(win).filter(f => (f.getAttribute("zen-workspace-id") || null) === wsId)
      : getWindowFolders(win);
    const exactId = candidates.find(f => f.id === q);
    if (exactId) return { win, windowIndex: i, folder: exactId };
  }

  const qLower = q.toLowerCase();
  const exactMatches = [];
  const partialMatches = [];
  for (let i = 0; i < wins.length; i++) {
    const win = wins[i];
    const candidates = wsId
      ? getWindowFolders(win).filter(f => (f.getAttribute("zen-workspace-id") || null) === wsId)
      : getWindowFolders(win);
    for (const f of candidates) {
      const label = String(f.label || "").toLowerCase();
      if (label === qLower) exactMatches.push({ win, windowIndex: i, folder: f });
      else if (label.includes(qLower)) partialMatches.push({ win, windowIndex: i, folder: f });
    }
  }

  if (exactMatches.length === 1) return exactMatches[0];
  if (exactMatches.length > 1) {
    throw new Error(
      `Ambiguous folder name "${q}": matches ${exactMatches.map(m => m.folder.id).join(", ")}`
    );
  }
  if (partialMatches.length === 1) return partialMatches[0];
  if (partialMatches.length > 1) {
    throw new Error(
      `Ambiguous folder "${q}": matches ${partialMatches.map(m => `${m.folder.label} (${m.folder.id})`).join(", ")}`
    );
  }

  const available = wins.flatMap(w => getWindowFolders(w).map(f => f.label || f.id));
  throw new Error(
    `Folder not found: "${q}". Available: ${available.length ? available.join(", ") : "(none)"}`
  );
}

function serializeTab(tab, windowIndex, wsNameMap) {
  const wsId = tab.getAttribute("zen-workspace-id") || null;
  const folder = getTabFolder(tab);
  let url = "";
  try {
    url = tab.linkedBrowser?.currentURI?.spec || "";
  } catch (_) {}
  return {
    id: tab.id || tab.linkedPanel || "",
    linkedPanel: tab.linkedPanel || null,
    windowIndex,
    workspaceId: wsId,
    workspaceName: wsId ? (wsNameMap.get(wsId) || null) : null,
    folderId: folder ? (folder.id || null) : null,
    folderName: folder ? (folder.label || null) : null,
    title: tab.label || "",
    url,
    active: !!tab.selected,
    pinned: !!tab.pinned,
    essential: tab.getAttribute("zen-essential") === "true",
    unloaded: tab.hasAttribute("pending"),
    audible: tab.hasAttribute("soundplaying"),
  };
}

function isRealTab(el) {
  if (!el) return false;
  if (el.tagName !== "tab") return false;
  if (el.closing) return false;
  if (el.hasAttribute("zen-empty-tab")) return false;
  return true;
}

function serializeFolder(folder, windowIndex, wsNameMap) {
  const wsId = folder.getAttribute("zen-workspace-id") || null;
  const parentFolder = folder.group?.isZenFolder ? folder.group : null;
  const directItems = Array.isArray(folder.allItems) ? folder.allItems : [];
  let tabCount = 0;
  let subfolderCount = 0;
  for (const item of directItems) {
    if (item?.isZenFolder) {
      subfolderCount += 1;
    } else if (isRealTab(item)) {
      tabCount += 1;
    } else if (item?.hasAttribute?.("split-view-group")) {
      for (const sub of item.tabs || []) {
        if (isRealTab(sub)) tabCount += 1;
      }
    }
  }
  const totalTabCount = (folder.tabs || []).filter(isRealTab).length;
  return {
    id: folder.id || "",
    name: folder.label || "",
    windowIndex,
    workspaceId: wsId,
    workspaceName: wsId ? (wsNameMap.get(wsId) || null) : null,
    parentFolderId: parentFolder ? (parentFolder.id || null) : null,
    collapsed: !!folder.collapsed,
    icon: folder.iconURL || null,
    tabCount,
    totalTabCount,
    subfolderCount,
  };
}

function listAllTabs(filterWsId = null, filterFolderId = null) {
  const wins = getBrowserWindows();
  const out = [];
  for (let i = 0; i < wins.length; i++) {
    const win = wins[i];
    const wsNameMap = makeWsNameMap(win);
    for (const tab of getWindowTabs(win)) {
      if (tab.hasAttribute("zen-empty-tab") || tab.closing) continue;
      const wsId = tab.getAttribute("zen-workspace-id") || null;
      if (filterWsId !== null && wsId !== filterWsId) continue;
      if (filterFolderId !== null) {
        const folder = getTabFolder(tab);
        if (!folder || folder.id !== filterFolderId) continue;
      }
      out.push(serializeTab(tab, i, wsNameMap));
    }
  }
  return out;
}

function findTabById(tabId) {
  const wins = getBrowserWindows();
  for (let i = 0; i < wins.length; i++) {
    const win = wins[i];
    for (const tab of getWindowTabs(win)) {
      if (tab.closing) continue;
      if (tab.id === tabId || (tab.linkedPanel && tab.linkedPanel === tabId)) {
        return { win, windowIndex: i, tab };
      }
    }
  }
  return null;
}

function tabBelongsToFolderRecursive(tab, folderId) {
  let cur = getTabFolder(tab);
  while (cur) {
    if (cur.id === folderId) return true;
    cur = cur.group?.isZenFolder ? cur.group : null;
  }
  return false;
}
"#;

/// Convert a user-supplied folder icon string into an href suitable for
/// `gZenFolders.setFolderUserIcon(folder, href)`.
///
/// - Empty string returns `""` (clears custom icon).
/// - URLs (`http://`, `https://`, `chrome://`, `data:`, `moz-`) are returned as-is.
/// - Any other string (such as an emoji or short glyph) is wrapped in a centered
///   percent-encoded SVG `data:image/svg+xml` URI.
pub fn icon_to_href(icon: &str) -> String {
    let trimmed = icon.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("chrome://")
        || lower.starts_with("data:")
        || lower.starts_with("moz-")
    {
        return trimmed.to_string();
    }

    let escaped = trimmed
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;");

    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><text x="50%" y="54%" dominant-baseline="middle" text-anchor="middle" font-size="48">{escaped}</text></svg>"#
    );
    format!("data:image/svg+xml;charset=utf-8,{}", percent_encode(&svg))
}

/// Validate that a URL is safe to open as a browser tab (`http://`, `https://`,
/// `about:blank`, or `about:newtab` only). Rejects privileged schemes such as
/// `file://`, `chrome://`, `javascript:`, `data:`, and `about:config`.
pub fn validate_open_url(url: &str) -> anyhow::Result<()> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        anyhow::bail!("Refusing to open empty URL");
    }
    if trimmed.bytes().any(|b| b < 0x20 || b == 0x7f) {
        anyhow::bail!("Refusing to open URL containing control characters");
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower == "about:blank"
        || lower == "about:newtab"
    {
        return Ok(());
    }
    anyhow::bail!("Refusing to open disallowed URL scheme: '{trimmed}'")
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for &b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(hex_upper(b >> 4));
            out.push(hex_upper(b & 0x0f));
        }
    }
    out
}

fn hex_upper(nibble: u8) -> char {
    match nibble {
        0..=9 => (b'0' + nibble) as char,
        10..=15 => (b'A' + (nibble - 10)) as char,
        _ => unreachable!(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_icon_returns_empty() {
        assert_eq!(icon_to_href(""), "");
        assert_eq!(icon_to_href("   "), "");
    }

    #[test]
    fn urls_pass_through_unchanged() {
        for url in [
            "https://example.com/icon.png",
            "http://example.com/i.svg",
            "chrome://browser/skin/foo.svg",
            "data:image/svg+xml;base64,AAAA",
            "moz-icon://stock/folder",
        ] {
            assert_eq!(icon_to_href(url), url);
        }
    }

    #[test]
    fn emoji_wraps_in_svg_data_uri() {
        let href = icon_to_href("🧪");
        assert!(href.starts_with("data:image/svg+xml;charset=utf-8,"));
        // UTF-8 encoding of 🧪 is F0 9F A7 AA
        assert!(href.contains("%F0%9F%A7%AA"));
    }

    #[test]
    fn xml_special_chars_are_escaped() {
        let href = icon_to_href("<&>");
        assert!(href.starts_with("data:image/svg+xml;charset=utf-8,"));
        assert!(href.contains("%26lt%3B%26amp%3B%26gt%3B"));
    }

    #[test]
    fn validate_open_url_allows_safe_and_rejects_privileged() {
        assert!(validate_open_url("https://example.com/path?a=1").is_ok());
        assert!(validate_open_url("http://localhost:8080").is_ok());
        assert!(validate_open_url("about:blank").is_ok());
        assert!(validate_open_url("about:newtab").is_ok());

        for bad in [
            "",
            "   ",
            "file:///etc/passwd",
            "chrome://browser/content/browser.xhtml",
            "javascript:alert(1)",
            "data:text/html,<script>alert(1)</script>",
            "about:config",
            "https://example.com/\nfoo",
        ] {
            assert!(validate_open_url(bad).is_err(), "expected error for {bad:?}");
        }
    }
}
