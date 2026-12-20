use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZipCliArg {
    pub output_path: Option<PathBuf>,
    pub archive_name: Option<String>,
    pub subpaths: Vec<PathBuf>,
    pub exclude_hidden: bool,
    pub include_secrets: bool,
    pub include_ignored: bool,
    pub excludes: Vec<String>,
    pub list_only: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GoalCliArg {
    pub objective: String,
    pub max_iterations: u32,
    pub verify_cmd: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandMode {
    Tui,
    Print(String),
    Goal(GoalCliArg),
    DaemonHost,
    Plan(Vec<String>),
    Zip(ZipCliArg),
    ListProviders,
    ListChats,
    Help,
    Version,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteConnectArg {
    pub target: String,
    pub password: Option<String>,
    pub code: Option<String>,
    pub relay_url: Option<String>,
    pub relay_code: Option<String>,
    pub device_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostServerArg {
    pub enable: bool,
    pub port: Option<u16>,
    pub password: Option<String>,
    pub relay_url: Option<String>,
    pub relay_code: Option<String>,
}

#[derive(Clone, Debug)]
pub struct CliConfig {
    pub mode: CommandMode,
    pub cwd: PathBuf,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub permission: Option<String>,
    pub continue_last: bool,
    pub json: bool,
    pub theme_override: Option<String>,
    pub start_tab: Option<String>,
    pub initial_goal: Option<GoalCliArg>,
    pub connect: Option<RemoteConnectArg>,
    pub host: HostServerArg,
    pub rest: Vec<String>,
    pub errors: Vec<String>,
}

pub const HELP_TEXT: &str = "\
Quorum CLI — Fullscreen Terminal Workspace & Remote-Server Runner

Usage:
  quorum-cli [folder]                        Launch fullscreen animated Quorum TUI
  quorum-cli -c [folder]                     Resume the latest chat for this folder
  quorum-cli -p \"prompt\" [folder]            One-shot answer on stdout (\"-p -\" reads stdin)
  quorum-cli goal \"<objective>\" [folder]     Autonomous goal loop until exact objective is achieved
  quorum-cli --goal \"<objective>\" [folder]   Launch fullscreen TUI and start goal loop immediately
  quorum-cli --connect <host:port>           Connect TUI directly to a remote Quorum host
  quorum-cli --relay <url> --relay-code <c>  Connect TUI through a Quorum Relay server
  quorum-cli --host [--daemon]               Run Quorum Remote Host (in TUI or headless daemon)
  quorum-cli providers                       List installed AI providers & detected models
  quorum-cli chats [folder]                  List chats stored in the shared Quorum profile
  quorum-cli plan <subcommand>               Manage persistent workspace plans (JSON)
  quorum-cli zip [folder] [options]          Create isolated .zip archive in .quorum sandbox

Zip Options:
  -o, --out <file.zip>       Explicit output archive path (default: .quorum/exports/<name>.zip)
      --name <stem>          Archive base name inside .quorum/exports/
      --path <rel>           Archive only specific relative file/folder (repeatable)
      --exclude <pattern>    Exclude filename, path or *.ext (repeatable)
      --exclude-hidden       Skip all dotfiles and hidden directories
      --include-secrets      Include .env / key / pem files (blocked by default)
      --include-ignored      Include build/cache dirs like target, node_modules, dist
      --list                 List existing exports in .quorum/exports/
      --json                 Print machine-readable JSON report

Options:
  -C, --cwd <dir>            Working directory (alternative to positional folder)
  -P, --provider <id>        claude | codex | antigravity | kimi | opencode | acp | ollama | local | api
  -m, --model <id>           Model ID
      --effort <level>       Effort level (low | medium | high | xhigh | max)
      --permission <mode>    Permission mode (ask | edit | plan | yolo | auto | noask | full)
  -c, --continue             Continue the most recent chat in the working directory
  -p, --print <prompt>       Non-interactive one-shot mode (use '-' to read from stdin)
      --goal <objective>     Start autonomous goal loop in TUI (or headless with `goal` subcommand)
      --max-iterations <N>   Max goal rounds (default: 12, 0 = unlimited)
      --verify <command>     Shell command that must exit 0 before goal is accepted
      --json                 With -p / goal: stream raw JSONL events
      --theme <dark|light>   Override TUI color theme
      --tab <name>           Start view: chat | remote | workflows | usage | plans | tools | settings
      --connect <host:port>  Remote LAN host to connect to on startup
      --password <secret>    Host password (for --connect or --host)
      --code <6-digits>      Pairing code (for --connect)
      --relay <ws-url>       Relay server WebSocket URL (ws:// or wss://)
      --relay-code <code>    Relay room code
      --device <name>        Device name shown on the remote host
      --host                 Enable Remote Host on startup
      --port <1-65535>       Remote Host LAN port (default: 4889)
      --daemon               Headless server mode (with --host, no TUI)
  -h, --help                 Show this help
  -v, --version              Show version

TUI Keys:
  Ctrl+K  Command Palette    Ctrl+M / F2  Model & Mode Picker    Ctrl+B  Toggle Sidebar
  Ctrl+G  Files/Git/Agents   Ctrl+T/W     New / Close Chat Tab   F1      Shortcuts Help
  F4..F9  Remote / Workflows / Usage / Tools / Plans / Settings  Ctrl+Q  Quit
";

pub fn parse_args(argv: &[String], base_cwd: &Path) -> CliConfig {
    let mut cfg = CliConfig {
        mode: CommandMode::Tui,
        cwd: base_cwd.to_path_buf(),
        provider: None,
        model: None,
        effort: None,
        permission: None,
        continue_last: false,
        json: false,
        theme_override: None,
        start_tab: None,
        initial_goal: None,
        connect: None,
        host: HostServerArg {
            enable: false,
            port: None,
            password: None,
            relay_url: None,
            relay_code: None,
        },
        rest: Vec::new(),
        errors: Vec::new(),
    };

    if let Some(first) = argv.first() {
        match first.as_str() {
            "plan" => {
                cfg.mode = CommandMode::Plan(argv[1..].to_vec());
                return cfg;
            }
            "providers" => {
                cfg.mode = CommandMode::ListProviders;
                return cfg;
            }
            "chats" => {
                cfg.mode = CommandMode::ListChats;
                if let Some(folder) = argv.get(1) {
                    apply_folder(&mut cfg, folder, base_cwd);
                }
                return cfg;
            }
            "zip" => {
                parse_zip_subcommand(&mut cfg, &argv[1..], base_cwd);
                return cfg;
            }
            "goal" => {
                parse_goal_subcommand(&mut cfg, &argv[1..], base_cwd);
                return cfg;
            }
            _ => {}
        }
    }

    let mut connect_target: Option<String> = None;
    let mut connect_password: Option<String> = None;
    let mut connect_code: Option<String> = None;
    let mut relay_url: Option<String> = None;
    let mut relay_code: Option<String> = None;
    let mut device_name: Option<String> = None;
    let mut daemon = false;
    let mut folder_explicit: Option<String> = None;
    let mut positional: Vec<String> = Vec::new();
    let mut print_prompt: Option<String> = None;
    let mut goal_objective: Option<String> = None;
    let mut goal_max_iterations = quorum_core::goal::DEFAULT_GOAL_MAX_ITERATIONS;
    let mut goal_verify_cmd: Option<String> = None;

    let mut idx = 0;
    while idx < argv.len() {
        let arg = &argv[idx];
        if arg == "--" {
            positional.extend(argv[idx + 1..].iter().cloned());
            break;
        }
        if !arg.starts_with('-') || arg == "-" {
            positional.push(arg.clone());
            idx += 1;
            continue;
        }

        let (flag, inline) = split_flag(arg);
        let mut take_value = |flag_name: &str, errors: &mut Vec<String>| -> Option<String> {
            if let Some(val) = inline {
                return Some(val.to_owned());
            }
            let Some(next) = argv.get(idx + 1) else {
                errors.push(format!("{flag_name} requires a value"));
                return None;
            };
            if next.starts_with('-') && next != "-" {
                errors.push(format!("{flag_name} requires a value"));
                return None;
            }
            idx += 1;
            Some(next.clone())
        };

        match flag {
            "-h" | "--help" => cfg.mode = CommandMode::Help,
            "-v" | "--version" => cfg.mode = CommandMode::Version,
            "--tui" | "-t" => {}
            "-c" | "--continue" => cfg.continue_last = true,
            "--json" => cfg.json = true,
            "--host" => cfg.host.enable = true,
            "--daemon" => daemon = true,
            "-p" | "--print" => {
                if let Some(v) = take_value(flag, &mut cfg.errors) {
                    print_prompt = Some(v);
                }
            }
            "--goal" => {
                if let Some(v) = take_value(flag, &mut cfg.errors) {
                    goal_objective = Some(v);
                }
            }
            "--max" | "--max-iterations" => {
                if let Some(raw) = take_value(flag, &mut cfg.errors) {
                    match raw.parse::<u32>() {
                        Ok(n) => goal_max_iterations = n,
                        Err(_) => cfg.errors.push(format!("Invalid max-iterations: {raw}")),
                    }
                }
            }
            "--unlimited" => goal_max_iterations = 0,
            "--verify" | "--check" => {
                if let Some(v) = take_value(flag, &mut cfg.errors) {
                    let trimmed = v.trim();
                    if !trimmed.is_empty() {
                        goal_verify_cmd = Some(trimmed.to_owned());
                    }
                }
            }
            "-C" | "--cwd" | "--folder" => {
                folder_explicit = take_value(flag, &mut cfg.errors);
            }
            "-P" | "--provider" => cfg.provider = take_value(flag, &mut cfg.errors),
            "-m" | "--model" => cfg.model = take_value(flag, &mut cfg.errors),
            "--effort" => cfg.effort = take_value(flag, &mut cfg.errors),
            "--permission" => cfg.permission = take_value(flag, &mut cfg.errors),
            "--theme" => cfg.theme_override = take_value(flag, &mut cfg.errors),
            "--tab" => cfg.start_tab = take_value(flag, &mut cfg.errors),
            "--connect" => connect_target = take_value(flag, &mut cfg.errors),
            "--password" => connect_password = take_value(flag, &mut cfg.errors),
            "--code" => connect_code = take_value(flag, &mut cfg.errors),
            "--relay" | "--relay-url" => relay_url = take_value(flag, &mut cfg.errors),
            "--relay-code" => relay_code = take_value(flag, &mut cfg.errors),
            "--device" => device_name = take_value(flag, &mut cfg.errors),
            "--port" => {
                if let Some(raw) = take_value(flag, &mut cfg.errors) {
                    match raw.parse::<u16>() {
                        Ok(port) if port > 0 => cfg.host.port = Some(port),
                        _ => cfg.errors.push(format!("Invalid port: {raw}")),
                    }
                }
            }
            _ => cfg.errors.push(format!("Unknown option: {arg}")),
        }
        idx += 1;
    }

    if let Some(folder) = folder_explicit {
        apply_folder(&mut cfg, &folder, base_cwd);
    } else if let Some(first_pos) = positional.first() {
        let resolved = resolve_path(first_pos, base_cwd);
        if resolved.exists() {
            cfg.cwd = if resolved.is_dir() {
                resolved
            } else {
                resolved.parent().unwrap_or(base_cwd).to_path_buf()
            };
            positional.remove(0);
        }
    }

    cfg.rest = positional;

    if let Some(obj) = goal_objective {
        let arg = GoalCliArg {
            objective: obj,
            max_iterations: goal_max_iterations,
            verify_cmd: goal_verify_cmd,
        };
        if print_prompt.is_some() {
            cfg.mode = CommandMode::Goal(arg);
        } else {
            cfg.initial_goal = Some(arg);
        }
    }

    if let Some(prompt) = print_prompt {
        if !matches!(cfg.mode, CommandMode::Goal(_)) {
            cfg.mode = CommandMode::Print(prompt);
        }
    } else if daemon {
        cfg.host.enable = true;
        cfg.mode = CommandMode::DaemonHost;
    } else if !cfg.rest.is_empty() && matches!(cfg.mode, CommandMode::Tui) {
        let missing = resolve_path(&cfg.rest[0], base_cwd);
        cfg.errors
            .push(format!("Path not found: {}", missing.display()));
    }

    if cfg.host.enable {
        cfg.host.password = connect_password.clone();
        cfg.host.relay_url = relay_url.clone();
        cfg.host.relay_code = relay_code.clone();
    }

    if let Some(target) = connect_target {
        cfg.connect = Some(RemoteConnectArg {
            target,
            password: connect_password,
            code: connect_code,
            relay_url: None,
            relay_code: None,
            device_name,
        });
    } else if !cfg.host.enable
        && let (Some(url), Some(code)) = (relay_url, relay_code)
    {
        cfg.connect = Some(RemoteConnectArg {
            target: String::new(),
            password: connect_password,
            code: connect_code,
            relay_url: Some(url),
            relay_code: Some(code),
            device_name,
        });
    }

    cfg
}

fn split_flag(arg: &str) -> (&str, Option<&str>) {
    if !arg.starts_with("--") {
        return (arg, None);
    }
    match arg.split_once('=') {
        Some((flag, value)) => (flag, Some(value)),
        None => (arg, None),
    }
}

fn parse_goal_subcommand(cfg: &mut CliConfig, argv: &[String], base_cwd: &Path) {
    let mut max_iterations = quorum_core::goal::DEFAULT_GOAL_MAX_ITERATIONS;
    let mut verify_cmd: Option<String> = None;
    let mut folder_explicit: Option<String> = None;
    let mut objective_parts: Vec<String> = Vec::new();

    let mut idx = 0usize;
    while idx < argv.len() {
        let raw = &argv[idx];
        if raw == "-h" || raw == "--help" {
            cfg.mode = CommandMode::Help;
            return;
        }
        if raw == "--json" {
            cfg.json = true;
            idx += 1;
            continue;
        }
        if raw == "--unlimited" || raw == "--infinite" {
            max_iterations = 0;
            idx += 1;
            continue;
        }
        let (flag, inline) = split_flag(raw);
        let mut take_val = |flag_name: &str, errors: &mut Vec<String>| -> Option<String> {
            if let Some(v) = inline {
                return Some(v.to_owned());
            }
            let Some(next) = argv.get(idx + 1) else {
                errors.push(format!("{flag_name} needs a value"));
                return None;
            };
            idx += 1;
            Some(next.clone())
        };
        match flag {
            "-C" | "--cwd" | "--folder" => folder_explicit = take_val(flag, &mut cfg.errors),
            "-P" | "--provider" => cfg.provider = take_val(flag, &mut cfg.errors),
            "-m" | "--model" => cfg.model = take_val(flag, &mut cfg.errors),
            "--effort" => cfg.effort = take_val(flag, &mut cfg.errors),
            "--permission" => cfg.permission = take_val(flag, &mut cfg.errors),
            "--max" | "--max-iterations" => {
                if let Some(val) = take_val(flag, &mut cfg.errors) {
                    match val.parse::<u32>() {
                        Ok(n) => max_iterations = n,
                        Err(_) => cfg.errors.push(format!("Invalid max-iterations: {val}")),
                    }
                }
            }
            "--verify" | "--check" => {
                if let Some(val) = take_val(flag, &mut cfg.errors) {
                    let trimmed = val.trim();
                    if !trimmed.is_empty() {
                        verify_cmd = Some(trimmed.to_owned());
                    }
                }
            }
            other if other.starts_with('-') => {
                cfg.errors.push(format!("Unknown goal option: {other}"));
            }
            positional => objective_parts.push(positional.to_owned()),
        }
        idx += 1;
    }

    if let Some(folder) = folder_explicit {
        apply_folder(cfg, &folder, base_cwd);
    } else if objective_parts.len() >= 2
        && let Some(last) = objective_parts.last()
    {
        let candidate = resolve_path(last, base_cwd);
        if candidate.is_dir() {
            cfg.cwd = candidate;
            objective_parts.pop();
        }
    }

    let objective = objective_parts.join(" ").trim().to_owned();
    if objective.is_empty() {
        cfg.errors.push(
            "goal requires an objective (e.g. quorum-cli goal \"Alle Tests reparieren\")"
                .to_owned(),
        );
        return;
    }
    cfg.mode = CommandMode::Goal(GoalCliArg {
        objective,
        max_iterations,
        verify_cmd,
    });
}

fn parse_zip_subcommand(cfg: &mut CliConfig, argv: &[String], base_cwd: &Path) {
    let mut zip_arg = ZipCliArg {
        output_path: None,
        archive_name: None,
        subpaths: Vec::new(),
        exclude_hidden: false,
        include_secrets: false,
        include_ignored: false,
        excludes: Vec::new(),
        list_only: false,
    };
    let mut folder_set = false;
    let mut idx = 0usize;
    while idx < argv.len() {
        let raw = &argv[idx];
        if raw == "-h" || raw == "--help" {
            cfg.mode = CommandMode::Help;
            return;
        }
        if raw == "--json" {
            cfg.json = true;
            idx += 1;
            continue;
        }
        if raw == "--exclude-hidden" {
            zip_arg.exclude_hidden = true;
            idx += 1;
            continue;
        }
        if raw == "--include-secrets" {
            zip_arg.include_secrets = true;
            idx += 1;
            continue;
        }
        if raw == "--include-ignored" {
            zip_arg.include_ignored = true;
            idx += 1;
            continue;
        }
        if raw == "--list" {
            zip_arg.list_only = true;
            idx += 1;
            continue;
        }
        let (flag, inline) = if raw.starts_with("--")
            && let Some((left, right)) = raw.split_once('=')
        {
            (left, Some(right.to_owned()))
        } else {
            (raw.as_str(), None)
        };
        let mut take_val = |flag_name: &str| -> Option<String> {
            if let Some(val) = inline.clone() {
                return Some(val);
            }
            let Some(next) = argv.get(idx + 1) else {
                cfg.errors.push(format!("{flag_name} needs a value"));
                return None;
            };
            idx += 1;
            Some(next.clone())
        };
        match flag {
            "-o" | "--out" | "--output" => {
                if let Some(val) = take_val(flag) {
                    zip_arg.output_path = Some(PathBuf::from(val));
                }
            }
            "--name" => {
                if let Some(val) = take_val(flag) {
                    zip_arg.archive_name = Some(val);
                }
            }
            "-C" | "--cwd" | "--folder" => {
                if let Some(val) = take_val(flag) {
                    apply_folder(cfg, &val, base_cwd);
                    folder_set = true;
                }
            }
            "--path" => {
                if let Some(val) = take_val(flag) {
                    zip_arg.subpaths.push(PathBuf::from(val));
                }
            }
            "--exclude" => {
                if let Some(val) = take_val(flag) {
                    zip_arg.excludes.push(val);
                }
            }
            other if other.starts_with('-') => {
                cfg.errors.push(format!("Unknown zip option: {other}"));
            }
            positional => {
                if !folder_set {
                    apply_folder(cfg, positional, base_cwd);
                    folder_set = true;
                } else {
                    zip_arg.subpaths.push(PathBuf::from(positional));
                }
            }
        }
        idx += 1;
    }
    cfg.mode = CommandMode::Zip(zip_arg);
}

fn apply_folder(cfg: &mut CliConfig, raw: &str, base_cwd: &Path) {
    let resolved = resolve_path(raw, base_cwd);
    if !resolved.exists() || !resolved.is_dir() {
        cfg.errors
            .push(format!("Folder not found: {}", resolved.display()));
        return;
    }
    cfg.cwd = resolved;
}

pub fn resolve_path(raw: &str, base_cwd: &Path) -> PathBuf {
    if raw == "~"
        && let Some(home) = home_dir()
    {
        return home;
    }
    if let Some(rest) = raw.strip_prefix("~/")
        && let Some(home) = home_dir()
    {
        return home.join(rest);
    }
    let path = PathBuf::from(raw);
    if path.is_absolute() {
        return path;
    }
    base_cwd.join(path)
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tui_print_connect_and_host_flags() {
        let base = std::env::temp_dir();
        let args = vec![
            "-P".to_owned(),
            "kimi".to_owned(),
            "-m".to_owned(),
            "kimi-k3.1-pro".to_owned(),
            "--effort=high".to_owned(),
            "-c".to_owned(),
        ];
        let cfg = parse_args(&args, &base);
        assert_eq!(cfg.mode, CommandMode::Tui);
        assert_eq!(cfg.provider.as_deref(), Some("kimi"));
        assert_eq!(cfg.model.as_deref(), Some("kimi-k3.1-pro"));
        assert_eq!(cfg.effort.as_deref(), Some("high"));
        assert!(cfg.continue_last);
        assert!(cfg.errors.is_empty());

        let remote_args = vec![
            "--connect".to_owned(),
            "192.168.1.42:4889".to_owned(),
            "--password".to_owned(),
            "secret".to_owned(),
        ];
        let remote = parse_args(&remote_args, &base);
        let conn = remote.connect.expect("remote connect arg");
        assert_eq!(conn.target, "192.168.1.42:4889");
        assert_eq!(conn.password.as_deref(), Some("secret"));

        let host_args = vec![
            "--host".to_owned(),
            "--daemon".to_owned(),
            "--port".to_owned(),
            "5100".to_owned(),
        ];
        let daemon = parse_args(&host_args, &base);
        assert_eq!(daemon.mode, CommandMode::DaemonHost);
        assert_eq!(daemon.host.port, Some(5100));
        assert!(daemon.errors.is_empty());
    }

    #[test]
    fn rejects_invalid_port_and_missing_value() {
        let base = std::env::temp_dir();
        let bad = parse_args(&["--port".to_owned(), "0".to_owned()], &base);
        assert!(!bad.errors.is_empty());

        let missing = parse_args(&["-m".to_owned()], &base);
        assert!(!missing.errors.is_empty());
    }

    #[test]
    fn parses_zip_subcommand_options() {
        let base = std::env::temp_dir();
        let args = vec![
            "zip".to_owned(),
            "--name".to_owned(),
            "release-snap".to_owned(),
            "--exclude".to_owned(),
            "*.log".to_owned(),
            "--exclude-hidden".to_owned(),
            "--json".to_owned(),
        ];
        let cfg = parse_args(&args, &base);
        assert!(cfg.errors.is_empty());
        assert!(cfg.json);
        let CommandMode::Zip(zip) = cfg.mode else {
            panic!("expected CommandMode::Zip");
        };
        assert_eq!(zip.archive_name.as_deref(), Some("release-snap"));
        assert_eq!(zip.excludes, vec!["*.log".to_owned()]);
        assert!(zip.exclude_hidden);
    }

    #[test]
    fn parses_goal_subcommand_and_tui_goal_flags() {
        let base = std::env::temp_dir();
        let sub = parse_args(
            &[
                "goal".to_owned(),
                "--max".to_owned(),
                "15".to_owned(),
                "--verify".to_owned(),
                "cargo test".to_owned(),
                "Alle Tests bestehen".to_owned(),
            ],
            &base,
        );
        assert!(sub.errors.is_empty());
        let CommandMode::Goal(g) = sub.mode else {
            panic!("expected CommandMode::Goal");
        };
        assert_eq!(g.objective, "Alle Tests bestehen");
        assert_eq!(g.max_iterations, 15);
        assert_eq!(g.verify_cmd.as_deref(), Some("cargo test"));

        let tui = parse_args(
            &[
                "--goal".to_owned(),
                "Bug fixen".to_owned(),
                "--unlimited".to_owned(),
            ],
            &base,
        );
        assert_eq!(tui.mode, CommandMode::Tui);
        let initial = tui.initial_goal.expect("initial goal");
        assert_eq!(initial.objective, "Bug fixen");
        assert_eq!(initial.max_iterations, 0);
    }
}
