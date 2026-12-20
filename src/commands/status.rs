use super::{print_json, ConnConfig};
use anyhow::Result;
use serde_json::Value;

pub fn status(cfg: &ConnConfig) -> Result<()> {
    let data = cfg.run_js(
        r#"
        const wins = getBrowserWindows();
        const win = getMainWindow();
        const workspaces = getWorkspaces(win);
        const activeWsId = win.gZenWorkspaces?.activeWorkspace || null;
        const activeWs = workspaces.find(w => w.uuid === activeWsId) || null;
        const tabs = listAllTabs();
        const folders = wins.flatMap(w => getWindowFolders(w));
        return {
          version: Services.appinfo.version,
          appName: Services.appinfo.name,
          windows: wins.length,
          workspaces: workspaces.length,
          folders: folders.length,
          activeWorkspace: activeWs ? (activeWs.name || activeWs.uuid) : activeWsId,
          activeWorkspaceId: activeWsId,
          tabs: tabs.length,
        };
        "#,
        &[],
    )?;

    if cfg.json {
        return print_json(&data);
    }

    let ver = data.get("version").and_then(Value::as_str).unwrap_or("?");
    let wins = data.get("windows").and_then(Value::as_u64).unwrap_or(0);
    let wss = data.get("workspaces").and_then(Value::as_u64).unwrap_or(0);
    let folders = data.get("folders").and_then(Value::as_u64).unwrap_or(0);
    let active = data
        .get("activeWorkspace")
        .and_then(Value::as_str)
        .unwrap_or("(none)");
    let tabs = data.get("tabs").and_then(Value::as_u64).unwrap_or(0);

    println!("Zen Browser {ver} (connected to {}:{})", cfg.host, cfg.port);
    println!("Windows:          {wins}");
    println!("Workspaces:       {wss}");
    println!("Folders:          {folders}");
    println!("Active workspace: {active}");
    println!("Total tabs:       {tabs}");
    Ok(())
}
