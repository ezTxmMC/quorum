//! Tauri's profile snapshot. The original Electron JSON is imported on first use.
use rusqlite::{Connection, OptionalExtension};
use serde_json::Value;
use std::{
    fs::{self, File, OpenOptions},
    io,
    path::Path,
    time::Duration,
};

pub struct DesktopProfile {
    connection: Connection,
    _owner: Option<File>,
}

impl DesktopProfile {
    pub fn open(root: &Path) -> io::Result<Self> {
        fs::create_dir_all(root)?;
        let owner = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(root.join("native-profile.lock"))?;
        owner.try_lock().map_err(io::Error::other)?;
        let connection = Connection::open(root.join("quorum.sqlite")).map_err(io::Error::other)?;
        connection
            .busy_timeout(Duration::from_secs(5))
            .map_err(io::Error::other)?;
        connection
            .execute_batch(
                "PRAGMA journal_mode=WAL;
            PRAGMA synchronous=NORMAL;
            PRAGMA temp_store=MEMORY;
            PRAGMA cache_size=-16000;
            PRAGMA wal_autocheckpoint=1000;
            PRAGMA journal_size_limit=67108864;
            CREATE TABLE IF NOT EXISTS desktop_profile (
                id INTEGER PRIMARY KEY CHECK(id = 1), document TEXT NOT NULL
            );",
            )
            .map_err(io::Error::other)?;
        Ok(Self {
            connection,
            _owner: Some(owner),
        })
    }

    /// Last-resort volatile store when the profile directory and temp dir are unavailable or locked.
    pub fn open_in_memory() -> io::Result<Self> {
        let connection = Connection::open_in_memory().map_err(io::Error::other)?;
        connection
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS desktop_profile (
                id INTEGER PRIMARY KEY CHECK(id = 1), document TEXT NOT NULL
            );",
            )
            .map_err(io::Error::other)?;
        Ok(Self {
            connection,
            _owner: None,
        })
    }

    pub fn load_raw(&self) -> io::Result<Option<String>> {
        self.connection
            .query_row(
                "SELECT document FROM desktop_profile WHERE id = 1",
                [],
                |row| row.get(0),
            )
            .optional()
            .map_err(io::Error::other)
    }

    pub fn load(&self) -> io::Result<Option<Value>> {
        self.load_raw()?
            .map(|text| serde_json::from_str(&text).map_err(io::Error::other))
            .transpose()
    }

    pub fn save_raw(&self, document: &str) -> io::Result<()> {
        let trimmed = document.trim();
        if !trimmed.starts_with('{') || !trimmed.ends_with('}') {
            return Err(io::Error::other("Ungültiges Quorum-Profil"));
        }
        self.connection
            .execute(
                "INSERT INTO desktop_profile(id, document) VALUES (1, ?)
            ON CONFLICT(id) DO UPDATE SET document = excluded.document",
                [trimmed],
            )
            .map_err(io::Error::other)?;
        if self._owner.is_some() {
            // Keep WAL bounded after large profile writes without blocking concurrent readers.
            let _ = self
                .connection
                .execute_batch("PRAGMA wal_checkpoint(PASSIVE);");
        }
        Ok(())
    }

    pub fn save(&self, value: &Value) -> io::Result<()> {
        if value["version"] != 1 || !value["sessions"].is_array() || !value["settings"].is_object()
        {
            return Err(io::Error::other("Ungültiges Quorum-Profil"));
        }
        self.save_raw(&serde_json::to_string(value)?)
    }
}

impl Drop for DesktopProfile {
    fn drop(&mut self) {
        if self._owner.is_some() {
            let _ = self
                .connection
                .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
        }
        if let Some(owner) = &self._owner {
            let _ = owner.unlock();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn snapshot_survives_reopen_and_invalid_save() {
        let root = std::env::temp_dir().join(format!("quorum-db-test-{}", std::process::id()));
        let db = DesktopProfile::open(&root).unwrap();
        assert!(DesktopProfile::open(&root).is_err());
        assert!(db.load().unwrap().is_none());
        let value = json!({"version":1,"settings":{},"sessions":[],"future":42});
        db.save(&value).unwrap();
        assert!(db.save(&Value::Null).is_err());
        drop(db);
        assert_eq!(
            DesktopProfile::open(&root).unwrap().load().unwrap(),
            Some(value)
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn in_memory_fallback_roundtrips_profile() {
        let mem = DesktopProfile::open_in_memory().unwrap();
        assert!(mem.load().unwrap().is_none());
        let value = json!({"version":1,"settings":{},"sessions":[]});
        mem.save(&value).unwrap();
        assert_eq!(mem.load().unwrap(), Some(value));
    }
}
