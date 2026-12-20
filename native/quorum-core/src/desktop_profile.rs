//! Quorum desktop profile persistence with fast split boot snapshots and legacy blob fallback.
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use serde_json::Value;
use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions},
    io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

const SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS desktop_profile (
    id INTEGER PRIMARY KEY CHECK(id = 1),
    document TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS profile_meta (
    id INTEGER PRIMARY KEY CHECK(id = 1),
    meta_json TEXT NOT NULL,
    authoritative INTEGER NOT NULL DEFAULT 0,
    source_octets INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS profile_sessions (
    id TEXT PRIMARY KEY,
    pos INTEGER NOT NULL,
    message_count INTEGER NOT NULL DEFAULT 0,
    header_json TEXT NOT NULL,
    full_json TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_profile_sessions_pos ON profile_sessions(pos);
";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionHeaderRow {
    pub id: String,
    pub message_count: usize,
    pub header_json: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BootProfileSnapshot {
    pub meta_json: String,
    pub sessions: Vec<SessionHeaderRow>,
    pub active_session_id: Option<String>,
    pub active_session_json: Option<String>,
}

#[derive(Clone, Copy, Debug)]
pub struct SessionSaveItem<'a> {
    pub id: &'a str,
    pub pos: usize,
    pub message_count: usize,
    pub header_json: Option<&'a str>,
    pub full_json: Option<&'a str>,
}

pub struct DesktopProfile {
    connection: Connection,
    db_path: Option<PathBuf>,
    _owner: Option<File>,
    wrote_since_open: AtomicBool,
}

/// Read-only WAL connection so UI chat hydration never waits on background writes or checkpoints.
pub struct DesktopProfileReader {
    connection: Connection,
}

impl DesktopProfileReader {
    pub fn open(sqlite_path: &Path) -> io::Result<Self> {
        let connection = Connection::open_with_flags(sqlite_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(io::Error::other)?;
        connection
            .busy_timeout(Duration::from_secs(5))
            .map_err(io::Error::other)?;
        let _ = connection.execute_batch(
            "PRAGMA temp_store=MEMORY;
             PRAGMA cache_size=-8000;",
        );
        Ok(Self { connection })
    }

    pub fn load_session_with_header(
        &self,
        session_id: &str,
    ) -> io::Result<Option<(String, String)>> {
        load_session_with_header_from_conn(&self.connection, session_id)
    }

    pub fn load_all_sessions_with_headers(&self) -> io::Result<Vec<(String, String, String)>> {
        load_all_sessions_with_headers_from_conn(&self.connection)
    }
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
        let sqlite_path = root.join("quorum.sqlite");
        let connection = Connection::open(&sqlite_path).map_err(io::Error::other)?;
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
                 PRAGMA journal_size_limit=67108864;",
            )
            .map_err(io::Error::other)?;
        connection
            .execute_batch(SCHEMA_SQL)
            .map_err(io::Error::other)?;
        Ok(Self {
            connection,
            db_path: Some(sqlite_path),
            _owner: Some(owner),
            wrote_since_open: AtomicBool::new(false),
        })
    }

    /// Last-resort volatile store when the profile directory and temp dir are unavailable or locked.
    pub fn open_in_memory() -> io::Result<Self> {
        let connection = Connection::open_in_memory().map_err(io::Error::other)?;
        connection
            .execute_batch(SCHEMA_SQL)
            .map_err(io::Error::other)?;
        Ok(Self {
            connection,
            db_path: None,
            _owner: None,
            wrote_since_open: AtomicBool::new(false),
        })
    }

    pub fn open_reader(&self) -> io::Result<Option<DesktopProfileReader>> {
        let Some(path) = &self.db_path else {
            return Ok(None);
        };
        DesktopProfileReader::open(path).map(Some)
    }

    /// Fast startup loader: reads settings + session headers + only the active session's messages.
    /// Automatically splits a legacy monolithic `desktop_profile` blob once on first use.
    pub fn load_boot_snapshot(&self) -> io::Result<Option<BootProfileSnapshot>> {
        if !self.is_split_current()? {
            let Some(legacy_raw) = load_legacy_document(&self.connection)? else {
                return Ok(None);
            };
            self.split_legacy_document(&legacy_raw)?;
        } else {
            self.reclaim_obsolete_legacy_blob()?;
        }

        let meta_opt: Option<String> = self
            .connection
            .query_row(
                "SELECT meta_json FROM profile_meta WHERE id = 1",
                [],
                |row| row.get(0),
            )
            .optional()
            .map_err(io::Error::other)?;
        let Some(meta_json) = meta_opt else {
            return Ok(None);
        };

        let mut stmt = self
            .connection
            .prepare("SELECT id, message_count, header_json FROM profile_sessions ORDER BY pos ASC")
            .map_err(io::Error::other)?;
        let rows = stmt
            .query_map([], |row| {
                let count: i64 = row.get(1)?;
                Ok(SessionHeaderRow {
                    id: row.get(0)?,
                    message_count: count.max(0) as usize,
                    header_json: row.get(2)?,
                })
            })
            .map_err(io::Error::other)?;

        let mut sessions = Vec::new();
        for row in rows {
            sessions.push(row.map_err(io::Error::other)?);
        }

        let active_session_id = pick_active_session_id(&meta_json, &sessions);
        let active_session_json = match active_session_id.as_deref() {
            Some(id) => self.load_session_raw(id)?,
            None => None,
        };

        Ok(Some(BootProfileSnapshot {
            meta_json,
            sessions,
            active_session_id,
            active_session_json,
        }))
    }

    /// Loads one full session JSON payload on demand (O(1) primary-key lookup).
    pub fn load_session_raw(&self, session_id: &str) -> io::Result<Option<String>> {
        self.connection
            .query_row(
                "SELECT full_json FROM profile_sessions WHERE id = ?1",
                [session_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(io::Error::other)
    }

    /// Loads both the latest header JSON and full session JSON in one primary-key lookup.
    pub fn load_session_with_header(
        &self,
        session_id: &str,
    ) -> io::Result<Option<(String, String)>> {
        load_session_with_header_from_conn(&self.connection, session_id)
    }

    /// Loads all full session JSON payloads in order (used lazily when aggregating history).
    pub fn load_all_sessions_raw(&self) -> io::Result<Vec<(String, String)>> {
        let mut stmt = self
            .connection
            .prepare("SELECT id, full_json FROM profile_sessions ORDER BY pos ASC")
            .map_err(io::Error::other)?;
        let rows = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .map_err(io::Error::other)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(io::Error::other)?);
        }
        Ok(out)
    }

    pub fn load_all_sessions_with_headers(&self) -> io::Result<Vec<(String, String, String)>> {
        load_all_sessions_with_headers_from_conn(&self.connection)
    }

    /// Persists profile metadata and only the modified/reordered sessions in a single transaction.
    pub fn save_incremental(
        &self,
        meta_json: &str,
        sessions: &[SessionSaveItem<'_>],
    ) -> io::Result<()> {
        let trimmed_meta = meta_json.trim();
        if !trimmed_meta.starts_with('{') || !trimmed_meta.ends_with('}') {
            return Err(io::Error::other("Ungültige Quorum-Profilmetadaten"));
        }

        // If a monolithic legacy blob has not been split yet, materialize every session row first
        // so untouched sessions are never dropped by an incremental delta save.
        if !self.is_split_current()?
            && let Some(legacy_raw) = load_legacy_document(&self.connection)?
        {
            self.split_legacy_document(&legacy_raw)?;
        }

        let tx = self
            .connection
            .unchecked_transaction()
            .map_err(io::Error::other)?;

        tx.execute(
            "INSERT INTO profile_meta(id, meta_json, authoritative, source_octets)
             VALUES (1, ?1, 1, 0)
             ON CONFLICT(id) DO UPDATE SET
                 meta_json = excluded.meta_json,
                 authoritative = 1,
                 source_octets = 0",
            params![trimmed_meta],
        )
        .map_err(io::Error::other)?;
        tx.execute("DELETE FROM desktop_profile WHERE id = 1", [])
            .map_err(io::Error::other)?;

        let keep_ids: HashSet<&str> = sessions.iter().map(|s| s.id).collect();
        let existing_ids: Vec<String> = {
            let mut stmt = tx
                .prepare("SELECT id FROM profile_sessions")
                .map_err(io::Error::other)?;
            let rows = stmt
                .query_map([], |row| row.get::<_, String>(0))
                .map_err(io::Error::other)?;
            let mut ids = Vec::new();
            for row in rows {
                ids.push(row.map_err(io::Error::other)?);
            }
            ids
        };

        {
            let mut del_stmt = tx
                .prepare("DELETE FROM profile_sessions WHERE id = ?1")
                .map_err(io::Error::other)?;
            for existing in &existing_ids {
                if !keep_ids.contains(existing.as_str()) {
                    del_stmt.execute([existing]).map_err(io::Error::other)?;
                }
            }
        }

        {
            let mut upsert_stmt = tx
                .prepare(
                    "INSERT INTO profile_sessions(id, pos, message_count, header_json, full_json)
                     VALUES (?1, ?2, ?3, ?4, ?5)
                     ON CONFLICT(id) DO UPDATE SET
                         pos = excluded.pos,
                         message_count = excluded.message_count,
                         header_json = excluded.header_json,
                         full_json = excluded.full_json",
                )
                .map_err(io::Error::other)?;
            let mut existing_full_stmt = tx
                .prepare("SELECT full_json FROM profile_sessions WHERE id = ?1")
                .map_err(io::Error::other)?;
            let mut header_stmt = tx
                .prepare(
                    "UPDATE profile_sessions
                     SET pos = ?2, message_count = ?3, header_json = ?4
                     WHERE id = ?1",
                )
                .map_err(io::Error::other)?;
            let mut pos_stmt = tx
                .prepare("UPDATE profile_sessions SET pos = ?2 WHERE id = ?1 AND pos != ?2")
                .map_err(io::Error::other)?;

            for item in sessions {
                let pos = item.pos as i64;
                let count = item.message_count as i64;
                match (item.header_json, item.full_json) {
                    (Some(hdr), Some(full)) => {
                        upsert_stmt
                            .execute(params![item.id, pos, count, hdr, full])
                            .map_err(io::Error::other)?;
                    }
                    (Some(hdr), None) => {
                        let existing_full: Option<String> = existing_full_stmt
                            .query_row([item.id], |row| row.get(0))
                            .optional()
                            .map_err(io::Error::other)?;
                        if let Some(full_raw) = existing_full
                            && let Ok(merged_full) = merge_header_into_full_json(hdr, &full_raw)
                        {
                            upsert_stmt
                                .execute(params![item.id, pos, count, hdr, merged_full])
                                .map_err(io::Error::other)?;
                        } else {
                            header_stmt
                                .execute(params![item.id, pos, count, hdr])
                                .map_err(io::Error::other)?;
                        }
                    }
                    (None, _) => {
                        pos_stmt
                            .execute(params![item.id, pos])
                            .map_err(io::Error::other)?;
                    }
                }
            }
        }

        tx.commit().map_err(io::Error::other)?;
        self.wrote_since_open.store(true, Ordering::Relaxed);
        if self._owner.is_some() {
            let _ = self
                .connection
                .execute_batch("PRAGMA wal_checkpoint(PASSIVE);");
        }
        Ok(())
    }

    pub fn load_raw(&self) -> io::Result<Option<String>> {
        load_raw_from_conn(&self.connection)
    }

    /// Reads the latest profile document from `quorum.sqlite` without acquiring the write lock.
    pub fn load_raw_readonly(root: &Path) -> io::Result<Option<String>> {
        let sqlite_path = root.join("quorum.sqlite");
        if !sqlite_path.is_file() {
            return Ok(None);
        }
        let conn = Connection::open_with_flags(&sqlite_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(io::Error::other)?;
        let _ = conn.busy_timeout(Duration::from_secs(2));
        load_raw_from_conn(&conn)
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
        let tx = self
            .connection
            .unchecked_transaction()
            .map_err(io::Error::other)?;
        tx.execute(
            "INSERT INTO desktop_profile(id, document) VALUES (1, ?1)
             ON CONFLICT(id) DO UPDATE SET document = excluded.document",
            [trimmed],
        )
        .map_err(io::Error::other)?;
        // Invalidate split index so the next boot cleanly re-indexes the updated monolithic blob.
        tx.execute("DELETE FROM profile_meta", [])
            .map_err(io::Error::other)?;
        tx.execute("DELETE FROM profile_sessions", [])
            .map_err(io::Error::other)?;
        tx.commit().map_err(io::Error::other)?;
        self.wrote_since_open.store(true, Ordering::Relaxed);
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

    fn is_split_current(&self) -> io::Result<bool> {
        is_split_current_on_conn(&self.connection)
    }

    fn reclaim_obsolete_legacy_blob(&self) -> io::Result<()> {
        if !has_legacy_document_row(&self.connection)? {
            return Ok(());
        }
        let tx = self
            .connection
            .unchecked_transaction()
            .map_err(io::Error::other)?;
        tx.execute("DELETE FROM desktop_profile WHERE id = 1", [])
            .map_err(io::Error::other)?;
        tx.execute(
            "UPDATE profile_meta SET authoritative = 1, source_octets = 0 WHERE id = 1",
            [],
        )
        .map_err(io::Error::other)?;
        tx.commit().map_err(io::Error::other)?;
        self.wrote_since_open.store(true, Ordering::Relaxed);
        Ok(())
    }

    fn split_legacy_document(&self, raw: &str) -> io::Result<()> {
        let mut root: serde_json::Map<String, Value> =
            serde_json::from_str(raw).map_err(io::Error::other)?;
        let sessions = match root.remove("sessions") {
            Some(Value::Array(list)) => list,
            _ => Vec::new(),
        };
        root.insert("sessions".to_owned(), Value::Array(Vec::new()));
        let meta_json = serde_json::to_string(&Value::Object(root)).map_err(io::Error::other)?;

        let tx = self
            .connection
            .unchecked_transaction()
            .map_err(io::Error::other)?;
        tx.execute("DELETE FROM profile_sessions", [])
            .map_err(io::Error::other)?;
        tx.execute(
            "INSERT INTO profile_meta(id, meta_json, authoritative, source_octets)
             VALUES (1, ?1, 1, 0)
             ON CONFLICT(id) DO UPDATE SET
                 meta_json = excluded.meta_json,
                 authoritative = 1,
                 source_octets = 0",
            params![meta_json],
        )
        .map_err(io::Error::other)?;

        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO profile_sessions(id, pos, message_count, header_json, full_json)
                     VALUES (?1, ?2, ?3, ?4, ?5)
                     ON CONFLICT(id) DO UPDATE SET
                         pos = excluded.pos,
                         message_count = excluded.message_count,
                         header_json = excluded.header_json,
                         full_json = excluded.full_json",
                )
                .map_err(io::Error::other)?;

            for (pos, mut session_val) in sessions.into_iter().enumerate() {
                let Some(obj) = session_val.as_object_mut() else {
                    continue;
                };
                let Some(id) = obj.get("id").and_then(Value::as_str).map(ToOwned::to_owned) else {
                    continue;
                };
                let full_json = serde_json::to_string(obj).map_err(io::Error::other)?;
                let message_count = obj
                    .get("messages")
                    .and_then(Value::as_array)
                    .map(Vec::len)
                    .unwrap_or(0);
                obj.insert("messages".to_owned(), Value::Array(Vec::new()));
                let header_json = serde_json::to_string(obj).map_err(io::Error::other)?;
                stmt.execute(params![
                    id,
                    pos as i64,
                    message_count as i64,
                    header_json,
                    full_json
                ])
                .map_err(io::Error::other)?;
            }
        }

        // Remove the duplicated monolithic blob once split rows are durably written in this tx.
        tx.execute("DELETE FROM desktop_profile WHERE id = 1", [])
            .map_err(io::Error::other)?;

        tx.commit().map_err(io::Error::other)?;
        self.wrote_since_open.store(true, Ordering::Relaxed);
        if self._owner.is_some() {
            let _ = self
                .connection
                .execute_batch("PRAGMA wal_checkpoint(PASSIVE);");
        }
        Ok(())
    }
}

impl Drop for DesktopProfile {
    fn drop(&mut self) {
        if self._owner.is_some() && self.wrote_since_open.load(Ordering::Relaxed) {
            // Non-blocking passive checkpoint keeps exit fast even with concurrent read-only CLI readers.
            let _ = self
                .connection
                .execute_batch("PRAGMA wal_checkpoint(PASSIVE);");
        }
        if let Some(owner) = &self._owner {
            let _ = owner.unlock();
        }
    }
}

fn has_table(conn: &Connection, name: &str) -> io::Result<bool> {
    let exists: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [name],
            |row| row.get(0),
        )
        .optional()
        .map_err(io::Error::other)?;
    Ok(exists.is_some())
}

fn has_legacy_document_row(conn: &Connection) -> io::Result<bool> {
    if !has_table(conn, "desktop_profile")? {
        return Ok(false);
    }
    let exists: Option<i64> = conn
        .query_row("SELECT 1 FROM desktop_profile WHERE id = 1", [], |row| {
            row.get(0)
        })
        .optional()
        .map_err(io::Error::other)?;
    Ok(exists.is_some())
}

fn legacy_document_octets(conn: &Connection) -> io::Result<i64> {
    if !has_table(conn, "desktop_profile")? {
        return Ok(0);
    }
    let octets: Option<i64> = conn
        .query_row(
            "SELECT octet_length(document) FROM desktop_profile WHERE id = 1",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(io::Error::other)?;
    Ok(octets.unwrap_or(0))
}

fn load_legacy_document(conn: &Connection) -> io::Result<Option<String>> {
    if !has_table(conn, "desktop_profile")? {
        return Ok(None);
    }
    conn.query_row(
        "SELECT document FROM desktop_profile WHERE id = 1",
        [],
        |row| row.get(0),
    )
    .optional()
    .map_err(io::Error::other)
}

fn load_session_with_header_from_conn(
    conn: &Connection,
    session_id: &str,
) -> io::Result<Option<(String, String)>> {
    if !has_table(conn, "profile_sessions")? {
        return Ok(None);
    }
    conn.query_row(
        "SELECT header_json, full_json FROM profile_sessions WHERE id = ?1",
        [session_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .optional()
    .map_err(io::Error::other)
}

fn load_all_sessions_with_headers_from_conn(
    conn: &Connection,
) -> io::Result<Vec<(String, String, String)>> {
    if !has_table(conn, "profile_sessions")? {
        return Ok(Vec::new());
    }
    let mut stmt = conn
        .prepare("SELECT id, header_json, full_json FROM profile_sessions ORDER BY pos ASC")
        .map_err(io::Error::other)?;
    let rows = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .map_err(io::Error::other)?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(io::Error::other)?);
    }
    Ok(out)
}

fn merge_header_into_full_json(header_json: &str, existing_full_json: &str) -> io::Result<String> {
    let mut header: serde_json::Map<String, Value> =
        serde_json::from_str(header_json).map_err(io::Error::other)?;
    let mut existing: serde_json::Map<String, Value> =
        serde_json::from_str(existing_full_json).map_err(io::Error::other)?;
    if let Some(messages) = existing.remove("messages") {
        header.insert("messages".to_owned(), messages);
    }
    serde_json::to_string(&Value::Object(header)).map_err(io::Error::other)
}

fn is_split_current_on_conn(conn: &Connection) -> io::Result<bool> {
    if !has_table(conn, "profile_meta")? || !has_table(conn, "profile_sessions")? {
        return Ok(false);
    }
    let row: Option<(i64, i64)> = conn
        .query_row(
            "SELECT authoritative, source_octets FROM profile_meta WHERE id = 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(io::Error::other)?;
    let Some((authoritative, source_octets)) = row else {
        return Ok(false);
    };
    if authoritative == 1 {
        if source_octets == 0 {
            return Ok(!has_legacy_document_row(conn)?);
        }
        // Upgraded from earlier beta builds that left the obsolete legacy blob behind:
        // every monolithic writer deletes `profile_meta`, so an authoritative split row is current.
        return Ok(true);
    }
    if source_octets == 0 {
        return Ok(!has_legacy_document_row(conn)?);
    }
    let legacy_octets = legacy_document_octets(conn)?;
    Ok(legacy_octets == source_octets)
}

fn load_raw_from_conn(conn: &Connection) -> io::Result<Option<String>> {
    if is_split_current_on_conn(conn)? {
        let meta_opt: Option<String> = conn
            .query_row(
                "SELECT meta_json FROM profile_meta WHERE id = 1",
                [],
                |row| row.get(0),
            )
            .optional()
            .map_err(io::Error::other)?;
        if let Some(meta_json) = meta_opt {
            let mut stmt = conn
                .prepare("SELECT full_json FROM profile_sessions ORDER BY pos ASC")
                .map_err(io::Error::other)?;
            let rows = stmt
                .query_map([], |row| row.get::<_, String>(0))
                .map_err(io::Error::other)?;
            let mut session_blobs = Vec::new();
            for row in rows {
                session_blobs.push(row.map_err(io::Error::other)?);
            }
            return Ok(Some(assemble_full_document(&meta_json, &session_blobs)?));
        }
    }
    load_legacy_document(conn)
}

fn assemble_full_document(meta_json: &str, sessions: &[String]) -> io::Result<String> {
    let mut map: serde_json::Map<String, Value> =
        serde_json::from_str(meta_json).map_err(io::Error::other)?;
    map.remove("sessions");
    let prefix = serde_json::to_string(&Value::Object(map)).map_err(io::Error::other)?;
    let trimmed = prefix.trim_end();
    let without_brace = trimmed
        .strip_suffix('}')
        .ok_or_else(|| io::Error::other("Ungültige Profilmetadaten"))?;

    let extra_bytes: usize = sessions.iter().map(|s| s.len() + 1).sum();
    let mut out = String::with_capacity(without_brace.len() + extra_bytes + 16);
    out.push_str(without_brace);
    if without_brace.trim() == "{" {
        out.push_str("\"sessions\":[");
    } else {
        out.push_str(",\"sessions\":[");
    }
    for (idx, blob) in sessions.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        out.push_str(blob);
    }
    out.push_str("]}");
    Ok(out)
}

fn pick_active_session_id(meta_json: &str, sessions: &[SessionHeaderRow]) -> Option<String> {
    if sessions.is_empty() {
        return None;
    }
    if let Ok(meta) = serde_json::from_str::<Value>(meta_json) {
        let remember = meta["settings"]["rememberLastChat"]
            .as_bool()
            .unwrap_or(true);
        if remember
            && let Some(last_id) = meta["settings"]["lastActiveChatId"].as_str()
            && sessions.iter().any(|s| s.id == last_id)
        {
            return Some(last_id.to_owned());
        }
    }
    sessions.first().map(|s| s.id.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn snapshot_survives_reopen_and_invalid_save() {
        let root = std::env::temp_dir().join(format!("quorum-db-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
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

    #[test]
    fn boot_snapshot_splits_legacy_blob_and_loads_only_active_session() {
        let mem = DesktopProfile::open_in_memory().unwrap();
        let legacy = json!({
            "version": 1,
            "settings": {
                "theme": "light",
                "rememberLastChat": true,
                "lastActiveChatId": "s2"
            },
            "sessions": [
                {
                    "id": "s1",
                    "title": "First",
                    "messages": [{"id": "m1", "role": "user", "blocks": [{"kind": "text", "text": "huge"}]}]
                },
                {
                    "id": "s2",
                    "title": "Second",
                    "messages": [
                        {"id": "m2", "role": "user", "blocks": []},
                        {"id": "m3", "role": "assistant", "blocks": []}
                    ]
                }
            ]
        });
        mem.save(&legacy).unwrap();

        let boot = mem.load_boot_snapshot().unwrap().unwrap();
        assert_eq!(boot.sessions.len(), 2);
        assert_eq!(boot.sessions[0].id, "s1");
        assert_eq!(boot.sessions[0].message_count, 1);
        assert_eq!(boot.sessions[1].id, "s2");
        assert_eq!(boot.sessions[1].message_count, 2);
        assert_eq!(boot.active_session_id.as_deref(), Some("s2"));

        let active_val: Value =
            serde_json::from_str(boot.active_session_json.as_deref().unwrap()).unwrap();
        assert_eq!(active_val["messages"].as_array().unwrap().len(), 2);

        // Header JSON must strip messages so startup stays tiny.
        let s1_hdr: Value = serde_json::from_str(&boot.sessions[0].header_json).unwrap();
        assert!(s1_hdr["messages"].as_array().unwrap().is_empty());

        // On-demand load returns the untouched full messages of s1.
        let s1_full: Value =
            serde_json::from_str(mem.load_session_raw("s1").unwrap().as_deref().unwrap()).unwrap();
        assert_eq!(s1_full["messages"][0]["id"], "m1");
    }

    #[test]
    fn incremental_save_preserves_deferred_sessions_and_reconstructs_full_raw() {
        let root = std::env::temp_dir().join(format!("quorum-db-incr-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let db = DesktopProfile::open(&root).unwrap();
        let initial = json!({
            "version": 1,
            "settings": {"theme": "dark", "lastActiveChatId": "s2"},
            "sessions": [
                {"id": "s1", "title": "Archive", "messages": [{"id": "m1", "role": "user", "blocks": []}]},
                {"id": "s2", "title": "Active", "messages": [{"id": "m2", "role": "user", "blocks": []}]}
            ]
        });
        db.save(&initial).unwrap();
        let _ = db.load_boot_snapshot().unwrap().unwrap();

        // Update only s2 + settings while keeping s1 untouched (header_json=None, full_json=None).
        let next_meta =
            json!({"version": 1, "settings": {"theme": "light", "lastActiveChatId": "s2"}})
                .to_string();
        let s2_hdr = json!({"id": "s2", "title": "Active Renamed", "messages": []}).to_string();
        let s2_full = json!({
            "id": "s2",
            "title": "Active Renamed",
            "messages": [
                {"id": "m2", "role": "user", "blocks": []},
                {"id": "m3", "role": "assistant", "blocks": []}
            ]
        })
        .to_string();
        db.save_incremental(
            &next_meta,
            &[
                SessionSaveItem {
                    id: "s1",
                    pos: 0,
                    message_count: 1,
                    header_json: None,
                    full_json: None,
                },
                SessionSaveItem {
                    id: "s2",
                    pos: 1,
                    message_count: 2,
                    header_json: Some(&s2_hdr),
                    full_json: Some(&s2_full),
                },
            ],
        )
        .unwrap();

        // Both load_raw() and read-only CLI load must see updated s2 AND preserved s1 messages!
        let full_raw = db.load_raw().unwrap().unwrap();
        let parsed: Value = serde_json::from_str(&full_raw).unwrap();
        assert_eq!(parsed["settings"]["theme"], "light");
        assert_eq!(parsed["sessions"].as_array().unwrap().len(), 2);
        assert_eq!(parsed["sessions"][0]["messages"][0]["id"], "m1");
        assert_eq!(parsed["sessions"][1]["title"], "Active Renamed");
        assert_eq!(
            parsed["sessions"][1]["messages"].as_array().unwrap().len(),
            2
        );

        let ro_raw = DesktopProfile::load_raw_readonly(&root).unwrap().unwrap();
        let ro_parsed: Value = serde_json::from_str(&ro_raw).unwrap();
        assert_eq!(ro_parsed, parsed);

        drop(db);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn incremental_save_splits_unsplit_legacy_blob_and_syncs_deferred_header_updates() {
        let root = std::env::temp_dir().join(format!("quorum-db-sync-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let db = DesktopProfile::open(&root).unwrap();
        let initial = json!({
            "version": 1,
            "settings": {"theme": "dark"},
            "sessions": [
                {"id": "s1", "title": "Old Title", "pinned": false, "messages": [{"id": "m1", "role": "user", "blocks": [{"kind": "text", "text": "keep me"}]}]},
                {"id": "s2", "title": "Untouched", "messages": [{"id": "m2", "role": "user", "blocks": []}]}
            ]
        });
        db.save(&initial).unwrap();

        // Save incrementally WITHOUT calling load_boot_snapshot first (e.g. right after store:seed).
        let meta = json!({"version": 1, "settings": {"theme": "light"}}).to_string();
        let s1_hdr =
            json!({"id": "s1", "title": "Renamed Deferred", "pinned": true, "messages": []})
                .to_string();
        db.save_incremental(
            &meta,
            &[
                SessionSaveItem {
                    id: "s1",
                    pos: 0,
                    message_count: 1,
                    header_json: Some(&s1_hdr),
                    full_json: None,
                },
                SessionSaveItem {
                    id: "s2",
                    pos: 1,
                    message_count: 1,
                    header_json: None,
                    full_json: None,
                },
            ],
        )
        .unwrap();

        // Obsolete legacy blob should be reclaimed and dedicated read-only reader sees fresh title + intact messages.
        assert!(!has_legacy_document_row(&db.connection).unwrap());
        let reader = db.open_reader().unwrap().unwrap();
        let (_hdr, s1_full_raw) = reader.load_session_with_header("s1").unwrap().unwrap();
        let s1_full: Value = serde_json::from_str(&s1_full_raw).unwrap();
        assert_eq!(s1_full["title"], "Renamed Deferred");
        assert_eq!(s1_full["pinned"], true);
        assert_eq!(s1_full["messages"][0]["id"], "m1");

        let (_hdr2, s2_full_raw) = reader.load_session_with_header("s2").unwrap().unwrap();
        let s2_full: Value = serde_json::from_str(&s2_full_raw).unwrap();
        assert_eq!(s2_full["messages"][0]["id"], "m2");

        drop(reader);
        drop(db);
        fs::remove_dir_all(root).unwrap();
    }
}
