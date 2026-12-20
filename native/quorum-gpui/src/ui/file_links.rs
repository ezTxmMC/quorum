use gpui::SharedString;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedFileLink {
    pub path: String,
    pub line_start: Option<usize>,
    pub line_end: Option<usize>,
    pub column: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkTarget {
    Web(SharedString),
    File(ParsedFileLink),
}

pub fn parse_link_target(raw: &str) -> Option<LinkTarget> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains('\n') || trimmed.contains('\r') {
        return None;
    }
    if trimmed.starts_with("https://")
        || trimmed.starts_with("http://")
        || trimmed.starts_with("mailto:")
    {
        return Some(LinkTarget::Web(SharedString::from(trimmed.to_owned())));
    }
    if let Some(file_link) = parse_file_uri(trimmed) {
        return Some(LinkTarget::File(file_link));
    }
    if has_disallowed_scheme(trimmed) {
        return None;
    }
    parse_local_path_target(trimmed).map(LinkTarget::File)
}

pub fn parse_file_uri(raw: &str) -> Option<ParsedFileLink> {
    let rest = raw
        .strip_prefix("file://")
        .or_else(|| raw.strip_prefix("FILE://"))?;
    let (without_frag, fragment) = split_fragment(rest);
    let (without_query, _) = without_frag.split_once('?').unwrap_or((without_frag, ""));

    let raw_path = if let Some(after_host) = without_query.strip_prefix("localhost/") {
        format!("/{after_host}")
    } else if without_query.eq_ignore_ascii_case("localhost") {
        return None;
    } else {
        without_query.to_owned()
    };

    let decoded = percent_decode(&raw_path);
    let normalized = normalize_windows_drive(&decoded);
    let (clean_path, colon_loc) = strip_colon_line_suffix(&normalized);
    let clean_path = clean_path.trim();
    if clean_path.is_empty() {
        return None;
    }

    let frag_loc = fragment.and_then(parse_line_spec);
    let (line_start, line_end, column) = frag_loc.or(colon_loc).unwrap_or((None, None, None));

    Some(ParsedFileLink {
        path: clean_path.to_owned(),
        line_start,
        line_end,
        column,
    })
}

fn parse_local_path_target(raw: &str) -> Option<ParsedFileLink> {
    if raw.starts_with('#') || raw.starts_with("//") {
        return None;
    }
    let (without_frag, fragment) = split_fragment(raw);
    let decoded = if without_frag.contains("%20") {
        percent_decode(without_frag)
    } else {
        without_frag.to_owned()
    };
    let (clean_path, colon_loc) = strip_colon_line_suffix(&decoded);
    let clean_path = clean_path.trim();
    if clean_path.is_empty() {
        return None;
    }

    let is_abs = clean_path.starts_with('/')
        || clean_path.starts_with("~/")
        || has_windows_drive_prefix(clean_path);
    let looks_relative_file = !is_abs && looks_like_relative_file_path(clean_path);
    if !is_abs && !looks_relative_file {
        return None;
    }

    let frag_loc = fragment.and_then(parse_line_spec);
    let (line_start, line_end, column) = frag_loc.or(colon_loc).unwrap_or((None, None, None));

    Some(ParsedFileLink {
        path: clean_path.to_owned(),
        line_start,
        line_end,
        column,
    })
}

fn split_fragment(input: &str) -> (&str, Option<&str>) {
    match input.split_once('#') {
        Some((head, frag)) if !frag.is_empty() => (head, Some(frag)),
        Some((head, _)) => (head, None),
        None => (input, None),
    }
}

fn has_windows_drive_prefix(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'/' || bytes[2] == b'\\')
}

fn normalize_windows_drive(path: &str) -> String {
    let bytes = path.as_bytes();
    if bytes.len() >= 4
        && bytes[0] == b'/'
        && bytes[1].is_ascii_alphabetic()
        && bytes[2] == b':'
        && (bytes[3] == b'/' || bytes[3] == b'\\')
    {
        return path[1..].to_owned();
    }
    path.to_owned()
}

fn has_disallowed_scheme(raw: &str) -> bool {
    if has_windows_drive_prefix(raw) {
        return false;
    }
    let Some((scheme, _)) = raw.split_once(':') else {
        return false;
    };
    scheme.len() >= 2
        && scheme
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphabetic)
        && scheme
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
}

fn looks_like_relative_file_path(path: &str) -> bool {
    if path.contains(char::is_whitespace) || path.contains("://") {
        return false;
    }
    if path.contains('/') || path.contains('\\') {
        return true;
    }
    let name = Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(path);
    if matches!(
        name,
        "Makefile" | "Dockerfile" | "LICENSE" | "README" | "Cargo.lock" | "justfile"
    ) {
        return true;
    }
    Path::new(path)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(is_known_file_extension)
}

fn is_known_file_extension(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "rs" | "ts"
            | "tsx"
            | "js"
            | "jsx"
            | "mjs"
            | "cjs"
            | "json"
            | "toml"
            | "yaml"
            | "yml"
            | "md"
            | "mdx"
            | "txt"
            | "py"
            | "go"
            | "c"
            | "h"
            | "cc"
            | "cpp"
            | "hpp"
            | "css"
            | "scss"
            | "html"
            | "xml"
            | "sql"
            | "sh"
            | "bash"
            | "zsh"
            | "fish"
            | "ps1"
            | "lock"
            | "env"
            | "ini"
            | "cfg"
            | "conf"
            | "log"
            | "diff"
            | "patch"
            | "png"
            | "jpg"
            | "jpeg"
            | "webp"
            | "gif"
            | "svg"
            | "bmp"
            | "ico"
            | "pdf"
            | "bbmodel"
            | "gltf"
            | "glb"
            | "obj"
    )
}

type LineSpec = (Option<usize>, Option<usize>, Option<usize>);

fn strip_colon_line_suffix(path: &str) -> (&str, Option<LineSpec>) {
    let min_colon_idx = if has_windows_drive_prefix(path) { 2 } else { 0 };
    let search = &path[min_colon_idx..];

    // Check `path:line:col` first, then `path:line-end` or `path:line`.
    if let Some(last_colon) = search.rfind(':') {
        let abs_last = min_colon_idx + last_colon;
        let tail = &path[abs_last + 1..];
        let head = &path[..abs_last];

        if let Ok(col_or_line) = tail.parse::<usize>()
            && col_or_line > 0
        {
            let head_search = &head[min_colon_idx..];
            if let Some(prev_colon) = head_search.rfind(':') {
                let abs_prev = min_colon_idx + prev_colon;
                let mid = &head[abs_prev + 1..];
                if let Ok(line_num) = mid.parse::<usize>()
                    && line_num > 0
                    && abs_prev > min_colon_idx
                {
                    return (
                        &path[..abs_prev],
                        Some((Some(line_num), None, Some(col_or_line))),
                    );
                }
            }
            if abs_last > min_colon_idx {
                return (head, Some((Some(col_or_line), None, None)));
            }
        } else if let Some(spec) = parse_line_spec(tail)
            && abs_last > min_colon_idx
        {
            return (head, Some(spec));
        }
    }

    (path, None)
}

fn parse_line_spec(spec: &str) -> Option<LineSpec> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return None;
    }
    let body = trimmed
        .strip_prefix('L')
        .or_else(|| trimmed.strip_prefix('l'))
        .unwrap_or(trimmed);

    if let Some((start_raw, end_raw)) = body.split_once('-') {
        let start = parse_positive_leading(start_raw)?;
        let end_clean = end_raw
            .strip_prefix('L')
            .or_else(|| end_raw.strip_prefix('l'))
            .unwrap_or(end_raw);
        let end = parse_positive_leading(end_clean)?;
        let (lo, hi) = if end >= start {
            (start, end)
        } else {
            (end, start)
        };
        return Some((Some(lo), (hi > lo).then_some(hi), None));
    }

    if let Some((line_raw, col_raw)) = body
        .split_once('C')
        .or_else(|| body.split_once('c'))
        .or_else(|| body.split_once(':'))
    {
        let line = parse_positive_leading(line_raw)?;
        let col = parse_positive_leading(col_raw);
        return Some((Some(line), None, col));
    }

    let line = body.parse::<usize>().ok().filter(|&n| n > 0)?;
    Some((Some(line), None, None))
}

fn parse_positive_leading(raw: &str) -> Option<usize> {
    let digits: String = raw.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() || digits.len() != raw.len() {
        return None;
    }
    digits.parse::<usize>().ok().filter(|&n| n > 0)
}

pub fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub fn format_line_suffix(link: &ParsedFileLink) -> Option<String> {
    match (link.line_start, link.line_end) {
        (Some(start), Some(end)) if end > start => Some(format!(":{start}-{end}")),
        (Some(start), _) => Some(format!(":{start}")),
        (None, _) => None,
    }
}

pub fn format_line_badge(link: &ParsedFileLink) -> Option<String> {
    match (link.line_start, link.line_end) {
        (Some(start), Some(end)) if end > start => Some(format!("L{start}–{end}")),
        (Some(start), _) => Some(format!("L{start}")),
        (None, _) => None,
    }
}

pub fn basename_for_path(path: &str) -> String {
    let trimmed = path.trim_end_matches(['/', '\\']);
    Path::new(trimmed)
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| path.to_owned())
}

pub fn display_label_for_file_link(
    raw_label: &str,
    link: &ParsedFileLink,
) -> (String, Option<String>) {
    let cleaned = raw_label
        .trim()
        .strip_prefix('`')
        .and_then(|s| s.strip_suffix('`'))
        .filter(|s| !s.is_empty() && !s.contains('`'))
        .unwrap_or(raw_label.trim());

    let looks_raw_url = cleaned.starts_with("file://")
        || cleaned.starts_with("FILE://")
        || cleaned == link.path
        || (cleaned.starts_with('/') && cleaned.ends_with(&basename_for_path(&link.path)));

    let base = if looks_raw_url {
        basename_for_path(&link.path)
    } else {
        cleaned.to_owned()
    };

    let Some(suffix) = format_line_suffix(link) else {
        return (base, None);
    };

    let already_has_line = link.line_start.is_some_and(|start| {
        let s = start.to_string();
        base.contains(&format!(":{s}"))
            || base.contains(&format!("#L{s}"))
            || base.contains(&format!("#l{s}"))
            || base.contains(&format!("L{s}"))
            || base.contains(&format!("Zeile {s}"))
            || base.contains(&format!("line {s}"))
    });

    if already_has_line {
        (base, None)
    } else {
        (base, Some(suffix))
    }
}

pub fn resolve_file_path(link: &ParsedFileLink, cwd: Option<&str>) -> PathBuf {
    if let Some(after_tilde) = link.path.strip_prefix("~/")
        && let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))
    {
        return PathBuf::from(home).join(after_tilde);
    }
    let path = Path::new(&link.path);
    if path.is_absolute() || has_windows_drive_prefix(&link.path) {
        return path.to_path_buf();
    }
    if let Some(dir) = cwd.map(str::trim).filter(|d| !d.is_empty()) {
        return Path::new(dir).join(path);
    }
    path.to_path_buf()
}

pub fn display_path_for_tooltip(link: &ParsedFileLink, cwd: Option<&str>) -> String {
    let resolved = resolve_file_path(link, cwd);
    let mut shown = if let Some(dir) = cwd.map(str::trim).filter(|d| !d.is_empty())
        && let Ok(rel) = resolved.strip_prefix(Path::new(dir))
    {
        let rel_str = rel.to_string_lossy();
        if rel_str.is_empty() {
            resolved.to_string_lossy().into_owned()
        } else {
            rel_str.into_owned()
        }
    } else if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))
        && let Ok(rel) = resolved.strip_prefix(Path::new(&home))
    {
        format!("~/{}", rel.to_string_lossy())
    } else {
        resolved.to_string_lossy().into_owned()
    };

    if let Some(suffix) = format_line_suffix(link) {
        shown.push_str(&suffix);
    }
    shown
}

pub fn is_image_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "ico"
            )
        })
}

pub fn code_lang_for_path(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("rs") => "rust",
        Some("ts" | "tsx") => "ts",
        Some("js" | "jsx" | "mjs" | "cjs") => "js",
        Some("py") => "python",
        Some("json") => "json",
        Some("toml") => "toml",
        Some("yaml" | "yml") => "yaml",
        Some("sh" | "bash" | "zsh") => "sh",
        Some("sql") => "sql",
        Some("go") => "go",
        Some("c" | "h") => "c",
        Some("cc" | "cpp" | "hpp") => "cpp",
        Some("rb") => "ruby",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_file_uris_with_line_ranges_and_percent_encoding() {
        let target =
            parse_link_target("file:///mnt/Stuff/My%20Project/src/window_state.rs#L10-L24");
        assert_eq!(
            target,
            Some(LinkTarget::File(ParsedFileLink {
                path: "/mnt/Stuff/My Project/src/window_state.rs".to_owned(),
                line_start: Some(10),
                line_end: Some(24),
                column: None,
            }))
        );

        let win = parse_link_target("file:///C:/Users/dev/app.ts#L42C7");
        assert_eq!(
            win,
            Some(LinkTarget::File(ParsedFileLink {
                path: "C:/Users/dev/app.ts".to_owned(),
                line_start: Some(42),
                line_end: None,
                column: Some(7),
            }))
        );
    }

    #[test]
    fn parses_relative_and_absolute_paths_and_rejects_unsafe_schemes() {
        let rel = parse_link_target("native/quorum-gpui/src/main.rs:38:5");
        assert_eq!(
            rel,
            Some(LinkTarget::File(ParsedFileLink {
                path: "native/quorum-gpui/src/main.rs".to_owned(),
                line_start: Some(38),
                line_end: None,
                column: Some(5),
            }))
        );

        let abs = parse_link_target("/etc/hosts");
        assert_eq!(
            abs,
            Some(LinkTarget::File(ParsedFileLink {
                path: "/etc/hosts".to_owned(),
                line_start: None,
                line_end: None,
                column: None,
            }))
        );

        assert_eq!(parse_link_target("javascript:alert(1)"), None);
        assert_eq!(parse_link_target("data:text/html,hi"), None);
        assert_eq!(parse_link_target("#section-heading"), None);
        assert_eq!(
            parse_link_target("https://example.com/a"),
            Some(LinkTarget::Web(SharedString::from("https://example.com/a")))
        );
    }

    #[test]
    fn formats_clean_labels_without_duplicating_line_numbers() {
        let link = ParsedFileLink {
            path: "/mnt/Stuff/quorum/src/store.rs".to_owned(),
            line_start: Some(1889),
            line_end: Some(1925),
            column: None,
        };

        assert_eq!(
            display_label_for_file_link("store.rs", &link),
            ("store.rs".to_owned(), Some(":1889-1925".to_owned()))
        );
        assert_eq!(
            display_label_for_file_link("`store.rs`", &link),
            ("store.rs".to_owned(), Some(":1889-1925".to_owned()))
        );
        assert_eq!(
            display_label_for_file_link("store.rs:1889-1925", &link),
            ("store.rs:1889-1925".to_owned(), None)
        );
        assert_eq!(
            display_label_for_file_link("file:///mnt/Stuff/quorum/src/store.rs#L1889-L1925", &link),
            ("store.rs".to_owned(), Some(":1889-1925".to_owned()))
        );
    }

    #[test]
    fn formats_workspace_relative_tooltip_paths() {
        let link = ParsedFileLink {
            path: "/repo/native/quorum-gpui/src/main.rs".to_owned(),
            line_start: Some(12),
            line_end: Some(20),
            column: None,
        };
        assert_eq!(
            display_path_for_tooltip(&link, Some("/repo")),
            "native/quorum-gpui/src/main.rs:12-20"
        );
    }
}
