//! Isolated `.quorum` sandbox ZIP archiver with symlink-escape and secret protection.
use super::Workspace;
use crc32fast::Hasher as Crc32Hasher;
use flate2::{Compression, write::DeflateEncoder};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, BufWriter, Read, Write},
    path::{Component, Path, PathBuf},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

pub const SANDBOX_ROOT_DIR: &str = ".quorum";
pub const SANDBOX_STAGE_SUBDIR: &str = "sandbox";
pub const SANDBOX_EXPORTS_SUBDIR: &str = "exports";

const MAX_ZIP_FILES: usize = 50_000;
const MAX_ZIP_TOTAL_BYTES: u64 = 512 * 1024 * 1024;
const MAX_ZIP_SINGLE_FILE_BYTES: u64 = 128 * 1024 * 1024;
const ZIP_VERSION_NEEDED: u16 = 20;
const ZIP_VERSION_MADE_BY_UNIX: u16 = (3 << 8) | 20;
const ZIP_FLAG_UTF8: u16 = 0x0800;
const ZIP_METHOD_STORE: u16 = 0;
const ZIP_METHOD_DEFLATE: u16 = 8;

const DEFAULT_IGNORED_DIRS: &[&str] = &[
    ".git",
    ".quorum",
    ".ai-hub",
    "node_modules",
    "target",
    "dist",
    "dist-cli",
    "dist-electron",
    "dist-service",
    "build",
    ".next",
    ".nuxt",
    ".venv",
    "venv",
    "__pycache__",
    ".cache",
    "coverage",
    ".aws",
    ".ssh",
    ".gnupg",
    ".azure",
];

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SandboxZipOptions {
    pub output_path: Option<PathBuf>,
    pub archive_name: Option<String>,
    pub subpaths: Vec<PathBuf>,
    pub exclude_hidden: bool,
    pub include_secrets: bool,
    pub include_ignored: bool,
    pub excludes: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SandboxZipReport {
    pub output_path: String,
    pub sandbox_dir: String,
    pub workspace_root: String,
    pub file_count: usize,
    pub raw_bytes: u64,
    pub compressed_bytes: u64,
    pub skipped_symlinks: usize,
    pub skipped_sensitive: usize,
    pub skipped_ignored: usize,
    pub sha256: String,
    pub duration_ms: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SandboxExportEntry {
    pub name: String,
    pub path: String,
    pub bytes: u64,
    pub modified_secs: u64,
}

struct SandboxStage {
    dir: PathBuf,
}

impl SandboxStage {
    fn create(workspace_root: &Path) -> io::Result<Self> {
        let base = workspace_root
            .join(SANDBOX_ROOT_DIR)
            .join(SANDBOX_STAGE_SUBDIR);
        fs::create_dir_all(&base)?;
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = base.join(format!("zip-{}-{stamp}", std::process::id()));
        fs::create_dir_all(&dir)?;
        restrict_dir_permissions(&dir);
        Ok(Self { dir })
    }

    fn part_file(&self) -> PathBuf {
        self.dir.join("archive.zip.part")
    }
}

impl Drop for SandboxStage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[cfg(unix)]
fn restrict_dir_permissions(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o700));
}

#[cfg(not(unix))]
fn restrict_dir_permissions(_path: &Path) {}

struct CollectedFile {
    canonical: PathBuf,
    archive_path: String,
    size: u64,
    executable: bool,
    dos_time: u16,
    dos_date: u16,
}

#[derive(Default)]
struct CollectStats {
    skipped_symlinks: usize,
    skipped_sensitive: usize,
    skipped_ignored: usize,
    total_raw_bytes: u64,
}

struct ZipCentralEntry {
    archive_path: Vec<u8>,
    method: u16,
    crc32: u32,
    compressed_size: u32,
    uncompressed_size: u32,
    local_header_offset: u32,
    external_attrs: u32,
    dos_time: u16,
    dos_date: u16,
}

/// Builds a compressed `.zip` archive of `workspace_root` inside an isolated `<workspace>/.quorum/sandbox/` staging folder.
pub fn create_sandbox_zip(
    workspace_root: &Path,
    options: &SandboxZipOptions,
) -> io::Result<SandboxZipReport> {
    let started = Instant::now();
    let workspace = Workspace::open(workspace_root)?;
    let root = workspace.root.clone();

    let stage = SandboxStage::create(&root)?;
    let sandbox_dir = stage.dir.to_string_lossy().into_owned();
    let output_path = resolve_output_path(&root, &stage.dir, options)?;

    let extra_excludes = load_excludes(&root, &options.excludes);
    let mut files = Vec::new();
    let mut stats = CollectStats::default();
    let mut visited_dirs = HashSet::new();

    if options.subpaths.is_empty() {
        collect_directory(
            &root,
            &root,
            &output_path,
            options,
            &extra_excludes,
            &mut visited_dirs,
            &mut files,
            &mut stats,
        )?;
    } else {
        for sub in &options.subpaths {
            let target = resolve_contained_subpath(&root, sub)?;
            let meta = fs::symlink_metadata(&target)?;
            if meta.file_type().is_symlink() {
                stats.skipped_symlinks += 1;
                continue;
            }
            if meta.is_dir() {
                collect_directory(
                    &root,
                    &target,
                    &output_path,
                    options,
                    &extra_excludes,
                    &mut visited_dirs,
                    &mut files,
                    &mut stats,
                )?;
            } else if meta.is_file() {
                collect_single_file(
                    &root,
                    &target,
                    &meta,
                    &output_path,
                    options,
                    &extra_excludes,
                    &mut files,
                    &mut stats,
                )?;
            }
        }
    }

    files.sort_by(|a, b| a.archive_path.cmp(&b.archive_path));

    let part_path = stage.part_file();
    let (compressed_bytes, sha256) = write_zip_to_path(&part_path, &files)?;

    if let Some(parent) = output_path.parent() {
        fs::create_dir_all(parent)?;
    }
    move_staged_file(&part_path, &output_path)?;

    Ok(SandboxZipReport {
        output_path: output_path.to_string_lossy().into_owned(),
        sandbox_dir,
        workspace_root: root.to_string_lossy().into_owned(),
        file_count: files.len(),
        raw_bytes: stats.total_raw_bytes,
        compressed_bytes,
        skipped_symlinks: stats.skipped_symlinks,
        skipped_sensitive: stats.skipped_sensitive,
        skipped_ignored: stats.skipped_ignored,
        sha256,
        duration_ms: started.elapsed().as_millis() as u64,
    })
}

/// Lists existing `.zip` archives created under `<workspace>/.quorum/exports/`, newest first.
pub fn list_sandbox_exports(workspace_root: &Path) -> io::Result<Vec<SandboxExportEntry>> {
    let workspace = Workspace::open(workspace_root)?;
    let exports_dir = workspace
        .root
        .join(SANDBOX_ROOT_DIR)
        .join(SANDBOX_EXPORTS_SUBDIR);
    if !exports_dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut entries = Vec::new();
    for item in fs::read_dir(&exports_dir)? {
        let Ok(item) = item else {
            continue;
        };
        let path = item.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let name = item.file_name().to_string_lossy().into_owned();
        if !name.ends_with(".zip") {
            continue;
        }
        let modified_secs = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        entries.push(SandboxExportEntry {
            name,
            path: path.to_string_lossy().into_owned(),
            bytes: meta.len(),
            modified_secs,
        });
    }
    entries.sort_by(|a, b| {
        b.modified_secs
            .cmp(&a.modified_secs)
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(entries)
}

fn resolve_contained_subpath(root: &Path, sub: &Path) -> io::Result<PathBuf> {
    if sub.is_absolute()
        || sub
            .components()
            .any(|part| !matches!(part, Component::Normal(_) | Component::CurDir))
    {
        return Err(io::Error::other(
            "Unterpfad muss relativ innerhalb des Workspaces liegen",
        ));
    }
    let joined = root.join(sub);
    let meta = fs::symlink_metadata(&joined)?;
    if meta.file_type().is_symlink() {
        return Ok(joined);
    }
    let canonical = joined.canonicalize()?;
    if !canonical.starts_with(root) {
        return Err(io::Error::other(
            "Pfad verlässt die Workspace-Sandbox über einen Symlink",
        ));
    }
    Ok(canonical)
}

fn resolve_output_path(
    root: &Path,
    stage_dir: &Path,
    options: &SandboxZipOptions,
) -> io::Result<PathBuf> {
    let raw_target = if let Some(explicit) = &options.output_path {
        if explicit.is_absolute() {
            explicit.clone()
        } else {
            if explicit
                .components()
                .any(|part| !matches!(part, Component::Normal(_) | Component::CurDir))
            {
                return Err(io::Error::other(
                    "Relativer Ausgabepfad darf den Workspace nicht verlassen",
                ));
            }
            root.join(explicit)
        }
    } else {
        let base_name = options
            .archive_name
            .as_deref()
            .map(sanitize_archive_stem)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| default_archive_stem(root));
        root.join(SANDBOX_ROOT_DIR)
            .join(SANDBOX_EXPORTS_SUBDIR)
            .join(format!("{base_name}.zip"))
    };

    let target = ensure_zip_extension(raw_target);
    if target.starts_with(stage_dir) {
        return Err(io::Error::other(
            "Ausgabepfad darf nicht im temporären Sandbox-Staging liegen",
        ));
    }
    if target.exists() && target.is_dir() {
        return Err(io::Error::other("Ausgabepfad ist ein Verzeichnis"));
    }
    Ok(target)
}

fn ensure_zip_extension(path: PathBuf) -> PathBuf {
    let has_zip = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("zip"));
    if has_zip {
        return path;
    }
    let mut name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_else(|| std::ffi::OsString::from("workspace"));
    name.push(".zip");
    path.with_file_name(name)
}

fn default_archive_stem(root: &Path) -> String {
    let folder = root
        .file_name()
        .and_then(|n| n.to_str())
        .map(sanitize_archive_stem)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "workspace".to_owned());
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{folder}-{secs}")
}

fn sanitize_archive_stem(raw: &str) -> String {
    let trimmed = raw
        .trim()
        .strip_suffix(".zip")
        .or_else(|| raw.trim().strip_suffix(".ZIP"))
        .unwrap_or(raw.trim());
    let mut out = String::with_capacity(trimmed.len());
    for ch in trimmed.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' || ch == '.' {
            out.push(ch);
        } else if ch.is_whitespace() {
            out.push('-');
        }
    }
    out.trim_matches('.').to_owned()
}

fn load_excludes(root: &Path, explicit: &[String]) -> Vec<String> {
    let mut list: Vec<String> = explicit
        .iter()
        .map(|s| normalize_exclude_rule(s))
        .filter(|s| !s.is_empty())
        .collect();
    let ignore_file = root.join(".quorumignore");
    if let Ok(text) = fs::read_to_string(ignore_file) {
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let rule = normalize_exclude_rule(trimmed);
            if !rule.is_empty() {
                list.push(rule);
            }
        }
    }
    list
}

fn normalize_exclude_rule(rule: &str) -> String {
    rule.trim()
        .replace('\\', "/")
        .trim_start_matches("./")
        .trim_end_matches('/')
        .to_owned()
}

fn matches_custom_exclude(rel: &str, name: &str, rules: &[String]) -> bool {
    for rule in rules {
        if let Some(ext) = rule.strip_prefix("*.") {
            if name.ends_with(&format!(".{ext}")) {
                return true;
            }
            continue;
        }
        if rule == name || rule == rel || rel.starts_with(&format!("{rule}/")) {
            return true;
        }
    }
    false
}

fn is_sensitive_file(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if lower == ".env" {
        return true;
    }
    if let Some(suffix) = lower.strip_prefix(".env.") {
        return !matches!(suffix, "example" | "sample" | "template");
    }
    if lower.starts_with("id_rsa")
        || lower.starts_with("id_ed25519")
        || lower.starts_with("id_dsa")
        || lower.starts_with("id_ecdsa")
        || lower == "credentials"
        || lower.starts_with("credentials.")
    {
        return true;
    }
    lower.ends_with(".pem")
        || lower.ends_with(".p12")
        || lower.ends_with(".pfx")
        || lower.ends_with(".key")
}

#[allow(clippy::too_many_arguments)]
fn collect_directory(
    root: &Path,
    dir: &Path,
    output_path: &Path,
    options: &SandboxZipOptions,
    excludes: &[String],
    visited_dirs: &mut HashSet<PathBuf>,
    files: &mut Vec<CollectedFile>,
    stats: &mut CollectStats,
) -> io::Result<()> {
    let canonical_dir = dir.canonicalize()?;
    if !canonical_dir.starts_with(root) {
        stats.skipped_symlinks += 1;
        return Ok(());
    }
    if !visited_dirs.insert(canonical_dir.clone()) {
        return Ok(());
    }

    let mut entries: Vec<fs::DirEntry> = fs::read_dir(&canonical_dir)?.flatten().collect();
    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        let path = entry.path();
        if path == output_path {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        let file_type = meta.file_type();
        if file_type.is_symlink() {
            stats.skipped_symlinks += 1;
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let rel = path
            .strip_prefix(root)
            .map_err(io::Error::other)?
            .to_string_lossy()
            .replace('\\', "/");

        if matches_custom_exclude(&rel, &name, excludes) {
            stats.skipped_ignored += 1;
            continue;
        }
        if options.exclude_hidden && name.starts_with('.') {
            stats.skipped_ignored += 1;
            continue;
        }

        if file_type.is_dir() {
            let always_skip_sandbox = name == SANDBOX_ROOT_DIR;
            let default_ignored =
                !options.include_ignored && DEFAULT_IGNORED_DIRS.contains(&name.as_str());
            if always_skip_sandbox || default_ignored {
                stats.skipped_ignored += 1;
                continue;
            }
            collect_directory(
                root,
                &path,
                output_path,
                options,
                excludes,
                visited_dirs,
                files,
                stats,
            )?;
            continue;
        }

        if file_type.is_file() {
            collect_single_file(
                root,
                &path,
                &meta,
                output_path,
                options,
                excludes,
                files,
                stats,
            )?;
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn collect_single_file(
    root: &Path,
    path: &Path,
    meta: &fs::Metadata,
    output_path: &Path,
    options: &SandboxZipOptions,
    excludes: &[String],
    files: &mut Vec<CollectedFile>,
    stats: &mut CollectStats,
) -> io::Result<()> {
    if path == output_path {
        return Ok(());
    }
    let canonical = path.canonicalize()?;
    if !canonical.starts_with(root) {
        stats.skipped_symlinks += 1;
        return Ok(());
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let rel = canonical
        .strip_prefix(root)
        .map_err(io::Error::other)?
        .to_string_lossy()
        .replace('\\', "/");
    if rel.starts_with(".quorum/") {
        stats.skipped_ignored += 1;
        return Ok(());
    }
    if matches_custom_exclude(&rel, &name, excludes) {
        stats.skipped_ignored += 1;
        return Ok(());
    }
    if !options.include_secrets && is_sensitive_file(&name) {
        stats.skipped_sensitive += 1;
        return Ok(());
    }

    let size = meta.len();
    if size > MAX_ZIP_SINGLE_FILE_BYTES {
        return Err(io::Error::other(format!(
            "Datei „{rel}“ überschreitet das 128-MiB-Sandbox-Limit"
        )));
    }
    if files.len() >= MAX_ZIP_FILES {
        return Err(io::Error::other(format!(
            "Workspace überschreitet das Sandbox-Limit von {MAX_ZIP_FILES} Dateien"
        )));
    }
    stats.total_raw_bytes = stats.total_raw_bytes.saturating_add(size);
    if stats.total_raw_bytes > MAX_ZIP_TOTAL_BYTES {
        return Err(io::Error::other(
            "Workspace überschreitet das Sandbox-Limit von 512 MiB Gesamtgröße",
        ));
    }

    let (dos_time, dos_date) = metadata_dos_datetime(meta);
    files.push(CollectedFile {
        canonical,
        archive_path: rel,
        size,
        executable: is_executable(meta),
        dos_time,
        dos_date,
    });
    Ok(())
}

#[cfg(unix)]
fn is_executable(meta: &fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    meta.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn is_executable(_meta: &fs::Metadata) -> bool {
    false
}

fn metadata_dos_datetime(meta: &fs::Metadata) -> (u16, u16) {
    let secs = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(315_532_800);
    unix_secs_to_dos(secs)
}

fn unix_secs_to_dos(secs: u64) -> (u16, u16) {
    // Civil date from Unix epoch (Howard Hinnant algorithm) clamped to DOS range 1980..=2107.
    let days = (secs / 86_400) as i64;
    let sod = secs % 86_400;
    let hour = ((sod / 3600) as u16).min(23);
    let minute = (((sod % 3600) / 60) as u16).min(59);
    let second_half = (((sod % 60) / 2) as u16).min(29);

    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u16;
    let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as u16;
    if month <= 2 {
        year += 1;
    }

    let dos_year = if year < 1980 {
        0u16
    } else if year > 2107 {
        127u16
    } else {
        (year - 1980) as u16
    };
    let dos_time = (hour << 11) | (minute << 5) | second_half;
    let dos_date = (dos_year << 9) | (month << 5) | day;
    (dos_time, dos_date)
}

struct HashingWriter<W: Write> {
    inner: W,
    hasher: Sha256,
    written: u64,
}

impl<W: Write> HashingWriter<W> {
    fn new(inner: W) -> Self {
        Self {
            inner,
            hasher: Sha256::new(),
            written: 0,
        }
    }

    fn finish(mut self) -> io::Result<(u64, String)> {
        self.inner.flush()?;
        let digest = self.hasher.finalize();
        let mut hex = String::with_capacity(64);
        for byte in digest {
            let _ = std::fmt::Write::write_fmt(&mut hex, format_args!("{byte:02x}"));
        }
        Ok((self.written, hex))
    }
}

impl<W: Write> Write for HashingWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.hasher.update(&buf[..n]);
        self.written += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

fn write_zip_to_path(dest: &Path, files: &[CollectedFile]) -> io::Result<(u64, String)> {
    let file = File::create(dest)?;
    let mut writer = HashingWriter::new(BufWriter::new(file));
    let mut central = Vec::with_capacity(files.len());

    for entry in files {
        let local_offset = u32::try_from(writer.written)
            .map_err(|_| io::Error::other("ZIP-Archiv überschreitet das 4-GiB-Limit"))?;

        let mut raw = Vec::with_capacity(entry.size as usize);
        File::open(&entry.canonical)?.read_to_end(&mut raw)?;

        let mut crc = Crc32Hasher::new();
        crc.update(&raw);
        let crc32 = crc.finalize();

        let (method, payload) = compress_payload(&raw)?;
        let uncompressed_size = u32::try_from(raw.len())
            .map_err(|_| io::Error::other("Datei überschreitet das ZIP32-Limit"))?;
        let compressed_size = u32::try_from(payload.len())
            .map_err(|_| io::Error::other("Komprimierte Datei überschreitet das ZIP32-Limit"))?;
        let name_bytes = entry.archive_path.as_bytes().to_vec();
        let name_len = u16::try_from(name_bytes.len())
            .map_err(|_| io::Error::other("Dateipfad ist zu lang für ZIP-Header"))?;

        write_u32_le(&mut writer, 0x0403_4b50)?;
        write_u16_le(&mut writer, ZIP_VERSION_NEEDED)?;
        write_u16_le(&mut writer, ZIP_FLAG_UTF8)?;
        write_u16_le(&mut writer, method)?;
        write_u16_le(&mut writer, entry.dos_time)?;
        write_u16_le(&mut writer, entry.dos_date)?;
        write_u32_le(&mut writer, crc32)?;
        write_u32_le(&mut writer, compressed_size)?;
        write_u32_le(&mut writer, uncompressed_size)?;
        write_u16_le(&mut writer, name_len)?;
        write_u16_le(&mut writer, 0)?;
        writer.write_all(&name_bytes)?;
        writer.write_all(&payload)?;

        let unix_mode: u32 = if entry.executable {
            0o100_755
        } else {
            0o100_644
        };
        central.push(ZipCentralEntry {
            archive_path: name_bytes,
            method,
            crc32,
            compressed_size,
            uncompressed_size,
            local_header_offset: local_offset,
            external_attrs: unix_mode << 16,
            dos_time: entry.dos_time,
            dos_date: entry.dos_date,
        });
    }

    let central_offset = u32::try_from(writer.written)
        .map_err(|_| io::Error::other("ZIP-Zentralverzeichnis überschreitet das 4-GiB-Limit"))?;
    let central_start = writer.written;

    for item in &central {
        let name_len = item.archive_path.len() as u16;
        write_u32_le(&mut writer, 0x0201_4b50)?;
        write_u16_le(&mut writer, ZIP_VERSION_MADE_BY_UNIX)?;
        write_u16_le(&mut writer, ZIP_VERSION_NEEDED)?;
        write_u16_le(&mut writer, ZIP_FLAG_UTF8)?;
        write_u16_le(&mut writer, item.method)?;
        write_u16_le(&mut writer, item.dos_time)?;
        write_u16_le(&mut writer, item.dos_date)?;
        write_u32_le(&mut writer, item.crc32)?;
        write_u32_le(&mut writer, item.compressed_size)?;
        write_u32_le(&mut writer, item.uncompressed_size)?;
        write_u16_le(&mut writer, name_len)?;
        write_u16_le(&mut writer, 0)?;
        write_u16_le(&mut writer, 0)?;
        write_u16_le(&mut writer, 0)?;
        write_u16_le(&mut writer, 0)?;
        write_u32_le(&mut writer, item.external_attrs)?;
        write_u32_le(&mut writer, item.local_header_offset)?;
        writer.write_all(&item.archive_path)?;
    }

    let central_size = u32::try_from(writer.written - central_start)
        .map_err(|_| io::Error::other("ZIP-Zentralverzeichnis ist zu groß"))?;
    let entry_count = u16::try_from(central.len())
        .map_err(|_| io::Error::other("ZIP-Archiv überschreitet 65.535 Einträge"))?;

    write_u32_le(&mut writer, 0x0605_4b50)?;
    write_u16_le(&mut writer, 0)?;
    write_u16_le(&mut writer, 0)?;
    write_u16_le(&mut writer, entry_count)?;
    write_u16_le(&mut writer, entry_count)?;
    write_u32_le(&mut writer, central_size)?;
    write_u32_le(&mut writer, central_offset)?;
    write_u16_le(&mut writer, 0)?;

    writer.finish()
}

fn compress_payload(raw: &[u8]) -> io::Result<(u16, Vec<u8>)> {
    if raw.len() < 32 {
        return Ok((ZIP_METHOD_STORE, raw.to_vec()));
    }
    let mut encoder =
        DeflateEncoder::new(Vec::with_capacity(raw.len() / 2), Compression::default());
    encoder.write_all(raw)?;
    let deflated = encoder.finish()?;
    if deflated.len() < raw.len() {
        return Ok((ZIP_METHOD_DEFLATE, deflated));
    }
    Ok((ZIP_METHOD_STORE, raw.to_vec()))
}

fn write_u16_le<W: Write>(writer: &mut W, value: u16) -> io::Result<()> {
    writer.write_all(&value.to_le_bytes())
}

fn write_u32_le<W: Write>(writer: &mut W, value: u32) -> io::Result<()> {
    writer.write_all(&value.to_le_bytes())
}

fn move_staged_file(src: &Path, dst: &Path) -> io::Result<()> {
    if fs::rename(src, dst).is_ok() {
        return Ok(());
    }
    // Cross-filesystem fallback when explicit output resides on a different mount.
    fs::copy(src, dst)?;
    let _ = fs::remove_file(src);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::read::DeflateDecoder;
    use std::collections::HashMap;

    fn read_zip_entries(path: &Path) -> HashMap<String, Vec<u8>> {
        let bytes = fs::read(path).unwrap();
        let mut cursor = 0usize;
        let mut entries = HashMap::new();
        while cursor + 4 <= bytes.len() {
            let sig = u32::from_le_bytes(bytes[cursor..cursor + 4].try_into().unwrap());
            if sig != 0x0403_4b50 {
                break;
            }
            let method = u16::from_le_bytes(bytes[cursor + 8..cursor + 10].try_into().unwrap());
            let crc_expected =
                u32::from_le_bytes(bytes[cursor + 14..cursor + 18].try_into().unwrap());
            let comp_size =
                u32::from_le_bytes(bytes[cursor + 18..cursor + 22].try_into().unwrap()) as usize;
            let raw_size =
                u32::from_le_bytes(bytes[cursor + 22..cursor + 26].try_into().unwrap()) as usize;
            let name_len =
                u16::from_le_bytes(bytes[cursor + 26..cursor + 28].try_into().unwrap()) as usize;
            let extra_len =
                u16::from_le_bytes(bytes[cursor + 28..cursor + 30].try_into().unwrap()) as usize;
            let name_start = cursor + 30;
            let data_start = name_start + name_len + extra_len;
            let data_end = data_start + comp_size;
            let name =
                String::from_utf8(bytes[name_start..name_start + name_len].to_vec()).unwrap();
            let payload = &bytes[data_start..data_end];
            let content = match method {
                ZIP_METHOD_STORE => payload.to_vec(),
                ZIP_METHOD_DEFLATE => {
                    let mut out = Vec::new();
                    DeflateDecoder::new(payload).read_to_end(&mut out).unwrap();
                    out
                }
                other => panic!("unexpected compression method {other}"),
            };
            assert_eq!(content.len(), raw_size);
            let mut crc = Crc32Hasher::new();
            crc.update(&content);
            assert_eq!(crc.finalize(), crc_expected);
            entries.insert(name, content);
            cursor = data_end;
        }
        entries
    }

    #[test]
    fn creates_sandboxed_zip_and_blocks_symlinks_and_secrets() {
        let base = std::env::temp_dir().join(format!(
            "quorum-sandbox-zip-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let ws = base.join("project");
        let outside = base.join("secret-outside.txt");
        fs::create_dir_all(ws.join("src")).unwrap();
        fs::create_dir_all(ws.join(".git")).unwrap();
        fs::create_dir_all(ws.join("node_modules/pkg")).unwrap();
        fs::write(&outside, b"TOP_SECRET_OUTSIDE").unwrap();

        let big_source = "pub fn quorum() { /* repeated for deflate */ }\n".repeat(40);
        fs::write(ws.join("src/main.rs"), &big_source).unwrap();
        fs::write(ws.join("Übersicht.txt"), "Hallo aus der .quorum Sandbox!").unwrap();
        fs::write(ws.join(".gitignore"), "target/\n").unwrap();
        fs::write(ws.join(".env.example"), "API_URL=http://localhost\n").unwrap();
        fs::write(ws.join(".env"), "SECRET_KEY=never_leak\n").unwrap();
        fs::write(ws.join("private.key"), "PRIVATE KEY\n").unwrap();
        fs::write(ws.join(".git/HEAD"), "ref: refs/heads/master\n").unwrap();
        fs::write(ws.join("node_modules/pkg/index.js"), "module.exports={}").unwrap();
        fs::write(ws.join(".quorumignore"), "*.log\n").unwrap();
        fs::write(ws.join("debug.log"), "ignored log").unwrap();

        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, ws.join("escape-link.txt")).unwrap();

        let report = create_sandbox_zip(
            &ws,
            &SandboxZipOptions {
                archive_name: Some("snapshot".to_owned()),
                ..Default::default()
            },
        )
        .unwrap();

        assert!(Path::new(&report.output_path).is_file());
        assert!(report.output_path.ends_with(".quorum/exports/snapshot.zip"));
        assert!(
            !Path::new(&report.sandbox_dir).exists(),
            "staging sandbox must be cleaned up"
        );
        assert_eq!(report.sha256.len(), 64);
        assert!(report.skipped_sensitive >= 2);
        assert!(report.skipped_ignored >= 3);
        #[cfg(unix)]
        assert_eq!(report.skipped_symlinks, 1);

        let entries = read_zip_entries(Path::new(&report.output_path));
        assert_eq!(entries.get("src/main.rs").unwrap(), big_source.as_bytes());
        assert_eq!(
            entries.get("Übersicht.txt").unwrap(),
            "Hallo aus der .quorum Sandbox!".as_bytes()
        );
        assert!(entries.contains_key(".gitignore"));
        assert!(entries.contains_key(".env.example"));
        assert!(!entries.contains_key(".env"));
        assert!(!entries.contains_key("private.key"));
        assert!(!entries.contains_key(".git/HEAD"));
        assert!(!entries.contains_key("node_modules/pkg/index.js"));
        assert!(!entries.contains_key("debug.log"));
        assert!(!entries.contains_key("escape-link.txt"));

        let listed = list_sandbox_exports(&ws).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "snapshot.zip");

        let traversal = create_sandbox_zip(
            &ws,
            &SandboxZipOptions {
                output_path: Some(PathBuf::from("../escaped.zip")),
                ..Default::default()
            },
        );
        assert!(traversal.is_err());

        fs::remove_dir_all(base).unwrap();
    }
}
