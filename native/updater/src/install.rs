//! Installs a downloaded Quorum update (Linux AppImage or macOS `.app` bundle): waits for the
//! running app to exit, swaps the installation atomically, and lets the caller relaunch it.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

const EXIT_TIMEOUT: Duration = Duration::from_secs(90);
#[cfg(target_os = "linux")]
const INTEGRATION_TIMEOUT: Duration = Duration::from_millis(2500);
const EXIT_POLL: Duration = Duration::from_millis(25);
#[cfg(target_os = "linux")]
const INTEGRATION_POLL: Duration = Duration::from_millis(50);
/// POSIX EXDEV errno when renaming across distinct filesystems/volumes.
const EXDEV: i32 = 18;
/// The Linux kernel truncates process names to 15 characters, so this is all that is left of `appimagelauncherd`.
#[cfg(target_os = "linux")]
const INTEGRATION_DAEMON: &str = "appimagelaunche";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    WaitingForExit,
    Installing,
    Integrating,
    Done,
    /// The app never exited (for example the user cancelled its quit dialog): nothing was changed.
    Cancelled,
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    German,
    English,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Job {
    pub source: PathBuf,
    pub target: PathBuf,
    pub pid: u32,
    pub link: Option<PathBuf>,
    pub cli_link: Option<PathBuf>,
    pub language: Language,
    /// Switches the app is restarted with, everything after `--`.
    pub relaunch: Vec<OsString>,
}

impl Job {
    pub fn parse(arguments: impl IntoIterator<Item = OsString>) -> Result<Self, String> {
        let mut source = None;
        let mut target = None;
        let mut pid = None;
        let mut link = None;
        let mut cli_link = None;
        let mut language = Language::English;
        let mut arguments = arguments.into_iter();
        while let Some(argument) = arguments.next() {
            let name = argument.to_string_lossy().into_owned();
            if name == "--" {
                break;
            }
            let value = arguments
                .next()
                .ok_or_else(|| format!("missing value for {name}"))?;
            match name.as_str() {
                "--source" => source = Some(PathBuf::from(value)),
                "--target" => target = Some(PathBuf::from(value)),
                "--link" => link = Some(PathBuf::from(value)),
                "--cli-link" => cli_link = Some(PathBuf::from(value)),
                "--pid" => {
                    pid = Some(
                        value
                            .to_string_lossy()
                            .parse::<u32>()
                            .map_err(|_| "invalid --pid".to_string())?,
                    );
                }
                "--lang" => {
                    if value == "de" {
                        language = Language::German;
                    }
                }
                _ => return Err(format!("unknown argument {name}")),
            }
        }
        Ok(Self {
            source: source.ok_or("missing --source")?,
            target: target.ok_or("missing --target")?,
            pid: pid.ok_or("missing --pid")?,
            link,
            cli_link,
            language,
            relaunch: arguments.collect(),
        })
    }
}

/// Runs the whole update and reports each phase. Returns the final phase.
pub fn run(job: &Job, report: impl Fn(Phase)) -> Phase {
    report(Phase::WaitingForExit);
    if !wait_for_exit(job.pid, EXIT_TIMEOUT) {
        report(Phase::Cancelled);
        return Phase::Cancelled;
    }
    report(Phase::Installing);
    let started = SystemTime::now();
    let app_bundle = is_app_bundle(&job.target);
    let install_result = if app_bundle {
        install_app_bundle(&job.source, &job.target)
    } else {
        swap(&job.source, &job.target)
    };
    if let Err(error) = install_result {
        let failed = Phase::Failed(error.to_string());
        report(failed.clone());
        return failed;
    }
    relink_user_bins(job, app_bundle);
    report(Phase::Integrating);
    #[cfg(target_os = "linux")]
    if !app_bundle && let Some(directory) = starters_directory() {
        wait_for_integration(&directory, &job.target, started, INTEGRATION_TIMEOUT);
    }
    #[cfg(not(target_os = "linux"))]
    let _ = started;
    if job.source.is_file() {
        let _ = fs::remove_file(&job.source);
    }
    report(Phase::Done);
    Phase::Done
}

pub fn is_app_bundle(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
}

#[cfg(any(target_os = "linux", test))]
fn proc_stat_indicates_alive(stat: &str) -> bool {
    // A zombie ('Z') or dead ('X') process under binfmt-bypass has already exited.
    let state = stat
        .rfind(')')
        .and_then(|end| stat.get(end + 2..end + 3))
        .unwrap_or("");
    !matches!(state, "Z" | "X")
}

fn process_alive(pid: u32) -> bool {
    #[cfg(target_os = "linux")]
    {
        let stat_path = PathBuf::from(format!("/proc/{pid}/stat"));
        let Ok(stat) = fs::read_to_string(&stat_path) else {
            return false;
        };
        proc_stat_indicates_alive(&stat)
    }
    #[cfg(not(target_os = "linux"))]
    {
        Command::new("/bin/kill")
            .args(["-0", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }
}

fn wait_for_exit(pid: u32, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while process_alive(pid) {
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(EXIT_POLL);
    }
    true
}

fn unique_suffix() -> String {
    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    format!("{}-{nanos}", std::process::id())
}

fn run_checked(program: &str, args: &[&std::ffi::OsStr]) -> io::Result<()> {
    let output = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .output()?;
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    let detail = if stderr.is_empty() {
        format!("{program} exited with status {}", output.status)
    } else {
        format!("{program}: {stderr}")
    };
    Err(io::Error::other(detail))
}

fn find_app_bundle_in_dir(dir: &Path) -> io::Result<PathBuf> {
    let preferred = dir.join("Quorum.app");
    if preferred.join("Contents/Info.plist").is_file() {
        return Ok(preferred);
    }
    let entries = fs::read_dir(dir)?;
    for entry in entries.flatten() {
        let candidate = entry.path();
        if is_app_bundle(&candidate) && candidate.join("Contents/Info.plist").is_file() {
            return Ok(candidate);
        }
    }
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        "No valid Quorum.app bundle found inside the update package",
    ))
}

fn extract_app_bundle(source: &Path, stage_dir: &Path) -> io::Result<PathBuf> {
    if source.is_dir() && is_app_bundle(source) {
        if !source.join("Contents/Info.plist").is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Source .app bundle is missing Contents/Info.plist",
            ));
        }
        return Ok(source.to_path_buf());
    }

    let ext = source
        .extension()
        .and_then(|e| e.to_str())
        .map_or_default(str::to_ascii_lowercase);
    fs::create_dir_all(stage_dir)?;

    if ext == "zip" {
        run_checked(
            "/usr/bin/ditto",
            &[
                "-x".as_ref(),
                "-k".as_ref(),
                source.as_os_str(),
                stage_dir.as_os_str(),
            ],
        )?;
        return find_app_bundle_in_dir(stage_dir);
    }

    if ext == "dmg" {
        let mount_dir = stage_dir.join("mnt");
        fs::create_dir_all(&mount_dir)?;
        // Mount with -nobrowse so Finder never pops open a DMG window during silent updates.
        run_checked(
            "/usr/bin/hdiutil",
            &[
                "attach".as_ref(),
                "-nobrowse".as_ref(),
                "-readonly".as_ref(),
                "-noverify".as_ref(),
                "-mountpoint".as_ref(),
                mount_dir.as_os_str(),
                source.as_os_str(),
            ],
        )?;
        let copy_result = (|| -> io::Result<PathBuf> {
            let mounted_app = find_app_bundle_in_dir(&mount_dir)?;
            let name = mounted_app
                .file_name()
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid app name"))?;
            let staged_app = stage_dir.join(name);
            run_checked(
                "/usr/bin/ditto",
                &[mounted_app.as_os_str(), staged_app.as_os_str()],
            )?;
            Ok(staged_app)
        })();
        let _ = Command::new("/usr/bin/hdiutil")
            .args(["detach", "-force"])
            .arg(&mount_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        return copy_result;
    }

    Err(io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("Unsupported macOS update archive: {}", source.display()),
    ))
}

fn copy_bundle_tree(source: &Path, target: &Path) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        run_checked("/usr/bin/ditto", &[source.as_os_str(), target.as_os_str()])
    }
    #[cfg(not(target_os = "macos"))]
    {
        fs::create_dir_all(target)?;
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            let file_type = entry.file_type()?;
            let src_path = entry.path();
            let dst_path = target.join(entry.file_name());
            if file_type.is_symlink() {
                let link_target = fs::read_link(&src_path)?;
                std::os::unix::fs::symlink(link_target, dst_path)?;
            } else if file_type.is_dir() {
                copy_bundle_tree(&src_path, &dst_path)?;
            } else {
                fs::copy(&src_path, &dst_path)?;
                let mode = entry.metadata()?.permissions().mode();
                fs::set_permissions(&dst_path, fs::Permissions::from_mode(mode))?;
            }
        }
        Ok(())
    }
}

#[cfg(any(target_os = "macos", test))]
pub fn shell_single_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// Replaces an installed `.app` bundle atomically with rollback if promotion fails.
pub fn swap_app_bundle(staged_app: &Path, target: &Path) -> io::Result<()> {
    match swap_app_bundle_direct(staged_app, target) {
        Ok(()) => Ok(()),
        #[cfg(target_os = "macos")]
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
            swap_app_bundle_elevated(staged_app, target)
        }
        Err(error) => Err(error),
    }
}

fn swap_app_bundle_direct(staged_app: &Path, target: &Path) -> io::Result<()> {
    let parent = target.parent().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "target bundle has no parent")
    })?;
    fs::create_dir_all(parent)?;
    let bundle_name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("Quorum.app");
    let suffix = unique_suffix();
    let incoming = parent.join(format!(".{bundle_name}.new.{suffix}"));
    let backup = parent.join(format!(".{bundle_name}.backup.{suffix}"));

    let staged_result = match fs::rename(staged_app, &incoming) {
        Ok(()) => Ok(()),
        Err(error) if error.raw_os_error() == Some(EXDEV) => {
            copy_bundle_tree(staged_app, &incoming)
        }
        Err(error) => Err(error),
    };
    if let Err(error) = staged_result {
        let _ = fs::remove_dir_all(&incoming);
        return Err(error);
    }

    let had_existing = target.exists();
    if had_existing && let Err(error) = fs::rename(target, &backup) {
        let _ = fs::remove_dir_all(&incoming);
        return Err(error);
    }

    if let Err(error) = fs::rename(&incoming, target) {
        if had_existing {
            let _ = fs::rename(&backup, target);
        }
        let _ = fs::remove_dir_all(&incoming);
        return Err(error);
    }

    if had_existing {
        let _ = fs::remove_dir_all(&backup);
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn swap_app_bundle_elevated(staged_app: &Path, target: &Path) -> io::Result<()> {
    let parent = target.parent().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "target bundle has no parent")
    })?;
    let bundle_name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("Quorum.app");
    let suffix = unique_suffix();
    let incoming = parent.join(format!(".{bundle_name}.new.{suffix}"));
    let backup = parent.join(format!(".{bundle_name}.backup.{suffix}"));

    let q_src = shell_single_quote(&staged_app.to_string_lossy());
    let q_dst = shell_single_quote(&target.to_string_lossy());
    let q_new = shell_single_quote(&incoming.to_string_lossy());
    let q_bak = shell_single_quote(&backup.to_string_lossy());
    let q_parent = shell_single_quote(&parent.to_string_lossy());

    let shell_cmd = format!(
        "set -e; mkdir -p {q_parent}; rm -rf {q_new} {q_bak}; \
         /usr/bin/ditto {q_src} {q_new}; \
         /usr/bin/xattr -dr com.apple.quarantine {q_new} 2>/dev/null || true; \
         if [ -e {q_dst} ]; then mv {q_dst} {q_bak}; fi; \
         if ! mv {q_new} {q_dst}; then \
           if [ -e {q_bak} ]; then mv {q_bak} {q_dst}; fi; \
           rm -rf {q_new}; exit 1; \
         fi; \
         rm -rf {q_bak}; touch {q_dst}"
    );
    let apple_script_arg = shell_cmd.replace('\\', "\\\\").replace('"', "\\\"");
    let apple_script =
        format!("do shell script \"{apple_script_arg}\" with administrator privileges");
    run_checked(
        "/usr/bin/osascript",
        &["-e".as_ref(), apple_script.as_ref()],
    )
}

fn install_app_bundle(source: &Path, target: &Path) -> io::Result<()> {
    let stage_dir = std::env::temp_dir().join(format!("quorum-macos-update-{}", unique_suffix()));
    let outcome = (|| -> io::Result<()> {
        let staged_app = extract_app_bundle(source, &stage_dir)?;
        let _ = Command::new("/usr/bin/xattr")
            .args(["-dr", "com.apple.quarantine"])
            .arg(&staged_app)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        swap_app_bundle(&staged_app, target)?;
        let _ = Command::new("/usr/bin/touch")
            .arg(target)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        Ok(())
    })();
    let _ = fs::remove_dir_all(&stage_dir);
    outcome
}

/// Replaces the target atomically: uses an instant rename on the same filesystem and falls back to copy+rename on EXDEV.
pub fn swap(source: &Path, target: &Path) -> io::Result<()> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::set_permissions(source, fs::Permissions::from_mode(0o755))?;
    match fs::rename(source, target) {
        Ok(()) => return Ok(()),
        Err(error) if error.raw_os_error() == Some(EXDEV) => {}
        Err(error) => return Err(error),
    }
    let mut staged = target.as_os_str().to_owned();
    staged.push(".new");
    let staged = PathBuf::from(staged);
    let result = fs::copy(source, &staged)
        .and_then(|_| fs::set_permissions(&staged, fs::Permissions::from_mode(0o755)))
        .and_then(|()| fs::rename(&staged, target));
    if result.is_err() {
        let _ = fs::remove_file(&staged);
    }
    result
}

/// Refreshes `~/.local/bin/quorum` and `~/.local/bin/quorum-cli` for both Linux AppImages and
/// macOS `.app` bundles. Failing to update convenience links never fails the update itself.
fn relink_user_bins(job: &Job, app_bundle: bool) {
    if app_bundle {
        if let Some(link) = &job.link {
            let gui_bin = job.target.join("Contents/MacOS/quorum");
            if gui_bin.is_file() {
                relink(link, &gui_bin);
            }
        }
        if let Some(cli_link) = &job.cli_link {
            let cli_bin = job.target.join("Contents/MacOS/quorum-cli");
            if cli_bin.is_file() {
                relink(cli_link, &cli_bin);
            }
        }
        return;
    }
    if let Some(link) = &job.link {
        relink(link, &job.target);
    }
    if let Some(cli_link) = &job.cli_link {
        relink(cli_link, &job.target);
    }
}

/// The command-line shortcut is a convenience: failing to refresh it must not fail the update.
fn relink(link: &Path, target: &Path) {
    if let Ok(meta) = fs::symlink_metadata(link)
        && !meta.file_type().is_symlink()
    {
        return;
    }
    if let Some(parent) = link.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::remove_file(link);
    let _ = std::os::unix::fs::symlink(target, link);
}

#[cfg(target_os = "linux")]
fn starters_directory() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join(".local/share/applications"))
}

/// Starters that AppImageLauncher wrote for this AppImage.
pub fn integration_starters(directory: &Path, target: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(directory) else {
        return Vec::new();
    };
    let needle = target.to_string_lossy();
    entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned());
            name.is_some_and(|name| name.starts_with("appimagekit_") && name.ends_with(".desktop"))
        })
        .filter(|path| fs::read_to_string(path).is_ok_and(|text| text.contains(needle.as_ref())))
        .collect()
}

#[cfg(target_os = "linux")]
fn integration_daemon_runs() -> bool {
    let Ok(entries) = fs::read_dir("/proc") else {
        return false;
    };
    entries.filter_map(Result::ok).any(|entry| {
        let is_pid = entry
            .file_name()
            .to_str()
            .is_some_and(|name| !name.is_empty() && name.bytes().all(|b| b.is_ascii_digit()));
        is_pid
            && fs::read_to_string(entry.path().join("comm"))
                .is_ok_and(|name| name.trim() == INTEGRATION_DAEMON)
    })
}

/// AppImageLauncher rewrites its starter a few seconds after the swap. Restarting before that runs into the change.
#[cfg(target_os = "linux")]
fn wait_for_integration(directory: &Path, target: &Path, since: SystemTime, timeout: Duration) {
    let starters = integration_starters(directory, target);
    if starters.is_empty() || !integration_daemon_runs() {
        return;
    }
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if starters.iter().any(|starter| rewritten(starter, since)) {
            return;
        }
        thread::sleep(INTEGRATION_POLL);
    }
}

#[cfg(target_os = "linux")]
fn rewritten(starter: &Path, since: SystemTime) -> bool {
    fs::metadata(starter)
        .and_then(|metadata| metadata.modified())
        .is_ok_and(|modified| modified >= since)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let directory =
            std::env::temp_dir().join(format!("quorum-updater-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir_all(&directory).unwrap();
        directory
    }

    fn arguments(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    #[test]
    fn parses_all_arguments() {
        let job = Job::parse(arguments(&[
            "--source",
            "/tmp/new",
            "--target",
            "/apps/q",
            "--pid",
            "42",
            "--link",
            "/bin/q",
            "--cli-link",
            "/bin/q-cli",
            "--lang",
            "de",
            "--",
            "--no-sandbox",
        ]))
        .unwrap();
        assert_eq!(job.source, PathBuf::from("/tmp/new"));
        assert_eq!(job.target, PathBuf::from("/apps/q"));
        assert_eq!(job.pid, 42);
        assert_eq!(job.link, Some(PathBuf::from("/bin/q")));
        assert_eq!(job.cli_link, Some(PathBuf::from("/bin/q-cli")));
        assert_eq!(job.language, Language::German);
        assert_eq!(job.relaunch, arguments(&["--no-sandbox"]));
    }

    #[test]
    fn rejects_incomplete_arguments() {
        assert!(Job::parse(arguments(&["--source", "/tmp/new", "--pid", "1"])).is_err());
        assert!(Job::parse(arguments(&["--source"])).is_err());
        assert!(Job::parse(arguments(&["--bogus", "x"])).is_err());
    }

    #[test]
    fn swap_replaces_the_target_and_makes_it_executable() {
        let directory = scratch("swap");
        let source = directory.join("download");
        let target = directory.join("apps/Quorum.AppImage");
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&source, b"new").unwrap();
        fs::write(&target, b"old").unwrap();
        swap(&source, &target).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"new");
        assert_eq!(
            fs::metadata(&target).unwrap().permissions().mode() & 0o777,
            0o755
        );
        assert!(!directory.join("apps/Quorum.AppImage.new").exists());
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn failed_swap_keeps_the_old_target() {
        let directory = scratch("failed-swap");
        let target = directory.join("Quorum.AppImage");
        fs::write(&target, b"old").unwrap();
        assert!(swap(&directory.join("missing"), &target).is_err());
        assert_eq!(fs::read(&target).unwrap(), b"old");
        assert!(!directory.join("Quorum.AppImage.new").exists());
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn finds_only_starters_of_this_app_image() {
        let directory = scratch("starters");
        let target = Path::new("/home/user/Applications/Quorum.AppImage");
        fs::write(
            directory.join("appimagekit_1-Quorum.desktop"),
            format!("Exec={} %U", target.display()),
        )
        .unwrap();
        fs::write(
            directory.join("appimagekit_2-Other.desktop"),
            "Exec=/other.AppImage",
        )
        .unwrap();
        fs::write(
            directory.join("quorum.desktop"),
            format!("Exec={}", target.display()),
        )
        .unwrap();
        let starters = integration_starters(&directory, target);
        assert_eq!(
            starters,
            vec![directory.join("appimagekit_1-Quorum.desktop")]
        );
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn a_vanished_process_counts_as_exited() {
        let mut child = std::process::Command::new("true").spawn().unwrap();
        let pid = child.id();
        child.wait().unwrap();
        assert!(wait_for_exit(pid, Duration::from_secs(2)));
        assert!(!wait_for_exit(
            std::process::id(),
            Duration::from_millis(250)
        ));
    }

    #[test]
    fn swap_app_bundle_replaces_existing_bundle_atomically() {
        let directory = scratch("app-bundle-swap");
        let staged = directory.join("stage/Quorum.app");
        let target = directory.join("Applications/Quorum.app");
        fs::create_dir_all(staged.join("Contents/MacOS")).unwrap();
        fs::create_dir_all(target.join("Contents/MacOS")).unwrap();
        fs::write(staged.join("Contents/Info.plist"), b"v2").unwrap();
        fs::write(staged.join("Contents/MacOS/quorum"), b"new-bin").unwrap();
        fs::write(target.join("Contents/Info.plist"), b"v1").unwrap();
        fs::write(target.join("Contents/MacOS/quorum"), b"old-bin").unwrap();

        swap_app_bundle(&staged, &target).unwrap();

        assert_eq!(fs::read(target.join("Contents/Info.plist")).unwrap(), b"v2");
        assert_eq!(
            fs::read(target.join("Contents/MacOS/quorum")).unwrap(),
            b"new-bin"
        );
        let leftovers: Vec<String> = fs::read_dir(directory.join("Applications"))
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(leftovers, vec!["Quorum.app".to_owned()]);

        // Verify relink_user_bins links both quorum and quorum-cli inside the .app bundle.
        fs::write(target.join("Contents/MacOS/quorum-cli"), b"new-cli").unwrap();
        let user_bin = directory.join("bin");
        let job = Job {
            source: staged,
            target: target.clone(),
            pid: 1,
            link: Some(user_bin.join("quorum")),
            cli_link: Some(user_bin.join("quorum-cli")),
            language: Language::English,
            relaunch: Vec::new(),
        };
        relink_user_bins(&job, true);
        assert_eq!(
            fs::read_link(user_bin.join("quorum")).unwrap(),
            target.join("Contents/MacOS/quorum")
        );
        assert_eq!(
            fs::read_link(user_bin.join("quorum-cli")).unwrap(),
            target.join("Contents/MacOS/quorum-cli")
        );
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn finds_valid_app_bundle_and_rejects_missing_plist() {
        let directory = scratch("find-bundle");
        let invalid = directory.join("Broken.app");
        fs::create_dir_all(&invalid).unwrap();
        assert!(find_app_bundle_in_dir(&directory).is_err());

        let valid = directory.join("Quorum.app");
        fs::create_dir_all(valid.join("Contents")).unwrap();
        fs::write(valid.join("Contents/Info.plist"), b"ok").unwrap();
        assert_eq!(find_app_bundle_in_dir(&directory).unwrap(), valid);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn proc_stat_treats_zombie_and_dead_processes_as_exited() {
        assert!(proc_stat_indicates_alive("42 (quorum) S 1 42 42 0 -1"));
        assert!(proc_stat_indicates_alive("42 (quorum (1)) R 1 42 42 0 -1"));
        assert!(!proc_stat_indicates_alive("42 (quorum) Z 1 42 42 0 -1"));
        assert!(!proc_stat_indicates_alive(
            "42 (quorum (bin)) X 1 42 42 0 -1"
        ));
    }

    #[test]
    fn shell_single_quote_escapes_spaces_and_apostrophes() {
        assert_eq!(
            shell_single_quote("/Applications/My 'App'/Quorum.app"),
            "'/Applications/My '\\''App'\\''/Quorum.app'"
        );
    }
}
