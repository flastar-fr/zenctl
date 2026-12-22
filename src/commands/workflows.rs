use super::{page, print_json, tabs, ConnConfig};
use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowStep {
    pub action: String,
    #[serde(default)]
    pub target: Option<String>,
    #[serde(default)]
    pub value: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub selector: Option<String>,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub url_contains: Option<String>,
    #[serde(default)]
    pub timeout: Option<u64>,
    #[serde(default)]
    pub clear: Option<bool>,
    #[serde(default)]
    pub enter: Option<bool>,
    #[serde(default)]
    pub submit: Option<bool>,
    #[serde(default)]
    pub fields: Option<Value>,
    #[serde(default)]
    pub links: bool,
    #[serde(default)]
    pub tables: bool,
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub out: Option<String>,
    #[serde(default)]
    pub scale: Option<f64>,
    #[serde(default)]
    pub workspace: Option<String>,
    #[serde(default)]
    pub section: Option<String>,
    #[serde(default)]
    pub outline: bool,
    #[serde(default)]
    pub max_chars: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowDef {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    pub steps: Vec<WorkflowStep>,
}

pub fn workflows_dir() -> Result<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let base = std::env::var_os("APPDATA")
            .or_else(|| std::env::var_os("LOCALAPPDATA"))
            .map(PathBuf::from)
            .ok_or_else(|| anyhow!("APPDATA environment variable is not set"))?;
        return Ok(base.join("zenctl").join("workflows"));
    }
    #[cfg(not(target_os = "windows"))]
    {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .ok_or_else(|| anyhow!("HOME environment variable is not set"))?;
        Ok(base.join("zenctl").join("workflows"))
    }
}

pub fn substitute_vars(input: &str, vars: &HashMap<String, String>) -> String {
    let mut out = input.to_string();
    for (k, v) in vars {
        let placeholder = format!("{{{{{k}}}}}");
        out = out.replace(&placeholder, v);
    }
    out
}

fn sub_opt(opt: Option<&str>, vars: &HashMap<String, String>) -> Option<String> {
    opt.map(|s| substitute_vars(s, vars))
}

fn sub_value(val: &Value, vars: &HashMap<String, String>) -> Value {
    match val {
        Value::String(s) => Value::String(substitute_vars(s, vars)),
        Value::Array(arr) => Value::Array(arr.iter().map(|x| sub_value(x, vars)).collect()),
        Value::Object(map) => {
            let mut m = serde_json::Map::new();
            for (k, v) in map {
                m.insert(k.clone(), sub_value(v, vars));
            }
            Value::Object(m)
        }
        other => other.clone(),
    }
}

pub fn resolve_workflow_path(name_or_path: &str) -> Result<PathBuf> {
    let direct = Path::new(name_or_path);
    if direct.exists() {
        return Ok(direct.to_path_buf());
    }
    let dir = workflows_dir()?;
    let with_ext = if name_or_path.ends_with(".json") {
        dir.join(name_or_path)
    } else {
        dir.join(format!("{name_or_path}.json"))
    };
    if with_ext.exists() {
        return Ok(with_ext);
    }
    bail!(
        "Workflow '{name_or_path}' not found (checked direct path and {})",
        dir.display()
    )
}

pub fn list(cfg: &ConnConfig) -> Result<()> {
    let dir = workflows_dir()?;
    let mut items = Vec::new();
    if dir.exists() {
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let raw = fs::read_to_string(&path).unwrap_or_default();
            let parsed: Result<WorkflowDef, _> = serde_json::from_str(&raw);
            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            match parsed {
                Ok(wf) => items.push(json!({
                    "name": wf.name.unwrap_or_else(|| stem.to_string()),
                    "file": stem,
                    "description": wf.description.unwrap_or_default(),
                    "stepsCount": wf.steps.len(),
                    "path": path.display().to_string(),
                })),
                Err(_) => items.push(json!({
                    "name": stem,
                    "file": stem,
                    "description": "(invalid JSON)",
                    "stepsCount": 0,
                    "path": path.display().to_string(),
                })),
            }
        }
    }

    if cfg.json {
        return print_json(&json!({ "dir": dir.display().to_string(), "workflows": items }));
    }
    if items.is_empty() {
        println!("No workflows found in {}.", dir.display());
        return Ok(());
    }
    for item in items {
        println!(
            "{}  ({} steps)  {}",
            item["file"].as_str().unwrap_or(""),
            item["stepsCount"].as_u64().unwrap_or(0),
            item["description"].as_str().unwrap_or("")
        );
    }
    Ok(())
}

pub fn parse_vars(raw_vars: &[String]) -> Result<HashMap<String, String>> {
    let mut map = HashMap::new();
    for item in raw_vars {
        let (k, v) = item
            .split_once('=')
            .with_context(|| format!("invalid --var '{item}': expected KEY=VALUE"))?;
        map.insert(k.trim().to_string(), v.to_string());
    }
    Ok(map)
}

pub fn run(
    cfg: &ConnConfig,
    name_or_path: &str,
    initial_tab: Option<&str>,
    raw_vars: &[String],
) -> Result<()> {
    let vars = parse_vars(raw_vars)?;
    let data = run_json(cfg, name_or_path, initial_tab, &vars)?;
    if cfg.json {
        return print_json(&data);
    }
    let count = data["steps"].as_array().map(|a| a.len()).unwrap_or(0);
    println!(
        "Workflow '{}' completed ({count} step(s), tab={}).",
        data["workflow"].as_str().unwrap_or(name_or_path),
        data["tabId"].as_str().unwrap_or("-")
    );
    Ok(())
}

pub(crate) fn run_json(
    cfg: &ConnConfig,
    name_or_path: &str,
    initial_tab: Option<&str>,
    vars: &HashMap<String, String>,
) -> Result<Value> {
    let path = resolve_workflow_path(name_or_path)?;
    let raw = fs::read_to_string(&path).with_context(|| format!("failed to read {}", path.display()))?;
    let wf: WorkflowDef = serde_json::from_str(&raw)
        .with_context(|| format!("invalid workflow JSON in {}", path.display()))?;

    let mut current_tab = initial_tab.map(str::to_string);
    let mut step_results = Vec::new();

    for (idx, step) in wf.steps.iter().enumerate() {
        let action = step.action.trim().to_ascii_lowercase();
        let res = match action.as_str() {
            "open" => {
                let url = sub_opt(step.url.as_deref(), vars)
                    .ok_or_else(|| anyhow!("step {}: 'open' requires url", idx + 1))?;
                crate::js::validate_open_url(&url)?;
                let ws = sub_opt(step.workspace.as_deref(), vars);
                let data = cfg.run_js(
                    r#"
                    const [url, wsQuery] = arguments;
                    const win = getMainWindow();
                    const wsId = wsQuery ? resolveWorkspace(win, wsQuery).uuid : (win.gZenWorkspaces?.activeWorkspace || null);
                    const opts = {
                      triggeringPrincipal: Services.scriptSecurityManager.getSystemPrincipal(),
                      inBackground: true,
                    };
                    if (wsId) opts.workspaceId = wsId;
                    const tab = win.gBrowser.addTab(url, opts);
                    if (wsId && tab.getAttribute("zen-workspace-id") !== wsId) {
                      tab.setAttribute("zen-workspace-id", wsId);
                    }
                    return { id: tab.id || tab.linkedPanel, url };
                    "#,
                    &[json!(url), json!(ws)],
                )?;
                if let Some(tid) = data["id"].as_str() {
                    current_tab = Some(tid.to_string());
                }
                data
            }
            "navigate" => {
                let tab_id = current_tab
                    .as_deref()
                    .ok_or_else(|| anyhow!("step {}: no active tabId (pass --tab or use 'open' first)", idx + 1))?;
                let url = sub_opt(step.url.as_deref(), vars)
                    .ok_or_else(|| anyhow!("step {}: 'navigate' requires url", idx + 1))?;
                page::navigate_json(cfg, tab_id, &url)?
            }
            "wait" => {
                let tab_id = current_tab
                    .as_deref()
                    .ok_or_else(|| anyhow!("step {}: no active tabId", idx + 1))?;
                let text = sub_opt(step.text.as_deref(), vars);
                let sel = sub_opt(step.selector.as_deref(), vars);
                let url_c = sub_opt(step.url_contains.as_deref(), vars);
                page::wait_json(
                    cfg,
                    tab_id,
                    text.as_deref(),
                    sel.as_deref(),
                    step.hidden,
                    url_c.as_deref(),
                    step.timeout.unwrap_or(10),
                )?
            }
            "click" => {
                let tab_id = current_tab
                    .as_deref()
                    .ok_or_else(|| anyhow!("step {}: no active tabId", idx + 1))?;
                let target = sub_opt(step.target.as_deref().or(step.selector.as_deref()), vars)
                    .ok_or_else(|| anyhow!("step {}: 'click' requires target", idx + 1))?;
                page::click_json(cfg, tab_id, &target)?
            }
            "type" => {
                let tab_id = current_tab
                    .as_deref()
                    .ok_or_else(|| anyhow!("step {}: no active tabId", idx + 1))?;
                let target = sub_opt(step.target.as_deref(), vars)
                    .ok_or_else(|| anyhow!("step {}: 'type' requires target", idx + 1))?;
                let text = sub_opt(step.value.as_deref().or(step.text.as_deref()), vars)
                    .unwrap_or_default();
                page::type_json(
                    cfg,
                    tab_id,
                    &target,
                    &text,
                    step.clear.unwrap_or(false),
                    step.enter.unwrap_or(false),
                )?
            }
            "fill" => {
                let tab_id = current_tab
                    .as_deref()
                    .ok_or_else(|| anyhow!("step {}: no active tabId", idx + 1))?;
                let fields_val = step
                    .fields
                    .as_ref()
                    .map(|v| sub_value(v, vars))
                    .ok_or_else(|| anyhow!("step {}: 'fill' requires fields", idx + 1))?;
                let fields_str = serde_json::to_string(&fields_val)?;
                let pairs = page::parse_fill_specs(Some(&fields_str), &[])?;
                page::fill_json(
                    cfg,
                    tab_id,
                    &pairs,
                    step.clear.unwrap_or(true),
                    step.submit.unwrap_or(false),
                )?
            }
            "select" => {
                let tab_id = current_tab
                    .as_deref()
                    .ok_or_else(|| anyhow!("step {}: no active tabId", idx + 1))?;
                let target = sub_opt(step.target.as_deref(), vars)
                    .ok_or_else(|| anyhow!("step {}: 'select' requires target", idx + 1))?;
                let opt = sub_opt(step.value.as_deref(), vars)
                    .ok_or_else(|| anyhow!("step {}: 'select' requires value", idx + 1))?;
                page::select_option_json(cfg, tab_id, &target, &opt)?
            }
            "press" => {
                let tab_id = current_tab
                    .as_deref()
                    .ok_or_else(|| anyhow!("step {}: no active tabId", idx + 1))?;
                let key = sub_opt(step.value.as_deref().or(step.target.as_deref()), vars)
                    .ok_or_else(|| anyhow!("step {}: 'press' requires value", idx + 1))?;
                page::press_json(cfg, tab_id, &key)?
            }
            "scroll" => {
                let tab_id = current_tab
                    .as_deref()
                    .ok_or_else(|| anyhow!("step {}: no active tabId", idx + 1))?;
                let target = sub_opt(step.target.as_deref(), vars).unwrap_or_else(|| "down".to_string());
                page::scroll_json(cfg, tab_id, &target)?
            }
            "extract" => {
                let tab_id = current_tab
                    .as_deref()
                    .ok_or_else(|| anyhow!("step {}: no active tabId", idx + 1))?;
                let sel = sub_opt(step.selector.as_deref(), vars);
                page::extract_json(
                    cfg,
                    tab_id,
                    sel.as_deref(),
                    step.links,
                    step.tables,
                    step.limit.unwrap_or(50),
                )?
            }
            "read" => {
                let tab_id = current_tab
                    .as_deref()
                    .ok_or_else(|| anyhow!("step {}: no active tabId", idx + 1))?;
                let sec = sub_opt(step.section.as_deref(), vars);
                tabs::read_json(
                    cfg,
                    tab_id,
                    step.max_chars.unwrap_or(12000),
                    step.outline,
                    sec.as_deref(),
                )?
            }
            "screenshot" => {
                let tab_id = current_tab
                    .as_deref()
                    .ok_or_else(|| anyhow!("step {}: no active tabId", idx + 1))?;
                let sel = sub_opt(step.selector.as_deref(), vars);
                let out = sub_opt(step.out.as_deref(), vars)
                    .ok_or_else(|| anyhow!("step {}: 'screenshot' requires out", idx + 1))?;
                page::screenshot_json(cfg, tab_id, sel.as_deref(), &out, step.scale.unwrap_or(1.0))?
            }
            other => bail!("step {}: unknown workflow action '{other}'", idx + 1),
        };
        step_results.push(json!({
            "step": idx + 1,
            "action": action,
            "result": res,
        }));
    }

    Ok(json!({
        "ok": true,
        "workflow": wf.name.unwrap_or_else(|| name_or_path.to_string()),
        "tabId": current_tab,
        "steps": step_results,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn substitutes_template_variables() {
        let mut vars = HashMap::new();
        vars.insert("query".to_string(), "zenctl rust".to_string());
        vars.insert("env".to_string(), "prod".to_string());
        assert_eq!(
            substitute_vars("https://example.com/{{env}}?q={{query}}", &vars),
            "https://example.com/prod?q=zenctl rust"
        );
    }
}
