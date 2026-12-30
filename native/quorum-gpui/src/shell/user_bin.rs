//! Keeps `~/.local/bin/quorum` and `~/.local/bin/quorum-cli` pointing at the running installed
//! Quorum bundle (Linux AppImage or macOS `.app`) without requiring admin rights.

#[cfg(unix)]
use std::fs;
#[cfg(unix)]
use std::path::{Path, PathBuf};

/// Refreshes user-local CLI symlinks on a background thread during startup so UI boot never waits.
pub fn sync_user_bin_links_async() {
    #[cfg(unix)]
    {
        let _ = std::thread::Builder::new()
            .name("quorum-user-bin".to_owned())
            .spawn(sync_user_bin_links);
    }
}

#[cfg(unix)]
fn sync_user_bin_links() {
    let Some(home) = std::env::var_os("HOME") else {
        return;
    };
    let bin_dir = PathBuf::from(home).join(".local/bin");
    let appimage = std::env::var_os("APPIMAGE").map(PathBuf::from);
    let exe = std::env::current_exe()
        .ok()
        .map(|path| fs::canonicalize(&path).unwrap_or(path));
    let Some(plan) = plan_user_bin_links(appimage.as_deref(), exe.as_deref()) else {
        return;
    };
    apply_user_bin_links(&bin_dir, &plan);
}

#[cfg(unix)]
#[derive(Debug, PartialEq, Eq)]
struct UserBinPlan {
    quorum: PathBuf,
    quorum_cli: Option<PathBuf>,
}

#[cfg(unix)]
fn is_ephemeral_or_readonly_path(path: &Path) -> bool {
    let text = path.to_string_lossy();
    text.starts_with("/tmp/")
        || text.starts_with("/var/tmp/")
        || text.starts_with("/Volumes/")
        || text.contains("/AppTranslocation/")
}

#[cfg(unix)]
fn is_cargo_build_path(path: &Path) -> bool {
    let text = path.to_string_lossy();
    text.contains("/target/debug/") || text.contains("/target/release/")
}

#[cfg(unix)]
fn is_macos_app_bundle_exe(exe: &Path) -> bool {
    let Some(macos_dir) = exe.parent() else {
        return false;
    };
    let Some(contents_dir) = macos_dir.parent() else {
        return false;
    };
    let Some(bundle_dir) = contents_dir.parent() else {
        return false;
    };
    macos_dir.file_name().is_some_and(|n| n == "MacOS")
        && contents_dir.file_name().is_some_and(|n| n == "Contents")
        && bundle_dir
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
}

#[cfg(unix)]
fn system_usr_bin_matches(exe: &Path) -> bool {
    let usr_bin = Path::new("/usr/bin/quorum");
    fs::canonicalize(usr_bin).is_ok_and(|resolved| resolved == exe)
}

#[cfg(unix)]
fn plan_user_bin_links(appimage: Option<&Path>, exe: Option<&Path>) -> Option<UserBinPlan> {
    plan_user_bin_links_with(appimage, exe, Path::is_file, system_usr_bin_matches)
}

#[cfg(unix)]
fn plan_user_bin_links_with(
    appimage: Option<&Path>,
    exe: Option<&Path>,
    file_exists: impl Fn(&Path) -> bool,
    usr_bin_matches: impl Fn(&Path) -> bool,
) -> Option<UserBinPlan> {
    if let Some(image) = appimage
        && file_exists(image)
        && !is_ephemeral_or_readonly_path(image)
    {
        // AppRun inspects ARGV0 and dispatches `quorum-cli` straight to its bundled CLI binary.
        return Some(UserBinPlan {
            quorum: image.to_path_buf(),
            quorum_cli: Some(image.to_path_buf()),
        });
    }

    let exe = exe?;
    if !file_exists(exe) || is_ephemeral_or_readonly_path(exe) || is_cargo_build_path(exe) {
        return None;
    }

    let sibling_cli = exe.parent().map(|dir| dir.join("quorum-cli"));
    let cli_target = sibling_cli.filter(|path| file_exists(path));

    if is_macos_app_bundle_exe(exe) {
        return Some(UserBinPlan {
            quorum: exe.to_path_buf(),
            quorum_cli: cli_target,
        });
    }

    if cli_target.is_some() && !usr_bin_matches(exe) {
        return Some(UserBinPlan {
            quorum: exe.to_path_buf(),
            quorum_cli: cli_target,
        });
    }

    None
}

#[cfg(unix)]
fn apply_user_bin_links(bin_dir: &Path, plan: &UserBinPlan) {
    ensure_symlink(&bin_dir.join("quorum"), &plan.quorum);
    if let Some(cli) = &plan.quorum_cli {
        ensure_symlink(&bin_dir.join("quorum-cli"), cli);
    }
}

#[cfg(unix)]
fn ensure_symlink(link: &Path, target: &Path) {
    if let Ok(meta) = fs::symlink_metadata(link) {
        if !meta.file_type().is_symlink() {
            // Respect real files/scripts the user placed manually in ~/.local/bin.
            return;
        }
        if fs::read_link(link).ok().as_deref() == Some(target) {
            return;
        }
        let _ = fs::remove_file(link);
    }
    if let Some(parent) = link.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = std::os::unix::fs::symlink(target, link);
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    use super::*;

    #[cfg(unix)]
    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("quorum-user-bin-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[cfg(unix)]
    #[test]
    fn plans_and_applies_links_for_macos_app_bundle_with_cli() {
        let dir = scratch("macos");
        // Put fake bundle under a non-/tmp path component check by testing with a nested marker?
        // Note: scratch lives under /tmp on Linux, so test apply_user_bin_links and path predicates directly.
        let bundle = dir.join("Applications/Quorum.app/Contents/MacOS");
        fs::create_dir_all(&bundle).unwrap();
        let gui = bundle.join("quorum");
        let cli = bundle.join("quorum-cli");
        fs::write(&gui, b"gui").unwrap();
        fs::write(&cli, b"cli").unwrap();
        assert!(is_macos_app_bundle_exe(&gui));

        let bin_dir = dir.join("home/.local/bin");
        let plan = UserBinPlan {
            quorum: gui.clone(),
            quorum_cli: Some(cli.clone()),
        };
        apply_user_bin_links(&bin_dir, &plan);
        assert_eq!(fs::read_link(bin_dir.join("quorum")).unwrap(), gui);
        assert_eq!(fs::read_link(bin_dir.join("quorum-cli")).unwrap(), cli);

        // Updating an existing symlink re-points it cleanly.
        let cli_v2 = bundle.join("quorum-cli-v2");
        fs::write(&cli_v2, b"cli2").unwrap();
        apply_user_bin_links(
            &bin_dir,
            &UserBinPlan {
                quorum: gui.clone(),
                quorum_cli: Some(cli_v2.clone()),
            },
        );
        assert_eq!(fs::read_link(bin_dir.join("quorum-cli")).unwrap(), cli_v2);

        // Manual non-symlink file in ~/.local/bin is never overwritten.
        fs::remove_file(bin_dir.join("quorum-cli")).unwrap();
        fs::write(bin_dir.join("quorum-cli"), b"custom wrapper").unwrap();
        apply_user_bin_links(&bin_dir, &plan);
        assert_eq!(
            fs::read(bin_dir.join("quorum-cli")).unwrap(),
            b"custom wrapper"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn skips_ephemeral_translocated_and_cargo_dev_paths() {
        let always_exists = |_: &Path| true;
        let not_usr_bin = |_: &Path| false;

        let appimage = Path::new("/home/user/.local/share/quorum/Quorum.AppImage");
        assert_eq!(
            plan_user_bin_links_with(Some(appimage), None, always_exists, not_usr_bin),
            Some(UserBinPlan {
                quorum: appimage.to_path_buf(),
                quorum_cli: Some(appimage.to_path_buf()),
            })
        );

        let mac_gui = Path::new("/Applications/Quorum.app/Contents/MacOS/quorum");
        let mac_cli = Path::new("/Applications/Quorum.app/Contents/MacOS/quorum-cli");
        assert_eq!(
            plan_user_bin_links_with(None, Some(mac_gui), always_exists, not_usr_bin),
            Some(UserBinPlan {
                quorum: mac_gui.to_path_buf(),
                quorum_cli: Some(mac_cli.to_path_buf()),
            })
        );

        assert_eq!(
            plan_user_bin_links_with(
                None,
                Some(Path::new(
                    "/Volumes/Quorum/Quorum.app/Contents/MacOS/quorum"
                )),
                always_exists,
                not_usr_bin
            ),
            None
        );
        assert_eq!(
            plan_user_bin_links_with(
                None,
                Some(Path::new(
                    "/private/var/folders/xx/AppTranslocation/ABC/d/Quorum.app/Contents/MacOS/quorum"
                )),
                always_exists,
                not_usr_bin
            ),
            None
        );
        assert_eq!(
            plan_user_bin_links_with(
                None,
                Some(Path::new(
                    "/home/dev/quorum/native/target/debug/quorum-gpui"
                )),
                always_exists,
                not_usr_bin
            ),
            None
        );
        // System .deb (/usr/bin/quorum -> /opt/Quorum/quorum) does not create redundant ~/.local/bin shadows.
        assert_eq!(
            plan_user_bin_links_with(
                None,
                Some(Path::new("/opt/Quorum/quorum")),
                always_exists,
                |_| true
            ),
            None
        );
    }
}
