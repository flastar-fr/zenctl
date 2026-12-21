use super::{format_tab_line, print_json, ConnConfig};
use anyhow::{bail, Result};
use serde_json::{json, Value};

pub fn audio(cfg: &ConnConfig) -> Result<()> {
    let data = cfg.run_js(
        r#"
        const wins = getBrowserWindows();
        const out = [];
        for (let i = 0; i < wins.length; i++) {
          const win = wins[i];
          const wsMap = makeWsNameMap(win);
          for (const tab of getWindowTabs(win)) {
            if (tab.hasAttribute("zen-empty-tab") || tab.closing) continue;
            const audible = tab.hasAttribute("soundplaying");
            const muted = !!tab.muted;
            if (!audible && !muted) continue;
            const item = serializeTab(tab, i, wsMap);
            item.muted = muted;
            out.push(item);
          }
        }
        return out;
        "#,
        &[],
    )?;

    if cfg.json {
        return print_json(&data);
    }

    let arr = data.as_array().map(Vec::as_slice).unwrap_or(&[]);
    if arr.is_empty() {
        println!("No audible or muted tabs.");
        return Ok(());
    }
    for tab in arr {
        let muted = tab.get("muted").and_then(Value::as_bool).unwrap_or(false);
        let tag = if muted { "[MUTED]" } else { "[AUDIO]" };
        println!("{tag}  {}", format_tab_line(tab));
    }
    Ok(())
}

pub fn mute(
    cfg: &ConnConfig,
    tab_ids: &[String],
    all: bool,
    except: Option<&str>,
    unmute: bool,
) -> Result<()> {
    if !all && tab_ids.is_empty() {
        bail!("Specify at least one <tab_id> or pass --all.");
    }

    let data = cfg.run_js(
        r#"
        const [tabIds, doAll, exceptId, wantUnmute] = arguments;
        const wantMuted = !wantUnmute;
        const changed = [];
        const notFound = [];

        if (doAll) {
          const wins = getBrowserWindows();
          for (let i = 0; i < wins.length; i++) {
            const win = wins[i];
            const wsMap = makeWsNameMap(win);
            for (const tab of getWindowTabs(win)) {
              if (tab.hasAttribute("zen-empty-tab") || tab.closing) continue;
              const id = tab.id || tab.linkedPanel;
              if (exceptId && (id === exceptId || tab.linkedPanel === exceptId)) continue;
              const isAudible = tab.hasAttribute("soundplaying");
              const isMuted = !!tab.muted;
              const shouldAct = wantMuted ? (isAudible && !isMuted) : isMuted;
              if (!shouldAct) continue;
              tab.toggleMuteAudio();
              const item = serializeTab(tab, i, wsMap);
              item.muted = !!tab.muted;
              changed.push(item);
            }
          }
        } else {
          for (const id of tabIds) {
            const found = findTabById(id);
            if (!found) {
              notFound.push(id);
              continue;
            }
            const { win, windowIndex, tab } = found;
            if (Boolean(tab.muted) !== wantMuted) {
              tab.toggleMuteAudio();
            }
            const item = serializeTab(tab, windowIndex, makeWsNameMap(win));
            item.muted = !!tab.muted;
            changed.push(item);
          }
        }
        return { wantMuted, changed, notFound };
        "#,
        &[json!(tab_ids), json!(all), json!(except), json!(unmute)],
    )?;

    if cfg.json {
        return print_json(&data);
    }

    let verb = if unmute { "Unmuted" } else { "Muted" };
    for tab in data
        .get("changed")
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

pub fn media(cfg: &ConnConfig, action: &str, tab_id: Option<&str>) -> Result<()> {
    let data = cfg.run_js(
        r#"
        const [action, tabId] = arguments;
        const targets = [];
        if (tabId) {
          const f = findTabById(tabId);
          if (!f) throw new Error(`Tab not found: ${tabId}`);
          targets.push(f);
        } else {
          const wins = getBrowserWindows();
          for (let i = 0; i < wins.length; i++) {
            const win = wins[i];
            for (const tab of getWindowTabs(win)) {
              if (tab.hasAttribute("zen-empty-tab") || tab.closing || tab.hasAttribute("pending")) continue;
              const mc = tab.linkedBrowser?.browsingContext?.mediaController;
              if (mc && (mc.isActive || tab.hasAttribute("soundplaying"))) {
                targets.push({ win, windowIndex: i, tab });
              }
            }
          }
        }

        const updated = [];
        for (const { win, windowIndex, tab } of targets) {
          const mc = tab.linkedBrowser?.browsingContext?.mediaController;
          if (!mc) continue;
          if (action === "play") mc.play();
          else if (action === "pause") mc.pause();
          else if (action === "stop") mc.stop();
          else if (action === "toggle") {
            if (mc.isPlaying) mc.pause();
            else mc.play();
          }
          const item = serializeTab(tab, windowIndex, makeWsNameMap(win));
          item.mediaPlaying = !!mc.isPlaying;
          updated.push(item);
        }
        return { action, count: updated.length, tabs: updated };
        "#,
        &[json!(action), json!(tab_id)],
    )?;

    if cfg.json {
        return print_json(&data);
    }
    let count = data.get("count").and_then(Value::as_u64).unwrap_or(0);
    println!("Media '{action}' applied to {count} tab(s).");
    Ok(())
}

pub fn history(cfg: &ConnConfig, query: Option<&str>, limit: usize) -> Result<()> {
    let data = cfg.run_js(
        r#"
        const [query, limit] = arguments;
        const win = getMainWindow();
        const PlacesUtils = win.PlacesUtils;
        if (!PlacesUtils?.promiseDBConnection) {
          throw new Error("PlacesUtils.promiseDBConnection is unavailable.");
        }
        const conn = await PlacesUtils.promiseDBConnection();
        const q = query ? `%${String(query).trim().toLowerCase()}%` : null;
        const sql = q
          ? `SELECT url, title, visit_count, last_visit_date
             FROM moz_places
             WHERE (LOWER(url) LIKE :q OR LOWER(COALESCE(title, '')) LIKE :q)
               AND hidden = 0
             ORDER BY last_visit_date DESC
             LIMIT :limit`
          : `SELECT url, title, visit_count, last_visit_date
             FROM moz_places
             WHERE hidden = 0 AND last_visit_date IS NOT NULL
             ORDER BY last_visit_date DESC
             LIMIT :limit`;
        const params = q ? { q, limit: Number(limit) || 25 } : { limit: Number(limit) || 25 };
        const rows = await conn.executeCached(sql, params);
        return rows.map(r => ({
          url: r.getResultByName("url") || "",
          title: r.getResultByName("title") || "",
          visitCount: r.getResultByName("visit_count") || 0,
          lastVisitMs: Math.floor((r.getResultByName("last_visit_date") || 0) / 1000),
        }));
        "#,
        &[json!(query), json!(limit)],
    )?;

    if cfg.json {
        return print_json(&data);
    }
    let arr = data.as_array().map(Vec::as_slice).unwrap_or(&[]);
    if arr.is_empty() {
        println!("No history entries found.");
        return Ok(());
    }
    for row in arr {
        let title = row.get("title").and_then(Value::as_str).unwrap_or("");
        let url = row.get("url").and_then(Value::as_str).unwrap_or("");
        let visits = row.get("visitCount").and_then(Value::as_u64).unwrap_or(0);
        println!("[{visits:>3}x]  {title}  <{url}>");
    }
    Ok(())
}

pub fn closed(cfg: &ConnConfig, limit: usize) -> Result<()> {
    let data = cfg.run_js(
        r#"
        const [limit] = arguments;
        const win = getMainWindow();
        if (!win.SessionStore?.getClosedTabDataForWindow) {
          throw new Error("SessionStore.getClosedTabDataForWindow is unavailable.");
        }
        const raw = win.SessionStore.getClosedTabDataForWindow(win) || [];
        return raw.slice(0, Number(limit) || 20).map((item, idx) => {
          const state = item.state || {};
          const entries = state.entries || [];
          const activeIdx = Math.max(0, (state.index || entries.length) - 1);
          const entry = entries[activeIdx] || entries[entries.length - 1] || {};
          return {
            index: idx,
            title: item.title || entry.title || "",
            url: entry.url || "",
            closedAt: item.closedAt || 0,
            workspaceId: state.zenWorkspace || null,
          };
        });
        "#,
        &[json!(limit)],
    )?;

    if cfg.json {
        return print_json(&data);
    }
    let arr = data.as_array().map(Vec::as_slice).unwrap_or(&[]);
    if arr.is_empty() {
        println!("No recently closed tabs.");
        return Ok(());
    }
    for item in arr {
        let idx = item.get("index").and_then(Value::as_u64).unwrap_or(0);
        let title = item.get("title").and_then(Value::as_str).unwrap_or("");
        let url = item.get("url").and_then(Value::as_str).unwrap_or("");
        println!("[{idx}]  {title}  <{url}>");
    }
    Ok(())
}

pub fn reopen(cfg: &ConnConfig, count: usize, index: Option<usize>) -> Result<()> {
    let data = cfg.run_js(
        r#"
        const [count, exactIndex] = arguments;
        const win = getMainWindow();
        if (!win.SessionStore?.undoCloseTab) {
          throw new Error("SessionStore.undoCloseTab is unavailable.");
        }
        const reopened = [];
        const wsMap = makeWsNameMap(win);
        const winIdx = getBrowserWindows().indexOf(win);
        if (exactIndex !== null && exactIndex !== undefined) {
          const tab = win.SessionStore.undoCloseTab(win, Number(exactIndex));
          if (tab) reopened.push(serializeTab(tab, winIdx, wsMap));
        } else {
          const n = Math.max(1, Number(count) || 1);
          for (let i = 0; i < n; i++) {
            if (win.SessionStore.getClosedTabCountForWindow(win) <= 0) break;
            const tab = win.SessionStore.undoCloseTab(win, 0);
            if (tab) reopened.push(serializeTab(tab, winIdx, wsMap));
          }
        }
        return { reopenedCount: reopened.length, tabs: reopened };
        "#,
        &[json!(count), json!(index)],
    )?;

    if cfg.json {
        return print_json(&data);
    }
    for tab in data
        .get("tabs")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
    {
        println!("Reopened: {}", format_tab_line(tab));
    }
    Ok(())
}

pub fn downloads(cfg: &ConnConfig, limit: usize, query: Option<&str>) -> Result<()> {
    let data = downloads_json(cfg, limit, query)?;

    if cfg.json {
        return print_json(&data);
    }

    let arr = data.as_array().map(Vec::as_slice).unwrap_or(&[]);
    if arr.is_empty() {
        println!("No downloads found.");
        return Ok(());
    }
    for d in arr {
        let name = d.get("filename").and_then(Value::as_str).unwrap_or("");
        let path = d.get("path").and_then(Value::as_str).unwrap_or("");
        let url = d.get("url").and_then(Value::as_str).unwrap_or("");
        println!("{name}  {path}  <{url}>");
    }
    Ok(())
}

pub(crate) fn downloads_json(cfg: &ConnConfig, limit: usize, query: Option<&str>) -> Result<Value> {
    Ok(cfg.run_js(
        r#"
        const [limit, query] = arguments;
        const maxItems = Math.max(1, Number(limit) || 20);
        const qLower = query ? String(query).trim().toLowerCase() : "";
        const items = [];
        const seenPaths = new Set();

        function addItem(entry) {
          const path = String(entry.path || "").trim();
          const url = String(entry.url || "").trim();
          const filename = String(entry.filename || (path ? path.split(/[\\/]/).pop() : "") || "").trim();
          if (!path && !url) return;
          if (qLower) {
            const hay = `${filename}\n${path}\n${url}`.toLowerCase();
            if (!hay.includes(qLower)) return;
          }
          const key = path || url;
          if (seenPaths.has(key)) return;
          seenPaths.add(key);
          items.push({
            filename,
            path,
            url,
            size: entry.size ?? null,
            succeeded: entry.succeeded !== false,
            endTime: entry.endTime ?? null,
          });
        }

        try {
          const { Downloads } = ChromeUtils.importESModule("resource://gre/modules/Downloads.sys.mjs");
          const list = await Downloads.getList(Downloads.ALL);
          const all = await list.getAll();
          for (const d of [...all].reverse()) {
            addItem({
              path: d.target?.path || "",
              url: d.source?.url || "",
              size: typeof d.target?.size === "number" ? d.target.size : null,
              succeeded: !!d.succeeded,
              endTime: d.endTime ? new Date(d.endTime).toISOString() : null,
            });
          }
        } catch (_) {}

        try {
          const win = getMainWindow();
          if (win.PlacesUtils?.withConnectionWrapper) {
            await win.PlacesUtils.withConnectionWrapper("zenctl-downloads", async (db) => {
              const rows = await db.execute(
                `SELECT p.url AS url, a.content AS dest, a.lastModified AS ts
                 FROM moz_annos a
                 JOIN moz_anno_attributes n ON n.id = a.anno_attribute_id
                 JOIN moz_places p ON p.id = a.place_id
                 WHERE n.name = 'downloads/destinationFileURI'
                 ORDER BY a.lastModified DESC
                 LIMIT :lim`,
                { lim: maxItems * 4 }
              );
              for (const row of rows) {
                const destUri = row.getResultByName("dest") || "";
                const url = row.getResultByName("url") || "";
                const ts = row.getResultByName("ts") || 0;
                let fsPath = destUri;
                if (destUri.startsWith("file://")) {
                  try {
                    fsPath = Services.io.newURI(destUri).QueryInterface(Ci.nsIFileURL).file.path;
                  } catch (_) {}
                }
                addItem({
                  path: fsPath,
                  url,
                  size: null,
                  succeeded: true,
                  endTime: ts ? new Date(Math.floor(ts / 1000)).toISOString() : null,
                });
              }
            });
          }
        } catch (_) {}

        return items.slice(0, maxItems);
        "#,
        &[json!(limit), json!(query)],
    )?)
}
