use serde::{Deserialize, Serialize};
use std::env;
use std::path::{Path, PathBuf};

pub const HELP_TEXT: &str = "\
Quorum — Native GPUI Workspace

Usage:
  quorum [folder]              Open Quorum (opens a new chat in folder if given)
  quorum --tray                Start hidden in the system tray
  quorum --tui [folder]        Launch terminal UI (via quorum-cli)

Options:
  -C, --cwd <dir>              Project folder to open
      --folder <dir>           Alias for --cwd
      --tray                   Start hidden in the system tray (autostart-friendly)
  -n, --new-window             Open/focus window even if already running
  -r, --reuse-window           Reuse the existing Quorum window
      --theme <dark|light|system>  Override color theme
      --view <spec>            Open a specific initial view
      --text-scale <factor>    Override UI text scale
  -h, --help                   Show this help
  -v, --version                Show version
";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchOptions {
    pub tray: bool,
    pub help: bool,
    pub version: bool,
    pub new_window: bool,
    pub reuse_window: bool,
    pub folder: Option<String>,
    pub theme: Option<String>,
    pub view: Option<String>,
    pub text_scale: Option<f32>,
}

impl LaunchOptions {
    pub fn from_env() -> Self {
        let args: Vec<String> = env::args().skip(1).collect();
        let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        parse_launch_options(&args, &cwd)
    }

    pub fn bypasses_single_instance(&self) -> bool {
        if self.view.is_some() {
            return true;
        }
        env::var("QUORUM_NO_SINGLE_INSTANCE")
            .or_else(|_| env::var("QUORUM_ALLOW_MULTI_INSTANCE"))
            .is_ok_and(|value| matches!(value.trim(), "1" | "true" | "yes"))
    }
}

pub fn app_version_string() -> String {
    if let Ok(release) = env::var("QUORUM_RELEASE_VERSION") {
        let trimmed = release.trim();
        if !trimmed.is_empty() {
            return trimmed.to_owned();
        }
    }
    env!("CARGO_PKG_VERSION").to_owned()
}

pub fn parse_launch_options(args: &[String], cwd: &Path) -> LaunchOptions {
    let mut opts = LaunchOptions::default();
    let mut positional: Vec<String> = Vec::new();
    let mut idx = 0;

    while idx < args.len() {
        let arg = &args[idx];
        if arg == "--" {
            positional.extend(args[idx + 1..].iter().cloned());
            break;
        }
        if !arg.starts_with('-') || arg == "-" {
            positional.push(arg.clone());
            idx += 1;
            continue;
        }

        let (flag, inline) = split_flag(arg);
        let mut take_value = || -> Option<String> {
            if let Some(val) = inline {
                return Some(val.to_owned());
            }
            let next = args.get(idx + 1)?;
            if next.starts_with('-') {
                return None;
            }
            idx += 1;
            Some(next.clone())
        };

        match flag {
            "-h" | "--help" => opts.help = true,
            "-v" | "--version" => opts.version = true,
            "--tray" => opts.tray = true,
            "-n" | "--new-window" => opts.new_window = true,
            "-r" | "--reuse-window" => opts.reuse_window = true,
            "-C" | "--cwd" | "--folder" => {
                if let Some(raw) = take_value() {
                    opts.folder = resolve_launch_folder(&raw, cwd);
                }
            }
            "--theme" => {
                if let Some(raw) = take_value() {
                    opts.theme = Some(raw);
                }
            }
            "--view" => {
                if let Some(raw) = take_value() {
                    opts.view = Some(raw);
                }
            }
            "--text-scale" => {
                if let Some(raw) = take_value()
                    && let Ok(parsed) = raw.parse::<f32>()
                    && parsed.is_finite()
                {
                    opts.text_scale = Some(parsed);
                }
            }
            _ => {}
        }
        idx += 1;
    }

    if opts.folder.is_none()
        && let Some(first) = positional.first()
    {
        opts.folder = resolve_launch_folder(first, cwd);
    }

    opts
}

fn split_flag(arg: &str) -> (&str, Option<&str>) {
    if !arg.starts_with("--") {
        return (arg, None);
    }
    let Some(eq_idx) = arg.find('=') else {
        return (arg, None);
    };
    (&arg[..eq_idx], Some(&arg[eq_idx + 1..]))
}

pub fn resolve_launch_folder(raw: &str, cwd: &Path) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let candidate = expand_path_input(trimmed, cwd);
    let target = if candidate.is_dir() {
        candidate
    } else if candidate.is_file() {
        candidate.parent()?.to_path_buf()
    } else {
        return None;
    };
    let canonical = target.canonicalize().unwrap_or(target);
    Some(canonical.to_string_lossy().into_owned())
}

fn expand_path_input(raw: &str, cwd: &Path) -> PathBuf {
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
    let normalized = raw.strip_prefix("file://").unwrap_or(raw);
    let path = Path::new(normalized);
    if path.is_absolute() {
        return path.to_path_buf();
    }
    cwd.join(path)
}

fn home_dir() -> Option<PathBuf> {
    env::var_os("HOME")
        .or_else(|| env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn parses_tray_and_inline_options() {
        let dir = env::temp_dir();
        let args = vec![
            "--tray".to_owned(),
            "--theme=light".to_owned(),
            "--text-scale".to_owned(),
            "1.25".to_owned(),
            "--view=settings:general".to_owned(),
        ];
        let parsed = parse_launch_options(&args, &dir);
        assert!(parsed.tray);
        assert_eq!(parsed.theme.as_deref(), Some("light"));
        assert_eq!(parsed.text_scale, Some(1.25));
        assert_eq!(parsed.view.as_deref(), Some("settings:general"));
        assert!(parsed.folder.is_none());
    }

    #[test]
    fn resolves_positional_directory_and_file_parent() {
        let base = env::temp_dir().join(format!("quorum-launch-test-{}", std::process::id()));
        let _ = fs::create_dir_all(&base);
        let file = base.join("sample.txt");
        let _ = fs::write(&file, "ok");
        let expected = base.canonicalize().unwrap().to_string_lossy().into_owned();

        let dir_opts = parse_launch_options(&[".".to_owned()], &base);
        assert_eq!(dir_opts.folder.as_deref(), Some(expected.as_str()));

        let file_opts = parse_launch_options(&["sample.txt".to_owned()], &base);
        assert_eq!(file_opts.folder.as_deref(), Some(expected.as_str()));

        let explicit_opts = parse_launch_options(
            &["-C".to_owned(), base.to_string_lossy().into_owned()],
            &env::temp_dir(),
        );
        assert_eq!(explicit_opts.folder.as_deref(), Some(expected.as_str()));

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn ignores_nonexistent_path_and_unknown_flags() {
        let dir = env::temp_dir();
        let args = vec![
            "--no-sandbox".to_owned(),
            "/definitely/nonexistent/quorum/path".to_owned(),
            "--tray".to_owned(),
        ];
        let parsed = parse_launch_options(&args, &dir);
        assert!(parsed.tray);
        assert!(parsed.folder.is_none());
    }
}
