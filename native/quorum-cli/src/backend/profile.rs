use crate::backend::models::{
    ChatSession, FsEntry, GitFileEntry, Message, PersistedData, PlanItem,
};
use quorum_core::{
    archive::data_directory,
    desktop_profile::DesktopProfile,
    plan::PlanStore,
    workspace::{Workspace, git as core_git},
};
use serde_json::json;
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};

pub struct ProfileHandle {
    root: PathBuf,
    writer: Option<DesktopProfile>,
    pub read_only: bool,
}

impl ProfileHandle {
    pub fn open() -> (Self, PersistedData) {
        let root = resolve_data_dir();
        let _ = fs::create_dir_all(&root);

        if let Ok(db) = DesktopProfile::open(&root) {
            let loaded = load_from_desktop_db(&db, &root);
            return (
                Self {
                    root,
                    writer: Some(db),
                    read_only: false,
                },
                loaded,
            );
        }

        // Desktop app likely holds native-profile.lock; open read-only WAL snapshot and sync turns via inbox.jsonl.
        let loaded = load_readonly_snapshot(&root);
        (
            Self {
                root,
                writer: None,
                read_only: true,
            },
            loaded,
        )
    }

    pub fn save(&self, data: &PersistedData) -> Result<(), String> {
        let Some(db) = &self.writer else {
            return Ok(());
        };
        let raw = serde_json::to_string(data).map_err(|e| e.to_string())?;
        db.save_raw(&raw).map_err(|e| e.to_string())
    }

    pub fn append_inbox_turn(&self, session: &ChatSession, messages: &[Message]) {
        if messages.is_empty() {
            return;
        }
        let entry = json!({
            "v": 1,
            "chat": {
                "id": session.id,
                "title": session.title,
                "cwd": session.cwd,
                "provider": session.provider,
                "options": session.options,
                "providerSessions": session.provider_sessions,
                "createdAt": session.created_at,
            },
            "messages": messages,
        });
        let Ok(payload) = serde_json::to_string(&entry) else {
            return;
        };
        let dir = self.root.join("inbox");
        if fs::create_dir_all(&dir).is_ok() {
            let now_ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0);
            let name = format!("{now_ms}-{}-{}.json", std::process::id(), session.id);
            let tmp = dir.join(format!(".{name}"));
            let target = dir.join(name);
            if fs::write(&tmp, &payload).is_ok() && fs::rename(&tmp, &target).is_ok() {
                return;
            }
            let _ = fs::remove_file(&tmp);
        }
        let path = self.root.join("inbox.jsonl");
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(file, "{payload}");
        }
    }
}

fn resolve_data_dir() -> PathBuf {
    data_directory().unwrap_or_else(|_| std::env::temp_dir().join("quorum"))
}

fn load_from_desktop_db(db: &DesktopProfile, root: &Path) -> PersistedData {
    if let Ok(Some(raw)) = db.load_raw()
        && let Ok(parsed) = serde_json::from_str::<PersistedData>(&raw)
    {
        return parsed;
    }
    load_json_fallback(root)
}

fn load_readonly_snapshot(root: &Path) -> PersistedData {
    if let Ok(Some(raw)) = DesktopProfile::load_raw_readonly(root)
        && let Ok(parsed) = serde_json::from_str::<PersistedData>(&raw)
    {
        return parsed;
    }
    load_json_fallback(root)
}

fn load_json_fallback(root: &Path) -> PersistedData {
    let hub_json = root.join("hub.json");
    if hub_json.is_file()
        && let Ok(raw) = fs::read_to_string(&hub_json)
        && let Ok(parsed) = serde_json::from_str::<PersistedData>(&raw)
    {
        return parsed;
    }
    PersistedData::default()
}

pub fn list_directory_native(dir: &Path) -> Vec<FsEntry> {
    let Ok(read_dir) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    for item in read_dir.flatten() {
        let name = item.file_name().to_string_lossy().to_string();
        if name.starts_with('.') && name != ".env" && name != ".gitignore" {
            continue;
        }
        let is_dir = item.file_type().map(|t| t.is_dir()).unwrap_or(false);
        entries.push(FsEntry { name, is_dir });
    }
    entries.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.cmp(&b.name)));
    entries
}

pub fn read_file_preview_native(dir: &Path, name: &str) -> Result<String, String> {
    let ws = Workspace::open(dir).map_err(|e| e.to_string())?;
    let text = ws.read(Path::new(name)).map_err(|e| e.to_string())?;
    if text.len() > 24_000 {
        let mut end = 24_000;
        while end > 0 && !text.is_char_boundary(end) {
            end -= 1;
        }
        return Ok(text[..end].to_owned());
    }
    Ok(text)
}

pub fn git_status_native(dir: &Path) -> Vec<GitFileEntry> {
    let Ok(changes) = core_git::status(dir) else {
        return Vec::new();
    };
    changes
        .into_iter()
        .map(|entry| GitFileEntry {
            status: entry.status,
            path: entry.path,
        })
        .collect()
}

pub fn git_diff_native(dir: &Path, file: Option<&str>) -> String {
    let Some(path) = file.filter(|p| !p.is_empty()) else {
        let changes = git_status_native(dir);
        let mut combined = String::new();
        for ch in changes.iter().take(6) {
            if let Ok(piece) = core_git::diff(dir, &ch.path)
                && !piece.trim().is_empty()
            {
                combined.push_str(&piece);
                combined.push('\n');
            }
        }
        return combined;
    };
    core_git::diff(dir, path).unwrap_or_default()
}

pub fn list_plans_native(workspace_filter: Option<&str>) -> Vec<PlanItem> {
    let path = resolve_data_dir().join("plans.sqlite");
    if !path.is_file() {
        return Vec::new();
    }
    let Ok(store) = PlanStore::open(&path) else {
        return Vec::new();
    };
    let Ok(list) = store.list() else {
        return Vec::new();
    };
    list.into_iter()
        .filter(|summary| workspace_filter.is_none_or(|wf| summary.root == wf))
        .map(|summary| {
            let (goal, steps) = store
                .get(&summary.id)
                .ok()
                .map(|plan| {
                    let goal = plan.definition["goal"]
                        .as_str()
                        .or_else(|| plan.definition["objective"].as_str())
                        .unwrap_or_default()
                        .to_owned();
                    let steps = plan.definition["steps"]
                        .as_array()
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|s| {
                                    let id = s["id"].as_str().unwrap_or("-");
                                    let title = s["title"].as_str()?;
                                    Some(format!("[{id}] {title}"))
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    (goal, steps)
                })
                .unwrap_or_default();
            PlanItem {
                id: summary.id,
                title: summary.title,
                status: summary.status,
                workspace_root: summary.root,
                summary: goal,
                steps,
            }
        })
        .collect()
}
