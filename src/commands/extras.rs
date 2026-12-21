use super::{print_json, ConnConfig};
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::path::Path;

pub fn decode_base64(input: &str) -> Result<Vec<u8>> {
    fn val(b: u8) -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }

    let bytes: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    if !bytes.len().is_multiple_of(4) {
        bail!("Invalid base64 length ({})", bytes.len());
    }
    let mut out = Vec::with_capacity((bytes.len() / 4) * 3);
    for chunk in bytes.as_chunks::<4>().0 {
        let a = val(chunk[0]).ok_or_else(|| anyhow::anyhow!("Invalid base64 char"))?;
        let b = val(chunk[1]).ok_or_else(|| anyhow::anyhow!("Invalid base64 char"))?;
        out.push((a << 2) | (b >> 4));
        if chunk[2] != b'=' {
            let c = val(chunk[2]).ok_or_else(|| anyhow::anyhow!("Invalid base64 char"))?;
            out.push(((b & 0x0f) << 4) | (c >> 2));
            if chunk[3] != b'=' {
                let d = val(chunk[3]).ok_or_else(|| anyhow::anyhow!("Invalid base64 char"))?;
                out.push(((c & 0x03) << 6) | d);
            }
        }
    }
    Ok(out)
}

pub fn screenshot(cfg: &ConnConfig, tab_id: Option<&str>, out_path: &str, scale: f64) -> Result<()> {
    let data = cfg.run_js(
        r#"
        const [tabId, scale] = arguments;
        let win, tab;
        if (tabId) {
          const f = findTabById(tabId);
          if (!f) throw new Error(`Tab not found: ${tabId}`);
          win = f.win;
          tab = f.tab;
        } else {
          win = getMainWindow();
          tab = win.gBrowser.selectedTab;
        }
        if (!tab) throw new Error("No target tab found.");
        if (tab.hasAttribute("pending")) {
          throw new Error("Target tab is unloaded (pending). Activate or reload it first.");
        }
        const wg = tab.linkedBrowser?.browsingContext?.currentWindowGlobal;
        if (!wg?.drawSnapshot) {
          throw new Error("drawSnapshot is unavailable on this tab.");
        }
        const sc = Math.max(0.25, Math.min(2.0, Number(scale) || 1.0));
        const bitmap = await wg.drawSnapshot(null, sc, "white");
        const canvas = win.document.createElementNS("http://www.w3.org/1999/xhtml", "canvas");
        canvas.width = bitmap.width;
        canvas.height = bitmap.height;
        const ctx = canvas.getContext("2d");
        ctx.drawImage(bitmap, 0, 0);
        bitmap.close();
        const dataUrl = canvas.toDataURL("image/png");
        const base64 = dataUrl.split(",")[1] || "";
        return {
          id: tab.id || tab.linkedPanel,
          title: tab.label || "",
          width: canvas.width,
          height: canvas.height,
          base64,
        };
        "#,
        &[json!(tab_id), json!(scale)],
    )?;

    let b64 = data
        .get("base64")
        .and_then(Value::as_str)
        .context("missing base64 PNG data")?;
    let bytes = decode_base64(b64)?;
    let path = Path::new(out_path);
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    std::fs::write(path, &bytes).with_context(|| format!("failed to write {}", path.display()))?;

    let summary = json!({
        "id": data["id"],
        "title": data["title"],
        "width": data["width"],
        "height": data["height"],
        "bytes": bytes.len(),
        "path": path.display().to_string(),
    });
    if cfg.json {
        return print_json(&summary);
    }
    println!(
        "Saved screenshot ({}x{}, {} bytes) -> {}",
        summary["width"].as_u64().unwrap_or(0),
        summary["height"].as_u64().unwrap_or(0),
        bytes.len(),
        path.display()
    );
    Ok(())
}

pub fn containers(cfg: &ConnConfig) -> Result<()> {
    let data = cfg.run_js(
        r#"
        const win = getMainWindow();
        const cis = win.ContextualIdentityService;
        if (!cis) throw new Error("ContextualIdentityService is unavailable.");
        return cis.getPublicIdentities().map(c => ({
          id: c.userContextId,
          name: c.name || cis.getUserContextLabel(c.userContextId) || `Container ${c.userContextId}`,
          color: c.color || "",
          icon: c.icon || "",
        }));
        "#,
        &[],
    )?;

    if cfg.json {
        return print_json(&data);
    }
    for c in data.as_array().map(Vec::as_slice).unwrap_or(&[]) {
        println!(
            "id={:<2}  {:<18}  color={:<8}  icon={}",
            c["id"].as_u64().unwrap_or(0),
            c["name"].as_str().unwrap_or(""),
            c["color"].as_str().unwrap_or(""),
            c["icon"].as_str().unwrap_or("")
        );
    }
    Ok(())
}

pub fn container_create(cfg: &ConnConfig, name: &str, color: &str, icon: &str) -> Result<()> {
    let data = cfg.run_js(
        r#"
        const [name, color, icon] = arguments;
        const win = getMainWindow();
        const cis = win.ContextualIdentityService;
        if (!cis) throw new Error("ContextualIdentityService is unavailable.");
        const created = cis.create(name, icon || "circle", color || "blue");
        return {
          id: created.userContextId,
          name: created.name || name,
          color: created.color || color,
          icon: created.icon || icon,
        };
        "#,
        &[json!(name), json!(color), json!(icon)],
    )?;

    if cfg.json {
        return print_json(&data);
    }
    println!(
        "Created container '{}' (id={}, color={}, icon={}).",
        data["name"].as_str().unwrap_or(name),
        data["id"].as_u64().unwrap_or(0),
        data["color"].as_str().unwrap_or(color),
        data["icon"].as_str().unwrap_or(icon),
    );
    Ok(())
}

pub fn compact(cfg: &ConnConfig, mode: Option<&str>) -> Result<()> {
    let data = cfg.run_js(
        r#"
        const [mode] = arguments;
        const win = getMainWindow();
        const mgr = win.gZenCompactModeManager;
        const prefKey = "zen.view.compact.enable-at-startup";
        const current = mgr && "preference" in mgr
          ? !!mgr.preference
          : Services.prefs.getBoolPref(prefKey, false);

        if (!mode) {
          return { enabled: current };
        }

        const next = mode === "toggle" ? !current : (mode === "on");
        if (mgr && "preference" in mgr) {
          mgr.preference = next;
        } else {
          Services.prefs.setBoolPref(prefKey, next);
        }
        return { previous: current, enabled: next };
        "#,
        &[json!(mode)],
    )?;

    if cfg.json {
        return print_json(&data);
    }
    let enabled = data.get("enabled").and_then(Value::as_bool).unwrap_or(false);
    println!("Compact mode: {}", if enabled { "on" } else { "off" });
    Ok(())
}

pub fn export_md(
    cfg: &ConnConfig,
    ws: Option<&str>,
    folder: Option<&str>,
    out_path: Option<&str>,
) -> Result<()> {
    let data = cfg.run_js(
        r#"
        const [wsQuery, folderQuery] = arguments;
        const win = getMainWindow();
        const wsId = wsQuery ? resolveWorkspace(win, wsQuery).uuid : null;
        const folderId = folderQuery ? findFolderByIdOrQuery(folderQuery, wsId).folder.id : null;
        const workspaces = getWorkspaces(win).filter(w => !wsId || w.uuid === wsId);
        const tabs = listAllTabs(wsId, null).filter(t => !folderId || t.folderId === folderId);
        return { workspaces, tabs };
        "#,
        &[json!(ws), json!(folder)],
    )?;

    let workspaces = data["workspaces"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let tabs = data["tabs"].as_array().map(Vec::as_slice).unwrap_or(&[]);

    let mut md = String::new();
    for w in workspaces {
        let w_uuid = w["uuid"].as_str().unwrap_or("");
        let w_name = w["name"].as_str().filter(|s| !s.is_empty()).unwrap_or(w_uuid);
        let ws_tabs: Vec<&Value> = tabs
            .iter()
            .filter(|t| t["workspaceId"].as_str() == Some(w_uuid))
            .collect();
        if ws_tabs.is_empty() {
            continue;
        }
        md.push_str(&format!("## {w_name}\n\n"));

        let mut seen_folders: Vec<String> = Vec::new();
        for t in &ws_tabs {
            if let Some(fnm) = t["folderName"].as_str() {
                if !seen_folders.iter().any(|x| x == fnm) {
                    seen_folders.push(fnm.to_string());
                }
            }
        }

        for fnm in &seen_folders {
            md.push_str(&format!("### {fnm}\n\n"));
            for t in ws_tabs.iter().filter(|t| t["folderName"].as_str() == Some(fnm.as_str())) {
                let title = t["title"].as_str().unwrap_or("").replace(['[', ']'], "");
                let url = t["url"].as_str().unwrap_or("");
                md.push_str(&format!("- [{title}]({url})\n"));
            }
            md.push('\n');
        }

        let ungrouped: Vec<&&Value> = ws_tabs
            .iter()
            .filter(|t| t["folderName"].as_str().is_none())
            .collect();
        if !ungrouped.is_empty() {
            if !seen_folders.is_empty() {
                md.push_str("### Ungrouped\n\n");
            }
            for t in ungrouped {
                let title = t["title"].as_str().unwrap_or("").replace(['[', ']'], "");
                let url = t["url"].as_str().unwrap_or("");
                md.push_str(&format!("- [{title}]({url})\n"));
            }
            md.push('\n');
        }
    }

    if let Some(path_str) = out_path {
        let p = Path::new(path_str);
        if let Some(parent) = p.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        std::fs::write(p, &md)?;
    }

    if cfg.json {
        return print_json(&json!({
            "markdown": md,
            "path": out_path,
            "tabCount": tabs.len(),
        }));
    }
    if let Some(path_str) = out_path {
        println!("Exported {} tab(s) to Markdown -> {path_str}", tabs.len());
    } else {
        print!("{md}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_base64_cleanly() {
        assert_eq!(decode_base64("SGVsbG8=").unwrap(), b"Hello");
        assert_eq!(decode_base64("aGVsbG8gd29ybGQ=").unwrap(), b"hello world");
        assert!(decode_base64("abc").is_err());
    }
}
