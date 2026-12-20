use super::stats::format_until_reset;
use crate::state::models::{ChatLimit, CliUsage, CodexLimits, UsageMeter};
use std::collections::HashSet;

#[derive(Clone, Debug)]
pub struct ActiveMeter {
    pub label: String,
    pub used: f64,
    pub reset: Option<String>,
    pub expired: bool,
    pub long_term: bool,
}

pub struct SessionUsageQuery<'a> {
    pub provider: &'a str,
    pub model_id: Option<&'a str>,
    pub model_label: Option<&'a str>,
    pub effort: Option<&'a str>,
    pub chat_mode: &'a str,
    pub image_engine: Option<&'a str>,
    pub limit: Option<&'a ChatLimit>,
    pub cli: Option<&'a CliUsage>,
    pub codex: Option<&'a CodexLimits>,
    pub now_millis: u64,
}

#[derive(Clone, Debug)]
pub struct SessionUsageSelection {
    pub relevant: Vec<ActiveMeter>,
    pub secondary: Vec<ActiveMeter>,
    pub active_used: Option<f64>,
    pub primary_label: Option<String>,
    pub show_used: bool,
}

fn is_explicit_short_label(lower: &str) -> bool {
    if lower.contains("session")
        || lower.contains("sitzung")
        || lower.contains("5h")
        || lower.contains("5 h")
        || lower.contains("5-hour")
        || lower.contains("5 hour")
        || lower.contains("five hour")
        || lower.contains("5 stund")
        || lower.contains("fünf stund")
        || lower.contains("short")
        || lower.contains("kurz")
        || lower.contains("hourly")
        || lower.contains("stündlich")
    {
        return true;
    }
    lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|tok| {
            tok.strip_suffix('h')
                .and_then(|n| n.parse::<u32>().ok())
                .is_some_and(|hours| (1..24).contains(&hours))
        })
}

fn is_explicit_long_label(lower: &str) -> bool {
    lower.contains("week")
        || lower.contains("woche")
        || lower.contains("7d")
        || lower.contains("7 d")
        || lower.contains("7-day")
        || lower.contains("7 day")
        || lower.contains("seven day")
        || lower.contains("month")
        || lower.contains("monat")
        || lower.contains("30d")
        || lower.contains("30 d")
}

fn is_long_term_reset(reset_text: &str) -> bool {
    let r_lower = reset_text.to_ascii_lowercase();
    if r_lower.contains("day")
        || r_lower.contains("tag")
        || r_lower.contains("week")
        || r_lower.contains("woche")
        || r_lower.contains("month")
        || r_lower.contains("monat")
    {
        return true;
    }
    let has_iso_date = r_lower.split_whitespace().any(|tok| {
        let bytes = tok.as_bytes();
        bytes.len() >= 10
            && bytes[4] == b'-'
            && bytes[7] == b'-'
            && bytes[0..4].iter().all(u8::is_ascii_digit)
            && bytes[5..7].iter().all(u8::is_ascii_digit)
            && bytes[8..10].iter().all(u8::is_ascii_digit)
    });
    if has_iso_date {
        return true;
    }
    r_lower.split(|c: char| !c.is_alphanumeric()).any(|tok| {
        if tok
            .strip_suffix('d')
            .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
        {
            return true;
        }
        matches!(
            tok,
            "mon"
                | "tue"
                | "wed"
                | "thu"
                | "fri"
                | "sat"
                | "sun"
                | "monday"
                | "tuesday"
                | "wednesday"
                | "thursday"
                | "friday"
                | "saturday"
                | "sunday"
                | "montag"
                | "dienstag"
                | "mittwoch"
                | "donnerstag"
                | "freitag"
                | "samstag"
                | "sonntag"
                | "jan"
                | "feb"
                | "mar"
                | "apr"
                | "may"
                | "jun"
                | "jul"
                | "aug"
                | "sep"
                | "oct"
                | "nov"
                | "dec"
                | "mär"
                | "mai"
                | "okt"
                | "dez"
        )
    })
}

pub fn is_long_term_window(label: &str, reset: Option<&str>) -> bool {
    let lower = label.to_ascii_lowercase();
    if is_explicit_short_label(&lower) {
        return false;
    }
    if is_explicit_long_label(&lower) {
        return true;
    }
    reset.is_some_and(is_long_term_reset)
}

pub fn matches_limit_window(limit: &ChatLimit, meter: &ActiveMeter) -> bool {
    if limit.window == "any" {
        return true;
    }
    meter.long_term == (limit.window == "weekly")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ClaudeTier {
    Fable,
    Opus,
    Sonnet,
    Haiku,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum ClaudeMeterKind {
    SharedShort,
    SharedWeekly,
    Tier {
        tiers: Vec<ClaudeTier>,
        long_term: bool,
    },
    ExtraUsage,
}

fn claude_tiers_in_text(text: &str) -> Vec<ClaudeTier> {
    let mut tiers = Vec::new();
    let lower = text.to_ascii_lowercase();
    for tok in lower.split(|c: char| !c.is_ascii_alphanumeric()) {
        let tier = match tok {
            "fable" => Some(ClaudeTier::Fable),
            "opus" => Some(ClaudeTier::Opus),
            "sonnet" => Some(ClaudeTier::Sonnet),
            "haiku" => Some(ClaudeTier::Haiku),
            _ => None,
        };
        if let Some(t) = tier
            && !tiers.contains(&t)
        {
            tiers.push(t);
        }
    }
    tiers
}

fn classify_claude_meter(label: &str, reset: Option<&str>) -> Option<ClaudeMeterKind> {
    let lower = label.to_ascii_lowercase();
    if lower.contains("24h")
        || lower.contains("24 h")
        || lower.contains("24-hour")
        || lower.contains("24 hour")
        || lower.contains("24 stunden")
        || lower.contains("daily")
        || lower.contains("täglich")
        || lower.contains("context window")
        || lower.contains("kontextfenster")
        || lower.contains("independent characteristics")
    {
        return None;
    }
    if lower.contains("extra usage")
        || lower.contains("extra-usage")
        || lower.contains("overage")
        || lower.contains("zusatzverbrauch")
        || lower == "extra"
        || lower.starts_with("extra ")
    {
        return Some(ClaudeMeterKind::ExtraUsage);
    }

    let tiers = claude_tiers_in_text(&lower);
    if !tiers.is_empty() {
        let long_term = if is_explicit_short_label(&lower) {
            false
        } else if is_explicit_long_label(&lower) {
            true
        } else if let Some(reset_text) = reset {
            is_long_term_reset(reset_text) || !reset_text.to_ascii_lowercase().contains("hour")
        } else {
            true
        };
        return Some(ClaudeMeterKind::Tier { tiers, long_term });
    }

    if is_explicit_short_label(&lower) {
        return Some(ClaudeMeterKind::SharedShort);
    }
    if is_explicit_long_label(&lower)
        || lower.contains("all models")
        || lower.contains("alle modelle")
    {
        return Some(ClaudeMeterKind::SharedWeekly);
    }
    None
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AntigravityPool {
    Gemini,
    Claude,
    Gpt,
}

fn antigravity_pools_in_text(text: &str) -> Vec<AntigravityPool> {
    let lower = text.to_ascii_lowercase();
    let mut pools = Vec::new();
    let mut push = |pool: AntigravityPool| {
        if !pools.contains(&pool) {
            pools.push(pool);
        }
    };
    if lower.contains("gemini") {
        push(AntigravityPool::Gemini);
    }
    if lower.contains("claude") || lower.contains("anthropic") {
        push(AntigravityPool::Claude);
    }
    if lower.contains("gpt") || lower.contains("openai") || lower.contains("codex") {
        push(AntigravityPool::Gpt);
    }
    if lower.contains("3p") || lower.contains("third party") || lower.contains("third-party") {
        push(AntigravityPool::Claude);
        push(AntigravityPool::Gpt);
    }
    pools
}

fn detect_antigravity_pool(
    model_id: Option<&str>,
    model_label: Option<&str>,
    chat_mode: &str,
    image_engine: Option<&str>,
) -> Option<AntigravityPool> {
    if chat_mode == "image"
        && let Some(engine) = image_engine
    {
        let lower = engine.to_ascii_lowercase();
        if lower.contains("gpt") || lower.contains("openai") || lower.contains("sunburst") {
            return Some(AntigravityPool::Gpt);
        }
        if lower.contains("gemini") || lower.contains("nano-banana") || lower.contains("imagen") {
            return Some(AntigravityPool::Gemini);
        }
    }

    let combined = match (model_id, model_label) {
        (Some(id), Some(lbl)) => format!("{id} {lbl}"),
        (Some(id), None) => id.to_owned(),
        (None, Some(lbl)) => lbl.to_owned(),
        (None, None) => return Some(AntigravityPool::Gemini),
    };
    let lower = combined.to_ascii_lowercase();
    if lower.trim().is_empty() {
        return Some(AntigravityPool::Gemini);
    }
    let has_token = |wanted: &[&str]| {
        lower
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|tok| wanted.contains(&tok))
    };
    if has_token(&["claude", "opus", "sonnet", "haiku", "fable", "anthropic"]) {
        return Some(AntigravityPool::Claude);
    }
    if has_token(&["gpt", "openai", "codex", "o3", "o4", "oss"]) {
        return Some(AntigravityPool::Gpt);
    }
    if has_token(&[
        "gemini",
        "neon",
        "carbon",
        "helium",
        "hydrogen",
        "orchestrator",
        "imagen",
        "veo",
        "flash",
        "pro",
    ]) || lower.contains("nano-banana")
    {
        return Some(AntigravityPool::Gemini);
    }
    None
}

fn is_window_only_leaf(leaf: &str) -> bool {
    let lower = leaf.to_ascii_lowercase();
    let has_window = is_explicit_short_label(&lower)
        || is_explicit_long_label(&lower)
        || lower.contains("limit")
        || lower.contains("hour")
        || lower.contains("stund");
    if !has_window {
        return false;
    }
    let has_specific_model = lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|tok| DISTINCT_MODEL_MARKERS.contains(&tok));
    !has_specific_model
}

fn normalize_model_tokens(text: &str) -> (Vec<String>, Option<&'static str>) {
    let mut tokens = Vec::new();
    let mut effort = None;
    let lower = text.to_ascii_lowercase();
    for raw in lower.split(|c: char| !c.is_ascii_alphanumeric()) {
        if raw.is_empty() {
            continue;
        }
        match raw {
            "xhigh" | "max" => {
                effort = Some("xhigh");
                continue;
            }
            "high" => {
                effort = Some("high");
                continue;
            }
            "medium" | "med" => {
                effort = Some("medium");
                continue;
            }
            "low" | "minimal" => {
                effort = Some("low");
                continue;
            }
            "thinking" | "default" | "auto" | "only" | "preview" | "latest" => continue,
            _ => {}
        }
        if !tokens.iter().any(|t| t == raw) {
            tokens.push(raw.to_owned());
        }
    }
    (tokens, effort)
}

const DISTINCT_MODEL_MARKERS: &[&str] = &[
    "neon", "carbon", "hydrogen", "helium", "fable", "sonnet", "opus", "haiku", "flash", "pro",
    "lite", "mini", "nano", "ultra", "oss", "o3", "o4",
];

fn extract_markers(tokens: &[String]) -> Vec<&str> {
    tokens
        .iter()
        .filter_map(|t| DISTINCT_MODEL_MARKERS.iter().copied().find(|m| *m == t))
        .collect()
}

fn extract_numbers(tokens: &[String]) -> Vec<&str> {
    tokens
        .iter()
        .filter(|t| t.chars().all(|c| c.is_ascii_digit()))
        .map(String::as_str)
        .collect()
}

fn is_antigravity_global_meter(full_label: &str) -> bool {
    let lower = full_label.to_ascii_lowercase();
    let has_model_or_pool_word = [
        "gemini",
        "claude",
        "anthropic",
        "gpt",
        "openai",
        "3p",
        "third party",
        "third-party",
        "sonnet",
        "opus",
        "haiku",
        "fable",
        "neon",
        "carbon",
        "hydrogen",
        "helium",
        "orchestrator",
        "flash",
        "oss",
        "kimi",
        "llama",
        "qwen",
        "deepseek",
    ]
    .iter()
    .any(|w| lower.contains(w));
    if has_model_or_pool_word {
        return false;
    }
    lower.contains("session")
        || lower.contains("sitzung")
        || lower.contains("week")
        || lower.contains("woche")
        || lower.contains("credit")
        || lower.contains("all model")
        || lower.contains("gesamt")
}

fn score_antigravity_clause(
    clause: &str,
    model_tokens: &[String],
    model_markers: &[&str],
    model_numbers: &[&str],
    active_effort: Option<&str>,
) -> u32 {
    let (clause_tokens, clause_effort) = normalize_model_tokens(clause);
    if clause_tokens.is_empty() || model_tokens.is_empty() {
        return 0;
    }
    let clause_markers = extract_markers(&clause_tokens);
    let clause_numbers = extract_numbers(&clause_tokens);

    // Reject conflicting brand prefixes when both specify one.
    let brands = ["gemini", "claude", "gpt", "kimi"];
    let model_brand = brands
        .iter()
        .copied()
        .find(|b| model_tokens.iter().any(|t| t == b));
    let clause_brand = brands
        .iter()
        .copied()
        .find(|b| clause_tokens.iter().any(|t| t == b));
    if let (Some(mb), Some(cb)) = (model_brand, clause_brand)
        && mb != cb
    {
        return 0;
    }

    // Distinct model family/codename markers must agree whenever present.
    if !model_markers.is_empty() && !clause_markers.is_empty() {
        let same_markers = model_markers.iter().all(|m| clause_markers.contains(m))
            && clause_markers.iter().all(|m| model_markers.contains(m));
        if !same_markers {
            return 0;
        }
    } else if !model_markers.is_empty() || !clause_markers.is_empty() {
        // One names a specific model family (e.g. "neon" or "flash") and the other only a brand.
        let shared = clause_tokens
            .iter()
            .filter(|t| model_tokens.contains(t))
            .count();
        if shared == 0 {
            return 0;
        }
        // Only allow generic brand-bucket match if the clause has no conflicting markers at all.
        if !clause_markers.is_empty() {
            return 0;
        }
    }

    // For versioned models without unique elemental codenames, version digits must not disagree.
    let has_codename = model_markers
        .iter()
        .any(|m| matches!(*m, "neon" | "carbon" | "hydrogen" | "helium"));
    if !has_codename && !model_numbers.is_empty() && !clause_numbers.is_empty() {
        let numbers_match = clause_numbers.iter().all(|n| model_numbers.contains(n));
        if !numbers_match {
            return 0;
        }
    }

    let overlap = clause_tokens
        .iter()
        .filter(|t| model_tokens.contains(t))
        .count();
    if overlap == 0 {
        return 0;
    }

    let mut score = 60 + (overlap as u32) * 20;
    if !model_markers.is_empty() && !clause_markers.is_empty() {
        score += 40;
    }
    if !model_numbers.is_empty()
        && !clause_numbers.is_empty()
        && clause_numbers.iter().all(|n| model_numbers.contains(n))
    {
        score += 15;
    }

    if let (Some(want_raw), Some(got)) = (active_effort, clause_effort) {
        let want = match want_raw.trim().to_ascii_lowercase().as_str() {
            "xhigh" | "max" => "xhigh",
            "high" => "high",
            "medium" | "med" => "medium",
            "low" | "minimal" => "low",
            _ => "",
        };
        if !want.is_empty() {
            if want == got {
                score += 18;
            } else if want == "xhigh" && got == "high" {
                score += 12;
            }
        }
    }
    score
}

fn antigravity_meter_match_score(
    meter_label: &str,
    model_id: Option<&str>,
    model_label: Option<&str>,
    effort: Option<&str>,
) -> u32 {
    let combined_model = match (model_id, model_label) {
        (Some(id), Some(lbl)) => format!("{id} {lbl}"),
        (Some(id), None) => id.to_owned(),
        (None, Some(lbl)) => lbl.to_owned(),
        (None, None) => return 0,
    };
    let (model_tokens, id_effort) = normalize_model_tokens(&combined_model);
    if model_tokens.is_empty() {
        return 0;
    }
    let eff = effort.or(id_effort);
    let model_markers = extract_markers(&model_tokens);
    let model_numbers = extract_numbers(&model_tokens);

    let clean = meter_label.rsplit(" · ").next().unwrap_or(meter_label);
    clean
        .split(['/', ',', '+', '&'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|clause| {
            score_antigravity_clause(clause, &model_tokens, &model_markers, &model_numbers, eff)
        })
        .max()
        .unwrap_or(0)
}

fn meter_to_active(provider: &str, m: UsageMeter) -> ActiveMeter {
    let label = match m.group.as_deref() {
        Some(g) if !g.is_empty() => format!("{g} · {}", m.label),
        _ => m.label.clone(),
    };
    let used = if provider == "antigravity" || m.kind == "remaining" {
        (100.0 - m.percent).clamp(0.0, 100.0)
    } else {
        m.percent.clamp(0.0, 100.0)
    };
    let long_term = if provider == "claude" {
        match classify_claude_meter(&label, m.reset.as_deref()) {
            Some(ClaudeMeterKind::SharedShort) => false,
            Some(ClaudeMeterKind::SharedWeekly) => true,
            Some(ClaudeMeterKind::Tier { long_term, .. }) => long_term,
            _ => is_long_term_window(&label, m.reset.as_deref()),
        }
    } else {
        is_long_term_window(&label, m.reset.as_deref())
    };
    ActiveMeter {
        label,
        used,
        reset: m.reset,
        expired: false,
        long_term,
    }
}

fn resolve_claude_meters(
    raw_meters: Vec<ActiveMeter>,
    model_id: Option<&str>,
    model_label: Option<&str>,
) -> (Vec<ActiveMeter>, Vec<ActiveMeter>) {
    let active_tier = model_id
        .and_then(|id| claude_tiers_in_text(id).into_iter().next())
        .or_else(|| model_label.and_then(|lbl| claude_tiers_in_text(lbl).into_iter().next()));

    let mut tier_specific = Vec::new();
    let mut shared_short = Vec::new();
    let mut shared_weekly = Vec::new();
    let mut secondary = Vec::new();

    for meter in raw_meters {
        match classify_claude_meter(&meter.label, meter.reset.as_deref()) {
            Some(ClaudeMeterKind::SharedShort) => shared_short.push(meter),
            Some(ClaudeMeterKind::SharedWeekly) => shared_weekly.push(meter),
            Some(ClaudeMeterKind::Tier { tiers, .. }) => {
                if active_tier.is_some_and(|t| tiers.contains(&t)) {
                    tier_specific.push(meter);
                } else {
                    secondary.push(meter);
                }
            }
            Some(ClaudeMeterKind::ExtraUsage) | None => secondary.push(meter),
        }
    }

    tier_specific.sort_by_key(|m| m.long_term);

    let mut relevant = Vec::new();
    if active_tier == Some(ClaudeTier::Fable) {
        // Put Fable's dedicated cap first when on a Fable model, followed by shared 5h & weekly limits.
        relevant.extend(tier_specific);
        relevant.extend(shared_short);
        relevant.extend(shared_weekly);
    } else {
        relevant.extend(shared_short);
        relevant.extend(shared_weekly);
        relevant.extend(tier_specific);
    }
    (relevant, secondary)
}

fn resolve_antigravity_meters(
    raw_meters: Vec<ActiveMeter>,
    query: &SessionUsageQuery<'_>,
) -> (Vec<ActiveMeter>, Vec<ActiveMeter>) {
    let active_pool = detect_antigravity_pool(
        query.model_id,
        query.model_label,
        query.chat_mode,
        query.image_engine,
    );
    let mut pool_matched = Vec::new();
    let mut global = Vec::new();
    let mut scored_models: Vec<(u32, ActiveMeter)> = Vec::new();
    let mut secondary = Vec::new();

    for meter in raw_meters {
        if is_antigravity_global_meter(&meter.label) {
            global.push(meter);
            continue;
        }
        let (group_part, leaf_part) = match meter.label.split_once(" · ") {
            Some((g, l)) => (Some(g), l),
            None => (None, meter.label.as_str()),
        };
        let group_pools = group_part.map_or_default(antigravity_pools_in_text);
        let leaf_pools = antigravity_pools_in_text(leaf_part);
        let meter_pools = if !group_pools.is_empty() {
            group_pools
        } else {
            leaf_pools
        };

        if !meter_pools.is_empty() && is_window_only_leaf(leaf_part) {
            if active_pool.is_some_and(|pool| meter_pools.contains(&pool)) {
                pool_matched.push(meter);
            } else {
                secondary.push(meter);
            }
            continue;
        }

        let score = antigravity_meter_match_score(
            &meter.label,
            query.model_id,
            query.model_label,
            query.effort,
        );
        scored_models.push((score, meter));
    }

    // Order short-term (5h) before weekly within the active pool for consistency across providers.
    pool_matched.sort_by_key(|m| m.long_term);

    let best_score = scored_models.iter().map(|(s, _)| *s).max().unwrap_or(0);
    let mut relevant = pool_matched;
    for (score, meter) in scored_models {
        if best_score > 0 && score == best_score {
            relevant.push(meter);
        } else {
            secondary.push(meter);
        }
    }
    relevant.extend(global);
    (relevant, secondary)
}

/// Formats a concise, localized quota meter label suitable for compact composer popovers,
/// tooltips, and limit banners without truncating away the window (5h vs weekly).
pub fn format_meter_label(provider: &str, label: &str, en: bool) -> String {
    if provider == "antigravity" {
        let (group_part, leaf_part) = match label.split_once(" · ") {
            Some((g, l)) => (Some(g), l),
            None => (None, label),
        };
        let pools = group_part
            .map(antigravity_pools_in_text)
            .filter(|p| !p.is_empty())
            .unwrap_or_else(|| antigravity_pools_in_text(leaf_part));
        if !pools.is_empty() && is_window_only_leaf(leaf_part) {
            let group_txt = if pools.contains(&AntigravityPool::Gemini) && pools.len() == 1 {
                "Gemini"
            } else if pools.contains(&AntigravityPool::Claude)
                && pools.contains(&AntigravityPool::Gpt)
            {
                "Claude & GPT"
            } else if pools.contains(&AntigravityPool::Claude) {
                "Claude"
            } else {
                "GPT"
            };
            let long_term = is_long_term_window(leaf_part, None);
            let win_txt = match (long_term, en) {
                (false, true) => "5h limit",
                (false, false) => "5h-Limit",
                (true, true) => "Weekly limit",
                (true, false) => "Wochenlimit",
            };
            return format!("{group_txt} · {win_txt}");
        }
        if let Some((group, leaf)) = label.split_once(" · ")
            && group.to_ascii_lowercase().contains("quota")
        {
            return leaf.to_owned();
        }
        return label.to_owned();
    }

    if provider == "claude" {
        return match classify_claude_meter(label, None) {
            Some(ClaudeMeterKind::SharedShort) => {
                if en { "Session (5h)" } else { "Sitzung (5h)" }.to_owned()
            }
            Some(ClaudeMeterKind::SharedWeekly) => if en {
                "Weekly (all models)"
            } else {
                "Wochenlimit (alle Modelle)"
            }
            .to_owned(),
            Some(ClaudeMeterKind::Tier { tiers, long_term }) if tiers.len() == 1 => {
                let tier_name = match tiers[0] {
                    ClaudeTier::Fable => "Fable",
                    ClaudeTier::Opus => "Opus",
                    ClaudeTier::Sonnet => "Sonnet",
                    ClaudeTier::Haiku => "Haiku",
                };
                match (long_term, en) {
                    (false, true) => format!("{tier_name} limit (5h)"),
                    (false, false) => format!("{tier_name}-Limit (5h)"),
                    (true, true) => format!("{tier_name} limit (weekly)"),
                    (true, false) => format!("{tier_name}-Limit (Woche)"),
                }
            }
            Some(ClaudeMeterKind::ExtraUsage) => {
                if en { "Extra usage" } else { "Extra-Nutzung" }.to_owned()
            }
            _ => label.to_owned(),
        };
    }

    label.to_owned()
}

/// Resolves the exact usage meters governing a chat session based on provider, active model,
/// effort, and optional chat usage limit window.
pub fn resolve_session_usage(query: &SessionUsageQuery<'_>) -> SessionUsageSelection {
    let show_used = matches!(query.provider, "claude" | "kimi");
    if query.chat_mode == "image" && query.image_engine.is_some_and(|e| e.starts_with("ollama:")) {
        return SessionUsageSelection {
            relevant: Vec::new(),
            secondary: Vec::new(),
            active_used: None,
            primary_label: None,
            show_used,
        };
    }

    let raw_meters = match query.provider {
        "codex" => current_meters("codex", None, query.codex, query.now_millis),
        "kimi" => current_meters("kimi", query.cli, None, query.now_millis),
        "claude" => current_meters("claude", query.cli, None, query.now_millis),
        "antigravity" => current_meters("antigravity", query.cli, None, query.now_millis),
        _ => Vec::new(),
    };

    if raw_meters.is_empty() {
        return SessionUsageSelection {
            relevant: Vec::new(),
            secondary: Vec::new(),
            active_used: None,
            primary_label: None,
            show_used,
        };
    }

    let (model_matched, mut secondary) = match query.provider {
        "claude" => resolve_claude_meters(raw_meters, query.model_id, query.model_label),
        "antigravity" => resolve_antigravity_meters(raw_meters, query),
        _ => (raw_meters, Vec::new()),
    };

    let relevant = if let Some(limit) = query.limit
        && limit.window != "any"
    {
        let mut matched = Vec::new();
        for meter in model_matched {
            if matches_limit_window(limit, &meter) {
                matched.push(meter);
            } else {
                secondary.push(meter);
            }
        }
        matched
    } else {
        model_matched
    };

    let mut active_used: Option<f64> = None;
    let mut primary_label: Option<String> = None;
    for meter in &relevant {
        if meter.expired || !meter.used.is_finite() {
            continue;
        }
        if active_used.is_none_or(|cur| meter.used > cur) {
            active_used = Some(meter.used);
            primary_label = Some(meter.label.clone());
        }
    }

    SessionUsageSelection {
        relevant,
        secondary,
        active_used,
        primary_label,
        show_used,
    }
}

pub fn quota_meters(provider: &str, meters: &[UsageMeter]) -> Vec<UsageMeter> {
    if provider == "kimi" {
        return meters
            .iter()
            .filter(|m| {
                let label = m.label.to_lowercase();
                if label.contains("context") {
                    return false;
                }
                label.contains("limit")
                    || label.contains("5h")
                    || label.contains("7d")
                    || label.contains("week")
                    || label.contains("month")
                    || label.contains("woche")
                    || label.contains("monat")
            })
            .cloned()
            .collect();
    }
    if provider != "claude" {
        return meters.to_vec();
    }
    meters
        .iter()
        .filter(|meter| {
            let label = match meter.group.as_deref() {
                Some(group) if !group.is_empty() => format!("{group} {}", meter.label),
                _ => meter.label.clone(),
            };
            classify_claude_meter(&label, meter.reset.as_deref()).is_some()
        })
        .cloned()
        .collect()
}

pub fn current_meters(
    provider: &str,
    cli: Option<&CliUsage>,
    codex: Option<&CodexLimits>,
    now_millis: u64,
) -> Vec<ActiveMeter> {
    if provider == "codex" {
        let Some(lim) = codex else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for win in [lim.primary.as_ref(), lim.secondary.as_ref()]
            .into_iter()
            .flatten()
        {
            let weekly = win.window_minutes >= 1440;
            let label = if weekly {
                "Wochenlimit".to_owned()
            } else {
                format!("{} h", (win.window_minutes + 30) / 60)
            };
            let expired = win.resets_at.saturating_mul(1000) <= now_millis;
            let reset = if expired {
                Some("Fenster abgelaufen".to_owned())
            } else {
                Some(format!(
                    "Zurücksetzung in {}",
                    format_until_reset(win.resets_at, now_millis)
                ))
            };
            out.push(ActiveMeter {
                label,
                used: win.used_percent.clamp(0.0, 100.0),
                reset,
                expired,
                long_term: weekly,
            });
        }
        return out;
    }

    if !matches!(provider, "claude" | "antigravity" | "kimi") {
        return Vec::new();
    }
    let Some(res) = cli.filter(|c| c.ok) else {
        return Vec::new();
    };
    quota_meters(provider, &res.meters)
        .into_iter()
        .map(|m| meter_to_active(provider, m))
        .collect()
}

pub fn merge_known_meters(mut next: CliUsage, prev: Option<&CliUsage>) -> CliUsage {
    if !next.ok || !next.partial {
        return next;
    }
    let Some(prev) = prev.filter(|p| p.ok && !p.meters.is_empty()) else {
        return next;
    };
    let existing: HashSet<String> = next
        .meters
        .iter()
        .map(|m| {
            format!(
                "{}|{}",
                m.group.as_deref().unwrap_or(""),
                m.label.to_lowercase()
            )
        })
        .collect();
    for m in &prev.meters {
        let key = format!(
            "{}|{}",
            m.group.as_deref().unwrap_or(""),
            m.label.to_lowercase()
        );
        if !existing.contains(&key) {
            next.meters.push(m.clone());
        }
    }
    next
}

// Mirrors src/lib/cliUsage.ts::parseMeters on cleaned TUI screen text.
