use crate::protocol::SavedProfile;
use std::{
    fs,
    path::{Path, PathBuf},
};

const PROFILE_FILE: &str = "remote-profile.json";

#[derive(Clone)]
pub struct ProfileStore {
    path: PathBuf,
}

impl ProfileStore {
    pub fn new(dir: &Path) -> Self {
        Self {
            path: dir.join(PROFILE_FILE),
        }
    }

    pub fn load(&self) -> Option<SavedProfile> {
        let raw = fs::read_to_string(&self.path).ok()?;
        serde_json::from_str(&raw).ok()
    }

    pub fn save(&self, profile: &SavedProfile) {
        let Some(parent) = self.path.parent() else {
            return;
        };
        if fs::create_dir_all(parent).is_err() {
            return;
        }
        let Ok(body) = serde_json::to_string_pretty(profile) else {
            return;
        };
        let tmp = self.path.with_extension("json.tmp");
        if fs::write(&tmp, body).is_err() {
            return;
        }
        let _ = fs::rename(&tmp, &self.path);
    }
}
