mod app;
mod args;
mod backend;
mod theme;
mod ui;

use args::{CliConfig, CommandMode, HELP_TEXT, parse_args};
use backend::{
    BackendBridge,
    catalog::{PROVIDER_ORDER, apply_mode_patch, is_valid_provider, provider_meta},
    models::{ProviderOptions, ProviderStatus, RemoteHostStatus},
    profile::{ProfileHandle, list_plans_native},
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
        CommandMode::Print(prompt) => run_print_mode(&cfg, prompt),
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

    if let Err(err) = bridge.call("hub:send", &[req]) {
        eprintln!("quorum-cli: {err}");
        return 1;
    }

    let mut wrote_delta = false;
    let mut full_text = String::new();
    let mut ok = false;

    while let Ok(ev) = rx.recv() {
        if ev.channel != "hub:event" || ev.payload["runId"].as_str() != Some(run_id.as_str()) {
            continue;
        }
        let inner = &ev.payload["event"];
        if cfg.json {
            println!("{inner}");
            if inner["type"].as_str() == Some("done") {
                ok = inner["ok"].as_bool().unwrap_or(false);
                break;
            }
            continue;
        }
        match inner["type"].as_str().unwrap_or_default() {
            "text" => {
                if let Some(delta) = inner["delta"].as_str() {
                    wrote_delta = true;
                    full_text.push_str(delta);
                    print!("{delta}");
                    let _ = io::stdout().flush();
                }
            }
            "text_full" => {
                if let Some(text) = inner["text"].as_str() {
                    full_text = text.to_owned();
                }
            }
            "notice" if inner["level"].as_str() != Some("info") => {
                if let Some(t) = inner["text"].as_str() {
                    eprintln!("{t}");
                }
            }
            "done" => {
                ok = inner["ok"].as_bool().unwrap_or(false);
                if !ok && let Some(err) = inner["error"].as_str() {
                    eprintln!("quorum-cli: {err}");
                }
                break;
            }
            _ => {}
        }
    }

    if !cfg.json {
        if !wrote_delta && !full_text.is_empty() {
            print!("{full_text}");
        }
        if !full_text.ends_with('\n') {
            println!();
        }
    }
    let _ = bridge.call("store:ack", &[json!([run_id])]);
    if ok { 0 } else { 1 }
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
