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
          for (const win of getBrowserWindows()) {
            for (const tab of getWindowTabs(win)) {
              if (tab.hasAttribute("zen-empty-tab") || tab.closing || tab.hasAttribute("pending")) continue;
              const mc = tab.linkedBrowser?.browsingContext?.mediaController;
              if (mc && (mc.isActive || tab.hasAttribute("soundplaying"))) {
                targets.push({ win, windowIndex: 0, tab });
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
        if (exactIndex !== null && exactIndex !== undefined) {
          const tab = win.SessionStore.undoCloseTab(win, Number(exactIndex));
          if (tab) reopened.push(serializeTab(tab, 0, wsMap));
        } else {
          const n = Math.max(1, Number(count) || 1);
          for (let i = 0; i < n; i++) {
            if (win.SessionStore.getClosedTabCountForWindow(win) <= 0) break;
            const tab = win.SessionStore.undoCloseTab(win, 0);
            if (tab) reopened.push(serializeTab(tab, 0, wsMap));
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
