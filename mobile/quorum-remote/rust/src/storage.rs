use crate::protocol::{AppSettings, SavedProfile};
use std::{
    fs,
    path::{Path, PathBuf},
};

const PROFILE_FILE: &str = "remote-profile.json";
const SETTINGS_FILE: &str = "remote-settings.json";

#[derive(Clone)]
pub struct ProfileStore {
    data_dir: PathBuf,
    profile_path: PathBuf,
    settings_path: PathBuf,
}

impl ProfileStore {
    pub fn new(dir: &Path) -> Self {
        Self {
            data_dir: dir.to_path_buf(),
            profile_path: dir.join(PROFILE_FILE),
            settings_path: dir.join(SETTINGS_FILE),
        }
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn load(&self) -> Option<SavedProfile> {
        let raw = fs::read_to_string(&self.profile_path).ok()?;
        serde_json::from_str(&raw).ok()
    }

    pub fn save(&self, profile: &SavedProfile) {
        write_json_atomic(&self.profile_path, profile);
    }

    pub fn clear_profile(&self) {
        let _ = fs::remove_file(&self.profile_path);
    }

    pub fn load_settings(&self, app_version: &str) -> AppSettings {
        fs::read_to_string(&self.settings_path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_else(|| AppSettings::default_for_version(app_version))
    }

    pub fn save_settings(&self, settings: &AppSettings) {
        write_json_atomic(&self.settings_path, settings);
    }
}

fn write_json_atomic<T: serde::Serialize>(path: &Path, value: &T) {
    let Some(parent) = path.parent() else {
        return;
    };
    if fs::create_dir_all(parent).is_err() {
        return;
    }
    let Ok(body) = serde_json::to_string_pretty(value) else {
        return;
    };
    let tmp = path.with_extension("json.tmp");
    if fs::write(&tmp, body).is_err() {
        return;
    }
    let _ = fs::rename(&tmp, path);
}
