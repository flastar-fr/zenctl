use super::{print_json, ConnConfig};
use anyhow::{Context, Result};
use serde_json::Value;

pub fn eval(cfg: &ConnConfig, js: &str, raw_args: &[String]) -> Result<()> {
    let mut parsed_args = Vec::with_capacity(raw_args.len());
    for raw in raw_args {
        let val: Value = serde_json::from_str(raw)
            .with_context(|| format!("invalid JSON for --arg '{raw}'"))?;
        parsed_args.push(val);
    }

    let body = format!(
        "const win = getMainWindow();\n\
         const gBrowser = win.gBrowser;\n\
         const gZenWorkspaces = win.gZenWorkspaces;\n\
         const gZenFolders = win.gZenFolders;\n\
         {js}"
    );
    let result = cfg.run_js(&body, &parsed_args)?;
    print_json(&result)
}
