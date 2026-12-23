#![recursion_limit = "256"]

mod audit;
mod cli;
mod commands;
mod js;
mod marionette;
mod mcp;
mod native_host;
mod setup;

use clap::Parser;
use cli::{
    BookmarkCommand, Cli, Command, FolderCommand, PageCommand, RuleCommand, SessionCommand,
    SnapshotCommand,
};
use commands::{
    bookmarks, eval, extras, folders, media_history, page, rules, self_update, snapshots, status,
    tabs, workflows, workspaces, ConnConfig,
};
use marionette::MarionetteError;
use setup::{launch_zen_with_mode, print_init_report, restart_zen, run_init, InitOptions};
use std::process::ExitCode;

const AI_GUIDE: &str = include_str!("../docs/AI_GUIDE.md");
const AI_GUIDE_SHORT: &str = "\
zenctl — Quick Cheat Sheet for AI Agents
========================================
Global flags: --json (always recommended), --host 127.0.0.1, --port 2828, --timeout 20
Exit codes:   0 ok | 1 error | 2 Marionette unreachable (run `zenctl init` or `zenctl launch --wait 10`)

Setup:
  zenctl init [--check | --dry-run | --uninstall | --launch]
  zenctl launch [--no-marionette] [--bin PATH] [--wait SECS]
  zenctl restart [--no-marionette | --marionette] [--bin PATH] [--wait SECS]
  zenctl docs [--short]

Inspect:
  zenctl --json status
  zenctl --json workspaces
  zenctl --json tabs [--ws WS] [--folder FOLDER] [--pinned] [--unloaded] [--active] [--search TEXT] [--stale 24h]
  zenctl sleep --stale 24h [--ws WS] [--dry-run]
  zenctl rules list | add <PATTERN> --ws <WS> [--folder F] | remove <ID|PATTERN>
  zenctl tidy [--ws WS] [--dry-run]
  zenctl ws-export [--ws WS] --out <FILE> | ws-import <FILE> [--name NAME]
  zenctl --json folders [--ws WS]

Workspaces:
  zenctl switch-ws <WS>
  zenctl unload-ws <WS | --other>

Tabs:
  zenctl open <URL...> [--ws WS] [--folder FOLDER] [--bg] [--pin]
  zenctl close [<TAB_ID...> | --match TEXT] [--ws WS] [--folder FOLDER] [--dry-run]
  zenctl downloads [--limit 20] [--query TEXT] | bookmarks search [<QUERY>] | bookmarks add <URL> [--title T] [--folder F]
  zenctl activate <TAB_ID>
  zenctl move <TAB_ID...> --to <WS>
  zenctl pin <TAB_ID...> | unpin <TAB_ID...> | reload <TAB_ID...> [--bypass-cache] | unload <TAB_ID...>

Folders:
  zenctl folder list [--ws WS]
  zenctl folder create <NAME> [TAB_ID...] [--ws WS] [--parent FOLDER] [--icon EMOJI|URL] [--collapsed]
  zenctl folder add <FOLDER> <TAB_ID...>
  zenctl folder remove <TAB_ID...> [--unpin]
  zenctl folder rename <FOLDER> <NEW_NAME>
  zenctl folder icon <FOLDER> [<EMOJI|URL> | --clear]
  zenctl folder move <FOLDER> --to <WS>
  zenctl folder collapse [<FOLDER> | --all] | expand [<FOLDER> | --all]
  zenctl folder unload <FOLDER>
  zenctl folder delete <FOLDER> [--keep-tabs]

Page interaction (HTTP/HTTPS tabs, traverses Shadow DOM):
  zenctl page inspect <TAB_ID> [--filter TEXT] [--limit 80]
  zenctl page click <TAB_ID> <REF|SELECTOR> | type <TAB_ID> <REF|SELECTOR> <TEXT> [--clear] [--enter]
  zenctl page fill <TAB_ID> --fields JSON | --field TARGET=VALUE [--submit]
  zenctl page wait <TAB_ID> [--text TEXT] [--selector SEL] [--hidden] [--url-contains STR] [--timeout 10]
  zenctl page console <TAB_ID> [--level all|error|warn|log] | network <TAB_ID> [--failed-only] | storage <TAB_ID>
  zenctl page scroll <TAB_ID> <up|down|top|bottom|REF|SELECTOR> | press <TAB_ID> <KEY>
  zenctl page upload <TAB_ID> <REF|SELECTOR> <FILE...>
  zenctl page navigate <TAB_ID> <URL> | back <TAB_ID> | forward <TAB_ID>
  zenctl page select <TAB_ID> <REF|SELECTOR> <OPTION> | extract <TAB_ID> [--links] [--tables] [--selector SEL]
  zenctl page screenshot <TAB_ID> [--selector SEL] --out <PATH> [--scale 1.0]
  zenctl read <TAB_ID> [--outline | --section INDEX|QUERY]
  zenctl watch <TAB_ID> [--selector SEL] [--text STR] [--once] [--notify]
  zenctl workflows | run <WORKFLOW> [--tab TAB_ID] [--var KEY=VALUE...]
  zenctl logs [--limit 50] [--tool NAME] [--clear]

Sessions:
  zenctl session save <NAME> | list | show <NAME> | switch <NAME> [--keep-current] | delete <NAME>

Escape hatch (privileged chrome JS):
  zenctl eval '<JS body returning JSON>' [--arg <JSON>...]
";

fn main() -> ExitCode {
    let cli = Cli::parse();
    let cfg = ConnConfig {
        host: cli.host.clone(),
        port: cli.port,
        timeout: cli.timeout,
        json: cli.json,
    };

    let result = dispatch(cli, &cfg);
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            if let Some(m_err) = err.downcast_ref::<MarionetteError>() {
                if matches!(m_err, MarionetteError::ConnectionRefused { .. }) {
                    eprintln!("Error: {m_err}");
                    return ExitCode::from(2);
                }
            }
            eprintln!("Error: {err:#}");
            ExitCode::from(1)
        }
    }
}

fn dispatch(cli: Cli, cfg: &ConnConfig) -> anyhow::Result<()> {
    match cli.command {
        Command::Init {
            check,
            dry_run,
            uninstall,
            launch,
        } => {
            let report = run_init(
                InitOptions {
                    check,
                    dry_run,
                    uninstall,
                    launch,
                },
                &cfg.host,
                cfg.port,
            )?;
            if cfg.json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                print_init_report(&report);
            }
            Ok(())
        }
        Command::Launch {
            no_marionette,
            bin,
            wait,
        } => {
            let marionette = !no_marionette;
            let desc = launch_zen_with_mode(
                bin.as_deref(),
                marionette,
                &cfg.host,
                cfg.port,
                if marionette { wait } else { None },
            )?;
            if cfg.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "launched": true,
                        "marionette": marionette,
                        "command": desc,
                        "endpoint": format!("{}:{}", cfg.host, cfg.port),
                        "waitedSecs": if marionette { wait } else { None },
                    }))?
                );
            } else if marionette {
                println!("Launched Zen Browser ({desc}).");
                if let Some(secs) = wait {
                    println!(
                        "Marionette is reachable at {}:{} (waited up to {secs}s).",
                        cfg.host, cfg.port
                    );
                }
            } else {
                println!("Launched Zen Browser in clean mode without Marionette ({desc}).");
            }
            Ok(())
        }
        Command::Restart {
            no_marionette,
            marionette: _,
            bin,
            wait,
        } => {
            let enable_marionette = !no_marionette;
            let report = restart_zen(bin.as_deref(), enable_marionette, &cfg.host, cfg.port, wait)?;
            if cfg.json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                let mode = if report.marionette {
                    "with Marionette"
                } else {
                    "in clean mode (without Marionette)"
                };
                println!("Restarted Zen Browser {mode} ({}).", report.command);
                println!("Shutdown method:      {}", report.shutdown_method);
                println!(
                    "Marionette reachable: {} ({})",
                    if report.marionette_reachable { "yes" } else { "no" },
                    report.endpoint
                );
            }
            Ok(())
        }
        Command::Docs { short } => {
            if short {
                print!("{AI_GUIDE_SHORT}");
            } else {
                print!("{AI_GUIDE}");
            }
            Ok(())
        }
        Command::Status => status::status(cfg),
        Command::Workspaces => workspaces::list(cfg),
        Command::SwitchWs { workspace } => workspaces::switch(cfg, &workspace),
        Command::UnloadWs { workspace, other } => {
            workspaces::unload(cfg, workspace.as_deref(), other)
        }
        Command::WsCreate {
            name,
            icon,
            container,
            bg,
        } => workspaces::create(cfg, &name, icon.as_deref(), container, bg),
        Command::WsRename {
            workspace,
            new_name,
        } => workspaces::rename(cfg, &workspace, &new_name),
        Command::WsReorder {
            workspace,
            position,
        } => workspaces::reorder(cfg, &workspace, position),
        Command::WsDelete { workspace } => workspaces::delete(cfg, &workspace),
        Command::Tabs {
            ws,
            folder,
            pinned,
            unloaded,
            active,
            search,
            stale,
        } => {
            let stale_secs = stale
                .as_deref()
                .map(tabs::parse_duration_secs)
                .transpose()?;
            tabs::list(
                cfg,
                tabs::TabFilter {
                    ws: ws.as_deref(),
                    folder: folder.as_deref(),
                    pinned,
                    unloaded,
                    active,
                    search: search.as_deref(),
                    stale_secs,
                },
            )
        }
        Command::Open {
            urls,
            ws,
            folder,
            container,
            bg,
            pin,
        } => tabs::open(
            cfg,
            &urls,
            ws.as_deref(),
            folder.as_deref(),
            container.as_deref(),
            bg,
            pin,
        ),
        Command::Close {
            tab_ids,
            match_str,
            ws,
            folder,
            dry_run,
        } => tabs::close(
            cfg,
            &tab_ids,
            match_str.as_deref(),
            ws.as_deref(),
            folder.as_deref(),
            dry_run,
        ),
        Command::Activate { tab_id } => tabs::activate(cfg, &tab_id),
        Command::Move { tab_ids, to } => tabs::move_tabs(cfg, &tab_ids, &to),
        Command::Pin { tab_ids } => tabs::pin(cfg, &tab_ids),
        Command::Unpin { tab_ids } => tabs::unpin(cfg, &tab_ids),
        Command::Reload {
            tab_ids,
            bypass_cache,
        } => tabs::reload(cfg, &tab_ids, bypass_cache),
        Command::Unload { tab_ids } => tabs::unload(cfg, &tab_ids),
        Command::Read {
            tab_id,
            max_chars,
            outline,
            section,
        } => tabs::read(cfg, &tab_id, max_chars, outline, section.as_deref()),
        Command::SearchContent {
            query,
            ws,
            max_matches,
        } => tabs::search_content(cfg, &query, ws.as_deref(), max_matches),
        Command::Dedupe {
            ws,
            keep,
            include_pinned,
            dry_run,
        } => tabs::dedupe(cfg, ws.as_deref(), &keep, include_pinned, dry_run),
        Command::Sort { ws, by, reverse } => tabs::sort(cfg, ws.as_deref(), &by, reverse),
        Command::Split { tab_ids, layout } => tabs::split(cfg, &tab_ids, &layout),
        Command::Unsplit { tab_id } => tabs::unsplit(cfg, tab_id.as_deref()),
        Command::EssentialAdd { tab_ids } => tabs::essential_add(cfg, &tab_ids),
        Command::EssentialRemove {
            tab_ids,
            keep_pinned,
        } => tabs::essential_remove(cfg, &tab_ids, keep_pinned),
        Command::Audio => media_history::audio(cfg),
        Command::Mute {
            tab_ids,
            all,
            except,
            unmute,
        } => media_history::mute(cfg, &tab_ids, all, except.as_deref(), unmute),
        Command::Media { action, tab_id } => {
            media_history::media(cfg, &action, tab_id.as_deref())
        }
        Command::Downloads { limit, query } => {
            media_history::downloads(cfg, limit, query.as_deref())
        }
        Command::Bookmarks { command } => match command {
            BookmarkCommand::Search { query, limit } => {
                bookmarks::search(cfg, query.as_deref(), limit)
            }
            BookmarkCommand::Add { url, title, folder } => {
                bookmarks::add(cfg, &url, title.as_deref(), folder.as_deref())
            }
        },
        Command::History { query, limit } => media_history::history(cfg, query.as_deref(), limit),
        Command::Closed { limit } => media_history::closed(cfg, limit),
        Command::Reopen { count, index } => media_history::reopen(cfg, count, index),
        Command::Screenshot { tab_id, out, scale } => {
            extras::screenshot(cfg, tab_id.as_deref(), &out, scale)
        }
        Command::Containers => extras::containers(cfg),
        Command::ContainerCreate { name, color, icon } => {
            extras::container_create(cfg, &name, &color, &icon)
        }
        Command::Compact { mode } => extras::compact(cfg, mode.as_deref()),
        Command::ExportMd { ws, folder, out } => {
            extras::export_md(cfg, ws.as_deref(), folder.as_deref(), out.as_deref())
        }
        Command::Folders { ws } => folders::list(cfg, ws.as_deref()),
        Command::Folder { command } => match command {
            FolderCommand::List { ws } => folders::list(cfg, ws.as_deref()),
            FolderCommand::Create {
                name,
                tab_ids,
                ws,
                parent,
                icon,
                collapsed,
            } => folders::create(
                cfg,
                &name,
                &tab_ids,
                ws.as_deref(),
                parent.as_deref(),
                icon.as_deref(),
                collapsed,
            ),
            FolderCommand::Add { folder, tab_ids } => folders::add_tabs(cfg, &folder, &tab_ids),
            FolderCommand::Remove { tab_ids, unpin } => folders::remove_tabs(cfg, &tab_ids, unpin),
            FolderCommand::Rename { folder, new_name } => folders::rename(cfg, &folder, &new_name),
            FolderCommand::Icon {
                folder,
                icon,
                clear,
            } => folders::set_icon(cfg, &folder, icon.as_deref(), clear),
            FolderCommand::Move { folder, to } => folders::move_folder(cfg, &folder, &to),
            FolderCommand::Collapse { folder, all } => {
                folders::set_collapsed(cfg, folder.as_deref(), all, true)
            }
            FolderCommand::Expand { folder, all } => {
                folders::set_collapsed(cfg, folder.as_deref(), all, false)
            }
            FolderCommand::Unload { folder } => folders::unload(cfg, &folder),
            FolderCommand::Delete { folder, keep_tabs } => {
                folders::delete(cfg, &folder, keep_tabs)
            }
            FolderCommand::ExportBookmarks {
                folder,
                parent_title,
            } => bookmarks::export_bookmarks(cfg, &folder, parent_title.as_deref()),
            FolderCommand::ImportBookmarks {
                bookmark_folder,
                ws,
                name,
            } => bookmarks::import_bookmarks(cfg, &bookmark_folder, ws.as_deref(), name.as_deref()),
        },
        Command::Snapshot { command } => match command {
            SnapshotCommand::Save { name } => snapshots::save(cfg, name.as_deref()),
            SnapshotCommand::List => snapshots::list(cfg),
            SnapshotCommand::Show { name } => snapshots::show(cfg, &name),
            SnapshotCommand::Restore { name, ws } => snapshots::restore(cfg, &name, ws.as_deref()),
            SnapshotCommand::Delete { name } => snapshots::delete(cfg, &name),
        },
        Command::Session { command } => match command {
            SessionCommand::Save { name } => snapshots::session_save(cfg, &name),
            SessionCommand::List => snapshots::session_list(cfg),
            SessionCommand::Show { name } => snapshots::session_show(cfg, &name),
            SessionCommand::Switch { name, keep_current } => {
                snapshots::session_switch(cfg, &name, keep_current)
            }
            SessionCommand::Delete { name } => snapshots::session_delete(cfg, &name),
        },
        Command::Page { command } => match command {
            PageCommand::Inspect {
                tab_id,
                filter,
                limit,
            } => page::inspect(cfg, &tab_id, filter.as_deref(), limit),
            PageCommand::Click { tab_id, target } => page::click(cfg, &tab_id, &target),
            PageCommand::Type {
                tab_id,
                target,
                text,
                clear,
                enter,
            } => page::type_text(cfg, &tab_id, &target, &text, clear, enter),
            PageCommand::Wait {
                tab_id,
                text,
                selector,
                hidden,
                url_contains,
                timeout,
            } => page::wait(
                cfg,
                &tab_id,
                text.as_deref(),
                selector.as_deref(),
                hidden,
                url_contains.as_deref(),
                timeout,
            ),
            PageCommand::Fill {
                tab_id,
                fields_json,
                field,
                append,
                submit,
            } => page::fill(
                cfg,
                &tab_id,
                fields_json.as_deref(),
                &field,
                !append,
                submit,
            ),
            PageCommand::Console {
                tab_id,
                level,
                clear,
                limit,
            } => page::console(cfg, &tab_id, &level, clear, limit),
            PageCommand::Network {
                tab_id,
                failed_only,
                clear,
                limit,
            } => page::network(cfg, &tab_id, failed_only, clear, limit),
            PageCommand::Storage {
                tab_id,
                kind,
                filter,
                remove,
                clear,
                limit,
            } => page::storage(
                cfg,
                &tab_id,
                &kind,
                filter.as_deref(),
                remove.as_deref(),
                clear,
                limit,
            ),
            PageCommand::Scroll { tab_id, target } => page::scroll(cfg, &tab_id, &target),
            PageCommand::Press { tab_id, key } => page::press(cfg, &tab_id, &key),
            PageCommand::Upload {
                tab_id,
                target,
                files,
            } => page::upload(cfg, &tab_id, &target, &files),
            PageCommand::Navigate { tab_id, url } => page::navigate(cfg, &tab_id, &url),
            PageCommand::Back { tab_id } => page::go_history(cfg, &tab_id, false),
            PageCommand::Forward { tab_id } => page::go_history(cfg, &tab_id, true),
            PageCommand::Select {
                tab_id,
                target,
                option,
            } => page::select_option(cfg, &tab_id, &target, &option),
            PageCommand::Extract {
                tab_id,
                selector,
                links,
                tables,
                limit,
            } => page::extract(cfg, &tab_id, selector.as_deref(), links, tables, limit),
            PageCommand::Screenshot {
                tab_id,
                selector,
                out,
                scale,
            } => page::screenshot(cfg, &tab_id, selector.as_deref(), &out, scale),
        },
        Command::Eval { js, args } => eval::eval(cfg, &js, &args),
        Command::NativeHost => native_host::run_native_host(cfg.host.clone(), cfg.port, cfg.timeout),
        Command::Mcp { allow_eval } => mcp::run_mcp_server(cfg, allow_eval),
        Command::Watch {
            tab_id,
            selector,
            text,
            interval,
            timeout,
            once,
            notify,
        } => page::watch(
            cfg,
            &tab_id,
            selector.as_deref(),
            text.as_deref(),
            interval,
            timeout,
            once,
            notify,
        ),
        Command::Sleep { stale, ws, dry_run } => {
            tabs::sleep_stale(cfg, &stale, ws.as_deref(), dry_run)
        }
        Command::Rules { command } => match command {
            RuleCommand::List => rules::list(cfg),
            RuleCommand::Add {
                pattern,
                ws,
                folder,
            } => rules::add(cfg, &pattern, &ws, folder.as_deref()),
            RuleCommand::Remove { id_or_pattern } => rules::remove(cfg, &id_or_pattern),
        },
        Command::Tidy { ws, dry_run } => rules::tidy(cfg, ws.as_deref(), dry_run),
        Command::WsExport { ws, out } => snapshots::ws_export(cfg, ws.as_deref(), &out),
        Command::WsImport { file, name } => snapshots::ws_import(cfg, &file, name.as_deref()),
        Command::Workflows => workflows::list(cfg),
        Command::Run {
            workflow,
            tab,
            var,
        } => workflows::run(cfg, &workflow, tab.as_deref(), &var),
        Command::Logs { limit, tool, clear } => {
            audit::show_logs(cfg, limit, tool.as_deref(), clear)
        }
        Command::SelfUpdate { check, force, repo } => self_update::run(cfg, check, force, &repo),
    }
}
