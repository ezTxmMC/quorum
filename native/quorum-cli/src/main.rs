mod app;
mod args;
mod backend;
mod theme;
mod ui;

use args::{CliConfig, CommandMode, GoalCliArg, HELP_TEXT, ZipCliArg, parse_args};
use backend::{
    BackendBridge,
    catalog::{PROVIDER_ORDER, apply_mode_patch, is_valid_provider, provider_meta},
    models::{ProviderOptions, ProviderStatus, RemoteHostStatus},
    profile::{ProfileHandle, list_plans_native},
};
use quorum_core::goal::{
    DEFAULT_VERIFY_TIMEOUT_SECS, GoalState, GoalStatus, GoalStepDecision, GoalVerdict,
    build_initial_goal_prompt, evaluate_goal_turn, parse_goal_verdict, run_verify_command,
};
use quorum_core::workspace::sandbox_zip::{
    SandboxZipOptions, create_sandbox_zip, list_sandbox_exports,
};
use serde_json::{Value, json};
use std::{
    env,
    io::{self, IsTerminal, Read, Write},
    process::ExitCode,
    sync::mpsc,
    time::Duration,
};
use uuid::Uuid;

fn main() -> ExitCode {
    let cwd = env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
    let raw_args: Vec<String> = env::args().skip(1).collect();
    let cfg = parse_args(&raw_args, &cwd);

    if matches!(cfg.mode, CommandMode::Help) {
        print!("{HELP_TEXT}");
        return ExitCode::SUCCESS;
    }
    if matches!(cfg.mode, CommandMode::Version) {
        println!("{}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    if !cfg.errors.is_empty() {
        for err in &cfg.errors {
            eprintln!("quorum-cli: {err}");
        }
        return ExitCode::from(2);
    }

    let code = match &cfg.mode {
        CommandMode::ListProviders => run_list_providers(),
        CommandMode::ListChats => run_list_chats(&cfg),
        CommandMode::Plan(sub) => run_plan_cli(sub, &cfg.cwd),
        CommandMode::Zip(zip_arg) => run_zip_cli(&cfg, zip_arg),
        CommandMode::Print(prompt) => run_print_mode(&cfg, prompt),
        CommandMode::Goal(goal_arg) => run_goal_cli(&cfg, goal_arg),
        CommandMode::DaemonHost => run_daemon_host(&cfg),
        CommandMode::Tui => {
            if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
                eprintln!(
                    "quorum-cli: interaktives Terminal benötigt (nutze -p \"prompt\" oder --host --daemon für Skripte/Server)"
                );
                2
            } else {
                match app::run_tui(&cfg) {
                    Ok(exit) => exit,
                    Err(err) => {
                        eprintln!("quorum-cli: {err}");
                        1
                    }
                }
            }
        }
        CommandMode::Help | CommandMode::Version => 0,
    };
    ExitCode::from(code as u8)
}

fn run_list_providers() -> i32 {
    let (tx, _rx) = mpsc::channel();
    let (bridge, _data, _) = BackendBridge::start(tx);
    println!("{:<14} {:<18} {:<10} VERSION", "ID", "NAME", "STATUS");
    for pid in PROVIDER_ORDER {
        let pm = provider_meta(pid);
        let status = bridge
            .call("providers:status", &[Value::String(pid.to_owned())])
            .ok()
            .and_then(|v| serde_json::from_value::<ProviderStatus>(v).ok());
        let (st, ver) = match status {
            Some(s) if s.installed => ("bereit", s.version.unwrap_or_else(|| "–".to_owned())),
            Some(_) => ("fehlt", "–".to_owned()),
            None => ("unbekannt", "–".to_owned()),
        };
        println!("{:<14} {:<18} {:<10} {}", pid, pm.name, st, ver);
    }
    0
}

fn run_list_chats(cfg: &CliConfig) -> i32 {
    let (_handle, data) = ProfileHandle::open();
    let cwd = cfg.cwd.display().to_string();
    let mut sessions: Vec<_> = data
        .sessions
        .iter()
        .filter(|s| s.cwd == cwd || data.sessions.len() <= 20)
        .collect();
    sessions.sort_by_key(|s| std::cmp::Reverse(s.updated_at));
    if sessions.is_empty() {
        println!("Keine gespeicherten Chats vorhanden.");
        return 0;
    }
    for (idx, sess) in sessions.iter().take(25).enumerate() {
        let title = if sess.title.trim().is_empty() {
            "Neuer Chat"
        } else {
            sess.title.as_str()
        };
        let pin = if sess.pinned { "★ " } else { "  " };
        println!(
            "{:>2}. {pin}{:<44} [{} · {} Nachr.]",
            idx + 1,
            title.chars().take(44).collect::<String>(),
            sess.provider,
            sess.messages.len()
        );
    }
    0
}

fn run_zip_cli(cfg: &CliConfig, zip: &ZipCliArg) -> i32 {
    if zip.list_only {
        match list_sandbox_exports(&cfg.cwd) {
            Ok(entries) => {
                if cfg.json {
                    if let Ok(pretty) = serde_json::to_string_pretty(&entries) {
                        println!("{pretty}");
                    }
                    return 0;
                }
                if entries.is_empty() {
                    println!("Keine Sandbox-ZIPs unter .quorum/exports/ vorhanden.");
                    return 0;
                }
                for entry in entries {
                    println!(
                        "{:<36} {:>10}  {}",
                        entry.name,
                        format_bytes_short(entry.bytes),
                        entry.path
                    );
                }
                return 0;
            }
            Err(err) => {
                eprintln!("quorum-cli zip: {err}");
                return 1;
            }
        }
    }

    let options = SandboxZipOptions {
        output_path: zip.output_path.clone(),
        archive_name: zip.archive_name.clone(),
        subpaths: zip.subpaths.clone(),
        exclude_hidden: zip.exclude_hidden,
        include_secrets: zip.include_secrets,
        include_ignored: zip.include_ignored,
        excludes: zip.excludes.clone(),
    };
    match create_sandbox_zip(&cfg.cwd, &options) {
        Ok(report) => {
            if cfg.json {
                if let Ok(pretty) = serde_json::to_string_pretty(&report) {
                    println!("{pretty}");
                }
                return 0;
            }
            let saved_pct = if report.raw_bytes > 0 && report.compressed_bytes <= report.raw_bytes {
                100.0 * (1.0 - (report.compressed_bytes as f64 / report.raw_bytes as f64))
            } else {
                0.0
            };
            println!("Sandbox-ZIP erstellt: {}", report.output_path);
            println!(
                "  Dateien: {}  ·  {} -> {} ({saved_pct:.1}% gespart)  ·  {} ms",
                report.file_count,
                format_bytes_short(report.raw_bytes),
                format_bytes_short(report.compressed_bytes),
                report.duration_ms
            );
            println!(
                "  Schutz: {} Symlinks, {} sensible Dateien, {} ignorierte Einträge übersprungen",
                report.skipped_symlinks, report.skipped_sensitive, report.skipped_ignored
            );
            println!("  SHA-256: {}", report.sha256);
            0
        }
        Err(err) => {
            eprintln!("quorum-cli zip: {err}");
            1
        }
    }
}

fn format_bytes_short(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        return format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0));
    }
    if bytes >= 1024 {
        return format!("{:.1} KB", bytes as f64 / 1024.0);
    }
    format!("{bytes} B")
}

fn run_plan_cli(sub: &[String], cwd: &std::path::Path) -> i32 {
    let cmd = sub.first().map(String::as_str).unwrap_or("--help");
    match cmd {
        "list" => {
            let filter = sub.get(1).map(String::as_str);
            let plans = list_plans_native(filter);
            let payload: Vec<Value> = plans
                .into_iter()
                .map(|p| {
                    json!({
                        "id": p.id,
                        "title": p.title,
                        "status": p.status,
                        "workspaceRoot": p.workspace_root,
                        "summary": p.summary,
                        "steps": p.steps,
                    })
                })
                .collect();
            if let Ok(pretty) = serde_json::to_string_pretty(&payload) {
                println!("{pretty}");
            }
            0
        }
        "show" => {
            let Some(id) = sub.get(1) else {
                eprintln!("Usage: quorum-cli plan show <plan-id>");
                return 2;
            };
            let plans = list_plans_native(None);
            let Some(found) = plans.into_iter().find(|p| p.id == *id) else {
                eprintln!("Plan nicht gefunden: {id}");
                return 1;
            };
            if let Ok(pretty) = serde_json::to_string_pretty(&json!({
                "id": found.id,
                "title": found.title,
                "status": found.status,
                "workspaceRoot": found.workspace_root,
                "summary": found.summary,
                "steps": found.steps,
            })) {
                println!("{pretty}");
            }
            0
        }
        _ => {
            println!(
                "Usage:\n  quorum-cli plan list [workspace]\n  quorum-cli plan show <plan-id>\n  (Workspace: {})",
                cwd.display()
            );
            0
        }
    }
}

fn run_print_mode(cfg: &CliConfig, raw_prompt: &str) -> i32 {
    let mut prompt = if raw_prompt == "-" {
        String::new()
    } else {
        raw_prompt.to_owned()
    };
    if !cfg.rest.is_empty() {
        if !prompt.is_empty() {
            prompt.push(' ');
        }
        prompt.push_str(&cfg.rest.join(" "));
    }
    if (raw_prompt == "-" || prompt.trim().is_empty()) && !io::stdin().is_terminal() {
        let mut piped = String::new();
        let _ = io::stdin().read_to_string(&mut piped);
        if !piped.trim().is_empty() {
            if !prompt.is_empty() {
                prompt.push_str("\n\n");
            }
            prompt.push_str(&piped);
        }
    }
    if prompt.trim().is_empty() {
        eprintln!("quorum-cli: empty prompt");
        return 2;
    }

    let (tx, rx) = mpsc::channel();
    let (bridge, data, _) = BackendBridge::start(tx);
    if !bridge.has_service() {
        eprintln!(
            "quorum-cli: {}",
            bridge
                .service_error
                .as_deref()
                .unwrap_or("Quorum-Service nicht verfügbar")
        );
        return 1;
    }

    let provider = cfg
        .provider
        .as_deref()
        .filter(|p| is_valid_provider(p))
        .unwrap_or(data.settings.default_provider.as_str())
        .to_owned();
    let mut opts = data
        .settings
        .provider_defaults
        .get(&provider)
        .cloned()
        .unwrap_or_else(ProviderOptions::default);
    opts.system_prompt = quorum_core::profile::compose_system_prompt(
        data.settings.system_prompt.as_deref(),
        opts.system_prompt.as_deref(),
        None,
    );
    if let Some(ref m) = cfg.model {
        opts.model = Some(m.clone());
    }
    if let Some(ref e) = cfg.effort {
        opts.effort = Some(e.clone());
    }
    let perm = cfg.permission.as_deref().unwrap_or("plan");
    apply_mode_patch(&provider, perm, &mut opts);

    let run_id = Uuid::new_v4().to_string();
    let req = json!({
        "runId": run_id,
        "provider": provider,
        "prompt": prompt,
        "cwd": cfg.cwd.display().to_string(),
        "options": opts,
    });

    let (ok, full_text, _) = execute_single_headless_turn(&bridge, &rx, &run_id, req, cfg.json);
    if !cfg.json && !full_text.ends_with('\n') {
        println!();
    }
    if ok { 0 } else { 1 }
}

fn execute_single_headless_turn(
    bridge: &BackendBridge,
    rx: &mpsc::Receiver<backend::BackendEvent>,
    run_id: &str,
    req: Value,
    json_mode: bool,
) -> (bool, String, Option<String>) {
    if let Err(err) = bridge.call("hub:run", &[req]) {
        eprintln!("quorum-cli: {err}");
        return (false, String::new(), None);
    }

    let mut wrote_delta = false;
    let mut full_text = String::new();
    let mut ok = false;
    let mut provider_session: Option<String> = None;

    'outer: while let Ok(ev) = rx.recv() {
        let mut items: Vec<(&str, &Value)> = Vec::new();
        if ev.channel == "hub:batch" {
            if let Some(arr) = ev.payload.as_array() {
                for item in arr {
                    if let Some(rid) = item["runId"].as_str() {
                        items.push((rid, &item["event"]));
                    }
                }
            } else if let Some(arr) = ev.payload["events"].as_array() {
                let top_run = ev.payload["runId"].as_str().unwrap_or_default();
                for item in arr {
                    let rid = item["runId"].as_str().unwrap_or(top_run);
                    let inner = item.get("event").unwrap_or(item);
                    items.push((rid, inner));
                }
            }
        } else if ev.channel == "hub:event"
            && let Some(rid) = ev.payload["runId"].as_str()
        {
            items.push((rid, &ev.payload["event"]));
        }

        for (rid, inner) in items {
            if rid != run_id {
                continue;
            }
            if inner["type"].as_str() == Some("session")
                && let Some(psid) = inner["sessionId"].as_str()
            {
                provider_session = Some(psid.to_owned());
            }
            match inner["type"].as_str().unwrap_or_default() {
                "text" => {
                    if let Some(delta) = inner["delta"].as_str() {
                        full_text.push_str(delta);
                        if !json_mode {
                            wrote_delta = true;
                            print!("{delta}");
                            let _ = io::stdout().flush();
                        }
                    }
                }
                "text_full" => {
                    if let Some(text) = inner["text"].as_str() {
                        full_text = text.to_owned();
                    }
                }
                "notice" if !json_mode && inner["level"].as_str() != Some("info") => {
                    if let Some(t) = inner["text"].as_str() {
                        eprintln!("{t}");
                    }
                }
                "done" => {
                    ok = inner["ok"].as_bool().unwrap_or(false);
                    if json_mode {
                        println!("{inner}");
                    } else if !ok && let Some(err) = inner["error"].as_str() {
                        eprintln!("quorum-cli: {err}");
                    }
                    break 'outer;
                }
                _ => {}
            }
            if json_mode {
                println!("{inner}");
            }
        }
    }

    if !json_mode && !wrote_delta && !full_text.is_empty() {
        print!("{full_text}");
    }
    (ok, full_text, provider_session)
}

fn run_goal_cli(cfg: &CliConfig, goal_arg: &GoalCliArg) -> i32 {
    let (tx, rx) = mpsc::channel();
    let (bridge, data, _) = BackendBridge::start(tx);
    if !bridge.has_service() {
        eprintln!(
            "quorum-cli goal: {}",
            bridge
                .service_error
                .as_deref()
                .unwrap_or("Quorum-Service nicht verfügbar")
        );
        return 1;
    }

    let provider = cfg
        .provider
        .as_deref()
        .filter(|p| is_valid_provider(p))
        .unwrap_or(data.settings.default_provider.as_str())
        .to_owned();
    let mut opts = data
        .settings
        .provider_defaults
        .get(&provider)
        .cloned()
        .unwrap_or_else(ProviderOptions::default);
    opts.system_prompt = quorum_core::profile::compose_system_prompt(
        data.settings.system_prompt.as_deref(),
        opts.system_prompt.as_deref(),
        None,
    );
    if let Some(ref m) = cfg.model {
        opts.model = Some(m.clone());
    }
    if let Some(ref e) = cfg.effort {
        opts.effort = Some(e.clone());
    }
    if let Some(ref mode) = cfg.permission {
        apply_mode_patch(&provider, mode, &mut opts);
    }

    let mut state = GoalState::new(
        goal_arg.objective.clone(),
        goal_arg.verify_cmd.clone(),
        goal_arg.max_iterations,
    );
    let mut next_prompt = build_initial_goal_prompt(&state);
    let mut provider_session: Option<String> = None;

    loop {
        if cfg.json {
            println!(
                "{}",
                json!({
                    "type": "goal_round",
                    "iteration": state.iteration,
                    "maxIterations": state.max_iterations,
                    "objective": state.objective,
                })
            );
        } else {
            eprintln!(
                "\n=== 🎯 Quorum Zielmodus · {} ===",
                state.format_progress()
            );
        }

        let run_id = Uuid::new_v4().to_string();
        let mut req = json!({
            "runId": run_id,
            "provider": provider,
            "prompt": next_prompt,
            "cwd": cfg.cwd.display().to_string(),
            "options": opts,
        });
        if let Some(ref psid) = provider_session {
            req["resume"] = json!({ "sessionId": psid });
        }

        let (ok, assistant_text, new_psid) =
            execute_single_headless_turn(&bridge, &rx, &run_id, req, cfg.json);
        if let Some(psid) = new_psid {
            provider_session = Some(psid);
        }
        if !cfg.json && !assistant_text.ends_with('\n') {
            println!();
        }

        let verify_result = if ok
            && matches!(
                parse_goal_verdict(&assistant_text),
                GoalVerdict::Achieved { .. }
            )
            && let Some(cmd) = state.verify_cmd.as_deref()
        {
            if !cfg.json {
                eprintln!("==> Prüfe Abnahmebefehl: {cmd}");
            }
            let out = run_verify_command(cmd, &cfg.cwd, DEFAULT_VERIFY_TIMEOUT_SECS);
            if cfg.json {
                println!("{}", json!({ "type": "goal_verify", "result": out }));
            } else {
                eprintln!(
                    "==> Verify {}: {} ({} ms)",
                    if out.ok { "OK" } else { "FEHLGESCHLAGEN" },
                    out.command,
                    out.duration_ms
                );
            }
            Some(out)
        } else {
            None
        };

        let run_err = (!ok).then_some("Anbieter-Lauf fehlgeschlagen");
        match evaluate_goal_turn(
            &mut state,
            &assistant_text,
            ok,
            run_err,
            verify_result.as_ref(),
        ) {
            GoalStepDecision::Continue { prompt, .. } => {
                next_prompt = prompt;
            }
            GoalStepDecision::Finished { status, summary } => {
                if cfg.json {
                    println!(
                        "{}",
                        json!({
                            "type": "goal_done",
                            "status": status,
                            "summary": summary,
                            "iterations": state.iteration,
                        })
                    );
                } else {
                    eprintln!("\n=== 🎯 {summary} ===");
                }
                return if status == GoalStatus::Achieved { 0 } else { 1 };
            }
        }
    }
}

fn run_daemon_host(cfg: &CliConfig) -> i32 {
    let mut app = app::QuorumTuiApp::new(cfg);
    if !app.backend.has_service() {
        eprintln!(
            "quorum-cli --daemon: {}",
            app.backend
                .service_error
                .as_deref()
                .unwrap_or("Node-Service nicht verfügbar")
        );
        return 1;
    }

    if let Some(ref pw) = cfg.host.password {
        let _ = app
            .backend
            .call("remote:set-password", &[Value::String(pw.clone())]);
    }
    let _ = app.backend.adopt_settings(&app.data.settings);
    if let Ok(val) = app.backend.call("remote:status", &[])
        && let Ok(st) = serde_json::from_value::<RemoteHostStatus>(val)
    {
        app.remote_host = st;
    }
    app.push_remote_snapshot();

    println!(
        "Quorum Remote Host aktiv (Port {}, Code: {})",
        app.remote_host.port, app.remote_host.pairing_code
    );
    if !app.remote_host.addresses.is_empty() {
        println!("LAN-Adressen: {}", app.remote_host.addresses.join(", "));
    }
    if app.remote_host.relay_enabled {
        println!(
            "Relay: {} (Code: {})",
            app.remote_host.relay_url, app.remote_host.relay_code
        );
    }
    println!("Läuft im Headless-Server-Modus. Ctrl+C zum Beenden.");

    loop {
        if let Ok(ev) = app.backend_rx.recv_timeout(Duration::from_millis(250)) {
            match ev.channel.as_str() {
                "hub:batch" => {
                    app.handle_hub_batch(&ev.payload);
                    app.push_remote_snapshot();
                }
                "hub:event" => {
                    app.handle_hub_event(&ev.payload);
                    app.push_remote_snapshot();
                }
                "remote:command" => app.handle_incoming_remote_command(&ev.payload),
                "remote:status" => {
                    if let Ok(st) = serde_json::from_value::<RemoteHostStatus>(ev.payload) {
                        app.remote_host = st;
                        app.push_remote_snapshot();
                    }
                }
                _ => {}
            }
        }
        app.flush_profile();
    }
}
