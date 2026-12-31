use crate::i18n::{Lang, tr};
use crate::state::backend::Backend;
use crate::state::catalog::image_engine_label;
use crate::state::context::{LiveActivityKind, classify_tool_kind, summarize_tool_input};
use crate::state::models::{Block, CompactionInfo, MessageUsage};
use crate::state::usage::api_cost_usd;
use crate::theme::{Theme, em, with_alpha};
use crate::ui::file_links::{
    LinkTarget, ParsedFileLink, display_label_for_file_link, display_path_for_tooltip,
    parse_file_uri, parse_link_target, resolve_file_path,
};
use crate::ui::icons::icon;
use crate::ui::motion::{
    disclosure_chevron, disclosure_enter, pulsing_text, smooth_scroll_x, smooth_scroll_y_nested,
    spinning_icon,
};
use crate::ui::primitives::{badge, build_tooltip_view};
use crate::ui::selectable_text::wrap_selectable_text;
use gpui::{
    AnyElement, ClipboardItem, FontStyle, FontWeight, HighlightStyle, InteractiveText,
    SharedString, StrikethroughStyle, StyledText, UnderlineStyle, div, img, prelude::*, px,
};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

const MAX_MD_CACHE_ENTRIES: usize = 2048;
const MAX_IMAGE_CACHE_ENTRIES: usize = 256;
const MAX_HIGHLIGHT_CODE_BYTES: usize = 64 * 1024;
const COPY_FLASH_DURATION: Duration = Duration::from_millis(1800);
const CODE_COLLAPSE_THRESHOLD_LINES: usize = 28;
const CODE_COLLAPSE_PREVIEW_LINES: usize = 12;

type MdCacheKey = (usize, u64);

struct BoundedMdCache {
    map: HashMap<MdCacheKey, (String, Arc<Vec<MdNode>>)>,
    order: VecDeque<MdCacheKey>,
}

impl BoundedMdCache {
    fn new() -> Self {
        Self {
            map: HashMap::with_capacity(64),
            order: VecDeque::with_capacity(64),
        }
    }

    fn get(&self, key: MdCacheKey, input: &str) -> Option<Arc<Vec<MdNode>>> {
        let (stored, nodes) = self.map.get(&key)?;
        if stored == input {
            return Some(Arc::clone(nodes));
        }
        None
    }

    fn insert(&mut self, key: MdCacheKey, input: String, nodes: Arc<Vec<MdNode>>) {
        if let std::collections::hash_map::Entry::Occupied(mut entry) = self.map.entry(key) {
            entry.insert((input, nodes));
            return;
        }
        if self.order.len() >= MAX_MD_CACHE_ENTRIES
            && let Some(evicted) = self.order.pop_front()
        {
            self.map.remove(&evicted);
        }
        self.order.push_back(key);
        self.map.insert(key, (input, nodes));
    }
}

thread_local! {
    static MD_CACHE: RefCell<BoundedMdCache> = RefCell::new(BoundedMdCache::new());
    static LIVE_MD_CACHE: RefCell<Option<(String, Arc<Vec<MdNode>>)>> = const { RefCell::new(None) };
    static IMAGE_EXISTS_CACHE: RefCell<HashMap<String, bool>> = RefCell::new(HashMap::with_capacity(32));
    static IMAGE_DIM_CACHE: RefCell<HashMap<String, Option<(u32, u32)>>> = RefCell::new(HashMap::with_capacity(32));
    static COPIED_FLASH: RefCell<HashMap<String, Instant>> = RefCell::new(HashMap::with_capacity(16));
    static COLLAPSED_CODE_BLOCKS: RefCell<HashSet<String>> = RefCell::new(HashSet::with_capacity(32));
    static OPEN_DETAILS_BLOCKS: RefCell<HashSet<String>> = RefCell::new(HashSet::with_capacity(32));
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let (chunks, remainder) = bytes.as_chunks::<8>();
    for &chunk in chunks {
        hash ^= u64::from_ne_bytes(chunk);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    for &b in remainder {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

fn fence_opener(trimmed: &str) -> Option<(u8, usize, &str)> {
    let first = *trimmed.as_bytes().first()?;
    if first != b'`' && first != b'~' {
        return None;
    }
    let count = trimmed.bytes().take_while(|&b| b == first).count();
    if count < 3 {
        return None;
    }
    let rest = &trimmed[count..];
    if first == b'`' && rest.contains('`') {
        return None;
    }
    Some((first, count, rest.trim()))
}

fn is_fence_closer(trimmed: &str, ch: u8, min_len: usize) -> bool {
    let count = trimmed.bytes().take_while(|&b| b == ch).count();
    count >= min_len && trimmed[count..].trim().is_empty()
}

/// Splits streaming markdown at the last completed top-level blank line outside an open code fence
/// so the stable prefix stays O(1) cached while only the active trailing block is re-parsed.
fn split_stable_markdown_prefix(input: &str) -> (&str, &str) {
    let mut open_fence: Option<(u8, usize)> = None;
    let mut split_at = 0usize;
    let mut offset = 0usize;
    for raw_line in input.split_inclusive('\n') {
        let trimmed = raw_line.trim();
        if let Some((fch, flen)) = open_fence {
            if is_fence_closer(trimmed, fch, flen) {
                open_fence = None;
            }
        } else if let Some((fch, flen, _)) = fence_opener(trimmed) {
            open_fence = Some((fch, flen));
        } else if trimmed.is_empty() {
            split_at = offset + raw_line.len();
        }
        offset += raw_line.len();
    }
    if split_at == 0 || split_at >= input.len() {
        return ("", input);
    }
    (&input[..split_at], &input[split_at..])
}

fn cached_static_markdown(input: &str) -> Arc<Vec<MdNode>> {
    let key = (input.len(), fnv1a_64(input.as_bytes()));
    if let Some(hit) = MD_CACHE.with(|cache| cache.borrow().get(key, input)) {
        return hit;
    }
    let parsed = Arc::new(parse_markdown(input));
    MD_CACHE.with(|cache| {
        cache
            .borrow_mut()
            .insert(key, input.to_owned(), Arc::clone(&parsed));
    });
    parsed
}

fn cached_markdown(input: &str, live: bool) -> Arc<Vec<MdNode>> {
    if live {
        if let Some(hit) = LIVE_MD_CACHE.with(|cell| {
            cell.borrow()
                .as_ref()
                .filter(|(cached, _)| cached == input)
                .map(|(_, nodes)| Arc::clone(nodes))
        }) {
            return hit;
        }
        let (stable_prefix, tail) = split_stable_markdown_prefix(input);
        let parsed = if stable_prefix.is_empty() {
            Arc::new(parse_markdown(input))
        } else {
            let prefix_nodes = cached_static_markdown(stable_prefix);
            let mut combined = Vec::with_capacity(prefix_nodes.len() + 8);
            combined.extend(prefix_nodes.iter().cloned());
            combined.extend(parse_markdown(tail));
            Arc::new(combined)
        };
        LIVE_MD_CACHE.with(|cell| {
            *cell.borrow_mut() = Some((input.to_owned(), Arc::clone(&parsed)));
        });
        return parsed;
    }

    cached_static_markdown(input)
}

pub fn cached_image_exists(path: &str) -> bool {
    if let Some(exists) = IMAGE_EXISTS_CACHE.with(|cache| cache.borrow().get(path).copied()) {
        return exists;
    }
    let exists = PathBuf::from(path).is_file();
    IMAGE_EXISTS_CACHE.with(|cache| {
        let mut map = cache.borrow_mut();
        if map.len() >= MAX_IMAGE_CACHE_ENTRIES {
            map.clear();
        }
        map.insert(path.to_owned(), exists);
    });
    exists
}

fn parse_png_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 24 || &bytes[0..8] != b"\x89PNG\r\n\x1a\n" || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    (w > 0 && h > 0).then_some((w, h))
}

fn parse_gif_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 10 || (&bytes[0..6] != b"GIF87a" && &bytes[0..6] != b"GIF89a") {
        return None;
    }
    let w = u32::from(u16::from_le_bytes([bytes[6], bytes[7]]));
    let h = u32::from(u16::from_le_bytes([bytes[8], bytes[9]]));
    (w > 0 && h > 0).then_some((w, h))
}

fn parse_webp_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 30 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return None;
    }
    match &bytes[12..16] {
        b"VP8X" => {
            let w = 1
                + (u32::from(bytes[24])
                    | (u32::from(bytes[25]) << 8)
                    | (u32::from(bytes[26]) << 16));
            let h = 1
                + (u32::from(bytes[27])
                    | (u32::from(bytes[28]) << 8)
                    | (u32::from(bytes[29]) << 16));
            (w > 0 && h > 0).then_some((w, h))
        }
        b"VP8 " => {
            if bytes[23..26] != [0x9d, 0x01, 0x2a] {
                return None;
            }
            let w = u32::from(u16::from_le_bytes([bytes[26], bytes[27]]) & 0x3fff);
            let h = u32::from(u16::from_le_bytes([bytes[28], bytes[29]]) & 0x3fff);
            (w > 0 && h > 0).then_some((w, h))
        }
        b"VP8L" => {
            if bytes[20] != 0x2f {
                return None;
            }
            let bits = u32::from_le_bytes([bytes[21], bytes[22], bytes[23], bytes[24]]);
            let w = (bits & 0x3fff) + 1;
            let h = ((bits >> 14) & 0x3fff) + 1;
            (w > 0 && h > 0).then_some((w, h))
        }
        _ => None,
    }
}

fn parse_jpeg_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 4 || bytes[0] != 0xff || bytes[1] != 0xd8 {
        return None;
    }
    let mut i = 2usize;
    while i + 3 < bytes.len() {
        while i < bytes.len() && bytes[i] != 0xff {
            i += 1;
        }
        while i < bytes.len() && bytes[i] == 0xff {
            i += 1;
        }
        if i >= bytes.len() {
            return None;
        }
        let marker = bytes[i];
        i += 1;
        if matches!(marker, 0xd9 | 0xda) {
            return None;
        }
        if matches!(marker, 0xd8 | 0x01 | 0xd0..=0xd7) {
            continue;
        }
        if i + 1 >= bytes.len() {
            return None;
        }
        let seg_len = usize::from(u16::from_be_bytes([bytes[i], bytes[i + 1]]));
        if seg_len < 2 || i + seg_len > bytes.len() {
            return None;
        }
        let is_sof = matches!(
            marker,
            0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf
        );
        if is_sof && seg_len >= 7 {
            let h = u32::from(u16::from_be_bytes([bytes[i + 3], bytes[i + 4]]));
            let w = u32::from(u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]));
            return (w > 0 && h > 0).then_some((w, h));
        }
        i += seg_len;
    }
    None
}

pub fn parse_image_dimensions_from_bytes(bytes: &[u8]) -> Option<(u32, u32)> {
    parse_png_dimensions(bytes)
        .or_else(|| parse_gif_dimensions(bytes))
        .or_else(|| parse_webp_dimensions(bytes))
        .or_else(|| parse_jpeg_dimensions(bytes))
}

fn read_up_to<R: std::io::Read>(reader: &mut R, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut total = 0;
    while total < buf.len() {
        let n = reader.read(&mut buf[total..])?;
        if n == 0 {
            break;
        }
        total += n;
    }
    Ok(total)
}

pub fn cached_image_dimensions(path: &str) -> Option<(u32, u32)> {
    if let Some(dims) = IMAGE_DIM_CACHE.with(|cache| cache.borrow().get(path).copied()) {
        return dims;
    }
    let dims = std::fs::File::open(path).ok().and_then(|mut file| {
        use std::io::{Seek, SeekFrom};
        let mut head = [0u8; 32];
        let head_len = read_up_to(&mut file, &mut head).ok()?;
        if let Some(found) = parse_png_dimensions(&head[..head_len])
            .or_else(|| parse_gif_dimensions(&head[..head_len]))
            .or_else(|| parse_webp_dimensions(&head[..head_len]))
        {
            return Some(found);
        }
        if head_len < 2 || head[0] != 0xff || head[1] != 0xd8 {
            return None;
        }
        file.seek(SeekFrom::Start(0)).ok()?;
        let mut buf = vec![0u8; 128 * 1024];
        let n = read_up_to(&mut file, &mut buf).ok()?;
        parse_jpeg_dimensions(&buf[..n])
    });
    IMAGE_DIM_CACHE.with(|cache| {
        let mut map = cache.borrow_mut();
        if map.len() >= MAX_IMAGE_CACHE_ENTRIES {
            map.clear();
        }
        map.insert(path.to_owned(), dims);
    });
    dims
}

/// Berechnet proportional skalierte Box-Maße innerhalb von `max_w × max_h`, damit GPUI-Bilder
/// niemals vertikal oder horizontal aus ihrer Bubble herausragen.
pub fn fit_image_box(dims: Option<(u32, u32)>, max_w: f32, max_h: f32) -> (f32, f32) {
    let Some((w, h)) = dims.filter(|&(w, h)| w > 0 && h > 0) else {
        return (max_w, max_h);
    };
    let wf = w as f32;
    let hf = h as f32;
    let scale = (max_w / wf).min(max_h / hf).min(1.0);
    (
        (wf * scale).clamp(24.0, max_w),
        (hf * scale).clamp(24.0, max_h),
    )
}

pub fn mark_copied_flash(key: String) {
    COPIED_FLASH.with(|cell| {
        let mut map = cell.borrow_mut();
        let now = Instant::now();
        map.retain(|_, ts| now.duration_since(*ts) < COPY_FLASH_DURATION);
        map.insert(key, now);
    });
}

pub fn is_copied_flash_active(key: &str) -> bool {
    COPIED_FLASH.with(|cell| {
        cell.borrow()
            .get(key)
            .is_some_and(|ts| ts.elapsed() < COPY_FLASH_DURATION)
    })
}

type FileLinkCallback = Arc<dyn Fn(ParsedFileLink, &mut gpui::Window, &mut gpui::App)>;

#[derive(Clone, Default)]
pub struct MarkdownContext {
    pub cwd: Option<String>,
    pub on_open_file: Option<FileLinkCallback>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InlineKind {
    Bold,
    Italic,
    Strike,
    Highlight,
    Kbd,
    FootnoteRef,
    Code,
    Link,
    FileLink,
    FileLineRef,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalloutKind {
    Note,
    Tip,
    Important,
    Warning,
    Caution,
    Summary,
    Pro,
    Con,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableAlign {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarkdownTocEntry {
    pub level: u8,
    pub title: String,
    pub node_index: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MarkdownDocStats {
    pub words: usize,
    pub reading_minutes: usize,
    pub headings: usize,
    pub tables: usize,
    pub code_blocks: usize,
    pub callouts: usize,
    pub details_blocks: usize,
    pub tasks_checked: usize,
    pub tasks_total: usize,
    pub footnotes: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedInline {
    pub text: SharedString,
    pub spans: Vec<(Range<usize>, InlineKind)>,
    pub links: Vec<(Range<usize>, LinkTarget)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodeTokenKind {
    Keyword,
    String,
    Comment,
    Number,
    TypeName,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeToken {
    pub range: Range<usize>,
    pub kind: CodeTokenKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MdNode {
    Heading {
        level: u8,
        inline: ParsedInline,
    },
    Paragraph(ParsedInline),
    CodeBlock {
        lang: SharedString,
        code: SharedString,
        tokens: Vec<CodeToken>,
    },
    ListItem {
        ordered: bool,
        index: usize,
        indent: usize,
        checked: Option<bool>,
        inline: ParsedInline,
    },
    Quote(Vec<ParsedInline>),
    Callout {
        kind: CalloutKind,
        title: Option<SharedString>,
        lines: Vec<ParsedInline>,
    },
    Details {
        summary: ParsedInline,
        body: Vec<MdNode>,
    },
    Table {
        headers: Vec<ParsedInline>,
        alignments: Vec<TableAlign>,
        rows: Vec<Vec<ParsedInline>>,
    },
    Footnotes(Vec<(SharedString, ParsedInline)>),
    Rule,
}

pub fn parse_markdown(input: &str) -> Vec<MdNode> {
    let mut nodes = Vec::new();
    let mut footnotes: Vec<(SharedString, ParsedInline)> = Vec::new();
    let mut lines = input.lines().peekable();
    let mut para = Vec::new();

    let flush_para = |buf: &mut Vec<String>, out: &mut Vec<MdNode>| {
        if buf.is_empty() {
            return;
        }
        out.push(MdNode::Paragraph(parse_inline(&buf.join("\n"))));
        buf.clear();
    };

    while let Some(raw_line) = lines.next() {
        let trimmed = raw_line.trim();
        if let Some((fch, flen, fence_lang)) = fence_opener(trimmed) {
            flush_para(&mut para, &mut nodes);
            let mut code_lines = Vec::new();
            for next_line in lines.by_ref() {
                if is_fence_closer(next_line.trim(), fch, flen) {
                    break;
                }
                code_lines.push(next_line);
            }
            let code_str = code_lines.join("\n");
            let tokens = tokenize_code(&code_str, fence_lang);
            nodes.push(MdNode::CodeBlock {
                lang: SharedString::from(fence_lang.to_owned()),
                code: SharedString::from(code_str),
                tokens,
            });
            continue;
        }

        if is_details_open(trimmed) {
            flush_para(&mut para, &mut nodes);
            let mut summary_text = extract_inline_summary(trimmed);
            let mut inner_lines: Vec<String> = Vec::new();
            for next_line in lines.by_ref() {
                let nt = next_line.trim();
                if nt.eq_ignore_ascii_case("</details>") {
                    break;
                }
                if summary_text.is_none()
                    && let Some(sum) = extract_inline_summary(nt)
                {
                    summary_text = Some(sum);
                    continue;
                }
                inner_lines.push(next_line.to_owned());
            }
            let summary = parse_inline(summary_text.as_deref().unwrap_or("Details"));
            let body = parse_markdown(&inner_lines.join("\n"));
            nodes.push(MdNode::Details { summary, body });
            continue;
        }

        if trimmed.is_empty() {
            flush_para(&mut para, &mut nodes);
            continue;
        }

        if let Some((label, body)) = parse_footnote_definition(trimmed) {
            flush_para(&mut para, &mut nodes);
            footnotes.push((SharedString::from(label.to_owned()), parse_inline(body)));
            continue;
        }

        if is_horizontal_rule(trimmed) {
            flush_para(&mut para, &mut nodes);
            nodes.push(MdNode::Rule);
            continue;
        }

        if let Some((level, rest)) = parse_heading_line(trimmed) {
            flush_para(&mut para, &mut nodes);
            nodes.push(MdNode::Heading {
                level,
                inline: parse_inline(rest),
            });
            continue;
        }

        if let Some(rest) = strip_blockquote_prefix(trimmed) {
            flush_para(&mut para, &mut nodes);
            let mut raw_quote_lines = vec![rest.to_owned()];
            while let Some(peeked) = lines.peek() {
                let Some(next_rest) = strip_blockquote_prefix(peeked.trim()) else {
                    break;
                };
                raw_quote_lines.push(next_rest.to_owned());
                lines.next();
            }
            if let Some((kind, custom_title)) = parse_callout_header(&raw_quote_lines[0]) {
                let body_lines: Vec<ParsedInline> = raw_quote_lines
                    .iter()
                    .skip(1)
                    .filter(|l| !l.trim().is_empty())
                    .map(|l| parse_inline(l))
                    .collect();
                nodes.push(MdNode::Callout {
                    kind,
                    title: custom_title.map(SharedString::from),
                    lines: body_lines,
                });
            } else {
                let quote_lines = raw_quote_lines
                    .iter()
                    .map(|l| parse_inline(l))
                    .collect::<Vec<_>>();
                nodes.push(MdNode::Quote(quote_lines));
            }
            continue;
        }

        if looks_like_table_row(trimmed)
            && lines
                .peek()
                .is_some_and(|next| is_table_separator(next.trim()))
        {
            flush_para(&mut para, &mut nodes);
            let headers = split_table_cells(trimmed)
                .into_iter()
                .map(|c| parse_inline(&c))
                .collect::<Vec<_>>();
            let sep_line = lines.next().unwrap_or_default();
            let alignments = parse_table_alignments(sep_line.trim());
            let mut rows = Vec::new();
            while let Some(peeked) = lines.peek() {
                let row_trimmed = peeked.trim();
                if row_trimmed.is_empty() || !looks_like_table_row(row_trimmed) {
                    break;
                }
                let cells = split_table_cells(row_trimmed)
                    .into_iter()
                    .map(|c| parse_inline(&c))
                    .collect::<Vec<_>>();
                rows.push(cells);
                lines.next();
            }
            nodes.push(MdNode::Table {
                headers,
                alignments,
                rows,
            });
            continue;
        }

        let leading_spaces = raw_line
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .fold(0usize, |acc, c| acc + if c == '\t' { 2 } else { 1 });
        let indent = (leading_spaces / 2).min(4);

        if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("+ "))
            .or_else(|| trimmed.strip_prefix("• "))
        {
            flush_para(&mut para, &mut nodes);
            let (checked, item_text) = if let Some(after) = rest.strip_prefix("[ ] ") {
                (Some(false), after)
            } else if let Some(after) = rest
                .strip_prefix("[x] ")
                .or_else(|| rest.strip_prefix("[X] "))
            {
                (Some(true), after)
            } else {
                (None, rest)
            };
            nodes.push(MdNode::ListItem {
                ordered: false,
                index: 0,
                indent,
                checked,
                inline: parse_inline(item_text),
            });
            continue;
        }

        if let Some((num_part, rest)) = trimmed
            .split_once(". ")
            .or_else(|| trimmed.split_once(") "))
            && !num_part.is_empty()
            && num_part.chars().all(|c| c.is_ascii_digit())
            && let Ok(index) = num_part.parse::<usize>()
        {
            flush_para(&mut para, &mut nodes);
            nodes.push(MdNode::ListItem {
                ordered: true,
                index,
                indent,
                checked: None,
                inline: parse_inline(rest),
            });
            continue;
        }

        para.push(raw_line.to_owned());
    }

    flush_para(&mut para, &mut nodes);
    if !footnotes.is_empty() {
        nodes.push(MdNode::Footnotes(footnotes));
    }
    nodes
}

fn is_details_open(trimmed: &str) -> bool {
    let lower = trimmed.to_ascii_lowercase();
    lower == "<details>" || lower == "<details open>" || lower.starts_with("<details ")
}

fn extract_inline_summary(line: &str) -> Option<String> {
    let lower = line.to_ascii_lowercase();
    let start = lower.find("<summary>")?;
    let after = start + "<summary>".len();
    let end = lower[after..].find("</summary>")?;
    let title = line[after..after + end].trim();
    if title.is_empty() {
        return None;
    }
    Some(title.to_owned())
}

fn parse_footnote_definition(trimmed: &str) -> Option<(&str, &str)> {
    let rest = trimmed.strip_prefix("[^")?;
    let close = rest.find("]:")?;
    let label = rest[..close].trim();
    if label.is_empty() || label.contains(char::is_whitespace) {
        return None;
    }
    let body = rest[close + 2..].trim();
    if body.is_empty() {
        return None;
    }
    Some((label, body))
}

fn parse_callout_header(first_line: &str) -> Option<(CalloutKind, Option<String>)> {
    let trimmed = first_line.trim();
    let rest = trimmed.strip_prefix("[!")?;
    let close = rest.find(']')?;
    let tag = rest[..close].trim().to_ascii_uppercase();
    let kind = match tag.as_str() {
        "NOTE" | "HINWEIS" | "INFO" => CalloutKind::Note,
        "TIP" | "TIPP" => CalloutKind::Tip,
        "IMPORTANT" | "WICHTIG" => CalloutKind::Important,
        "WARNING" | "WARNUNG" => CalloutKind::Warning,
        "CAUTION" | "ACHTUNG" | "RISIKO" => CalloutKind::Caution,
        "SUMMARY" | "FAZIT" | "CONSENSUS" | "KONSENS" | "ERGEBNIS" => CalloutKind::Summary,
        "PRO" | "VORTEIL" | "VORTEILE" => CalloutKind::Pro,
        "CON" | "KONTRA" | "NACHTEIL" | "NACHTEILE" => CalloutKind::Con,
        _ => return None,
    };
    let trailing = rest[close + 1..].trim();
    let title = (!trailing.is_empty()).then(|| trailing.to_owned());
    Some((kind, title))
}

fn parse_table_alignments(sep_row: &str) -> Vec<TableAlign> {
    split_table_cells(sep_row)
        .into_iter()
        .map(|cell| {
            let trimmed = cell.trim();
            let left = trimmed.starts_with(':');
            let right = trimmed.ends_with(':');
            match (left, right) {
                (true, true) => TableAlign::Center,
                (false, true) => TableAlign::Right,
                _ => TableAlign::Left,
            }
        })
        .collect()
}

pub fn analyze_markdown_document(input: &str) -> (Vec<MarkdownTocEntry>, MarkdownDocStats) {
    let nodes = cached_markdown(input, false);
    let mut toc = Vec::new();
    let mut stats = MarkdownDocStats::default();
    collect_markdown_stats(&nodes, &mut toc, &mut stats);
    stats.words = input.split_whitespace().count();
    stats.reading_minutes = (stats.words / 200).max(usize::from(stats.words > 0));
    (toc, stats)
}

fn collect_markdown_stats(
    nodes: &[MdNode],
    toc: &mut Vec<MarkdownTocEntry>,
    stats: &mut MarkdownDocStats,
) {
    for (idx, node) in nodes.iter().enumerate() {
        match node {
            MdNode::Heading { level, inline } => {
                stats.headings += 1;
                if *level <= 4 {
                    toc.push(MarkdownTocEntry {
                        level: *level,
                        title: inline.text.to_string(),
                        node_index: idx,
                    });
                }
            }
            MdNode::Table { .. } => stats.tables += 1,
            MdNode::CodeBlock { .. } => stats.code_blocks += 1,
            MdNode::Callout { .. } => stats.callouts += 1,
            MdNode::Details { body, .. } => {
                stats.details_blocks += 1;
                let mut ignored_toc = Vec::new();
                collect_markdown_stats(body, &mut ignored_toc, stats);
            }
            MdNode::ListItem {
                checked: Some(done),
                ..
            } => {
                stats.tasks_total += 1;
                if *done {
                    stats.tasks_checked += 1;
                }
            }
            MdNode::Footnotes(items) => stats.footnotes += items.len(),
            _ => {}
        }
    }
}

fn is_horizontal_rule(trimmed: &str) -> bool {
    if trimmed.len() < 3 {
        return false;
    }
    let Some(first) = trimmed.chars().next() else {
        return false;
    };
    matches!(first, '-' | '*' | '_') && trimmed.chars().all(|c| c == first || c == ' ')
}

fn parse_heading_line(trimmed: &str) -> Option<(u8, &str)> {
    let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let rest = trimmed.get(hashes..)?.strip_prefix(' ')?;
    Some((hashes as u8, rest.trim()))
}

fn strip_blockquote_prefix(trimmed: &str) -> Option<&str> {
    trimmed
        .strip_prefix("> ")
        .or_else(|| trimmed.strip_prefix('>'))
}

fn looks_like_table_row(trimmed: &str) -> bool {
    trimmed.contains('|') && trimmed.len() >= 3
}

fn is_table_separator(trimmed: &str) -> bool {
    if !trimmed.contains('|') || !trimmed.contains('-') {
        return false;
    }
    trimmed.chars().all(|c| matches!(c, '|' | '-' | ':' | ' '))
}

fn split_table_cells(row: &str) -> Vec<String> {
    let trimmed = row.trim();
    let trimmed = trimmed.strip_prefix('|').unwrap_or(trimmed);
    let trimmed = if trimmed.ends_with('|') && !trimmed.ends_with("\\|") {
        &trimmed[..trimmed.len() - 1]
    } else {
        trimmed
    };
    let mut cells = Vec::new();
    let mut cur = String::new();
    let mut chars = trimmed.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' && chars.peek() == Some(&'|') {
            chars.next();
            cur.push('|');
        } else if ch == '|' {
            cells.push(cur.trim().to_owned());
            cur.clear();
        } else {
            cur.push(ch);
        }
    }
    cells.push(cur.trim().to_owned());
    cells
}

pub fn parse_inline(input: &str) -> ParsedInline {
    let mut text = String::with_capacity(input.len());
    let mut spans = Vec::new();
    let mut links = Vec::new();
    parse_inline_into(input, &mut text, &mut spans, &mut links);
    ParsedInline {
        text: SharedString::from(text),
        spans,
        links,
    }
}

fn parse_inline_into(
    input: &str,
    text: &mut String,
    spans: &mut Vec<(Range<usize>, InlineKind)>,
    links: &mut Vec<(Range<usize>, LinkTarget)>,
) {
    let mut rest = input;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix('\\')
            && let Some(esc) = after.chars().next()
            && matches!(
                esc,
                '\\' | '`'
                    | '*'
                    | '_'
                    | '{'
                    | '}'
                    | '['
                    | ']'
                    | '('
                    | ')'
                    | '#'
                    | '+'
                    | '-'
                    | '.'
                    | '!'
                    | '~'
                    | '|'
            )
        {
            text.push(esc);
            rest = &after[esc.len_utf8()..];
            continue;
        }
        if let Some(after) = rest.strip_prefix('`')
            && let Some(end) = after.find('`')
            && end > 0
        {
            let start = text.len();
            text.push_str(&after[..end]);
            spans.push((start..text.len(), InlineKind::Code));
            rest = &after[end + 1..];
            continue;
        }
        if let Some((label, target, consumed)) = parse_md_link(rest) {
            match target {
                LinkTarget::Web(url) => {
                    let start = text.len();
                    parse_inline_into(label, text, spans, links);
                    let range = start..text.len();
                    spans.push((range.clone(), InlineKind::Link));
                    links.push((range, LinkTarget::Web(url)));
                }
                LinkTarget::File(file_link) => {
                    let (base_label, line_suffix) = display_label_for_file_link(label, &file_link);
                    let start = text.len();
                    text.push_str(&base_label);
                    let base_end = text.len();
                    spans.push((start..base_end, InlineKind::FileLink));
                    if let Some(suffix) = line_suffix {
                        text.push_str(&suffix);
                        spans.push((base_end..text.len(), InlineKind::FileLineRef));
                    }
                    links.push((start..text.len(), LinkTarget::File(file_link)));
                }
            }
            rest = &rest[consumed..];
            continue;
        }
        if let Some((url, consumed)) = parse_bare_url(rest) {
            if let Some(file_link) = parse_file_uri(url) {
                let (base_label, line_suffix) = display_label_for_file_link(url, &file_link);
                let start = text.len();
                text.push_str(&base_label);
                let base_end = text.len();
                spans.push((start..base_end, InlineKind::FileLink));
                if let Some(suffix) = line_suffix {
                    text.push_str(&suffix);
                    spans.push((base_end..text.len(), InlineKind::FileLineRef));
                }
                links.push((start..text.len(), LinkTarget::File(file_link)));
            } else {
                let start = text.len();
                text.push_str(url);
                let range = start..text.len();
                spans.push((range.clone(), InlineKind::Link));
                links.push((range, LinkTarget::Web(SharedString::from(url.to_owned()))));
            }
            rest = &rest[consumed..];
            continue;
        }
        if let Some(after) = rest.strip_prefix("**")
            && let Some(end) = after.find("**")
            && end > 0
        {
            let start = text.len();
            parse_inline_into(&after[..end], text, spans, links);
            spans.push((start..text.len(), InlineKind::Bold));
            rest = &after[end + 2..];
            continue;
        }
        if let Some(after) = rest.strip_prefix("__")
            && !text.ends_with(|c: char| c.is_alphanumeric())
            && let Some(end) = after.find("__")
            && end > 0
        {
            let start = text.len();
            parse_inline_into(&after[..end], text, spans, links);
            spans.push((start..text.len(), InlineKind::Bold));
            rest = &after[end + 2..];
            continue;
        }
        if let Some(after) = rest.strip_prefix("==")
            && let Some(end) = after.find("==")
            && end > 0
        {
            let start = text.len();
            parse_inline_into(&after[..end], text, spans, links);
            spans.push((start..text.len(), InlineKind::Highlight));
            rest = &after[end + 2..];
            continue;
        }
        if let Some(after) = rest
            .strip_prefix("<kbd>")
            .or_else(|| rest.strip_prefix("<KBD>"))
            && let Some(end) = after.find("</kbd>").or_else(|| after.find("</KBD>"))
            && end > 0
        {
            let start = text.len();
            text.push_str(after[..end].trim());
            spans.push((start..text.len(), InlineKind::Kbd));
            rest = &after[end + 6..];
            continue;
        }
        if let Some(after) = rest.strip_prefix("[^")
            && let Some(end) = after.find(']')
            && end > 0
            && !after[..end].contains(char::is_whitespace)
            && !after[end + 1..].starts_with(':')
        {
            let start = text.len();
            text.push('[');
            text.push_str(&after[..end]);
            text.push(']');
            spans.push((start..text.len(), InlineKind::FootnoteRef));
            rest = &after[end + 1..];
            continue;
        }
        if let Some(after) = rest.strip_prefix("~~")
            && let Some(end) = after.find("~~")
            && end > 0
        {
            let start = text.len();
            parse_inline_into(&after[..end], text, spans, links);
            spans.push((start..text.len(), InlineKind::Strike));
            rest = &after[end + 2..];
            continue;
        }
        if let Some(after) = rest.strip_prefix('*')
            && !after.starts_with('*')
            && !after.starts_with(' ')
            && let Some(end) = after.find('*')
            && end > 0
            && !after[..end].ends_with(' ')
        {
            let start = text.len();
            parse_inline_into(&after[..end], text, spans, links);
            spans.push((start..text.len(), InlineKind::Italic));
            rest = &after[end + 1..];
            continue;
        }
        if let Some(after) = rest.strip_prefix('_')
            && !text.ends_with(|c: char| c.is_alphanumeric())
            && !after.starts_with('_')
            && !after.starts_with(' ')
            && let Some(end) = after.find('_')
            && end > 0
            && !after[..end].ends_with(' ')
            && !after[end + 1..].starts_with(|c: char| c.is_alphanumeric())
        {
            let start = text.len();
            parse_inline_into(&after[..end], text, spans, links);
            spans.push((start..text.len(), InlineKind::Italic));
            rest = &after[end + 1..];
            continue;
        }
        if let Some(ch) = rest.chars().next() {
            text.push(ch);
            rest = &rest[ch.len_utf8()..];
        }
    }
}

fn parse_md_link(input: &str) -> Option<(&str, LinkTarget, usize)> {
    let after_open = input.strip_prefix('[')?;
    let close_bracket = after_open.find("](")?;
    let label = &after_open[..close_bracket];
    if label.is_empty() || label.contains('\n') {
        return None;
    }
    let after_paren = &after_open[close_bracket + 2..];
    // Support balanced parentheses inside URLs like Wikipedia links or paths with parens.
    let mut depth = 0usize;
    let mut close_paren = None;
    for (idx, ch) in after_paren.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                if depth == 0 {
                    close_paren = Some(idx);
                    break;
                }
                depth -= 1;
            }
            '\n' => return None,
            _ => {}
        }
    }
    let close_paren = close_paren?;
    let raw_target = after_paren[..close_paren].trim();
    let target = parse_link_target(raw_target)?;
    let consumed = 1 + close_bracket + 2 + close_paren + 1;
    Some((label, target, consumed))
}

fn parse_bare_url(input: &str) -> Option<(&str, usize)> {
    let min_len = if input.starts_with("https://") {
        "https://".len()
    } else if input.starts_with("http://") {
        "http://".len()
    } else if input.starts_with("file://") {
        "file://".len()
    } else {
        return None;
    };
    let mut end = input
        .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\''))
        .unwrap_or(input.len());
    while end > 0 {
        let last = input.as_bytes()[end - 1];
        if matches!(last, b'.' | b',' | b';' | b']') {
            end -= 1;
        } else if last == b')' {
            let slice = &input[..end];
            let opens = slice.bytes().filter(|&b| b == b'(').count();
            let closes = slice.bytes().filter(|&b| b == b')').count();
            if closes > opens {
                end -= 1;
            } else {
                break;
            }
        } else {
            break;
        }
    }
    if end <= min_len {
        return None;
    }
    Some((&input[..end], end))
}

pub(crate) fn tokenize_code(code: &str, lang: &str) -> Vec<CodeToken> {
    if code.len() > MAX_HIGHLIGHT_CODE_BYTES {
        return Vec::new();
    }
    let lang_l = lang.to_ascii_lowercase();
    let hash_comments = matches!(
        lang_l.as_str(),
        "py" | "python" | "sh" | "bash" | "zsh" | "shell" | "yaml" | "yml" | "toml" | "rb" | "ruby"
    );
    let slash_comments = !hash_comments || matches!(lang_l.as_str(), "c" | "cpp" | "rust" | "rs");
    let bytes = code.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    let mut tokens = Vec::new();

    while i < len {
        let b = bytes[i];
        if slash_comments && b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            let start = i;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            tokens.push(CodeToken {
                range: start..i,
                kind: CodeTokenKind::Comment,
            });
            continue;
        }
        if slash_comments && b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            let start = i;
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(len);
            tokens.push(CodeToken {
                range: start..i,
                kind: CodeTokenKind::Comment,
            });
            continue;
        }
        if hash_comments && b == b'#' {
            let start = i;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            tokens.push(CodeToken {
                range: start..i,
                kind: CodeTokenKind::Comment,
            });
            continue;
        }
        if b == b'"' || b == b'\'' || b == b'`' {
            let quote = b;
            let start = i;
            let is_rust = matches!(lang_l.as_str(), "rust" | "rs");
            // In Rust, `'a`, `'static`, `'_` are lifetimes/labels, NOT single-quoted strings.
            if quote == b'\''
                && is_rust
                && i + 1 < len
                && (bytes[i + 1].is_ascii_alphabetic() || bytes[i + 1] == b'_')
            {
                let single_char_lit = i + 2 < len && bytes[i + 2] == b'\'';
                if !single_char_lit {
                    i += 1;
                    while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                        i += 1;
                    }
                    tokens.push(CodeToken {
                        range: start..i,
                        kind: CodeTokenKind::TypeName,
                    });
                    continue;
                }
            }
            i += 1;
            let mut closed = false;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if bytes[i] == quote {
                    i += 1;
                    closed = true;
                    break;
                }
                if bytes[i] == b'\n' && quote != b'`' {
                    break;
                }
                i += 1;
            }
            if closed || quote != b'\'' {
                tokens.push(CodeToken {
                    range: start..i,
                    kind: CodeTokenKind::String,
                });
            }
            continue;
        }
        if b.is_ascii_digit()
            && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric() && bytes[i - 1] != b'_')
        {
            let start = i;
            while i < len && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'.' | b'_')) {
                i += 1;
            }
            tokens.push(CodeToken {
                range: start..i,
                kind: CodeTokenKind::Number,
            });
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let word = &code[start..i];
            if is_code_keyword(word) {
                tokens.push(CodeToken {
                    range: start..i,
                    kind: CodeTokenKind::Keyword,
                });
            } else if word.len() >= 2
                && word.as_bytes()[0].is_ascii_uppercase()
                && word.bytes().any(|c| c.is_ascii_lowercase())
            {
                tokens.push(CodeToken {
                    range: start..i,
                    kind: CodeTokenKind::TypeName,
                });
            }
            continue;
        }
        i += 1;
    }

    tokens
}

fn is_code_keyword(word: &str) -> bool {
    matches!(
        word,
        "fn" | "let"
            | "mut"
            | "pub"
            | "struct"
            | "enum"
            | "impl"
            | "trait"
            | "use"
            | "mod"
            | "match"
            | "if"
            | "else"
            | "for"
            | "while"
            | "loop"
            | "return"
            | "break"
            | "continue"
            | "async"
            | "await"
            | "const"
            | "static"
            | "where"
            | "type"
            | "move"
            | "ref"
            | "in"
            | "as"
            | "true"
            | "false"
            | "self"
            | "Self"
            | "function"
            | "export"
            | "import"
            | "from"
            | "default"
            | "interface"
            | "class"
            | "extends"
            | "new"
            | "try"
            | "catch"
            | "throw"
            | "def"
            | "elif"
            | "pass"
            | "with"
            | "yield"
            | "lambda"
            | "None"
            | "True"
            | "False"
            | "SELECT"
            | "FROM"
            | "WHERE"
            | "INSERT"
            | "UPDATE"
            | "DELETE"
            | "CREATE"
            | "TABLE"
            | "null"
            | "undefined"
            | "void"
            | "var"
            | "package"
            | "func"
            | "defer"
            | "go"
    )
}

#[derive(Clone, Copy)]
struct InlineTextStyle {
    base_color: gpui::Hsla,
    font_size_em: f32,
    line_height_em: f32,
}

fn render_inline(
    theme: &Theme,
    lang: Lang,
    inline: &ParsedInline,
    base_color: gpui::Hsla,
    elem_id: SharedString,
    md_ctx: &MarkdownContext,
) -> AnyElement {
    let body_size = theme.chat_font_size;
    let body_lh = body_size * (22.5 / 14.0);
    render_inline_sized(
        theme,
        lang,
        inline,
        InlineTextStyle {
            base_color,
            font_size_em: body_size,
            line_height_em: body_lh,
        },
        elem_id,
        md_ctx,
    )
}

fn render_inline_sized(
    theme: &Theme,
    lang: Lang,
    inline: &ParsedInline,
    text_style: InlineTextStyle,
    elem_id: SharedString,
    md_ctx: &MarkdownContext,
) -> AnyElement {
    let InlineTextStyle {
        base_color,
        font_size_em,
        line_height_em,
    } = text_style;
    let mut highlights: Vec<(Range<usize>, HighlightStyle)> =
        Vec::with_capacity(inline.spans.len());
    let mut font_overrides: Vec<(Range<usize>, SharedString)> = Vec::new();

    for (range, kind) in &inline.spans {
        if range.is_empty() {
            continue;
        }
        let style = match kind {
            InlineKind::Bold => HighlightStyle {
                font_weight: Some(FontWeight::SEMIBOLD),
                ..Default::default()
            },
            InlineKind::Italic => HighlightStyle {
                font_style: Some(FontStyle::Italic),
                ..Default::default()
            },
            InlineKind::Strike => HighlightStyle {
                color: Some(theme.subtle),
                strikethrough: Some(StrikethroughStyle {
                    thickness: px(1.0),
                    color: Some(theme.subtle),
                }),
                ..Default::default()
            },
            InlineKind::Highlight => HighlightStyle {
                color: Some(theme.text),
                font_weight: Some(FontWeight::MEDIUM),
                background_color: Some(with_alpha(theme.warn_soft, 0.95)),
                ..Default::default()
            },
            InlineKind::Kbd => {
                font_overrides.push((range.clone(), SharedString::from(theme.code_font)));
                HighlightStyle {
                    color: Some(theme.text),
                    font_weight: Some(FontWeight::SEMIBOLD),
                    background_color: Some(with_alpha(theme.overlay, 0.98)),
                    ..Default::default()
                }
            }
            InlineKind::FootnoteRef => HighlightStyle {
                color: Some(theme.accent),
                font_weight: Some(FontWeight::SEMIBOLD),
                background_color: Some(with_alpha(theme.accent_soft, 0.65)),
                ..Default::default()
            },
            InlineKind::Code => {
                font_overrides.push((range.clone(), SharedString::from(theme.code_font)));
                HighlightStyle {
                    color: Some(theme.text),
                    background_color: Some(with_alpha(theme.overlay, 0.95)),
                    ..Default::default()
                }
            }
            InlineKind::Link => HighlightStyle {
                color: Some(theme.accent),
                underline: Some(UnderlineStyle {
                    thickness: px(1.0),
                    color: Some(with_alpha(theme.accent, 0.7)),
                    wavy: false,
                }),
                ..Default::default()
            },
            InlineKind::FileLink => {
                font_overrides.push((range.clone(), SharedString::from(theme.code_font)));
                HighlightStyle {
                    color: Some(theme.accent),
                    font_weight: Some(FontWeight::MEDIUM),
                    background_color: Some(with_alpha(theme.accent_soft, 0.78)),
                    underline: Some(UnderlineStyle {
                        thickness: px(1.0),
                        color: Some(with_alpha(theme.accent, 0.42)),
                        wavy: false,
                    }),
                    ..Default::default()
                }
            }
            InlineKind::FileLineRef => {
                font_overrides.push((range.clone(), SharedString::from(theme.code_font)));
                HighlightStyle {
                    color: Some(with_alpha(theme.accent, 0.78)),
                    background_color: Some(with_alpha(theme.accent_soft, 0.78)),
                    underline: Some(UnderlineStyle {
                        thickness: px(1.0),
                        color: Some(with_alpha(theme.accent, 0.30)),
                        wavy: false,
                    }),
                    ..Default::default()
                }
            }
        };
        highlights.push((range.clone(), style));
    }

    let mut styled = StyledText::new(inline.text.clone());
    if !highlights.is_empty() {
        styled = styled.with_highlights(highlights);
    }
    if !font_overrides.is_empty() {
        styled = styled.with_font_family_overrides(font_overrides);
    }
    let text_layout = styled.layout().clone();
    let sel_id = elem_id.clone();

    let content = if inline.links.is_empty() {
        styled.into_any_element()
    } else {
        let ranges: Vec<Range<usize>> = inline.links.iter().map(|(r, _)| r.clone()).collect();
        let targets: Vec<LinkTarget> = inline.links.iter().map(|(_, t)| t.clone()).collect();
        let tip_ranges = ranges.clone();
        let tip_targets = targets.clone();
        let tip_cwd = md_ctx.cwd.clone();
        let tip_theme = *theme;
        let click_cwd = md_ctx.cwd.clone();
        let on_open_file = md_ctx.on_open_file.clone();

        InteractiveText::new(elem_id, styled)
            .on_click(ranges, move |idx, window, cx| {
                let Some(target) = targets.get(idx) else {
                    return;
                };
                match target {
                    LinkTarget::Web(url) => cx.open_url(url.as_ref()),
                    LinkTarget::File(file_link) => {
                        if let Some(ref handler) = on_open_file {
                            handler(file_link.clone(), window, cx);
                        } else {
                            let resolved = resolve_file_path(file_link, click_cwd.as_deref());
                            let _ = Backend::open_path(&resolved.to_string_lossy());
                        }
                    }
                }
            })
            .tooltip(move |char_idx, _window, cx| {
                let link_idx = tip_ranges
                    .iter()
                    .position(|range| range.contains(&char_idx))?;
                let target = tip_targets.get(link_idx)?;
                match target {
                    LinkTarget::File(file_link) => {
                        let shown = display_path_for_tooltip(file_link, tip_cwd.as_deref());
                        Some(build_tooltip_view(
                            tip_theme,
                            shown,
                            Some(SharedString::from(tr(lang, "Öffnen"))),
                            cx,
                        ))
                    }
                    LinkTarget::Web(url) => Some(build_tooltip_view(
                        tip_theme,
                        url.clone(),
                        Some(SharedString::from("Browser")),
                        cx,
                    )),
                }
            })
            .into_any_element()
    };

    div()
        .w_full()
        .text_size(em(font_size_em))
        .line_height(em(line_height_em))
        .text_color(base_color)
        .child(wrap_selectable_text(
            sel_id,
            inline.text.clone(),
            text_layout,
            content,
            with_alpha(theme.accent, 0.30),
        ))
        .into_any_element()
}

fn render_code_block(
    theme: &Theme,
    lang: Lang,
    code_lang: &SharedString,
    code: &SharedString,
    tokens: &[CodeToken],
    block_uid: &str,
    idx: usize,
) -> AnyElement {
    let copy_key = format!("copy-code-{block_uid}-{idx}");
    let collapse_key = format!("fold-code-{block_uid}-{idx}");
    let copied = is_copied_flash_active(&copy_key);
    let copy_payload = code.clone();
    let copy_label = if copied {
        tr(lang, "Kopiert")
    } else {
        tr(lang, "Kopieren")
    };
    let lang_label = if code_lang.is_empty() {
        SharedString::from("code")
    } else {
        code_lang.clone()
    };
    let line_count = code.lines().count().max(1);
    let collapsible = line_count > CODE_COLLAPSE_THRESHOLD_LINES;
    let collapsed = collapsible && is_code_collapsed(&collapse_key);
    let hidden_lines = line_count.saturating_sub(CODE_COLLAPSE_PREVIEW_LINES);
    let line_meta = match (lang, line_count) {
        (Lang::En, 1) => "1 line".to_owned(),
        (Lang::En, n) => format!("{n} lines"),
        (_, 1) => "1 Zeile".to_owned(),
        (_, n) => format!("{n} Zeilen"),
    };

    let (display_code, preview_byte_end): (SharedString, usize) = if collapsed {
        let mut end = 0usize;
        for (i, line) in code.split_inclusive('\n').enumerate() {
            if i >= CODE_COLLAPSE_PREVIEW_LINES {
                break;
            }
            end += line.len();
        }
        let clipped = code[..end.min(code.len())].trim_end_matches('\n');
        (SharedString::from(clipped.to_owned()), clipped.len())
    } else {
        (code.clone(), code.len())
    };

    let palette = theme.code_palette();
    let highlights: Vec<(Range<usize>, HighlightStyle)> = tokens
        .iter()
        .filter(|tok| !tok.range.is_empty() && tok.range.end <= preview_byte_end)
        .map(|tok| {
            let color = match tok.kind {
                CodeTokenKind::Keyword => palette.keyword,
                CodeTokenKind::String => palette.string,
                CodeTokenKind::Comment => palette.comment,
                CodeTokenKind::Number => palette.number,
                CodeTokenKind::TypeName => palette.type_name,
            };
            let font_style = if tok.kind == CodeTokenKind::Comment {
                Some(FontStyle::Italic)
            } else {
                None
            };
            (
                tok.range.clone(),
                HighlightStyle {
                    color: Some(color),
                    font_style,
                    ..Default::default()
                },
            )
        })
        .collect();

    let mut styled_code = StyledText::new(display_code.clone());
    if !highlights.is_empty() {
        styled_code = styled_code.with_highlights(highlights);
    }
    let code_layout = styled_code.layout().clone();
    let code_sel_id = SharedString::from(format!("code-sel-{block_uid}-{idx}"));

    let copy_key_click = copy_key.clone();
    let fold_key_header = collapse_key.clone();
    let fold_key_footer = collapse_key.clone();
    div()
        .w_full()
        .flex()
        .flex_col()
        .rounded(theme.radius)
        .border_1()
        .border_color(theme.border)
        .bg(theme.surface)
        .overflow_hidden()
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .px(em(12.0))
                .py(em(6.0))
                .border_b_1()
                .border_color(with_alpha(theme.border, 0.7))
                .bg(with_alpha(theme.base, 0.3))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(8.0))
                        .child(
                            div()
                                .text_size(em(11.0))
                                .font_family(theme.code_font)
                                .text_color(theme.subtle)
                                .child(lang_label),
                        )
                        .child(
                            div()
                                .text_size(em(10.5))
                                .font_family(theme.code_font)
                                .text_color(with_alpha(theme.subtle, 0.75))
                                .child(SharedString::from(line_meta)),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(4.0))
                        .when(collapsible, |row| {
                            row.child(
                                div()
                                    .id(SharedString::from(format!("fold-hdr-{block_uid}-{idx}")))
                                    .px(em(7.5))
                                    .py(em(2.5))
                                    .rounded(theme.radius_sm)
                                    .flex()
                                    .items_center()
                                    .gap(em(4.0))
                                    .text_size(em(11.0))
                                    .text_color(theme.muted)
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme.hover).text_color(theme.text))
                                    .on_click(move |_ev, window, _cx| {
                                        toggle_code_collapsed(&fold_key_header);
                                        window.refresh();
                                    })
                                    .child(icon(
                                        if collapsed {
                                            "chevron-down"
                                        } else {
                                            "chevron-up"
                                        },
                                        11.5,
                                        theme.muted,
                                    ))
                                    .child(if collapsed {
                                        tr(lang, "Aufklappen")
                                    } else {
                                        tr(lang, "Einklappen")
                                    }),
                            )
                        })
                        .child(
                            div()
                                .id(SharedString::from(copy_key))
                                .px(em(7.5))
                                .py(em(2.5))
                                .rounded(theme.radius_sm)
                                .flex()
                                .items_center()
                                .gap(em(4.5))
                                .text_size(em(11.0))
                                .text_color(if copied { theme.ok } else { theme.muted })
                                .when(copied, |d| d.bg(theme.ok_soft))
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.hover).text_color(theme.text))
                                .on_click(move |_ev, window, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        copy_payload.to_string(),
                                    ));
                                    mark_copied_flash(copy_key_click.clone());
                                    window.refresh();
                                    window
                                        .spawn(cx, async move |cx| {
                                            cx.background_executor()
                                                .timer(COPY_FLASH_DURATION)
                                                .await;
                                            let _ = cx.update(|window, _| window.refresh());
                                        })
                                        .detach();
                                })
                                .child(icon(
                                    if copied { "check" } else { "copy" },
                                    11.5,
                                    if copied { theme.ok } else { theme.muted },
                                ))
                                .child(copy_label),
                        ),
                ),
        )
        .child({
            let code_size = (theme.chat_font_size - 1.5).max(10.5);
            let code_lh = code_size * (19.0 / 12.5);
            smooth_scroll_x(SharedString::from(format!("code-scroll-{block_uid}-{idx}")))
                .w_full()
                .px(em(13.0))
                .py(em(11.0))
                .font_family(theme.code_font)
                .text_size(em(code_size))
                .line_height(em(code_lh))
                .text_color(theme.text)
                .child(wrap_selectable_text(
                    code_sel_id,
                    display_code,
                    code_layout,
                    styled_code.into_any_element(),
                    with_alpha(theme.accent, 0.30),
                ))
        })
        .when(collapsed, |d| {
            let expand_text = if lang == Lang::En {
                format!("Show all {line_count} lines (+{hidden_lines} more)")
            } else {
                format!("Alle {line_count} Zeilen anzeigen (+{hidden_lines} weitere)")
            };
            d.child(
                div()
                    .id(SharedString::from(format!("fold-ftr-{block_uid}-{idx}")))
                    .w_full()
                    .px(em(12.0))
                    .py(em(6.0))
                    .border_t_1()
                    .border_color(with_alpha(theme.border, 0.7))
                    .bg(with_alpha(theme.base, 0.35))
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(em(6.0))
                    .text_size(em(11.5))
                    .text_color(theme.accent)
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.hover))
                    .on_click(move |_ev, window, _cx| {
                        toggle_code_collapsed(&fold_key_footer);
                        window.refresh();
                    })
                    .child(icon("chevron-down", 12.0, theme.accent))
                    .child(SharedString::from(expand_text)),
            )
        })
        .into_any_element()
}

fn is_code_collapsed(key: &str) -> bool {
    COLLAPSED_CODE_BLOCKS.with(|cell| cell.borrow().contains(key))
}

fn toggle_code_collapsed(key: &str) {
    COLLAPSED_CODE_BLOCKS.with(|cell| {
        let mut set = cell.borrow_mut();
        if !set.remove(key) {
            if set.len() >= 512 {
                set.clear();
            }
            set.insert(key.to_owned());
        }
    });
}

fn is_details_open_state(key: &str) -> bool {
    OPEN_DETAILS_BLOCKS.with(|cell| cell.borrow().contains(key))
}

fn toggle_details_open(key: &str) {
    OPEN_DETAILS_BLOCKS.with(|cell| {
        let mut set = cell.borrow_mut();
        if !set.remove(key) {
            if set.len() >= 512 {
                set.clear();
            }
            set.insert(key.to_owned());
        }
    });
}

#[derive(Clone, Copy)]
struct MdRenderEnv<'a> {
    theme: &'a Theme,
    lang: Lang,
    block_uid: &'a str,
    md_ctx: &'a MarkdownContext,
    editorial: bool,
}

fn render_table(
    env: MdRenderEnv<'_>,
    headers: &[ParsedInline],
    alignments: &[TableAlign],
    rows: &[Vec<ParsedInline>],
    idx: usize,
) -> AnyElement {
    let MdRenderEnv {
        theme,
        lang,
        block_uid,
        md_ctx,
        ..
    } = env;
    let col_count = headers
        .len()
        .max(rows.iter().map(Vec::len).max().unwrap_or(0))
        .max(1);
    let col_align = |c: usize| alignments.get(c).copied().unwrap_or(TableAlign::Left);
    smooth_scroll_x(SharedString::from(format!("tbl-{block_uid}-{idx}")))
        .w_full()
        .rounded(theme.radius_sm)
        .border_1()
        .border_color(theme.border)
        .bg(with_alpha(theme.surface, 0.55))
        .child(
            div()
                .w_full()
                .flex()
                .flex_col()
                .child(
                    div()
                        .w_full()
                        .flex()
                        .bg(with_alpha(theme.overlay, 0.7))
                        .border_b_1()
                        .border_color(theme.border_strong)
                        .children((0..col_count).map(|c| {
                            let cell = headers.get(c);
                            let align = col_align(c);
                            div()
                                .flex_1()
                                .min_w(em(88.0))
                                .px(em(10.0))
                                .py(em(6.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .when(align == TableAlign::Center, |d| d.text_center())
                                .when(align == TableAlign::Right, |d| d.text_right())
                                .when(c > 0, |d| d.border_l_1().border_color(theme.border))
                                .when_some(cell, |d, inline| {
                                    d.child(render_inline(
                                        theme,
                                        lang,
                                        inline,
                                        theme.text,
                                        SharedString::from(format!("th-{block_uid}-{idx}-{c}")),
                                        md_ctx,
                                    ))
                                })
                        })),
                )
                .children(rows.iter().enumerate().map(|(r, row)| {
                    div()
                        .w_full()
                        .flex()
                        .when(r > 0, |d| d.border_t_1().border_color(theme.border))
                        .when(r % 2 == 1, |d| d.bg(with_alpha(theme.base, 0.22)))
                        .children((0..col_count).map(|c| {
                            let cell = row.get(c);
                            let align = col_align(c);
                            div()
                                .flex_1()
                                .min_w(em(88.0))
                                .px(em(10.0))
                                .py(em(6.0))
                                .when(align == TableAlign::Center, |d| d.text_center())
                                .when(align == TableAlign::Right, |d| d.text_right())
                                .when(c > 0, |d| d.border_l_1().border_color(theme.border))
                                .when_some(cell, |d, inline| {
                                    d.child(render_inline(
                                        theme,
                                        lang,
                                        inline,
                                        theme.text,
                                        SharedString::from(format!("td-{block_uid}-{idx}-{r}-{c}")),
                                        md_ctx,
                                    ))
                                })
                        }))
                })),
        )
        .into_any_element()
}

fn render_callout(
    env: MdRenderEnv<'_>,
    kind: CalloutKind,
    title: Option<&SharedString>,
    lines: &[ParsedInline],
    idx: usize,
) -> AnyElement {
    let MdRenderEnv {
        theme,
        lang,
        block_uid,
        md_ctx,
        ..
    } = env;
    let (ico, default_title, tone, soft_bg) = match kind {
        CalloutKind::Note => ("info", tr(lang, "Hinweis"), theme.accent, theme.accent_soft),
        CalloutKind::Tip => ("sparkles", tr(lang, "Tipp"), theme.ok, theme.ok_soft),
        CalloutKind::Important => (
            "flame",
            tr(lang, "Wichtig"),
            theme.accent,
            theme.accent_soft,
        ),
        CalloutKind::Warning => (
            "triangle-alert",
            tr(lang, "Warnung"),
            theme.warn,
            theme.warn_soft,
        ),
        CalloutKind::Caution => (
            "octagon-alert",
            tr(lang, "Risiko"),
            theme.bad,
            theme.bad_soft,
        ),
        CalloutKind::Summary => (
            "clipboard-check",
            tr(lang, "Fazit"),
            theme.ok,
            theme.ok_soft,
        ),
        CalloutKind::Pro => ("check-circle-2", tr(lang, "Pro"), theme.ok, theme.ok_soft),
        CalloutKind::Con => ("circle-x", tr(lang, "Kontra"), theme.bad, theme.bad_soft),
    };
    let heading: SharedString = title
        .cloned()
        .unwrap_or_else(|| SharedString::from(default_title));

    div()
        .w_full()
        .rounded(theme.radius)
        .border_1()
        .border_color(with_alpha(tone, 0.30))
        .border_l(px(3.0))
        .bg(with_alpha(soft_bg, 0.52))
        .px(em(13.0))
        .py(em(10.0))
        .flex()
        .flex_col()
        .gap(em(6.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(em(7.0))
                .text_size(em(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tone)
                .child(icon(ico, 13.5, tone))
                .child(heading),
        )
        .when(!lines.is_empty(), |col| {
            col.child(div().w_full().flex().flex_col().gap(em(4.0)).children(
                lines.iter().enumerate().map(|(li, line)| {
                    render_inline(
                        theme,
                        lang,
                        line,
                        theme.text,
                        SharedString::from(format!("co-{block_uid}-{idx}-{li}")),
                        md_ctx,
                    )
                }),
            ))
        })
        .into_any_element()
}

fn render_details(
    env: MdRenderEnv<'_>,
    summary: &ParsedInline,
    body: &[MdNode],
    idx: usize,
) -> AnyElement {
    let MdRenderEnv {
        theme,
        lang,
        block_uid,
        md_ctx,
        editorial,
    } = env;
    let key = format!("details-{block_uid}-{idx}");
    let open = is_details_open_state(&key);
    let click_key = key.clone();
    let nested_uid = format!("{block_uid}-d{idx}");

    div()
        .w_full()
        .rounded(theme.radius)
        .border_1()
        .border_color(if open {
            with_alpha(theme.accent, 0.34)
        } else {
            theme.border
        })
        .bg(with_alpha(theme.surface, 0.62))
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(
            div()
                .id(SharedString::from(key))
                .w_full()
                .px(em(12.0))
                .py(em(8.5))
                .flex()
                .items_center()
                .gap(em(8.0))
                .cursor_pointer()
                .hover(|s| s.bg(with_alpha(theme.hover, 0.65)))
                .on_click(move |_ev, window, _cx| {
                    toggle_details_open(&click_key);
                    window.refresh();
                })
                .child(disclosure_chevron(
                    SharedString::from(format!("det-chev-{block_uid}-{idx}")),
                    open,
                    13.0,
                    if open { theme.accent } else { theme.muted },
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .font_weight(FontWeight::MEDIUM)
                        .child(render_inline(
                            theme,
                            lang,
                            summary,
                            theme.text,
                            SharedString::from(format!("det-sum-{block_uid}-{idx}")),
                            md_ctx,
                        )),
                ),
        )
        .when(open && !body.is_empty(), |col| {
            col.child(disclosure_enter(
                SharedString::from(format!("det-body-{block_uid}-{idx}")),
                div()
                    .w_full()
                    .px(em(14.0))
                    .py(em(11.0))
                    .border_t_1()
                    .border_color(with_alpha(theme.border, 0.75))
                    .bg(with_alpha(theme.base, 0.24))
                    .child(render_markdown_nodes(
                        MdRenderEnv {
                            theme,
                            lang,
                            block_uid: &nested_uid,
                            md_ctx,
                            editorial,
                        },
                        body,
                        None,
                    )),
            ))
        })
        .into_any_element()
}

fn render_footnotes(
    theme: &Theme,
    lang: Lang,
    items: &[(SharedString, ParsedInline)],
    block_uid: &str,
    idx: usize,
    md_ctx: &MarkdownContext,
) -> AnyElement {
    let font_size = (theme.chat_font_size - 1.5).max(11.0);
    let line_height = font_size * (18.5 / 12.5);
    div()
        .w_full()
        .mt(em(8.0))
        .pt(em(10.0))
        .border_t_1()
        .border_color(with_alpha(theme.border, 0.85))
        .flex()
        .flex_col()
        .gap(em(6.0))
        .child(
            div()
                .text_size(em(11.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.subtle)
                .child(tr(lang, "Quellen & Fußnoten")),
        )
        .children(items.iter().enumerate().map(|(fi, (label, inline))| {
            div()
                .w_full()
                .flex()
                .items_start()
                .gap(em(8.0))
                .child(
                    div()
                        .mt(em(2.0))
                        .px(em(5.5))
                        .py(em(1.0))
                        .rounded(theme.radius_sm)
                        .bg(theme.accent_soft)
                        .font_family(theme.code_font)
                        .text_size(em(10.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.accent)
                        .flex_shrink_0()
                        .child(SharedString::from(format!("[{label}]"))),
                )
                .child(div().flex_1().min_w_0().child(render_inline_sized(
                    theme,
                    lang,
                    inline,
                    InlineTextStyle {
                        base_color: theme.muted,
                        font_size_em: font_size,
                        line_height_em: line_height,
                    },
                    SharedString::from(format!("fn-{block_uid}-{idx}-{fi}")),
                    md_ctx,
                )))
        }))
        .into_any_element()
}

pub fn render_markdown(
    theme: &Theme,
    lang: Lang,
    text: &str,
    block_uid: &str,
    live: bool,
) -> AnyElement {
    render_markdown_with_context(
        theme,
        lang,
        text,
        block_uid,
        live,
        &MarkdownContext::default(),
    )
}

pub fn render_markdown_with_context(
    theme: &Theme,
    lang: Lang,
    text: &str,
    block_uid: &str,
    live: bool,
    md_ctx: &MarkdownContext,
) -> AnyElement {
    let nodes = cached_markdown(text, live);
    render_markdown_nodes(
        MdRenderEnv {
            theme,
            lang,
            block_uid,
            md_ctx,
            editorial: false,
        },
        &nodes,
        None,
    )
}

/// Editorial document renderer for structured Markdown reports (e.g. multi-model discussion results).
pub fn render_markdown_document(
    theme: &Theme,
    lang: Lang,
    text: &str,
    block_uid: &str,
    live: bool,
    md_ctx: &MarkdownContext,
    highlighted_heading: Option<usize>,
) -> AnyElement {
    let nodes = cached_markdown(text, live);
    render_markdown_nodes(
        MdRenderEnv {
            theme,
            lang,
            block_uid,
            md_ctx,
            editorial: true,
        },
        &nodes,
        highlighted_heading,
    )
}

/// Line-numbered raw Markdown viewer with copy button for inspecting or exporting the exact source.
pub fn render_raw_markdown_source(
    theme: &Theme,
    lang: Lang,
    text: &str,
    block_uid: &str,
) -> AnyElement {
    let copy_key = format!("raw-md-copy-{block_uid}");
    let copied = is_copied_flash_active(&copy_key);
    let copy_payload = SharedString::from(text.to_owned());
    let copy_key_click = copy_key.clone();
    let lines: Vec<&str> = if text.is_empty() {
        Vec::new()
    } else {
        text.lines().collect()
    };
    let line_count = lines.len();
    let char_count = text.chars().count();
    let code_size = (theme.chat_font_size - 1.5).max(11.0);
    let code_lh = code_size * (19.5 / 12.5);
    let meta = if lang == Lang::En {
        format!("{line_count} lines · {char_count} chars")
    } else {
        format!("{line_count} Zeilen · {char_count} Zeichen")
    };

    div()
        .w_full()
        .rounded(theme.radius_lg)
        .border_1()
        .border_color(theme.border)
        .bg(theme.surface)
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(
            div()
                .w_full()
                .px(em(14.0))
                .py(em(8.0))
                .border_b_1()
                .border_color(with_alpha(theme.border, 0.8))
                .bg(with_alpha(theme.base, 0.35))
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(em(8.0))
                        .child(icon("code-2", 13.0, theme.accent))
                        .child(
                            div()
                                .font_family(theme.code_font)
                                .text_size(em(11.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text)
                                .child("markdown"),
                        )
                        .child(
                            div()
                                .text_size(em(11.0))
                                .text_color(theme.subtle)
                                .child(SharedString::from(meta)),
                        ),
                )
                .child(
                    div()
                        .id(SharedString::from(copy_key))
                        .px(em(8.5))
                        .py(em(3.5))
                        .rounded(theme.radius_sm)
                        .flex()
                        .items_center()
                        .gap(em(5.0))
                        .text_size(em(11.5))
                        .text_color(if copied { theme.ok } else { theme.muted })
                        .when(copied, |d| d.bg(theme.ok_soft))
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.hover).text_color(theme.text))
                        .on_click(move |_ev, window, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(
                                copy_payload.to_string(),
                            ));
                            mark_copied_flash(copy_key_click.clone());
                            window.refresh();
                            window
                                .spawn(cx, async move |cx| {
                                    cx.background_executor().timer(COPY_FLASH_DURATION).await;
                                    let _ = cx.update(|window, _| window.refresh());
                                })
                                .detach();
                        })
                        .child(icon(
                            if copied { "check" } else { "copy" },
                            12.0,
                            if copied { theme.ok } else { theme.muted },
                        ))
                        .child(if copied {
                            tr(lang, "Kopiert")
                        } else {
                            tr(lang, "Kopieren")
                        }),
                ),
        )
        .child(
            div()
                .w_full()
                .px(em(12.0))
                .py(em(10.0))
                .flex()
                .flex_col()
                .gap(em(1.5))
                .children(lines.into_iter().enumerate().map(|(idx, line)| {
                    let trimmed = line.trim_start();
                    let line_color = if trimmed.starts_with('#') {
                        theme.accent
                    } else if trimmed.starts_with("> [!") {
                        theme.ok
                    } else if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
                        theme.warn
                    } else if trimmed.starts_with('>') || trimmed.starts_with('|') {
                        theme.muted
                    } else {
                        theme.text
                    };
                    let weight = if trimmed.starts_with('#') {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::NORMAL
                    };
                    div()
                        .w_full()
                        .flex()
                        .items_start()
                        .gap(em(12.0))
                        .font_family(theme.code_font)
                        .text_size(em(code_size))
                        .line_height(em(code_lh))
                        .child(
                            div()
                                .w(em(32.0))
                                .flex_shrink_0()
                                .text_right()
                                .text_color(with_alpha(theme.subtle, 0.65))
                                .child(SharedString::from(format!("{}", idx + 1))),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .font_weight(weight)
                                .text_color(line_color)
                                .child(SharedString::from(if line.is_empty() {
                                    " ".to_owned()
                                } else {
                                    line.to_owned()
                                })),
                        )
                })),
        )
        .into_any_element()
}

fn render_markdown_nodes(
    env: MdRenderEnv<'_>,
    nodes: &[MdNode],
    highlighted_heading: Option<usize>,
) -> AnyElement {
    let MdRenderEnv {
        theme,
        lang,
        block_uid,
        md_ctx,
        editorial,
    } = env;
    let font_scale = theme.chat_font_size / 14.0;
    let gap_em = if editorial {
        (theme.density.md_gap_em() + 3.0).max(10.0)
    } else {
        theme.density.md_gap_em()
    };

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(em(gap_em))
        .children(nodes.iter().enumerate().map(|(idx, node)| {
            match node {
                MdNode::Heading { level, inline } => {
                    let (base_size, base_lh) = if editorial {
                        match level {
                            1 => (23.0_f32, 30.0_f32),
                            2 => (18.0_f32, 25.0_f32),
                            3 => (15.5_f32, 22.5_f32),
                            4 => (14.2_f32, 21.0_f32),
                            _ => (13.2_f32, 20.0_f32),
                        }
                    } else {
                        match level {
                            1 => (19.5_f32, 26.0_f32),
                            2 => (16.8_f32, 23.5_f32),
                            3 => (15.0_f32, 22.0_f32),
                            4 => (14.0_f32, 21.0_f32),
                            _ => (13.2_f32, 20.0_f32),
                        }
                    };
                    let size_em = base_size * font_scale;
                    let lh_em = base_lh * font_scale;
                    let is_highlighted = highlighted_heading == Some(idx);

                    let heading_inline = render_inline_sized(
                        theme,
                        lang,
                        inline,
                        InlineTextStyle {
                            base_color: theme.text,
                            font_size_em: size_em,
                            line_height_em: lh_em,
                        },
                        SharedString::from(format!("hd-{block_uid}-{idx}")),
                        md_ctx,
                    );

                    if editorial && *level == 1 {
                        return div()
                            .w_full()
                            .when(idx > 0, |d| d.pt(em(10.0)))
                            .pb(em(8.0))
                            .when(is_highlighted, |d| {
                                d.px(em(10.0))
                                    .rounded(theme.radius_sm)
                                    .bg(with_alpha(theme.accent_soft, 0.6))
                            })
                            .flex()
                            .flex_col()
                            .gap(em(6.0))
                            .font_weight(FontWeight::BOLD)
                            .child(heading_inline)
                            .child(div().w(em(48.0)).h(px(2.5)).rounded_full().bg(theme.accent))
                            .into_any_element();
                    }

                    if editorial && *level == 2 {
                        return div()
                            .w_full()
                            .when(idx > 0, |d| d.pt(em(12.0)))
                            .pb(em(5.0))
                            .border_b_1()
                            .border_color(with_alpha(theme.border, 0.7))
                            .when(is_highlighted, |d| {
                                d.px(em(8.0))
                                    .rounded(theme.radius_sm)
                                    .bg(with_alpha(theme.accent_soft, 0.55))
                            })
                            .flex()
                            .items_center()
                            .gap(em(8.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(
                                div()
                                    .w(px(3.0))
                                    .h(em(15.0))
                                    .rounded_full()
                                    .bg(theme.accent)
                                    .flex_shrink_0(),
                            )
                            .child(div().flex_1().min_w_0().child(heading_inline))
                            .into_any_element();
                    }

                    div()
                        .w_full()
                        .pt(em(if editorial { 8.0 } else { 5.0 }))
                        .when(is_highlighted, |d| {
                            d.px(em(8.0))
                                .py(em(2.0))
                                .rounded(theme.radius_sm)
                                .bg(with_alpha(theme.accent_soft, 0.55))
                        })
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(heading_inline)
                        .into_any_element()
                }
                MdNode::Paragraph(p) => render_inline(
                    theme,
                    lang,
                    p,
                    theme.text,
                    SharedString::from(format!("p-{block_uid}-{idx}")),
                    md_ctx,
                ),
                MdNode::Quote(lines) => div()
                    .w_full()
                    .pl(em(13.0))
                    .pr(em(10.0))
                    .py(em(6.0))
                    .border_l_2()
                    .border_color(theme.accent)
                    .bg(with_alpha(theme.surface, 0.42))
                    .rounded_r(theme.radius_sm)
                    .flex()
                    .flex_col()
                    .gap(em(3.5))
                    .children(lines.iter().enumerate().map(|(li, q)| {
                        render_inline(
                            theme,
                            lang,
                            q,
                            theme.muted,
                            SharedString::from(format!("q-{block_uid}-{idx}-{li}")),
                            md_ctx,
                        )
                    }))
                    .into_any_element(),
                MdNode::Callout { kind, title, lines } => {
                    render_callout(env, *kind, title.as_ref(), lines, idx)
                }
                MdNode::Details { summary, body } => render_details(env, summary, body, idx),
                MdNode::Footnotes(items) => {
                    render_footnotes(theme, lang, items, block_uid, idx, md_ctx)
                }
                MdNode::Rule => {
                    if editorial {
                        div()
                            .w_full()
                            .my(em(6.0))
                            .flex()
                            .items_center()
                            .gap(em(10.0))
                            .child(div().flex_1().h(px(1.0)).bg(with_alpha(theme.border, 0.85)))
                            .child(
                                div()
                                    .size(em(4.5))
                                    .rounded_full()
                                    .bg(with_alpha(theme.accent, 0.6)),
                            )
                            .child(div().flex_1().h(px(1.0)).bg(with_alpha(theme.border, 0.85)))
                            .into_any_element()
                    } else {
                        div()
                            .w_full()
                            .h(px(1.0))
                            .my(em(4.0))
                            .bg(theme.border)
                            .into_any_element()
                    }
                }
                MdNode::ListItem {
                    ordered,
                    index,
                    indent,
                    checked,
                    inline,
                } => {
                    let marker: AnyElement = if let Some(is_checked) = checked {
                        icon(
                            if *is_checked {
                                "check-circle-2"
                            } else {
                                "circle-dashed"
                            },
                            14.0,
                            if *is_checked { theme.ok } else { theme.subtle },
                        )
                    } else {
                        let bullet = if *ordered {
                            format!("{index}.")
                        } else if *indent > 0 {
                            "◦".to_owned()
                        } else {
                            "•".to_owned()
                        };
                        div()
                            .text_size(em(13.5 * font_scale))
                            .line_height(em(22.5 * font_scale))
                            .text_color(if editorial && *ordered {
                                theme.accent
                            } else {
                                theme.subtle
                            })
                            .font_weight(if editorial && *ordered {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .flex_shrink_0()
                            .child(SharedString::from(bullet))
                            .into_any_element()
                    };
                    let item_color = if *checked == Some(true) {
                        theme.muted
                    } else {
                        theme.text
                    };
                    div()
                        .w_full()
                        .flex()
                        .items_start()
                        .gap(em(8.0))
                        .pl(em(6.0 + (*indent as f32) * 14.0))
                        .child(
                            div()
                                .pt(if checked.is_some() { em(4.0) } else { em(0.0) })
                                .child(marker),
                        )
                        .child(div().flex_1().min_w_0().child(render_inline(
                            theme,
                            lang,
                            inline,
                            item_color,
                            SharedString::from(format!("li-{block_uid}-{idx}")),
                            md_ctx,
                        )))
                        .into_any_element()
                }
                MdNode::Table {
                    headers,
                    alignments,
                    rows,
                } => render_table(env, headers, alignments, rows, idx),
                MdNode::CodeBlock {
                    lang: code_lang,
                    code,
                    tokens,
                } => render_code_block(theme, lang, code_lang, code, tokens, block_uid, idx),
            }
        }))
        .into_any_element()
}

#[derive(Clone, Copy)]
pub struct BlockRenderOpts<'a> {
    pub key: &'a str,
    pub expanded: bool,
    pub live: bool,
}

pub fn render_block(
    theme: &Theme,
    lang: Lang,
    block: &Block,
    opts: BlockRenderOpts<'_>,
    md_ctx: &MarkdownContext,
    on_toggle: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
) -> AnyElement {
    let BlockRenderOpts {
        key: block_key,
        expanded,
        live,
    } = opts;
    match block {
        Block::Text { text } => {
            render_markdown_with_context(theme, lang, text, block_key, live, md_ctx)
        }
        Block::Inject { text } => div()
            .w_full()
            .flex()
            .justify_end()
            .child(
                div()
                    .max_w(em(680.0))
                    .px(em(12.0))
                    .py(em(7.0))
                    .rounded(theme.radius)
                    .border_1()
                    .border_color(with_alpha(theme.accent, 0.35))
                    .bg(theme.accent_soft)
                    .flex()
                    .flex_col()
                    .gap(em(4.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(em(5.0))
                            .text_size(em(10.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.accent)
                            .child(icon("send", 10.5, theme.accent))
                            .child(tr(lang, "Direkt")),
                    )
                    .child(
                        div()
                            .text_size(em(13.0))
                            .line_height(em(20.0))
                            .text_color(theme.text)
                            .child(SharedString::from(text.clone())),
                    ),
            )
            .into_any_element(),
        Block::Thinking { text } => {
            let toggle_id = SharedString::from(format!("think-{block_key}"));
            let char_count = text.chars().count();
            let is_open = expanded || live;
            div()
                .w_full()
                .flex()
                .flex_col()
                .rounded(theme.radius)
                .border_1()
                .border_color(if live {
                    with_alpha(theme.accent, 0.35)
                } else {
                    with_alpha(theme.border, 0.8)
                })
                .bg(with_alpha(theme.surface, 0.50))
                .overflow_hidden()
                .child(
                    div()
                        .id(toggle_id)
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(em(8.0))
                        .px(em(12.0))
                        .py(em(8.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(with_alpha(theme.hover, 0.5)))
                        .on_click(move |_ev, win, cx| on_toggle(win, cx))
                        .child(icon(
                            "brain",
                            14.0,
                            if live { theme.accent } else { theme.subtle },
                        ))
                        .child(if live {
                            pulsing_text(
                                SharedString::from(format!("think-lbl-{block_key}")),
                                div()
                                    .text_size(em(12.5))
                                    .text_color(theme.muted)
                                    .child(tr(lang, "Denkt nach …")),
                            )
                            .into_any_element()
                        } else {
                            div()
                                .text_size(em(12.5))
                                .text_color(theme.subtle)
                                .child(tr(lang, "Gedankengang"))
                                .into_any_element()
                        })
                        .when(char_count > 0, |d| {
                            d.child(
                                div()
                                    .text_size(em(11.0))
                                    .text_color(with_alpha(theme.subtle, 0.75))
                                    .child(SharedString::from(format!("({char_count})"))),
                            )
                        })
                        .child(disclosure_chevron(
                            SharedString::from(format!("think-chev-{block_key}")),
                            is_open,
                            12.0,
                            theme.subtle,
                        )),
                )
                .when(is_open && !text.is_empty(), |d| {
                    d.child(disclosure_enter(
                        SharedString::from(format!("think-open-{block_key}")),
                        smooth_scroll_y_nested(SharedString::from(format!(
                            "think-body-{block_key}"
                        )))
                        .w_full()
                        .max_h(em(200.0))
                        .px(em(12.0))
                        .py(em(9.0))
                        .border_t_1()
                        .border_color(with_alpha(theme.border, 0.7))
                        .text_size(em(12.5))
                        .line_height(em(19.0))
                        .text_color(theme.muted)
                        .child(SharedString::from(text.clone())),
                    ))
                })
                .into_any_element()
        }
        Block::Tool {
            name,
            input,
            output,
            running,
            is_error,
            ..
        } => {
            let is_running = live && running.unwrap_or(false);
            let failed = is_error.unwrap_or(false);
            let agent_pill = format_inline_agent_pill(name, input);
            let kind = classify_tool_kind(name);
            let kind_ico = match kind {
                LiveActivityKind::Command => "terminal",
                LiveActivityKind::Search => "search",
                LiveActivityKind::Edit => "file-pen-line",
                LiveActivityKind::Read => "file",
                _ => "wrench",
            };
            let tone = if is_running {
                theme.accent
            } else if failed {
                theme.bad
            } else if agent_pill.is_some() {
                theme.accent
            } else {
                theme.ok
            };
            let (pill_icon, label, subtitle) = if let Some((ico, lbl, sub)) = agent_pill {
                (ico, lbl, sub)
            } else {
                let sum = summarize_tool_input(name, input);
                let sub = (sum != *name).then_some(sum);
                (kind_ico, name.clone(), sub)
            };
            let has_details = !input.is_null() || output.as_deref().is_some_and(|s| !s.is_empty());
            let toggle_id = SharedString::from(format!("tool-card-{block_key}"));

            div()
                .w_full()
                .flex()
                .flex_col()
                .rounded(theme.radius_sm)
                .bg(with_alpha(theme.surface, 0.65))
                .border_1()
                .border_color(if is_running {
                    with_alpha(theme.accent, 0.42)
                } else if failed {
                    with_alpha(theme.bad, 0.35)
                } else {
                    theme.border
                })
                .overflow_hidden()
                .child(
                    div()
                        .id(toggle_id)
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(em(7.0))
                        .px(em(10.0))
                        .py(em(5.5))
                        .when(has_details, |el| {
                            el.cursor_pointer()
                                .hover(|s| s.bg(with_alpha(theme.hover, 0.55)))
                                .on_click(move |_ev, win, cx| on_toggle(win, cx))
                        })
                        .child(if is_running {
                            spinning_icon(
                                SharedString::from(format!("tool-spin-{block_key}")),
                                "loader-circle",
                                13.0,
                                tone,
                            )
                            .into_any_element()
                        } else {
                            icon(if failed { "circle-alert" } else { pill_icon }, 13.0, tone)
                        })
                        .child(
                            div()
                                .font_family("JetBrains Mono")
                                .text_size(em(11.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text)
                                .flex_shrink_0()
                                .child(SharedString::from(label)),
                        )
                        .when_some(subtitle, |row, sub| {
                            row.child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(em(11.0))
                                    .text_color(theme.subtle)
                                    .truncate()
                                    .child(SharedString::from(sub)),
                            )
                        })
                        .when(has_details, |row| {
                            row.child(disclosure_chevron(
                                SharedString::from(format!("tool-chev-{block_key}")),
                                expanded,
                                11.5,
                                theme.subtle,
                            ))
                        }),
                )
                .when(expanded && has_details, |col| {
                    let input_pretty = (!input.is_null())
                        .then(|| serde_json::to_string_pretty(input).unwrap_or_default())
                        .filter(|s| !s.is_empty());
                    col.child(disclosure_enter(
                        SharedString::from(format!("tool-open-{block_key}")),
                        smooth_scroll_y_nested(SharedString::from(format!(
                            "tool-detail-{block_key}"
                        )))
                        .w_full()
                        .max_h(em(240.0))
                        .border_t_1()
                        .border_color(with_alpha(theme.border, 0.7))
                        .bg(with_alpha(theme.base, 0.35))
                        .p(em(10.0))
                        .flex()
                        .flex_col()
                        .gap(em(8.0))
                        .when_some(input_pretty, |d, inp| {
                            d.child(
                                div()
                                    .font_family("JetBrains Mono")
                                    .text_size(em(11.0))
                                    .line_height(em(16.5))
                                    .text_color(theme.muted)
                                    .child(SharedString::from(inp)),
                            )
                        })
                        .when_some(
                            output
                                .as_deref()
                                .filter(|s| !s.is_empty())
                                .map(ToOwned::to_owned),
                            |d, out| {
                                d.child(
                                    div()
                                        .pt(em(6.0))
                                        .border_t_1()
                                        .border_color(with_alpha(theme.border, 0.5))
                                        .font_family("JetBrains Mono")
                                        .text_size(em(11.0))
                                        .line_height(em(16.5))
                                        .text_color(if failed { theme.bad } else { theme.text })
                                        .child(SharedString::from(out)),
                                )
                            },
                        ),
                    ))
                })
                .into_any_element()
        }
        Block::Image { path, engine } => {
            let exists = cached_image_exists(path);
            let label_prefix = tr(lang, "Bild");
            div()
                .flex()
                .flex_col()
                .gap(em(4.0))
                .when(exists, |d| {
                    let (img_w, img_h) = fit_image_box(cached_image_dimensions(path), 420.0, 320.0);
                    d.child(
                        div()
                            .w(em(img_w))
                            .h(em(img_h))
                            .flex_shrink_0()
                            .overflow_hidden()
                            .rounded(theme.radius)
                            .border_1()
                            .border_color(theme.border)
                            .child(
                                img(PathBuf::from(path))
                                    .w_full()
                                    .h_full()
                                    .object_fit(gpui::ObjectFit::Contain),
                            ),
                    )
                })
                .when(!exists, |d| {
                    d.child(
                        div()
                            .px(em(10.0))
                            .py(em(6.0))
                            .rounded(theme.radius_sm)
                            .bg(theme.surface)
                            .text_size(em(11.5))
                            .text_color(theme.subtle)
                            .child(SharedString::from(format!("{label_prefix}: {path}"))),
                    )
                })
                .when_some(engine.as_deref(), |d, eng| {
                    d.child(
                        div()
                            .text_size(em(10.5))
                            .text_color(theme.subtle)
                            .child(SharedString::from(image_engine_label(eng).to_owned())),
                    )
                })
                .into_any_element()
        }
        Block::Model { project_id } => badge(
            theme,
            format!("{} · {project_id}", tr(lang, "3D-Projekt")),
            theme.accent,
            theme.accent_soft,
        )
        .into_any_element(),
        Block::Unknown(_) => div().into_any_element(),
    }
}

fn format_inline_agent_pill(
    name: &str,
    input: &serde_json::Value,
) -> Option<(&'static str, String, Option<String>)> {
    let base = quorum_core::agents::tool_base_name(name).to_ascii_lowercase();
    let str_field = |keys: &[&str]| -> Option<String> {
        let obj = input.as_object()?;
        for &k in keys {
            if let Some(s) = obj.get(k).and_then(|v| v.as_str()).map(str::trim)
                && !s.is_empty()
            {
                let clipped: String = s.chars().take(60).collect();
                return Some(clipped);
            }
        }
        None
    };

    if matches!(
        base.as_str(),
        "swarm" | "swarm_add" | "swarm_spawn" | "swarm_kill" | "swarm_model" | "swarm_title"
    ) {
        let action = if base == "swarm" {
            str_field(&["action", "Action"])
                .unwrap_or_default()
                .to_ascii_lowercase()
        } else {
            base.trim_start_matches("swarm_").to_owned()
        };
        return match action.as_str() {
            "add" | "spawn" => {
                let target = str_field(&["name", "Name"]).unwrap_or_else(|| "worker".to_owned());
                let tasks_len = input
                    .get("tasks")
                    .and_then(|v| v.as_array())
                    .map_or(0, Vec::len);
                let n = input.get("n").and_then(|v| v.as_u64()).unwrap_or(1);
                let label = if tasks_len > 1 {
                    format!("Swarm · @{target} ×{tasks_len}")
                } else if n > 1 {
                    format!("Swarm · @{target} ×{n}")
                } else {
                    format!("Swarm · @{target}")
                };
                let sub = str_field(&["model", "Model", "workspace", "Workspace"]);
                Some(("network", label, sub))
            }
            "title" => {
                let title = str_field(&["title", "Title"])?;
                Some(("network", format!("Swarm · {title}"), None))
            }
            "kill" => {
                let target = str_field(&["name", "Name"]).unwrap_or_else(|| "worker".to_owned());
                Some(("network", format!("Swarm · Kill @{target}"), None))
            }
            "model" => {
                let target = str_field(&["name", "Name"]).unwrap_or_else(|| "all".to_owned());
                let model = str_field(&["model", "Model"]);
                Some(("network", format!("Swarm · Modell @{target}"), model))
            }
            _ => None,
        };
    }

    if matches!(base.as_str(), "run_workflow" | "workflow") {
        let desc = str_field(&["Description", "description", "ScriptPath"])
            .unwrap_or_else(|| "Workflow".to_owned());
        return Some(("workflow", format!("Workflow · {desc}"), None));
    }

    if matches!(
        base.as_str(),
        "invoke_subagent"
            | "agent"
            | "task"
            | "spawn_agent"
            | "spawn_subagent"
            | "browser_subagent"
    ) {
        let role = str_field(&["Role", "role", "Description", "description", "TaskName"])
            .unwrap_or_else(|| "Subagent".to_owned());
        let kind = str_field(&["TypeName", "subagent_type", "agent_type"]);
        return Some(("bot", format!("Agent · {role}"), kind));
    }

    None
}

pub fn render_compaction(theme: &Theme, lang: Lang, info: &CompactionInfo) -> AnyElement {
    let text = if lang == Lang::En {
        format!(
            "Compacted · {} msgs · {} → {} tok",
            info.messages, info.tokens_before, info.tokens_after
        )
    } else {
        format!(
            "Kompaktiert · {} Nachr. · {} → {} Tok",
            info.messages, info.tokens_before, info.tokens_after
        )
    };
    badge(theme, text, theme.accent, theme.accent_soft).into_any_element()
}

pub fn render_usage_footer(
    theme: &Theme,
    usage: &MessageUsage,
    model: Option<&str>,
    provider: &str,
) -> Option<AnyElement> {
    let mut parts: Vec<String> = Vec::new();
    if let Some(in_t) = usage.input_tokens
        && in_t > 0
    {
        parts.push(format!("↑ {}", fmt_tokens(in_t)));
    }
    if let Some(out_t) = usage.output_tokens
        && out_t > 0
    {
        parts.push(format!("↓ {}", fmt_tokens(out_t)));
    }
    if let Some(cached) = usage.cached_tokens
        && cached > 0
    {
        parts.push(format!("Cache {}", fmt_tokens(cached)));
    }
    let est_cost = usage.cost_usd.filter(|c| *c > 0.0).or_else(|| {
        let computed = api_cost_usd(usage, model, provider);
        (computed > 0.0005).then_some(computed)
    });
    if let Some(cost) = est_cost {
        parts.push(format!("≈ ${cost:.3}"));
    }
    if let Some(ms) = usage.duration_ms
        && ms > 0
    {
        parts.push(format!("{:.1}s", ms as f64 / 1000.0));
    }
    if let Some(turns) = usage.turns
        && turns > 1
    {
        parts.push(format!("{turns}×"));
    }
    if parts.is_empty() {
        return None;
    }
    Some(
        div()
            .pt(em(2.0))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(em(12.0))
            .text_size(em(11.0))
            .text_color(theme.subtle)
            .children(
                parts
                    .into_iter()
                    .map(|p| div().child(SharedString::from(p))),
            )
            .into_any_element(),
    )
}

pub fn fmt_tokens(count: u64) -> String {
    if count >= 1_000_000_000 {
        return format!("{:.1}B", count as f64 / 1_000_000_000.0);
    }
    if count >= 1_000_000 {
        return format!("{:.1}M", count as f64 / 1_000_000.0);
    }
    if count >= 1_000 {
        return format!("{:.1}k", count as f64 / 1_000.0);
    }
    count.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_headings_lists_tables_quotes_and_code() {
        let md = "# Titel\n#### Sub\n\n> Zeile 1\n> Zeile 2\n\n| A | B |\n|---|---|\n| 1 | 2 |\n\n- Punkt 1\n  - Kind\n\n```rust\nfn main() { let x = 42; }\n```";
        let nodes = parse_markdown(md);
        assert!(matches!(nodes[0], MdNode::Heading { level: 1, .. }));
        assert!(matches!(nodes[1], MdNode::Heading { level: 4, .. }));
        assert!(matches!(nodes[2], MdNode::Quote(ref q) if q.len() == 2));
        assert!(
            matches!(nodes[3], MdNode::Table { ref headers, ref rows, .. } if headers.len() == 2 && rows.len() == 1)
        );
        assert!(matches!(nodes[4], MdNode::ListItem { indent: 0, .. }));
        assert!(matches!(nodes[5], MdNode::ListItem { indent: 1, .. }));
        assert!(
            matches!(nodes[6], MdNode::CodeBlock { ref lang, ref tokens, .. } if lang == "rust" && !tokens.is_empty())
        );
    }

    #[test]
    fn parses_inline_formatting_and_links() {
        let parsed = parse_inline(
            "Hi **bold** *ital* ~~del~~ `code` [Quorum](https://example.com) https://rust-lang.org.",
        );
        assert!(parsed.text.contains("Quorum"));
        assert_eq!(parsed.links.len(), 2);
        assert_eq!(
            parsed.links[0].1,
            LinkTarget::Web(SharedString::from("https://example.com"))
        );
        assert_eq!(
            parsed.links[1].1,
            LinkTarget::Web(SharedString::from("https://rust-lang.org"))
        );
        assert!(parsed.spans.iter().any(|(_, k)| *k == InlineKind::Bold));
        assert!(parsed.spans.iter().any(|(_, k)| *k == InlineKind::Italic));
        assert!(parsed.spans.iter().any(|(_, k)| *k == InlineKind::Strike));
        assert!(parsed.spans.iter().any(|(_, k)| *k == InlineKind::Code));
    }

    #[test]
    fn parses_markdown_and_bare_file_links_with_line_ranges() {
        let parsed = parse_inline(
            "Fix in [store.rs](file:///repo/src/store.rs#L10-L25) and file:///repo/src/main.rs#L42.",
        );
        assert!(parsed.text.contains("store.rs:10-25"));
        assert!(parsed.text.contains("main.rs:42"));
        assert!(!parsed.text.contains("file://"));
        assert_eq!(parsed.links.len(), 2);
        assert_eq!(
            parsed.links[0].1,
            LinkTarget::File(ParsedFileLink {
                path: "/repo/src/store.rs".to_owned(),
                line_start: Some(10),
                line_end: Some(25),
                column: None,
            })
        );
        assert_eq!(
            parsed.links[1].1,
            LinkTarget::File(ParsedFileLink {
                path: "/repo/src/main.rs".to_owned(),
                line_start: Some(42),
                line_end: None,
                column: None,
            })
        );
        assert!(parsed.spans.iter().any(|(_, k)| *k == InlineKind::FileLink));
        assert!(
            parsed
                .spans
                .iter()
                .any(|(_, k)| *k == InlineKind::FileLineRef)
        );
    }

    #[test]
    fn splits_streaming_markdown_only_outside_code_fences() {
        let closed = "Absatz 1.\n\n```rust\nfn a() {}\n\nfn b() {}\n```\n\nAbsatz 2 tippt";
        let (prefix, tail) = split_stable_markdown_prefix(closed);
        assert!(prefix.ends_with("```\n\n"));
        assert_eq!(tail, "Absatz 2 tippt");

        let open_fence = "Absatz 1.\n\n```rust\nfn a() {}\n\nfn b()";
        let (prefix2, tail2) = split_stable_markdown_prefix(open_fence);
        assert_eq!(prefix2, "Absatz 1.\n\n");
        assert!(tail2.starts_with("```rust"));
    }

    #[test]
    fn handles_gfm_tasks_tilde_fences_escaped_pipes_and_rust_lifetimes() {
        let md = "- [ ] Todo\n- [x] Done\n\n| Col | Val |\n|---|---|\n| a\\|b | ok |\n\n~~~rust\nfn foo<'a>(s: &'static str) -> &'a str { let c = 'x'; s }\n~~~";
        let nodes = parse_markdown(md);
        assert!(matches!(
            nodes[0],
            MdNode::ListItem {
                checked: Some(false),
                ..
            }
        ));
        assert!(matches!(
            nodes[1],
            MdNode::ListItem {
                checked: Some(true),
                ..
            }
        ));
        if let MdNode::Table { rows, .. } = &nodes[2] {
            assert_eq!(rows[0][0].text.as_ref(), "a|b");
        } else {
            panic!("expected table");
        }
        if let MdNode::CodeBlock {
            lang, code, tokens, ..
        } = &nodes[3]
        {
            assert_eq!(lang, "rust");
            // Lifetimes `'a` and `'static` must NOT turn the rest of the line into a string token!
            let string_tokens: Vec<&str> = tokens
                .iter()
                .filter(|t| t.kind == CodeTokenKind::String)
                .map(|t| &code[t.range.clone()])
                .collect();
            assert_eq!(string_tokens, vec!["'x'"]);
        } else {
            panic!("expected tilde code block");
        }
    }

    #[test]
    fn parses_callouts_details_table_alignment_highlights_kbd_and_footnotes() {
        let md = "\
# Entscheidungsbericht

> [!SUMMARY] Einigung erzielt
> Alle Modelle empfehlen ==Rust + SQLite== mit <kbd>Ctrl</kbd>+<kbd>S</kbd>[^1].

| Kriterium | Gewicht | Ergebnis |
|:----------|:-------:|---------:|
| Latenz    | Hoch    | 2 ms     |

<details>
<summary>Tiefenanalyse</summary>

- [x] Benchmark geprüft
- [ ] Rollout planen

</details>

[^1]: Gemessen auf Linux x86_64.
";
        let nodes = parse_markdown(md);
        assert!(matches!(nodes[0], MdNode::Heading { level: 1, .. }));
        assert!(matches!(
            nodes[1],
            MdNode::Callout {
                kind: CalloutKind::Summary,
                title: Some(ref t),
                ref lines,
            } if t == "Einigung erzielt" && lines.len() == 1
        ));
        if let MdNode::Callout { lines, .. } = &nodes[1] {
            assert!(
                lines[0]
                    .spans
                    .iter()
                    .any(|(_, k)| *k == InlineKind::Highlight)
            );
            assert!(lines[0].spans.iter().any(|(_, k)| *k == InlineKind::Kbd));
            assert!(
                lines[0]
                    .spans
                    .iter()
                    .any(|(_, k)| *k == InlineKind::FootnoteRef)
            );
        }
        assert!(matches!(
            nodes[2],
            MdNode::Table { ref alignments, .. }
            if alignments == &[TableAlign::Left, TableAlign::Center, TableAlign::Right]
        ));
        assert!(matches!(
            nodes[3],
            MdNode::Details { ref summary, ref body }
            if summary.text.as_ref() == "Tiefenanalyse" && body.len() == 2
        ));
        assert!(matches!(
            nodes[4],
            MdNode::Footnotes(ref fns) if fns.len() == 1 && fns[0].0.as_ref() == "1"
        ));

        let (toc, stats) = analyze_markdown_document(md);
        assert_eq!(toc.len(), 1);
        assert_eq!(toc[0].title, "Entscheidungsbericht");
        assert_eq!(stats.headings, 1);
        assert_eq!(stats.callouts, 1);
        assert_eq!(stats.tables, 1);
        assert_eq!(stats.details_blocks, 1);
        assert_eq!(stats.tasks_checked, 1);
        assert_eq!(stats.tasks_total, 2);
        assert_eq!(stats.footnotes, 1);
        assert!(stats.words > 10);
    }

    #[test]
    fn parses_image_headers_and_fits_boxes_within_bounds() {
        let mut png = Vec::from(*b"\x89PNG\r\n\x1a\n");
        png.extend_from_slice(&13u32.to_be_bytes());
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&400u32.to_be_bytes());
        png.extend_from_slice(&2000u32.to_be_bytes());
        let png_dims = parse_image_dimensions_from_bytes(&png);
        assert_eq!(png_dims, Some((400, 2000)));

        let jpeg = [
            0xff, 0xd8, // SOI
            0xff, 0xe1, 0x00, 0x06, 0x45, 0x78, 0x69, 0x66, // APP1 (len 6)
            0xff, 0xc0, 0x00, 0x0b, 0x08, // SOF0 header + precision
            0x05, 0x00, // height = 1280
            0x02, 0xd0, // width = 720
            0x03, 0x01, 0x11, 0x00, // components
            0xff, 0xd9, // EOI
        ];
        assert_eq!(parse_image_dimensions_from_bytes(&jpeg), Some((720, 1280)));

        let mut webp_vp8x = [0u8; 30];
        webp_vp8x[0..4].copy_from_slice(b"RIFF");
        webp_vp8x[8..12].copy_from_slice(b"WEBP");
        webp_vp8x[12..16].copy_from_slice(b"VP8X");
        webp_vp8x[24..27].copy_from_slice(&1919u32.to_le_bytes()[..3]);
        webp_vp8x[27..30].copy_from_slice(&1079u32.to_le_bytes()[..3]);
        assert_eq!(
            parse_image_dimensions_from_bytes(&webp_vp8x),
            Some((1920, 1080))
        );

        let mut gif = Vec::from(*b"GIF89a");
        gif.extend_from_slice(&300u16.to_le_bytes());
        gif.extend_from_slice(&900u16.to_le_bytes());
        assert_eq!(parse_image_dimensions_from_bytes(&gif), Some((300, 900)));

        let (pw, ph) = fit_image_box(png_dims, 220.0, 160.0);
        assert!((pw - 32.0).abs() < 0.01);
        assert!((ph - 160.0).abs() < 0.01);

        let (narrow_w, narrow_h) = fit_image_box(Some((100, 4000)), 220.0, 160.0);
        assert!((narrow_w - 24.0).abs() < 0.01);
        assert!((narrow_h - 160.0).abs() < 0.01);

        let (lw, lh) = fit_image_box(Some((1600, 800)), 220.0, 160.0);
        assert!((lw - 220.0).abs() < 0.01);
        assert!((lh - 110.0).abs() < 0.01);

        let (sw, sh) = fit_image_box(Some((120, 80)), 220.0, 160.0);
        assert!((sw - 120.0).abs() < 0.01);
        assert!((sh - 80.0).abs() < 0.01);

        assert_eq!(fit_image_box(None, 220.0, 160.0), (220.0, 160.0));
    }
}
