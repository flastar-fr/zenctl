use super::{print_json, ConnConfig};
use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RoutingRule {
    pub id: String,
    pub pattern: String,
    pub workspace: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
}

pub fn rules_path() -> Result<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let base = std::env::var_os("APPDATA")
            .or_else(|| std::env::var_os("LOCALAPPDATA"))
            .map(PathBuf::from)
            .ok_or_else(|| anyhow!("APPDATA environment variable is not set"))?;
        return Ok(base.join("zenctl").join("rules.json"));
    }
    #[cfg(not(target_os = "windows"))]
    {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .ok_or_else(|| anyhow!("HOME environment variable is not set"))?;
        Ok(base.join("zenctl").join("rules.json"))
    }
}

pub fn load_rules(path: &Path) -> Result<Vec<RoutingRule>> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let raw = fs::read_to_string(path).with_context(|| format!("failed to read {}", path.display()))?;
    if raw.trim().is_empty() {
        return Ok(Vec::new());
    }
    let rules: Vec<RoutingRule> =
        serde_json::from_str(&raw).with_context(|| format!("invalid JSON in {}", path.display()))?;
    Ok(rules)
}

pub fn save_rules(path: &Path, rules: &[RoutingRule]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(rules)?;
    fs::write(path, json)?;
    Ok(())
}

pub fn matches_pattern(pattern: &str, url: &str) -> bool {
    let p = pattern.trim().to_ascii_lowercase();
    let u = url.trim().to_ascii_lowercase();
    if p.is_empty() {
        return false;
    }
    if !p.contains('*') {
        return u.contains(&p);
    }
    let parts: Vec<&str> = p.split('*').collect();
    let mut pos = 0usize;
    let first_anchored = !p.starts_with('*');
    let last_anchored = !p.ends_with('*');

    for (idx, part) in parts.iter().enumerate() {
        if part.is_empty() {
            continue;
        }
        if idx == 0 && first_anchored {
            if !u.starts_with(part) {
                return false;
            }
            pos = part.len();
        } else if idx == parts.len() - 1 && last_anchored {
            return u[pos..].ends_with(part);
        } else if let Some(found) = u[pos..].find(part) {
            pos += found + part.len();
        } else {
            return false;
        }
    }
    true
}

pub fn add_rule_to_path(
    path: &Path,
    pattern: &str,
    workspace: &str,
    folder: Option<&str>,
) -> Result<RoutingRule> {
    let pat = pattern.trim();
    let ws = workspace.trim();
    if pat.is_empty() || ws.is_empty() {
        bail!("pattern and workspace must not be empty");
    }
    let mut rules = load_rules(path)?;
    let id = format!("rule-{}", rules.len() + 1);
    let rule = RoutingRule {
        id,
        pattern: pat.to_string(),
        workspace: ws.to_string(),
        folder: folder.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string),
    };
    rules.push(rule.clone());
    save_rules(path, &rules)?;
    Ok(rule)
}

pub fn remove_rule_from_path(path: &Path, id_or_pattern: &str) -> Result<usize> {
    let needle = id_or_pattern.trim();
    let rules = load_rules(path)?;
    let before = rules.len();
    let kept: Vec<RoutingRule> = rules
        .into_iter()
        .filter(|r| r.id != needle && r.pattern != needle)
        .collect();
    let removed = before.saturating_sub(kept.len());
    if removed > 0 {
        save_rules(path, &kept)?;
    }
    Ok(removed)
}

pub fn list(cfg: &ConnConfig) -> Result<()> {
    let path = rules_path()?;
    let rules = load_rules(&path)?;
    if cfg.json {
        return print_json(&json!({ "path": path.display().to_string(), "rules": rules }));
    }
    if rules.is_empty() {
        println!("No routing rules configured ({}).", path.display());
        return Ok(());
    }
    for r in &rules {
        let folder = r.folder.as_deref().unwrap_or("-");
        println!("{}  pattern={}  ->  ws={}  folder={}", r.id, r.pattern, r.workspace, folder);
    }
    Ok(())
}

pub fn add(cfg: &ConnConfig, pattern: &str, ws: &str, folder: Option<&str>) -> Result<()> {
    let path = rules_path()?;
    let rule = add_rule_to_path(&path, pattern, ws, folder)?;
    if cfg.json {
        return print_json(&json!({ "ok": true, "rule": rule }));
    }
    println!(
        "Added {} ({} -> ws={}, folder={})",
        rule.id,
        rule.pattern,
        rule.workspace,
        rule.folder.as_deref().unwrap_or("-")
    );
    Ok(())
}

pub fn remove(cfg: &ConnConfig, id_or_pattern: &str) -> Result<()> {
    let path = rules_path()?;
    let removed = remove_rule_from_path(&path, id_or_pattern)?;
    if cfg.json {
        return print_json(&json!({ "ok": removed > 0, "removed": removed }));
    }
    if removed == 0 {
        println!("No rule matched '{id_or_pattern}'.");
    } else {
        println!("Removed {removed} rule(s).");
    }
    Ok(())
}

pub fn tidy(cfg: &ConnConfig, ws: Option<&str>, dry_run: bool) -> Result<()> {
    let data = tidy_json(cfg, ws, dry_run)?;
    if cfg.json {
        return print_json(&data);
    }
    let count = data["movedCount"].as_u64().unwrap_or(0);
    if dry_run {
        println!("Dry-run: {count} tab(s) would be routed.");
    } else {
        println!("Routed {count} tab(s).");
    }
    if let Some(arr) = data["actions"].as_array() {
        for a in arr {
            println!(
                "  {}  {} -> ws={} folder={}",
                a["tabId"].as_str().unwrap_or(""),
                a["title"].as_str().unwrap_or(""),
                a["toWorkspace"].as_str().unwrap_or(""),
                a["toFolder"].as_str().unwrap_or("-"),
            );
        }
    }
    Ok(())
}

pub(crate) fn tidy_json(cfg: &ConnConfig, ws: Option<&str>, dry_run: bool) -> Result<Value> {
    let path = rules_path()?;
    let rules = load_rules(&path)?;
    if rules.is_empty() {
        return Ok(json!({
            "ok": true,
            "dryRun": dry_run,
            "movedCount": 0,
            "actions": [],
            "message": format!("No rules configured in {}", path.display()),
        }));
    }

    let tabs_val = cfg.run_js(
        r#"
        const [wsQuery] = arguments;
        const win = getMainWindow();
        const wsId = wsQuery ? resolveWorkspace(win, wsQuery).uuid : null;
        return listAllTabs(wsId, null).filter(t => !t.pinned && !t.essential);
        "#,
        &[json!(ws)],
    )?;
    let tabs = tabs_val.as_array().cloned().unwrap_or_default();

    let mut plan = Vec::new();
    for tab in tabs {
        let url = tab["url"].as_str().unwrap_or("");
        let tab_id = tab["id"].as_str().unwrap_or("");
        if tab_id.is_empty() || url.is_empty() {
            continue;
        }
        if let Some(rule) = rules.iter().find(|r| matches_pattern(&r.pattern, url)) {
            plan.push(json!({
                "tabId": tab_id,
                "title": tab["title"].as_str().unwrap_or(""),
                "url": url,
                "ruleId": rule.id,
                "toWorkspace": rule.workspace,
                "toFolder": rule.folder,
            }));
        }
    }

    if dry_run || plan.is_empty() {
        return Ok(json!({
            "ok": true,
            "dryRun": dry_run,
            "movedCount": plan.len(),
            "actions": plan,
        }));
    }

    let executed = cfg.run_js(
        r#"
        const [actions] = arguments;
        const win = getMainWindow();
        const results = [];
        for (const act of actions) {
          const found = findTabById(act.tabId);
          if (!found) continue;
          const { win: tw, tab } = found;
          const targetWs = resolveWorkspace(tw, act.toWorkspace);
          const curWs = tab.getAttribute("zen-workspace-id") || "";
          if (curWs !== targetWs.uuid) {
            if (typeof tw.gZenWorkspaces?.moveTabToWorkspace === "function") {
              await tw.gZenWorkspaces.moveTabToWorkspace(tab, targetWs.uuid);
            } else {
              tab.setAttribute("zen-workspace-id", targetWs.uuid);
            }
          }
          if (act.toFolder) {
            let folderObj = null;
            try {
              folderObj = findFolderByIdOrQuery(act.toFolder, targetWs.uuid).folder;
            } catch (_) {
              folderObj = tw.gZenFolders.createFolder([], {
                name: act.toFolder,
                workspaceId: targetWs.uuid,
              });
            }
            if (folderObj) {
              if (typeof folderObj.addTabs === "function") {
                folderObj.addTabs([tab]);
              } else if (typeof tw.gZenFolders?.addTabsToFolder === "function") {
                tw.gZenFolders.addTabsToFolder(folderObj, [tab]);
              }
            }
          }
          results.push(act);
        }
        return { ok: true, dryRun: false, movedCount: results.length, actions: results };
        "#,
        &[json!(plan)],
    )?;
    Ok(executed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_glob_and_substring_patterns() {
        assert!(matches_pattern("github.com", "https://github.com/flastar-fr/zenctl"));
        assert!(matches_pattern("*github.com/flastar*", "https://github.com/flastar-fr/zenctl"));
        assert!(!matches_pattern("*gitlab.com*", "https://github.com/flastar-fr/zenctl"));
        assert!(matches_pattern("https://docs.rs/*", "https://docs.rs/serde/latest/serde/"));
        assert!(!matches_pattern("", "https://example.com"));
    }

    #[test]
    fn add_list_and_remove_rules_roundtrip() {
        let dir = std::env::temp_dir().join(format!("zenctl-rules-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("rules.json");

        let r1 = add_rule_to_path(&path, "*github.com*", "Dev", Some("Repos")).unwrap();
        let r2 = add_rule_to_path(&path, "youtube.com", "Media", None).unwrap();
        assert_eq!(load_rules(&path).unwrap().len(), 2);

        let removed = remove_rule_from_path(&path, &r1.id).unwrap();
        assert_eq!(removed, 1);
        let left = load_rules(&path).unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].id, r2.id);

        let _ = fs::remove_dir_all(&dir);
    }
}
