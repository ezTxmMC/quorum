use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const MAX_ARCHIVE_BYTES: u64 = 256 * 1024 * 1024;
const ROW_CHARACTERS: usize = 140;
pub const DATA_DIR_NAME: &str = ".quorum";
pub const MIGRATION_MARKER: &str = ".migrated-from-ai-hub";

const LEGACY_SKIP_NAMES: &[&str] = &[
    "Cache",
    "Code Cache",
    "Crashpad",
    "DawnGraphiteCache",
    "DawnWebGPUCache",
    "Dictionaries",
    "DIPS",
    "DIPS-wal",
    "DIPS-shm",
    "GPUCache",
    "GPUPersistentCache",
    "Local State",
    "Local Storage",
    "Network Persistent State",
    "Preferences",
    "Session Storage",
    "Shared Dictionary",
    "SingletonCookie",
    "SingletonLock",
    "SingletonSocket",
    "Trust Tokens",
    "Trust Tokens-journal",
    "blob_storage",
    "declarative_performance_observer.db",
    "declarative_performance_observer.db-journal",
    "native-profile.lock",
    "pty-helper.py",
    ".migration.lock",
    MIGRATION_MARKER,
];

const LEGACY_STATE_MARKERS: &[&str] = &[
    "quorum.sqlite",
    "hub.json",
    "plans.sqlite",
    "workflows.json",
    "models.json",
    "3d",
    "tools",
    "sandboxes",
    "images",
];

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MigrationReport {
    pub migrated: bool,
    pub source: Option<PathBuf>,
    pub target: PathBuf,
    pub copied_files: usize,
    pub rewritten_paths: usize,
}

#[derive(Debug, Default, Deserialize)]
pub struct Archive {
    #[serde(default)]
    pub sessions: Vec<Session>,
}

#[derive(Debug, Deserialize)]
pub struct Session {
    pub id: String,
    pub title: String,
    #[serde(default, rename = "updatedAt")]
    pub updated_at: u64,
    #[serde(default)]
    pub cwd: String,
    pub provider: String,
    #[serde(default)]
    pub options: serde_json::Value,
    #[serde(default, rename = "nativePlan")]
    pub native_plan: serde_json::Value,
    #[serde(default, rename = "nativeGroup")]
    pub native_group: serde_json::Value,
    #[serde(default)]
    pub messages: Vec<Message>,
}

#[derive(Debug, Deserialize)]
pub struct Message {
    pub role: String,
    #[serde(default)]
    pub images: Vec<String>,
    #[serde(default)]
    pub files: Vec<crate::workspace::attachments::ChatFile>,
    #[serde(default)]
    pub attachments: Vec<InlineImage>,
    #[serde(default)]
    pub blocks: Vec<Block>,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct InlineImage {
    pub name: String,
    pub mime: String,
    pub data: String,
}

#[derive(Debug, Deserialize)]
pub struct Block {
    pub kind: String,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub output: Option<String>,
    #[serde(default)]
    pub input: serde_json::Value,
}

/// Explicitly read-only until migrations and native writes preserve every legacy field.
pub fn load(path: &Path) -> io::Result<Archive> {
    let file = File::open(path)?;
    if file.metadata()?.len() > MAX_ARCHIVE_BYTES {
        return Err(io::Error::other(
            "hub.json exceeds the 256 MiB import limit",
        ));
    }
    serde_json::from_reader(BufReader::new(file)).map_err(io::Error::other)
}

pub fn data_directory() -> io::Result<PathBuf> {
    if let Some(directory) = std::env::var_os("QUORUM_DATA_DIR")
        && !directory.is_empty()
    {
        return Ok(PathBuf::from(directory));
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
    let home =
        home.ok_or_else(|| io::Error::other("Home directory unavailable; set QUORUM_DATA_DIR"))?;
    let home_path = PathBuf::from(home);
    let target = home_path.join(DATA_DIR_NAME);
    let _ = ensure_migrated_for_home(&home_path, &target);
    Ok(target)
}

pub fn legacy_data_directories(home: &Path) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if cfg!(target_os = "macos") {
        candidates.push(home.join("Library/Application Support/ai-hub"));
    } else if cfg!(target_os = "windows") {
        let appdata = std::env::var_os("APPDATA")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join("AppData/Roaming"));
        candidates.push(appdata.join("ai-hub"));
    } else {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
            candidates.push(PathBuf::from(xdg).join("ai-hub"));
        }
        candidates.push(home.join(".config/ai-hub"));
    }
    candidates.push(home.join(".ai-hub"));

    let mut unique = Vec::new();
    for path in candidates {
        if !unique.contains(&path) {
            unique.push(path);
        }
    }
    unique
}

fn has_existing_quorum_data(dir: &Path) -> bool {
    dir.join("quorum.sqlite").is_file()
        || dir.join("hub.json").is_file()
        || dir.join("plans.sqlite").is_file()
}

fn has_legacy_quorum_data(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    LEGACY_STATE_MARKERS
        .iter()
        .any(|marker| dir.join(marker).exists())
}

fn ensure_migrated_for_home(home: &Path, target: &Path) -> io::Result<MigrationReport> {
    if target.join(MIGRATION_MARKER).is_file() || has_existing_quorum_data(target) {
        return Ok(MigrationReport {
            migrated: false,
            source: None,
            target: target.to_path_buf(),
            copied_files: 0,
            rewritten_paths: 0,
        });
    }
    let Some(legacy) = legacy_data_directories(home)
        .into_iter()
        .find(|candidate| candidate != target && has_legacy_quorum_data(candidate))
    else {
        return Ok(MigrationReport {
            migrated: false,
            source: None,
            target: target.to_path_buf(),
            copied_files: 0,
            rewritten_paths: 0,
        });
    };
    migrate_legacy_data_directory(&legacy, target)
}

/// Copies Quorum state from a legacy `ai-hub` directory into `.quorum` without altering the source.
pub fn migrate_legacy_data_directory(legacy: &Path, target: &Path) -> io::Result<MigrationReport> {
    if legacy == target || !has_legacy_quorum_data(legacy) {
        return Ok(MigrationReport {
            migrated: false,
            source: None,
            target: target.to_path_buf(),
            copied_files: 0,
            rewritten_paths: 0,
        });
    }
    fs::create_dir_all(target)?;
    let lock_file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(target.join(".migration.lock"))?;
    lock_file.lock().map_err(io::Error::other)?;

    if target.join(MIGRATION_MARKER).is_file() || has_existing_quorum_data(target) {
        let _ = lock_file.unlock();
        return Ok(MigrationReport {
            migrated: false,
            source: None,
            target: target.to_path_buf(),
            copied_files: 0,
            rewritten_paths: 0,
        });
    }

    let mut copied_files = 0usize;
    for entry in fs::read_dir(legacy)? {
        let Ok(entry) = entry else {
            continue;
        };
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if should_skip_legacy_top_entry(&name_str) {
            continue;
        }
        let src = entry.path();
        let dst = target.join(&name);
        copied_files += copy_tree_non_destructive(&src, &dst)?;
    }

    let mut rewritten_paths = 0usize;
    rewritten_paths += rewrite_migrated_hub_json(legacy, target);
    rewritten_paths += rewrite_migrated_models_json(legacy, target);
    rewritten_paths += rewrite_migrated_sqlite_profile(legacy, target);

    write_migration_marker(legacy, target, copied_files, rewritten_paths)?;
    let _ = lock_file.unlock();

    Ok(MigrationReport {
        migrated: true,
        source: Some(legacy.to_path_buf()),
        target: target.to_path_buf(),
        copied_files,
        rewritten_paths,
    })
}

fn should_skip_legacy_top_entry(name: &str) -> bool {
    if LEGACY_SKIP_NAMES.contains(&name) {
        return true;
    }
    name.ends_with(".tmp") || name.starts_with("Singleton")
}

fn copy_tree_non_destructive(src: &Path, dst: &Path) -> io::Result<usize> {
    let Ok(meta) = fs::symlink_metadata(src) else {
        return Ok(0);
    };
    let file_type = meta.file_type();
    if file_type.is_symlink() {
        if dst.symlink_metadata().is_ok() {
            return Ok(0);
        }
        copy_symlink(src, dst)?;
        return Ok(1);
    }
    if file_type.is_dir() {
        fs::create_dir_all(dst)?;
        let mut count = 0usize;
        let Ok(entries) = fs::read_dir(src) else {
            return Ok(0);
        };
        for entry in entries.flatten() {
            count += copy_tree_non_destructive(&entry.path(), &dst.join(entry.file_name()))?;
        }
        return Ok(count);
    }
    if !file_type.is_file() || dst.exists() {
        return Ok(0);
    }
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)?;
    }
    if fs::copy(src, dst).is_ok() {
        let _ = fs::set_permissions(dst, meta.permissions());
        return Ok(1);
    }
    Ok(0)
}

#[cfg(unix)]
fn copy_symlink(src: &Path, dst: &Path) -> io::Result<()> {
    let link_target = fs::read_link(src)?;
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)?;
    }
    std::os::unix::fs::symlink(link_target, dst)
}

#[cfg(not(unix))]
fn copy_symlink(_src: &Path, _dst: &Path) -> io::Result<()> {
    Ok(())
}

fn rewrite_settings_paths(
    doc: &mut serde_json::Value,
    legacy_prefix: &str,
    new_prefix: &str,
) -> usize {
    let Some(settings) = doc
        .get_mut("settings")
        .and_then(serde_json::Value::as_object_mut)
    else {
        return 0;
    };
    let mut changes = 0usize;
    for map_key in ["binaries", "sandboxed"] {
        let Some(map) = settings
            .get_mut(map_key)
            .and_then(serde_json::Value::as_object_mut)
        else {
            continue;
        };
        for value in map.values_mut() {
            if let Some(updated) = replace_path_prefix(value.as_str(), legacy_prefix, new_prefix) {
                *value = serde_json::Value::String(updated);
                changes += 1;
            }
        }
    }
    if let Some(cwd_val) = settings.get_mut("defaultCwd")
        && let Some(updated) = replace_path_prefix(cwd_val.as_str(), legacy_prefix, new_prefix)
    {
        *cwd_val = serde_json::Value::String(updated);
        changes += 1;
    }
    if let Some(llama_val) = settings.get_mut("llamaBinary")
        && let Some(updated) = replace_path_prefix(llama_val.as_str(), legacy_prefix, new_prefix)
    {
        *llama_val = serde_json::Value::String(updated);
        changes += 1;
    }
    if let Some(ollama_obj) = settings
        .get_mut("ollama")
        .and_then(serde_json::Value::as_object_mut)
        && let Some(bin_val) = ollama_obj.get_mut("binary")
        && let Some(updated) = replace_path_prefix(bin_val.as_str(), legacy_prefix, new_prefix)
    {
        *bin_val = serde_json::Value::String(updated);
        changes += 1;
    }
    changes
}

fn rewrite_session_image_paths(
    session: &mut serde_json::Value,
    legacy_prefix: &str,
    new_prefix: &str,
) -> usize {
    let Some(messages) = session
        .get_mut("messages")
        .and_then(serde_json::Value::as_array_mut)
    else {
        return 0;
    };
    let mut changes = 0usize;
    for msg in messages {
        if let Some(images) = msg
            .get_mut("images")
            .and_then(serde_json::Value::as_array_mut)
        {
            for item in images {
                if let Some(updated) = replace_path_prefix(item.as_str(), legacy_prefix, new_prefix)
                {
                    *item = serde_json::Value::String(updated);
                    changes += 1;
                }
            }
        }
        if let Some(blocks) = msg
            .get_mut("blocks")
            .and_then(serde_json::Value::as_array_mut)
        {
            for block in blocks {
                if block.get("kind").and_then(serde_json::Value::as_str) == Some("image")
                    && let Some(path_val) = block.get_mut("path")
                    && let Some(updated) =
                        replace_path_prefix(path_val.as_str(), legacy_prefix, new_prefix)
                {
                    *path_val = serde_json::Value::String(updated);
                    changes += 1;
                }
            }
        }
    }
    changes
}

fn rewrite_migrated_models_json(legacy: &Path, target: &Path) -> usize {
    let path = target.join("models.json");
    let Ok(raw) = fs::read_to_string(&path) else {
        return 0;
    };
    let legacy_str = legacy.to_string_lossy();
    if !raw.contains(legacy_str.as_ref()) {
        return 0;
    }
    let target_str = target.to_string_lossy();
    let Ok(mut doc) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return 0;
    };
    let mut changes = 0usize;
    let items_opt = if let Some(arr) = doc.as_array_mut() {
        Some(arr)
    } else {
        doc.get_mut("models")
            .and_then(serde_json::Value::as_array_mut)
    };
    if let Some(items) = items_opt {
        for item in items {
            if let Some(path_val) = item.get_mut("path")
                && let Some(updated) =
                    replace_path_prefix(path_val.as_str(), &legacy_str, &target_str)
            {
                *path_val = serde_json::Value::String(updated);
                changes += 1;
            }
        }
    }
    if changes == 0 {
        return 0;
    }
    let Ok(serialized) = serde_json::to_vec_pretty(&doc) else {
        return 0;
    };
    let tmp = target.join("models.json.migrate.tmp");
    if fs::write(&tmp, serialized).is_ok() && fs::rename(&tmp, &path).is_ok() {
        return changes;
    }
    let _ = fs::remove_file(tmp);
    0
}

fn replace_path_prefix(
    value: Option<&str>,
    legacy_prefix: &str,
    new_prefix: &str,
) -> Option<String> {
    let raw = value?;
    let rest = raw.strip_prefix(legacy_prefix)?;
    if !rest.is_empty() && !rest.starts_with('/') && !rest.starts_with('\\') {
        return None;
    }
    Some(format!("{new_prefix}{rest}"))
}

fn rewrite_migrated_hub_json(legacy: &Path, target: &Path) -> usize {
    let path = target.join("hub.json");
    let Ok(meta) = fs::metadata(&path) else {
        return 0;
    };
    if meta.len() > MAX_ARCHIVE_BYTES {
        return 0;
    }
    let legacy_str = legacy.to_string_lossy();
    let target_str = target.to_string_lossy();
    let Ok(raw) = fs::read_to_string(&path) else {
        return 0;
    };
    if !raw.contains(legacy_str.as_ref()) {
        return 0;
    }
    let Ok(mut doc) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return 0;
    };
    let mut changes = rewrite_settings_paths(&mut doc, &legacy_str, &target_str);
    if let Some(sessions) = doc
        .get_mut("sessions")
        .and_then(serde_json::Value::as_array_mut)
    {
        for session in sessions {
            changes += rewrite_session_image_paths(session, &legacy_str, &target_str);
        }
    }
    if changes == 0 {
        return 0;
    }
    let Ok(serialized) = serde_json::to_vec(&doc) else {
        return 0;
    };
    let tmp = target.join("hub.json.migrate.tmp");
    if fs::write(&tmp, serialized).is_ok() && fs::rename(&tmp, &path).is_ok() {
        return changes;
    }
    let _ = fs::remove_file(tmp);
    0
}

fn rewrite_migrated_sqlite_profile(legacy: &Path, target: &Path) -> usize {
    let db_path = target.join("quorum.sqlite");
    if !db_path.is_file() {
        return 0;
    }
    let Ok(conn) = Connection::open(&db_path) else {
        return 0;
    };
    let _ = conn.busy_timeout(Duration::from_secs(5));
    let legacy_str = legacy.to_string_lossy();
    let target_str = target.to_string_lossy();
    let mut total_changes = 0usize;

    let raw_opt: Option<String> = conn
        .query_row(
            "SELECT document FROM desktop_profile WHERE id = 1",
            [],
            |row| row.get(0),
        )
        .optional()
        .ok()
        .flatten();
    if let Some(raw) = raw_opt
        && raw.contains(legacy_str.as_ref())
        && let Ok(mut doc) = serde_json::from_str::<serde_json::Value>(&raw)
    {
        let mut changes = rewrite_settings_paths(&mut doc, &legacy_str, &target_str);
        if let Some(sessions) = doc
            .get_mut("sessions")
            .and_then(serde_json::Value::as_array_mut)
        {
            for session in sessions {
                changes += rewrite_session_image_paths(session, &legacy_str, &target_str);
            }
        }
        if changes > 0
            && let Ok(serialized) = serde_json::to_string(&doc)
            && conn
                .execute(
                    "UPDATE desktop_profile SET document = ? WHERE id = 1",
                    [serialized],
                )
                .is_ok()
        {
            let _ = conn.execute("DELETE FROM profile_meta", []);
            let _ = conn.execute("DELETE FROM profile_sessions", []);
            return changes;
        }
    }

    let meta_opt: Option<String> = conn
        .query_row(
            "SELECT meta_json FROM profile_meta WHERE id = 1",
            [],
            |row| row.get(0),
        )
        .optional()
        .ok()
        .flatten();
    if let Some(meta_raw) = meta_opt
        && meta_raw.contains(legacy_str.as_ref())
        && let Ok(mut meta_doc) = serde_json::from_str::<serde_json::Value>(&meta_raw)
    {
        let changes = rewrite_settings_paths(&mut meta_doc, &legacy_str, &target_str);
        if changes > 0
            && let Ok(serialized) = serde_json::to_string(&meta_doc)
            && conn
                .execute(
                    "UPDATE profile_meta SET meta_json = ? WHERE id = 1",
                    [serialized],
                )
                .is_ok()
        {
            total_changes += changes;
        }
    }

    let rows: Vec<(String, String)> = conn
        .prepare("SELECT id, full_json FROM profile_sessions")
        .and_then(|mut stmt| {
            let iter = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
            Ok(iter.flatten().collect())
        })
        .unwrap_or_default();
    for (id, full_json) in rows {
        if !full_json.contains(legacy_str.as_ref()) {
            continue;
        }
        let Ok(mut session_doc) = serde_json::from_str::<serde_json::Value>(&full_json) else {
            continue;
        };
        let changes = rewrite_session_image_paths(&mut session_doc, &legacy_str, &target_str);
        if changes > 0
            && let Ok(serialized) = serde_json::to_string(&session_doc)
            && conn
                .execute(
                    "UPDATE profile_sessions SET full_json = ? WHERE id = ?",
                    rusqlite::params![serialized, id],
                )
                .is_ok()
        {
            total_changes += changes;
        }
    }

    total_changes
}

fn write_migration_marker(
    legacy: &Path,
    target: &Path,
    copied_files: usize,
    rewritten_paths: usize,
) -> io::Result<()> {
    let migrated_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let payload = serde_json::json!({
        "from": legacy.to_string_lossy(),
        "copiedFiles": copied_files,
        "rewrittenPaths": rewritten_paths,
        "migratedAt": migrated_at,
    });
    let marker = target.join(MIGRATION_MARKER);
    let tmp = target.join(format!("{MIGRATION_MARKER}.tmp"));
    fs::write(&tmp, serde_json::to_vec_pretty(&payload)?)?;
    fs::rename(tmp, marker)
}

/// Rows are prepared off-thread once per selection; the GPU list only requests visible rows.
pub fn transcript(session: &Session) -> Vec<Arc<str>> {
    let mut rows = Vec::new();
    for message in &session.messages {
        rows.push(Arc::from(format!("── {} ──", message.role)));
        for block in &message.blocks {
            if let Some(text) = &block.text {
                wrap_rows(text, &mut rows);
                continue;
            }
            if let Some(name) = &block.name {
                rows.push(Arc::from(format!("[{}] {name}", block.kind)));
            }
        }
        if let Some(error) = &message.error {
            wrap_rows(&format!("Fehler: {error}"), &mut rows);
        }
        rows.push(Arc::from(""));
    }
    rows
}

fn wrap_rows(text: &str, rows: &mut Vec<Arc<str>>) {
    for line in text.split('\n') {
        let mut start = 0;
        for (count, (offset, _)) in line.char_indices().enumerate() {
            if count > 0 && count % ROW_CHARACTERS == 0 {
                rows.push(Arc::from(&line[start..offset]));
                start = offset;
            }
        }
        rows.push(Arc::from(&line[start..]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop_profile::DesktopProfile;
    use serde_json::json;

    #[test]
    fn migrates_legacy_ai_hub_to_dot_quorum_cleanly() {
        let base = std::env::temp_dir().join(format!(
            "quorum-migrate-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let legacy = base.join(".config/ai-hub");
        let target = base.join(".quorum");
        fs::create_dir_all(legacy.join("sandboxes/claude/home/.local/bin")).unwrap();
        fs::create_dir_all(legacy.join("Cache")).unwrap();
        fs::create_dir_all(legacy.join("3d")).unwrap();

        let old_bin = legacy
            .join("sandboxes/claude/home/.local/bin/claude")
            .to_string_lossy()
            .into_owned();
        fs::write(&old_bin, "#!/bin/sh\n").unwrap();
        fs::write(legacy.join("Cache/junk.bin"), b"ignored").unwrap();
        fs::write(legacy.join("hub.json.99.1.tmp"), b"stale").unwrap();
        fs::write(legacy.join("3d/mesh.txt"), b"cube").unwrap();

        let profile = json!({
            "version": 1,
            "settings": {
                "binaries": { "claude": old_bin },
                "sandboxed": { "claude": old_bin },
                "defaultCwd": legacy.join("scratch").to_string_lossy()
            },
            "sessions": []
        });
        fs::write(
            legacy.join("hub.json"),
            serde_json::to_vec(&profile).unwrap(),
        )
        .unwrap();
        let db = DesktopProfile::open(&legacy).unwrap();
        db.save(&profile).unwrap();
        drop(db);

        let first = migrate_legacy_data_directory(&legacy, &target).unwrap();
        assert!(first.migrated);
        assert!(first.copied_files >= 3);
        assert!(first.rewritten_paths >= 6);
        assert!(target.join(MIGRATION_MARKER).is_file());
        assert!(target.join("3d/mesh.txt").is_file());
        assert!(!target.join("Cache").exists());
        assert!(!target.join("hub.json.99.1.tmp").exists());

        let expected_bin = target
            .join("sandboxes/claude/home/.local/bin/claude")
            .to_string_lossy()
            .into_owned();
        let migrated_hub: serde_json::Value =
            serde_json::from_slice(&fs::read(target.join("hub.json")).unwrap()).unwrap();
        assert_eq!(
            migrated_hub["settings"]["sandboxed"]["claude"],
            expected_bin
        );
        assert_eq!(migrated_hub["settings"]["binaries"]["claude"], expected_bin);

        let migrated_db = DesktopProfile::open(&target).unwrap();
        let loaded = migrated_db.load().unwrap().unwrap();
        assert_eq!(loaded["settings"]["sandboxed"]["claude"], expected_bin);
        drop(migrated_db);

        // Source remains untouched and second run is an idempotent no-op.
        let original_hub: serde_json::Value =
            serde_json::from_slice(&fs::read(legacy.join("hub.json")).unwrap()).unwrap();
        assert_eq!(original_hub["settings"]["sandboxed"]["claude"], old_bin);
        let second = migrate_legacy_data_directory(&legacy, &target).unwrap();
        assert!(!second.migrated);

        fs::remove_dir_all(base).unwrap();
    }
}
