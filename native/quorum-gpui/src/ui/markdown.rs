use crate::i18n::{Lang, tr};
use crate::state::models::{Block, CompactionInfo, MessageUsage};
use crate::theme::{Theme, with_alpha};
use crate::ui::primitives::badge;
use gpui::{AnyElement, ClipboardItem, FontWeight, SharedString, div, img, prelude::*, px};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

const MAX_MD_CACHE_ENTRIES: usize = 256;

type MdCacheMap = HashMap<(usize, u64), Arc<Vec<MdNode>>>;

thread_local! {
    static MD_CACHE: RefCell<MdCacheMap> = RefCell::new(HashMap::with_capacity(64));
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

fn cached_markdown(input: &str) -> Arc<Vec<MdNode>> {
    let key = (input.len(), fnv1a_64(input.as_bytes()));
    if let Some(hit) = MD_CACHE.with(|cache| cache.borrow().get(&key).cloned()) {
        return hit;
    }
    let parsed = Arc::new(parse_markdown(input));
    MD_CACHE.with(|cache| {
        let mut map = cache.borrow_mut();
        if map.len() >= MAX_MD_CACHE_ENTRIES {
            map.clear();
        }
        map.insert(key, Arc::clone(&parsed));
    });
    parsed
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MdNode {
    Heading {
        level: u8,
        text: String,
    },
    Paragraph(String),
    CodeBlock {
        lang: String,
        code: String,
    },
    ListItem {
        ordered: bool,
        index: usize,
        text: String,
    },
    Quote(String),
    Rule,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum InlineRun {
    Plain(String),
    Bold(String),
    Code(String),
}

pub fn parse_markdown(input: &str) -> Vec<MdNode> {
    let mut nodes = Vec::new();
    let mut lines = input.lines().peekable();
    let mut para = Vec::new();

    let flush_para = |buf: &mut Vec<String>, out: &mut Vec<MdNode>| {
        if buf.is_empty() {
            return;
        }
        out.push(MdNode::Paragraph(buf.join("\n")));
        buf.clear();
    };

    while let Some(raw_line) = lines.next() {
        let trimmed = raw_line.trim();
        if let Some(fence_lang) = trimmed.strip_prefix("```") {
            flush_para(&mut para, &mut nodes);
            let mut code_lines = Vec::new();
            for next_line in lines.by_ref() {
                if next_line.trim_start().starts_with("```") {
                    break;
                }
                code_lines.push(next_line);
            }
            nodes.push(MdNode::CodeBlock {
                lang: fence_lang.trim().to_owned(),
                code: code_lines.join("\n"),
            });
            continue;
        }

        if trimmed.is_empty() {
            flush_para(&mut para, &mut nodes);
            continue;
        }

        if trimmed == "---" || trimmed == "***" || trimmed == "___" {
            flush_para(&mut para, &mut nodes);
            nodes.push(MdNode::Rule);
            continue;
        }

        if let Some(rest) = trimmed.strip_prefix("### ") {
            flush_para(&mut para, &mut nodes);
            nodes.push(MdNode::Heading {
                level: 3,
                text: rest.to_owned(),
            });
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("## ") {
            flush_para(&mut para, &mut nodes);
            nodes.push(MdNode::Heading {
                level: 2,
                text: rest.to_owned(),
            });
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("# ") {
            flush_para(&mut para, &mut nodes);
            nodes.push(MdNode::Heading {
                level: 1,
                text: rest.to_owned(),
            });
            continue;
        }

        if let Some(rest) = trimmed.strip_prefix("> ") {
            flush_para(&mut para, &mut nodes);
            nodes.push(MdNode::Quote(rest.to_owned()));
            continue;
        }

        if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("• "))
        {
            flush_para(&mut para, &mut nodes);
            nodes.push(MdNode::ListItem {
                ordered: false,
                index: 0,
                text: rest.to_owned(),
            });
            continue;
        }

        if let Some((num_part, rest)) = trimmed.split_once(". ")
            && !num_part.is_empty()
            && num_part.chars().all(|c| c.is_ascii_digit())
            && let Ok(index) = num_part.parse::<usize>()
        {
            flush_para(&mut para, &mut nodes);
            nodes.push(MdNode::ListItem {
                ordered: true,
                index,
                text: rest.to_owned(),
            });
            continue;
        }

        para.push(raw_line.to_owned());
    }

    flush_para(&mut para, &mut nodes);
    nodes
}

fn parse_inline(text: &str) -> Vec<InlineRun> {
    let mut runs = Vec::new();
    let mut rest = text;
    let mut plain = String::new();

    let flush_plain = |buf: &mut String, out: &mut Vec<InlineRun>| {
        if !buf.is_empty() {
            out.push(InlineRun::Plain(std::mem::take(buf)));
        }
    };

    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix('`')
            && let Some(end) = after.find('`')
        {
            flush_plain(&mut plain, &mut runs);
            runs.push(InlineRun::Code(after[..end].to_owned()));
            rest = &after[end + 1..];
            continue;
        }
        if let Some(after) = rest.strip_prefix("**")
            && let Some(end) = after.find("**")
        {
            flush_plain(&mut plain, &mut runs);
            runs.push(InlineRun::Bold(after[..end].to_owned()));
            rest = &after[end + 2..];
            continue;
        }
        if let Some(ch) = rest.chars().next() {
            plain.push(ch);
            rest = &rest[ch.len_utf8()..];
        }
    }

    flush_plain(&mut plain, &mut runs);
    runs
}

fn render_inline(theme: &Theme, text: &str) -> AnyElement {
    let runs = parse_inline(text);
    if runs.len() == 1
        && let InlineRun::Plain(s) = &runs[0]
    {
        return div()
            .w_full()
            .text_size(px(13.5))
            .line_height(px(21.0))
            .text_color(theme.text)
            .child(SharedString::from(s.clone()))
            .into_any_element();
    }

    div()
        .w_full()
        .flex()
        .flex_wrap()
        .items_baseline()
        .text_size(px(13.5))
        .line_height(px(21.0))
        .text_color(theme.text)
        .children(runs.into_iter().map(|run| {
            match run {
                InlineRun::Plain(s) => div().child(SharedString::from(s)).into_any_element(),
                InlineRun::Bold(s) => div()
                    .font_weight(FontWeight::BOLD)
                    .child(SharedString::from(s))
                    .into_any_element(),
                InlineRun::Code(s) => div()
                    .mx(px(1.5))
                    .px(px(5.0))
                    .py(px(1.0))
                    .rounded(px(4.0))
                    .bg(theme.surface)
                    .border_1()
                    .border_color(theme.border)
                    .font_family("JetBrains Mono")
                    .text_size(px(12.0))
                    .text_color(theme.accent)
                    .child(SharedString::from(s))
                    .into_any_element(),
            }
        }))
        .into_any_element()
}

pub fn render_markdown(theme: &Theme, lang: Lang, text: &str, block_uid: &str) -> AnyElement {
    let nodes = cached_markdown(text);
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .children(nodes.iter().enumerate().map(|(idx, node)| {
            match node {
                MdNode::Heading { level, text } => {
                    let size = match level {
                        1 => px(18.0),
                        2 => px(15.5),
                        _ => px(14.0),
                    };
                    div()
                        .w_full()
                        .pt(px(4.0))
                        .text_size(size)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .child(SharedString::from(text.clone()))
                        .into_any_element()
                }
                MdNode::Paragraph(p) => render_inline(theme, p),
                MdNode::Quote(q) => div()
                    .w_full()
                    .pl(px(10.0))
                    .py(px(3.0))
                    .border_l_2()
                    .border_color(theme.accent)
                    .text_color(theme.muted)
                    .child(render_inline(theme, q))
                    .into_any_element(),
                MdNode::Rule => div()
                    .w_full()
                    .h(px(1.0))
                    .my(px(4.0))
                    .bg(theme.border)
                    .into_any_element(),
                MdNode::ListItem {
                    ordered,
                    index,
                    text,
                } => {
                    let bullet = if *ordered {
                        format!("{index}.")
                    } else {
                        "•".to_owned()
                    };
                    div()
                        .w_full()
                        .flex()
                        .items_start()
                        .gap(px(8.0))
                        .pl(px(4.0))
                        .child(
                            div()
                                .text_size(px(13.0))
                                .text_color(theme.subtle)
                                .flex_shrink_0()
                                .child(SharedString::from(bullet)),
                        )
                        .child(div().flex_1().min_w_0().child(render_inline(theme, text)))
                        .into_any_element()
                }
                MdNode::CodeBlock {
                    lang: code_lang,
                    code,
                } => {
                    let copy_payload = code.clone();
                    let copy_label = tr(lang, "Kopieren");
                    let lang_label = if code_lang.is_empty() {
                        "code".to_owned()
                    } else {
                        code_lang.clone()
                    };
                    let copy_id = SharedString::from(format!("copy-code-{block_uid}-{idx}"));
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .rounded(theme.radius_sm)
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.base)
                        .overflow_hidden()
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .items_center()
                                .justify_between()
                                .px(px(10.0))
                                .py(px(5.0))
                                .bg(theme.surface)
                                .border_b_1()
                                .border_color(theme.border)
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .font_family("JetBrains Mono")
                                        .text_color(theme.subtle)
                                        .child(SharedString::from(lang_label)),
                                )
                                .child(
                                    div()
                                        .id(copy_id)
                                        .px(px(7.0))
                                        .py(px(2.0))
                                        .rounded(px(5.0))
                                        .text_size(px(11.0))
                                        .text_color(theme.muted)
                                        .cursor_pointer()
                                        .hover(|s| s.bg(theme.hover).text_color(theme.text))
                                        .on_click(move |_ev, _win, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                copy_payload.clone(),
                                            ));
                                        })
                                        .child(copy_label),
                                ),
                        )
                        .child(
                            div()
                                .w_full()
                                .p(px(10.0))
                                .font_family("JetBrains Mono")
                                .text_size(px(12.0))
                                .line_height(px(18.0))
                                .text_color(theme.text)
                                .child(SharedString::from(code.clone())),
                        )
                        .into_any_element()
                }
            }
        }))
        .into_any_element()
}

pub fn render_block(
    theme: &Theme,
    lang: Lang,
    block: &Block,
    block_key: String,
    thinking_expanded: bool,
    on_toggle_thinking: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
) -> AnyElement {
    match block {
        Block::Text { text } => render_markdown(theme, lang, text, &block_key),
        Block::Inject { text } => div()
            .w_full()
            .px(px(10.0))
            .py(px(6.0))
            .rounded(theme.radius_sm)
            .border_1()
            .border_color(with_alpha(theme.accent, 0.3))
            .bg(theme.accent_soft)
            .text_size(px(12.0))
            .text_color(theme.text)
            .child(SharedString::from(text.clone()))
            .into_any_element(),
        Block::Thinking { text } => {
            let toggle_id = SharedString::from(format!("think-{block_key}"));
            let preview_chars = text.chars().count();
            div()
                .w_full()
                .flex()
                .flex_col()
                .rounded(theme.radius_sm)
                .border_1()
                .border_color(theme.border)
                .bg(theme.surface)
                .overflow_hidden()
                .child(
                    div()
                        .id(toggle_id)
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .px(px(10.0))
                        .py(px(6.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.hover))
                        .on_click(move |_ev, win, cx| on_toggle_thinking(win, cx))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .text_size(px(12.0))
                                .text_color(theme.muted)
                                .child(if thinking_expanded { "▾" } else { "▸" })
                                .child(tr(lang, "Gedankengang")),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(theme.subtle)
                                .child(SharedString::from(format!("{preview_chars} Z."))),
                        ),
                )
                .when(thinking_expanded, |d| {
                    d.child(
                        div()
                            .w_full()
                            .px(px(10.0))
                            .py(px(8.0))
                            .border_t_1()
                            .border_color(theme.border)
                            .text_size(px(12.0))
                            .line_height(px(18.0))
                            .text_color(theme.muted)
                            .child(SharedString::from(text.clone())),
                    )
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
            let is_running = running.unwrap_or(false);
            let failed = is_error.unwrap_or(false);
            let (tone, tone_bg, status_label) = if is_running {
                (theme.accent, theme.accent_soft, "läuft …")
            } else if failed {
                (theme.bad, theme.bad_soft, "Fehler")
            } else {
                (theme.ok, theme.ok_soft, "fertig")
            };
            let input_preview = compact_json_preview(input, 120);
            let output_preview = output.as_deref().map(|o| clip_lines(o, 6, 360));
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(5.0))
                .px(px(10.0))
                .py(px(7.0))
                .rounded(theme.radius_sm)
                .border_1()
                .border_color(theme.border)
                .bg(theme.surface)
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .min_w_0()
                                .child(
                                    div()
                                        .w(px(7.0))
                                        .h(px(7.0))
                                        .rounded_full()
                                        .bg(tone)
                                        .flex_shrink_0(),
                                )
                                .child(
                                    div()
                                        .font_family("JetBrains Mono")
                                        .text_size(px(12.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(theme.text)
                                        .child(SharedString::from(name.clone())),
                                ),
                        )
                        .child(badge(theme, status_label, tone, tone_bg)),
                )
                .when(!input_preview.is_empty(), |d| {
                    d.child(
                        div()
                            .font_family("JetBrains Mono")
                            .text_size(px(11.0))
                            .text_color(theme.subtle)
                            .child(SharedString::from(input_preview)),
                    )
                })
                .when_some(output_preview, |d, out| {
                    d.child(
                        div()
                            .w_full()
                            .p(px(7.0))
                            .rounded(px(6.0))
                            .bg(theme.base)
                            .font_family("JetBrains Mono")
                            .text_size(px(11.0))
                            .text_color(if failed { theme.bad } else { theme.muted })
                            .child(SharedString::from(out)),
                    )
                })
                .into_any_element()
        }
        Block::Image { path, engine } => {
            let p = PathBuf::from(path);
            let exists = p.is_file();
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .when(exists, |d| {
                    d.child(
                        img(p)
                            .max_w(px(420.0))
                            .max_h(px(320.0))
                            .rounded(theme.radius_sm)
                            .border_1()
                            .border_color(theme.border),
                    )
                })
                .when(!exists, |d| {
                    d.child(
                        div()
                            .px(px(10.0))
                            .py(px(6.0))
                            .rounded(theme.radius_sm)
                            .bg(theme.surface)
                            .text_size(px(11.5))
                            .text_color(theme.subtle)
                            .child(SharedString::from(format!("Bild: {path}"))),
                    )
                })
                .when_some(engine.clone(), |d, eng| {
                    d.child(
                        div()
                            .text_size(px(10.5))
                            .text_color(theme.subtle)
                            .child(SharedString::from(eng)),
                    )
                })
                .into_any_element()
        }
        Block::Model { project_id } => badge(
            theme,
            format!("3D-Projekt · {project_id}"),
            theme.accent,
            theme.accent_soft,
        )
        .into_any_element(),
    }
}

pub fn render_compaction(theme: &Theme, info: &CompactionInfo) -> AnyElement {
    let text = format!(
        "Kompaktiert · {} Nachr. · {} → {} Tok",
        info.messages, info.tokens_before, info.tokens_after
    );
    badge(theme, text, theme.accent, theme.accent_soft).into_any_element()
}

pub fn render_usage_footer(theme: &Theme, usage: &MessageUsage) -> AnyElement {
    let mut parts = Vec::new();
    if let Some(in_t) = usage.input_tokens {
        parts.push(format!("In {}", fmt_tokens(in_t)));
    }
    if let Some(out_t) = usage.output_tokens {
        parts.push(format!("Out {}", fmt_tokens(out_t)));
    }
    if let Some(cached) = usage.cached_tokens
        && cached > 0
    {
        parts.push(format!("Cache {}", fmt_tokens(cached)));
    }
    if let Some(cost) = usage.cost_usd
        && cost > 0.0
    {
        parts.push(format!("${cost:.4}"));
    }
    if let Some(ms) = usage.duration_ms
        && ms > 0
    {
        parts.push(format!("{:.1}s", ms as f64 / 1000.0));
    }
    div()
        .text_size(px(11.0))
        .text_color(theme.subtle)
        .child(SharedString::from(parts.join(" · ")))
        .into_any_element()
}

pub fn fmt_tokens(count: u64) -> String {
    if count >= 1_000_000 {
        return format!("{:.1}M", count as f64 / 1_000_000.0);
    }
    if count >= 1_000 {
        return format!("{:.1}k", count as f64 / 1_000.0);
    }
    count.to_string()
}

fn compact_json_preview(val: &serde_json::Value, max_chars: usize) -> String {
    if val.is_null() {
        return String::new();
    }
    let raw = if let Some(s) = val.as_str() {
        s.to_owned()
    } else {
        val.to_string()
    };
    let single = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = single.chars();
    let clipped: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        return format!("{clipped}…");
    }
    clipped
}

fn clip_lines(text: &str, max_lines: usize, max_chars: usize) -> String {
    let joined: String = text.lines().take(max_lines).collect::<Vec<_>>().join("\n");
    let mut chars = joined.chars();
    let clipped: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() || text.lines().count() > max_lines {
        return format!("{clipped}\n…");
    }
    clipped
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn parses_headings_lists_and_fenced_code_blocks() {
        let md = "# Titel\n\nHallo **Welt** mit `code`.\n\n- Punkt 1\n- Punkt 2\n\n```rust\nfn main() {}\n```";
        let nodes = parse_markdown(md);
        assert!(matches!(nodes[0], MdNode::Heading { level: 1, .. }));
        assert!(matches!(nodes[1], MdNode::Paragraph(_)));
        assert!(matches!(nodes[2], MdNode::ListItem { ordered: false, .. }));
        assert!(matches!(nodes[4], MdNode::CodeBlock { ref lang, .. } if lang == "rust"));
    }
}
