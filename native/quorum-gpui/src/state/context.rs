use crate::state::catalog::is_provider_enabled;
use crate::state::models::{
    Block, ChatLimit, ChatSession, FallbackModel, HandoffInfo, Message, ModeSetting,
    ProviderOptions, Settings,
};
use crate::state::usage::ActiveMeter;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

pub const HANDOFF_BUDGET: usize = 24_000;
pub const COMPACT_BUDGET: usize = 120_000;
pub const COMPACT_KEEP_CHARS: usize = 8_000;
pub const DEFAULT_AUTO_COMPACT_TOKENS: u64 = 60_000;

const CHARS_PER_TOKEN: usize = 4;
const MESSAGE_CAP: usize = 4_000;
const MESSAGE_HEAD: usize = 2_600;
const MESSAGE_TAIL: usize = 1_200;
const GOAL_CAP: usize = 1_500;
const COMMAND_CAP: usize = 160;
const MAX_FILES: usize = 40;
const MAX_COMMANDS: usize = 12;

#[derive(Clone, Debug, Default)]
pub struct WorkDigest {
    pub files: Vec<String>,
    pub commands: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct CompactionPlan {
    pub head: Vec<Message>,
    pub tail: Vec<Message>,
}

#[derive(Clone, Debug)]
pub struct HandoffResult {
    pub text: String,
    pub info: HandoffInfo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveActivityKind {
    Command,
    Search,
    Edit,
    Read,
    Task,
    Thinking,
    Processing,
    Responding,
    Working,
}

#[derive(Clone, Debug)]
pub struct LiveActivity {
    pub kind: LiveActivityKind,
    pub summary: String,
    pub count: usize,
}

pub fn effective_chat_mode(options: &ProviderOptions) -> &'static str {
    if options
        .image_gen
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty())
    {
        return "image";
    }
    match options.chat_mode.as_deref() {
        Some("text" | "direct") => "text",
        Some("image") => "image",
        Some("model") => "model",
        _ => "coding",
    }
}

pub fn is_text_only_provider(provider: &str) -> bool {
    matches!(provider, "ollama" | "local" | "api")
}

pub fn mode_options(options: &ProviderOptions, mode: &str) -> ProviderOptions {
    let mut next = options.clone();
    next.chat_mode = Some(mode.to_owned());
    if mode != "image" {
        next.image_gen = None;
    }
    next
}

pub fn switch_chat_mode(
    session: &mut ChatSession,
    next_mode: &str,
    engines: &[crate::state::catalog::ImageEngine],
) -> bool {
    let current = effective_chat_mode(&session.options);
    if current == next_mode {
        return false;
    }
    let prev_provider = session.provider.clone();
    let prev_options = session.options.clone();
    session.mode_settings.insert(
        current.to_owned(),
        ModeSetting {
            provider: prev_provider.clone(),
            options: prev_options.clone(),
        },
    );

    let remembered = session.mode_settings.get(next_mode).cloned();
    let mut provider = remembered
        .as_ref()
        .map(|r| r.provider.clone())
        .unwrap_or(prev_provider);
    let mut options = mode_options(
        remembered
            .as_ref()
            .map(|r| &r.options)
            .unwrap_or(&prev_options),
        next_mode,
    );

    if next_mode == "image"
        && options
            .image_gen
            .as_deref()
            .is_none_or(|s| s.trim().is_empty())
        && let Some(engine) = engines
            .iter()
            .find(|e| e.provider == provider)
            .or_else(|| engines.first())
    {
        provider = engine.provider.clone();
        options.model = None;
        options.image_gen = Some(engine.id.clone());
        options.effort = None;
        options.speed = None;
    }

    session.provider = provider;
    session.options = options;
    session.provider_sessions.clear();
    true
}

pub fn effective_fallbacks(session: &ChatSession, settings: &Settings) -> Vec<FallbackModel> {
    let source = session.fallbacks.as_deref().unwrap_or(&settings.fallbacks);
    source
        .iter()
        .filter(|entry| is_provider_enabled(&entry.provider, &settings.disabled_providers))
        .cloned()
        .collect()
}

pub fn limit_usage_percent(limit: &ChatLimit, meters: &[ActiveMeter]) -> Option<f64> {
    let want_weekly = limit.window == "weekly";
    let want_any = limit.window == "any";
    meters
        .iter()
        .filter(|m| {
            if m.expired || !m.used.is_finite() {
                return false;
            }
            if want_any {
                return true;
            }
            let lower = m.label.to_ascii_lowercase();
            let is_weekly = lower.contains("week")
                || lower.contains("woche")
                || lower.contains("7d")
                || lower.contains("7 d");
            is_weekly == want_weekly
        })
        .map(|m| m.used)
        .reduce(f64::max)
}

pub fn is_usage_limit_error(error: &str) -> bool {
    let lower = error.to_ascii_lowercase();
    let phrases = [
        "usage limit",
        "rate limit",
        "rate-limit",
        "ratelimit",
        "limit reached",
        "limit exceeded",
        "limit has been reached",
        "limit has been exceeded",
        "hit your limit",
        "hit your usage limit",
        "out of usage",
        "out of extra usage",
        "quota",
        "too many requests",
        "resource exhausted",
        "resource_exhausted",
        "insufficient_credits",
        "insufficient credits",
        "credit balance",
        "overloaded",
        "billing",
    ];
    if phrases.iter().any(|p| lower.contains(p)) {
        return true;
    }
    lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|tok| tok == "429")
}

pub fn message_plain_text(message: &Message) -> String {
    let mut parts = Vec::new();
    for block in &message.blocks {
        if let Block::Text { text } = block
            && !text.trim().is_empty()
        {
            parts.push(text.as_str());
        }
    }
    parts.join("\n").trim().to_owned()
}

pub fn estimate_tokens(messages: &[Message]) -> u64 {
    let mut chars = 0usize;
    for msg in messages {
        for block in &msg.blocks {
            match block {
                Block::Text { text } | Block::Thinking { text } | Block::Inject { text } => {
                    chars += text.len();
                }
                Block::Tool { input, output, .. } => {
                    chars += output.as_ref().map_or(0, String::len);
                    chars += serde_json::to_string(input).map_or(0, |s| s.len());
                }
                _ => {}
            }
        }
    }
    ((chars as f64) / (CHARS_PER_TOKEN as f64)).round() as u64
}

pub fn work_digest(messages: &[Message]) -> WorkDigest {
    let mut seen_files = HashSet::new();
    let mut files = Vec::new();
    let mut commands: Vec<String> = Vec::new();

    for msg in messages {
        for block in &msg.blocks {
            let Block::Tool { name, input, .. } = block else {
                continue;
            };
            for file in edited_files(name, input) {
                if seen_files.insert(file.clone()) {
                    files.push(file);
                }
            }
            if let Some(cmd) = command_of(name, input)
                && commands.last() != Some(&cmd)
            {
                commands.push(cmd);
            }
        }
    }
    if files.len() > MAX_FILES {
        files = files.split_off(files.len() - MAX_FILES);
    }
    if commands.len() > MAX_COMMANDS {
        commands = commands.split_off(commands.len() - MAX_COMMANDS);
    }
    WorkDigest { files, commands }
}

pub fn missed_messages(session: &ChatSession) -> Vec<Message> {
    let mut last_same: Option<usize> = None;
    for (idx, msg) in session.messages.iter().enumerate().rev() {
        if msg.role == "assistant"
            && (msg.provider.is_none()
                || msg.provider.as_deref() == Some(session.provider.as_str()))
        {
            last_same = Some(idx);
            break;
        }
    }
    let start = last_same.map_or(0, |i| i + 1);
    let rest = &session.messages[start..];
    let has_other_provider = rest.iter().any(|m| {
        m.role == "assistant"
            && m.provider
                .as_deref()
                .is_some_and(|p| p != session.provider.as_str())
    });
    if has_other_provider {
        rest.to_vec()
    } else {
        Vec::new()
    }
}

pub fn transcript(messages: &[Message], en: bool, budget: usize) -> (String, usize, usize) {
    let first_user = messages.iter().position(|m| m.role == "user");
    let mut pinned = HashSet::new();
    for (idx, msg) in messages.iter().enumerate() {
        if msg.role == "system" || first_user == Some(idx) {
            pinned.insert(idx);
        }
    }

    let mut lines: HashMap<usize, String> = HashMap::new();
    let mut remaining = budget as isize;
    for &idx in &pinned {
        let cap = if first_user == Some(idx) {
            GOAL_CAP
        } else {
            usize::MAX
        };
        let text = format_message_line(&messages[idx], en, cap);
        remaining -= text.len() as isize;
        lines.insert(idx, text);
    }

    for idx in (0..messages.len()).rev() {
        if pinned.contains(&idx) {
            continue;
        }
        let text = format_message_line(&messages[idx], en, MESSAGE_CAP);
        if text.is_empty() {
            continue;
        }
        if remaining - (text.len() as isize) < 0 && lines.len() > pinned.len() {
            break;
        }
        remaining -= text.len() as isize;
        lines.insert(idx, text);
    }

    let mut kept: Vec<(usize, String)> = lines
        .into_iter()
        .filter(|(_, text)| !text.is_empty())
        .collect();
    kept.sort_by_key(|(idx, _)| *idx);

    let total = messages
        .iter()
        .filter(|m| !format_message_line(m, en, MESSAGE_CAP).is_empty())
        .count();
    let omitted = total.saturating_sub(kept.len());

    let boundary = first_user.unwrap_or(0);
    let mut out = Vec::new();
    for (idx, text) in &kept {
        if pinned.contains(idx) && *idx <= boundary {
            out.push(text.clone());
        }
    }
    if omitted > 0 {
        out.push(if en {
            format!("[… {omitted} older messages omitted …]")
        } else {
            format!("[… {omitted} ältere Nachrichten ausgelassen …]")
        });
    }
    for (idx, text) in &kept {
        if !(pinned.contains(idx) && *idx <= boundary) {
            out.push(text.clone());
        }
    }
    (out.join("\n\n"), kept.len(), omitted)
}

pub fn plan_compaction(messages: &[Message], keep_chars: usize) -> CompactionPlan {
    let mut cut = messages.len();
    let mut used = 0usize;
    for (idx, msg) in messages.iter().enumerate().rev() {
        used += message_plain_text(msg).len();
        if used > keep_chars && cut < messages.len() {
            break;
        }
        if msg.role == "user" {
            cut = idx;
        }
    }
    let head = messages[..cut].to_vec();
    let tail = messages[cut..]
        .iter()
        .filter(|m| m.role != "system")
        .cloned()
        .collect();
    CompactionPlan { head, tail }
}

pub fn compaction_prompt(head: &[Message], en: bool, budget: usize, focus: Option<&str>) -> String {
    let intro = if en {
        "You are compacting a conversation so it can continue in a fresh context without losing anything that matters. Write the summary in exactly these sections, as short bullet points, without a preface and without using tools:"
    } else {
        "Du verdichtest eine Unterhaltung, damit sie in einem frischen Kontext ohne Verlust des Wichtigen weitergeht. Schreibe die Zusammenfassung in genau diesen Abschnitten, als kurze Stichpunkte, ohne Einleitung und ohne Werkzeuge zu nutzen:"
    };
    let sections = if en {
        [
            "## Goal – what the user wants, in their words",
            "## Decisions – what was decided and why",
            "## State – what is done, what works, what is broken",
            "## Details – exact file paths, identifiers, commands, values and error messages worth keeping",
            "## Preferences – how the user wants things done, corrections they gave",
            "## Open – unfinished tasks and the next concrete step",
        ]
        .join("\n")
    } else {
        [
            "## Ziel – was der Nutzer will, in seinen Worten",
            "## Entscheidungen – was entschieden wurde und warum",
            "## Stand – was fertig ist, was funktioniert, was kaputt ist",
            "## Details – exakte Dateipfade, Bezeichner, Befehle, Werte und Fehlermeldungen, die gebraucht werden",
            "## Präferenzen – wie der Nutzer es haben will, seine Korrekturen",
            "## Offen – unerledigte Aufgaben und der nächste konkrete Schritt",
        ]
        .join("\n")
    };
    let rules = if en {
        "Keep facts exact, never invent. Carry an earlier summary forward instead of dropping it. Omit small talk and abandoned ideas."
    } else {
        "Fakten exakt übernehmen, nichts erfinden. Eine frühere Zusammenfassung fortschreiben statt verwerfen. Smalltalk und verworfene Ideen weglassen."
    };
    let focus_line = focus.map(str::trim).filter(|s| !s.is_empty()).map(|f| {
        if en {
            format!("Pay special attention to: {f}")
        } else {
            format!("Achte besonders auf: {f}")
        }
    });
    let header = if en {
        "--- CONVERSATION ---"
    } else {
        "--- UNTERHALTUNG ---"
    };
    let (body, _, _) = transcript(head, en, budget);

    let mut parts = vec![intro.to_owned(), sections, rules.to_owned()];
    if let Some(f) = focus_line {
        parts.push(f);
    }
    parts.push(header.to_owned());
    parts.push(body);
    parts.join("\n\n")
}

pub fn compaction_summary(summary: &str, head: &[Message], en: bool) -> String {
    let facts = format_digest_block(&work_digest(head), en);
    let trimmed = summary.trim();
    if facts.is_empty() {
        trimmed.to_owned()
    } else {
        format!("{trimmed}\n\n---\n{facts}")
    }
}

pub fn build_handoff(
    messages: &[Message],
    target: &str,
    en: bool,
    budget: usize,
    cwd: Option<&str>,
) -> Option<HandoffResult> {
    let (body_text, included, _) = transcript(messages, en, budget);
    if included == 0 {
        return None;
    }
    let previous = messages
        .iter()
        .rev()
        .find(|m| {
            m.role == "assistant"
                && m.provider
                    .as_deref()
                    .is_some_and(|p| !p.is_empty() && p != target)
        })
        .and_then(|m| m.provider.clone());
    let from = previous.clone().unwrap_or_else(|| target.to_owned());

    let intro = if en {
        match &previous {
            Some(prev) => format!(
                "[Handoff – you are taking over this conversation from another assistant ({prev}). The context below is background, do not reply to it.]"
            ),
            None => "[Handoff – you are taking over this conversation. The context below is background, do not reply to it.]".to_owned(),
        }
    } else {
        match &previous {
            Some(prev) => format!(
                "[Übergabe – du übernimmst diese Unterhaltung von einem anderen Assistenten ({prev}). Der Kontext unten ist Hintergrund, antworte nicht darauf.]"
            ),
            None => "[Übergabe – du übernimmst diese Unterhaltung. Der Kontext unten ist Hintergrund, antworte nicht darauf.]".to_owned(),
        }
    };

    let folder = cwd.map(str::trim).filter(|s| !s.is_empty()).map(|d| {
        if en {
            format!("Project folder: {d}")
        } else {
            format!("Projektordner: {d}")
        }
    });
    let facts = format_digest_block(&work_digest(messages), en);
    let guide = if en {
        "Continue seamlessly: keep the decisions already made, do not redo finished work, and check the current files on disk before changing them – they already contain the changes listed above."
    } else {
        "Mach nahtlos weiter: Halte dich an die getroffenen Entscheidungen, wiederhole keine erledigte Arbeit und prüfe vor Änderungen den aktuellen Stand der Dateien – sie enthalten die oben genannten Änderungen bereits."
    };

    let mut parts = vec![intro];
    if let Some(f) = folder {
        parts.push(f);
    }
    if !facts.is_empty() {
        parts.push(facts);
    }
    parts.push(
        if en {
            "--- Conversation so far ---"
        } else {
            "--- Bisheriger Verlauf ---"
        }
        .to_owned(),
    );
    parts.push(body_text);
    parts.push(
        if en {
            "--- End of context ---"
        } else {
            "--- Ende des Kontexts ---"
        }
        .to_owned(),
    );
    parts.push(guide.to_owned());
    parts.push(
        if en {
            "[The user's current message:]"
        } else {
            "[Aktuelle Nachricht des Nutzers:]"
        }
        .to_owned(),
    );

    let text = format!("{}\n", parts.join("\n\n"));
    let tokens = ((text.len() as f64) / (CHARS_PER_TOKEN as f64)).round() as u64;
    Some(HandoffResult {
        text,
        info: HandoffInfo {
            from,
            messages: included as u64,
            tokens,
        },
    })
}

pub fn classify_tool_kind(name: &str) -> LiveActivityKind {
    let lower = name.to_ascii_lowercase();
    if [
        "bash",
        "shell",
        "command",
        "terminal",
        "exec",
        "write_stdin",
    ]
    .iter()
    .any(|k| lower.contains(k))
    {
        return LiveActivityKind::Command;
    }
    if [
        "grep", "glob", "find", "search", "suche", "web", "fetch", "url", "browser",
    ]
    .iter()
    .any(|k| lower.contains(k))
    {
        return LiveActivityKind::Search;
    }
    if [
        "edit",
        "write",
        "replace",
        "file_change",
        "apply_patch",
        "notebook",
        "create_file",
    ]
    .iter()
    .any(|k| lower.contains(k))
    {
        return LiveActivityKind::Edit;
    }
    if ["read", "view", "cat", "list_dir"]
        .iter()
        .any(|k| lower.contains(k))
        || lower == "ls"
    {
        return LiveActivityKind::Read;
    }
    LiveActivityKind::Task
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChecklistStep {
    pub title: String,
    pub status: ChecklistStatus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChecklistStatus {
    InProgress,
    Done,
    Pending,
    Failed,
    Skipped,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BackgroundTaskStats {
    pub total: usize,
    pub running: usize,
    pub errors: usize,
    pub commands: usize,
    pub reads: usize,
    pub edits: usize,
    pub searches: usize,
}

fn is_checklist_tool_name(name: &str) -> bool {
    let base = quorum_core::agents::tool_base_name(name).to_ascii_lowercase();
    matches!(base.as_str(), "update_steps" | "todowrite" | "todo_write")
}

fn parse_checklist_steps(input: &Value) -> Vec<ChecklistStep> {
    let owned_array;
    let raw_items: Option<&[Value]> = match input.get("steps").or_else(|| input.get("todos")) {
        Some(Value::Array(arr)) => Some(arr.as_slice()),
        Some(Value::String(s)) => {
            if let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(s) {
                owned_array = arr;
                Some(owned_array.as_slice())
            } else {
                None
            }
        }
        _ => None,
    };
    let Some(items) = raw_items else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let title = item
                .get("title")
                .or_else(|| item.get("content"))
                .or_else(|| item.get("activeForm"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())?;
            let status_raw = item
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("pending")
                .trim()
                .to_ascii_lowercase();
            let status = match status_raw.as_str() {
                "in_progress" | "running" | "active" => ChecklistStatus::InProgress,
                "done" | "completed" => ChecklistStatus::Done,
                "failed" | "error" => ChecklistStatus::Failed,
                "skipped" | "cancelled" | "canceled" => ChecklistStatus::Skipped,
                _ => ChecklistStatus::Pending,
            };
            Some(ChecklistStep {
                title: clip_chars(&collapse_ws(title), 100),
                status,
            })
        })
        .collect()
}

pub fn extract_latest_checklist(blocks: &[Block]) -> Vec<ChecklistStep> {
    for block in blocks.iter().rev() {
        if let Block::Tool { name, input, .. } = block
            && is_checklist_tool_name(name)
        {
            let steps = parse_checklist_steps(input);
            if !steps.is_empty() {
                return steps;
            }
        }
    }
    Vec::new()
}

pub fn summarize_background_tasks(blocks: &[Block]) -> BackgroundTaskStats {
    let mut stats = BackgroundTaskStats::default();
    for block in blocks {
        if let Block::Tool {
            name,
            running,
            is_error,
            ..
        } = block
        {
            stats.total += 1;
            if running.unwrap_or(false) {
                stats.running += 1;
            }
            if is_error.unwrap_or(false) {
                stats.errors += 1;
            }
            match classify_tool_kind(name) {
                LiveActivityKind::Command => stats.commands += 1,
                LiveActivityKind::Read => stats.reads += 1,
                LiveActivityKind::Edit => stats.edits += 1,
                LiveActivityKind::Search => stats.searches += 1,
                _ => {}
            }
        }
    }
    stats
}

pub fn format_background_task_breakdown(stats: &BackgroundTaskStats, en: bool) -> String {
    let mut parts: Vec<String> = Vec::new();
    if stats.commands > 0 {
        parts.push(if en {
            if stats.commands == 1 {
                "1 command".to_owned()
            } else {
                format!("{} commands", stats.commands)
            }
        } else if stats.commands == 1 {
            "1 Befehl".to_owned()
        } else {
            format!("{} Befehle", stats.commands)
        });
    }
    if stats.reads > 0 {
        parts.push(if en {
            format!("{} read", stats.reads)
        } else {
            format!("{} gelesen", stats.reads)
        });
    }
    if stats.edits > 0 {
        parts.push(if en {
            format!("{} edited", stats.edits)
        } else {
            format!("{} bearbeitet", stats.edits)
        });
    }
    if stats.searches > 0 {
        parts.push(if en {
            format!("{} searched", stats.searches)
        } else {
            format!("{} gesucht", stats.searches)
        });
    }
    if stats.errors > 0 {
        parts.push(if en {
            if stats.errors == 1 {
                "1 error".to_owned()
            } else {
                format!("{} errors", stats.errors)
            }
        } else {
            format!("{} Fehler", stats.errors)
        });
    }
    parts.join(" · ")
}

fn shorten_tool_path(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches('"');
    let parts: Vec<&str> = trimmed
        .split(['/', '\\'])
        .filter(|s| !s.is_empty())
        .collect();
    if parts.len() >= 2 {
        return format!("{}/{}", parts[parts.len() - 2], parts[parts.len() - 1]);
    }
    if let Some(last) = parts.last() {
        return (*last).to_owned();
    }
    trimmed.to_owned()
}

pub fn summarize_tool_input(name: &str, input: &Value) -> String {
    if is_checklist_tool_name(name) {
        let steps = parse_checklist_steps(input);
        if !steps.is_empty() {
            if let Some(active) = steps
                .iter()
                .find(|s| s.status == ChecklistStatus::InProgress)
            {
                return active.title.clone();
            }
            let done = steps
                .iter()
                .filter(|s| s.status == ChecklistStatus::Done)
                .count();
            return format!("{done}/{}", steps.len());
        }
    }
    if let Some(s) = input.as_str() {
        let collapsed = collapse_ws(s);
        if !collapsed.is_empty() {
            return clip_chars(&collapsed, 120);
        }
    }
    if let Some(obj) = input.as_object() {
        let summary_keys = ["toolSummary", "Role", "role", "Description", "description"];
        for key in summary_keys {
            if let Some(val) = obj.get(key).and_then(Value::as_str) {
                let collapsed = collapse_ws(val);
                if !collapsed.is_empty() {
                    return clip_chars(&collapsed, 120);
                }
            }
        }
        let path_keys = ["Path", "file_path", "path", "AbsolutePath", "TargetFile"];
        for key in path_keys {
            if let Some(val) = obj.get(key).and_then(Value::as_str) {
                let short = shorten_tool_path(val);
                if !short.is_empty() {
                    return clip_chars(&short, 120);
                }
            }
        }
        let fallback_keys = [
            "command",
            "cmd",
            "CommandLine",
            "pattern",
            "query",
            "Query",
            "url",
            "prompt",
            "Prompt",
        ];
        for key in fallback_keys {
            if let Some(val) = obj.get(key).and_then(Value::as_str) {
                let collapsed = collapse_ws(val);
                if !collapsed.is_empty() {
                    return clip_chars(&collapsed, 120);
                }
            }
        }
    }
    name.to_owned()
}

pub fn current_live_activity(blocks: &[Block]) -> LiveActivity {
    let mut active_count = 0usize;
    let mut latest_active: Option<(&str, &Value)> = None;
    let mut latest_active_work: Option<(&str, &Value)> = None;
    for block in blocks {
        if let Block::Tool {
            name,
            input,
            running,
            ..
        } = block
            && running.unwrap_or(false)
        {
            active_count += 1;
            latest_active = Some((name.as_str(), input));
            if !is_checklist_tool_name(name) {
                latest_active_work = Some((name.as_str(), input));
            }
        }
    }
    if let Some((name, input)) = latest_active_work.or(latest_active) {
        return LiveActivity {
            kind: classify_tool_kind(name),
            summary: summarize_tool_input(name, input),
            count: active_count,
        };
    }

    let active_step_title = extract_latest_checklist(blocks)
        .into_iter()
        .find(|s| s.status == ChecklistStatus::InProgress)
        .map(|s| s.title)
        .unwrap_or_default();

    match blocks.last() {
        Some(Block::Thinking { .. }) => LiveActivity {
            kind: LiveActivityKind::Thinking,
            summary: active_step_title,
            count: 1,
        },
        Some(Block::Tool { name, input, .. }) => LiveActivity {
            kind: if is_checklist_tool_name(name) {
                LiveActivityKind::Working
            } else {
                LiveActivityKind::Processing
            },
            summary: summarize_tool_input(name, input),
            count: 1,
        },
        Some(Block::Text { .. }) => LiveActivity {
            kind: LiveActivityKind::Responding,
            summary: active_step_title,
            count: 1,
        },
        _ => LiveActivity {
            kind: LiveActivityKind::Working,
            summary: active_step_title,
            count: 1,
        },
    }
}

pub fn activity_label(kind: LiveActivityKind, en: bool) -> &'static str {
    match (kind, en) {
        (LiveActivityKind::Command, true) => "Running command",
        (LiveActivityKind::Command, false) => "Führt Befehl aus",
        (LiveActivityKind::Search, true) => "Searching",
        (LiveActivityKind::Search, false) => "Sucht",
        (LiveActivityKind::Edit, true) => "Editing file",
        (LiveActivityKind::Edit, false) => "Bearbeitet Datei",
        (LiveActivityKind::Read, true) => "Reading file",
        (LiveActivityKind::Read, false) => "Liest Datei",
        (LiveActivityKind::Task, true) => "Running tool",
        (LiveActivityKind::Task, false) => "Führt Aufgabe aus",
        (LiveActivityKind::Thinking, true) => "Thinking …",
        (LiveActivityKind::Thinking, false) => "Denkt nach …",
        (LiveActivityKind::Processing, true) => "Processing result",
        (LiveActivityKind::Processing, false) => "Verarbeitet Ergebnis",
        (LiveActivityKind::Responding, true) => "Responding …",
        (LiveActivityKind::Responding, false) => "Antwortet …",
        (LiveActivityKind::Working, true) => "Working …",
        (LiveActivityKind::Working, false) => "Arbeitet …",
    }
}

pub fn cap_tool_value(val: Value) -> Value {
    match val {
        Value::String(s) if s.chars().count() > 2048 => {
            Value::String(format!("{}…", clip_chars(&s, 2048)))
        }
        Value::Array(arr) => Value::Array(arr.into_iter().take(50).map(cap_tool_value).collect()),
        Value::Object(map) => Value::Object(
            map.into_iter()
                .take(100)
                .map(|(k, v)| (k, cap_tool_value(v)))
                .collect(),
        ),
        other => other,
    }
}

pub fn cap_tool_output(text: String) -> String {
    if text.chars().count() <= 4096 {
        return text;
    }
    format!("{}…", clip_chars(&text, 4096))
}

fn format_digest_block(digest: &WorkDigest, en: bool) -> String {
    let mut parts = Vec::new();
    if !digest.files.is_empty() {
        let heading = if en {
            "Files changed so far"
        } else {
            "Bisher geänderte Dateien"
        };
        let list = digest
            .files
            .iter()
            .map(|f| format!("- {f}"))
            .collect::<Vec<_>>()
            .join("\n");
        parts.push(format!("{heading}:\n{list}"));
    }
    if !digest.commands.is_empty() {
        let heading = if en {
            "Recently run commands"
        } else {
            "Zuletzt ausgeführte Befehle"
        };
        let list = digest
            .commands
            .iter()
            .map(|c| format!("- `{c}`"))
            .collect::<Vec<_>>()
            .join("\n");
        parts.push(format!("{heading}:\n{list}"));
    }
    parts.join("\n\n")
}

fn format_message_line(message: &Message, en: bool, cap: usize) -> String {
    let raw_text = message_plain_text(message);
    let text = if cap == MESSAGE_CAP {
        clip_middle(&raw_text)
    } else if cap == usize::MAX {
        raw_text
    } else {
        clip_chars(&raw_text, cap)
    };
    let note = format_tool_note(message, en);
    if text.is_empty() && note.is_empty() {
        return String::new();
    }
    let speaker = match message.role.as_str() {
        "user" => if en { "User" } else { "Nutzer" }.to_owned(),
        "system" => if en {
            "Summary of the earlier conversation"
        } else {
            "Zusammenfassung des früheren Verlaufs"
        }
        .to_owned(),
        _ => {
            let base = if en { "Assistant" } else { "Assistent" };
            match (&message.provider, &message.model) {
                (Some(p), Some(m)) if !p.is_empty() && !m.is_empty() => {
                    format!("{base} ({p} · {m})")
                }
                (Some(p), _) if !p.is_empty() => format!("{base} ({p})"),
                _ => base.to_owned(),
            }
        }
    };
    format!("{speaker}: {text}{note}")
}

fn format_tool_note(message: &Message, en: bool) -> String {
    let tool_count = message
        .blocks
        .iter()
        .filter(|b| matches!(b, Block::Tool { .. }))
        .count();
    if tool_count == 0 {
        return String::new();
    }
    let digest = work_digest(std::slice::from_ref(message));
    let mut parts = vec![format!(
        "{tool_count} {}",
        if en { "tool calls" } else { "Werkzeugaufrufe" }
    )];
    if !digest.files.is_empty() {
        let tail: Vec<&str> = digest
            .files
            .iter()
            .rev()
            .take(6)
            .rev()
            .map(String::as_str)
            .collect();
        parts.push(format!(
            "{}: {}",
            if en { "edited" } else { "geändert" },
            tail.join(", ")
        ));
    }
    if !digest.commands.is_empty() {
        let tail: Vec<String> = digest
            .commands
            .iter()
            .rev()
            .take(3)
            .rev()
            .map(|c| format!("`{c}`"))
            .collect();
        parts.push(format!(
            "{}: {}",
            if en { "ran" } else { "ausgeführt" },
            tail.join(", ")
        ));
    }
    format!(" [{}]", parts.join(" · "))
}

fn edited_files(name: &str, input: &Value) -> Vec<String> {
    if classify_tool_kind(name) != LiveActivityKind::Edit {
        return Vec::new();
    }
    let keys = [
        "file_path",
        "path",
        "AbsolutePath",
        "TargetFile",
        "notebook_path",
        "filename",
    ];
    if let Some(direct) = input_str_field(input, &keys) {
        return vec![direct];
    }
    let patch = input
        .as_str()
        .map(ToOwned::to_owned)
        .or_else(|| input_str_field(input, &["patch", "input", "changes"]))
        .unwrap_or_default();
    patch
        .lines()
        .filter_map(|line| {
            line.strip_prefix("*** Update File: ")
                .or_else(|| line.strip_prefix("*** Add File: "))
                .or_else(|| line.strip_prefix("*** Delete File: "))
                .map(|rest| rest.trim().to_owned())
        })
        .filter(|s| !s.is_empty())
        .collect()
}

fn command_of(name: &str, input: &Value) -> Option<String> {
    if classify_tool_kind(name) != LiveActivityKind::Command {
        return None;
    }
    let raw = input_str_field(input, &["command", "cmd", "CommandLine"])?;
    let collapsed = collapse_ws(&raw);
    if collapsed.is_empty() {
        return None;
    }
    Some(clip_chars(&collapsed, COMMAND_CAP))
}

fn input_str_field(input: &Value, keys: &[&str]) -> Option<String> {
    let obj = input.as_object()?;
    for key in keys {
        if let Some(val) = obj.get(*key) {
            if let Some(s) = val.as_str()
                && !s.is_empty()
            {
                return Some(s.to_owned());
            }
            if let Some(arr) = val.as_array()
                && !arr.is_empty()
            {
                let joined = arr
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(" ");
                if !joined.is_empty() {
                    return Some(joined);
                }
            }
        }
    }
    None
}

fn collapse_ws(input: &str) -> String {
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn clip_chars(input: &str, max: usize) -> String {
    if input.chars().count() <= max {
        return input.to_owned();
    }
    let prefix: String = input.chars().take(max).collect();
    format!("{prefix}…")
}

fn clip_middle(input: &str) -> String {
    let total = input.chars().count();
    if total <= MESSAGE_CAP {
        return input.to_owned();
    }
    let head: String = input.chars().take(MESSAGE_HEAD).collect();
    let tail: String = input
        .chars()
        .skip(total.saturating_sub(MESSAGE_TAIL))
        .collect();
    format!("{head}\n[…]\n{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_usage_limit_errors_reliably() {
        assert!(is_usage_limit_error("Error 429: Too Many Requests"));
        assert!(is_usage_limit_error("You hit your usage limit for today"));
        assert!(is_usage_limit_error("API rate-limit exceeded"));
        assert!(!is_usage_limit_error("Syntax error on line 42"));
    }

    #[test]
    fn builds_handoff_with_work_digest() {
        let msgs = vec![
            Message {
                id: "u1".to_owned(),
                role: "user".to_owned(),
                blocks: vec![Block::Text {
                    text: "Fix login".to_owned(),
                }],
                ..Default::default()
            },
            Message {
                id: "a1".to_owned(),
                role: "assistant".to_owned(),
                provider: Some("claude".to_owned()),
                blocks: vec![
                    Block::Tool {
                        id: "t1".to_owned(),
                        name: "edit_file".to_owned(),
                        input: serde_json::json!({ "file_path": "src/auth.rs" }),
                        output: Some("ok".to_owned()),
                        running: Some(false),
                        is_error: Some(false),
                        parent_id: None,
                        extra: HashMap::new(),
                    },
                    Block::Text {
                        text: "Updated auth.".to_owned(),
                    },
                ],
                ..Default::default()
            },
        ];
        let handoff = build_handoff(&msgs, "codex", false, HANDOFF_BUDGET, Some("/repo"))
            .expect("handoff generated");
        assert_eq!(handoff.info.from, "claude");
        assert_eq!(handoff.info.messages, 2);
        assert!(handoff.text.contains("src/auth.rs"));
        assert!(handoff.text.contains("/repo"));
    }

    #[test]
    fn plans_compaction_without_splitting_user_turn() {
        let msgs = vec![
            Message {
                id: "u1".to_owned(),
                role: "user".to_owned(),
                blocks: vec![Block::Text {
                    text: "first".to_owned(),
                }],
                ..Default::default()
            },
            Message {
                id: "a1".to_owned(),
                role: "assistant".to_owned(),
                blocks: vec![Block::Text {
                    text: "a".repeat(200),
                }],
                ..Default::default()
            },
            Message {
                id: "u2".to_owned(),
                role: "user".to_owned(),
                blocks: vec![Block::Text {
                    text: "recent".to_owned(),
                }],
                ..Default::default()
            },
            Message {
                id: "a2".to_owned(),
                role: "assistant".to_owned(),
                blocks: vec![Block::Text {
                    text: "reply".to_owned(),
                }],
                ..Default::default()
            },
        ];
        let plan = plan_compaction(&msgs, 50);
        assert_eq!(plan.head.len(), 2);
        assert_eq!(plan.tail.len(), 2);
        assert_eq!(plan.tail[0].role, "user");
    }

    #[test]
    fn summarizes_antigravity_tools_checklist_and_background_task_stats() {
        let blocks = vec![
            Block::Tool {
                id: "t1".to_owned(),
                name: "read_file".to_owned(),
                input: serde_json::json!({ "Path": "/mnt/repo/native/quorum-gpui/src/shell/dock.rs" }),
                output: Some("ok".to_owned()),
                running: Some(false),
                is_error: Some(false),
                parent_id: None,
                extra: HashMap::new(),
            },
            Block::Tool {
                id: "t2".to_owned(),
                name: "update_steps".to_owned(),
                input: serde_json::json!({
                    "steps": [
                        { "title": "Read dock", "status": "done" },
                        { "title": "Build tests", "status": "in_progress" }
                    ]
                }),
                output: Some("OK".to_owned()),
                running: Some(false),
                is_error: Some(false),
                parent_id: None,
                extra: HashMap::new(),
            },
            Block::Tool {
                id: "t3".to_owned(),
                name: "run_command".to_owned(),
                input: serde_json::json!({
                    "CommandLine": "cargo test",
                    "toolSummary": "Run unit tests"
                }),
                output: None,
                running: Some(true),
                is_error: Some(false),
                parent_id: None,
                extra: HashMap::new(),
            },
        ];

        assert_eq!(
            summarize_tool_input(
                "read_file",
                &serde_json::json!({ "Path": "/a/b/shell/dock.rs" })
            ),
            "shell/dock.rs"
        );
        assert_eq!(
            summarize_tool_input(
                "run_command",
                &serde_json::json!({ "CommandLine": "x", "toolSummary": "Run tests" })
            ),
            "Run tests"
        );

        let checklist = extract_latest_checklist(&blocks);
        assert_eq!(checklist.len(), 2);
        assert_eq!(checklist[1].title, "Build tests");
        assert_eq!(checklist[1].status, ChecklistStatus::InProgress);

        let act = current_live_activity(&blocks);
        assert_eq!(act.kind, LiveActivityKind::Command);
        assert_eq!(act.summary, "Run unit tests");

        let stats = summarize_background_tasks(&blocks);
        assert_eq!(stats.total, 3);
        assert_eq!(stats.running, 1);
        assert_eq!(stats.commands, 1);
        assert_eq!(stats.reads, 1);
        assert_eq!(
            format_background_task_breakdown(&stats, false),
            "1 Befehl · 1 gelesen"
        );
    }
}
