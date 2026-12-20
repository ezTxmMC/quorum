use crate::state::backend::Backend;
use crate::state::catalog::PROVIDER_ORDER;
use crate::state::models::{
    CliUsage, CodexLimits, MessageUsage, PersistedData, UsageMeter, UsageReport,
};
use crate::state::store::now_ms;
use crate::ui::ansi::AnsiTerminalBuffer;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::process::Command;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsageRange {
    Month,
    ThreeMonths,
    SixMonths,
    All,
}

#[derive(Clone, Debug)]
pub struct UsageEntry {
    pub provider: String,
    pub timestamp: u64,
    pub fresh_input: u64,
    pub cached_input: u64,
    pub output: u64,
    pub cost: f64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ProviderUsageSummary {
    pub msgs: u64,
    pub fresh_input: u64,
    pub cached_input: u64,
    pub output: u64,
    pub cost: f64,
}

#[derive(Clone, Debug)]
pub struct DailyProviderUsage {
    pub date: String,
    pub by_provider: HashMap<&'static str, u64>,
    pub total: u64,
}

#[derive(Clone, Debug)]
pub struct ActiveMeter {
    pub label: String,
    pub used: f64,
    pub reset: Option<String>,
    pub expired: bool,
}

#[derive(Clone, Copy)]
struct Price {
    input: f64,
    output: f64,
    cache: f64,
}

#[derive(Clone, Copy, Default)]
struct PrevSnapshot {
    input: u64,
    output: u64,
    cached: u64,
    cost: f64,
}

pub fn fmt_compact_tokens(n: u64) -> String {
    if n >= 1_000_000_000 {
        return format!("{:.2}B", n as f64 / 1e9);
    }
    if n >= 1_000_000 {
        return format!("{:.1}M", n as f64 / 1e6);
    }
    if n >= 1_000 {
        return format!("{:.1}k", n as f64 / 1e3);
    }
    n.to_string()
}

pub fn fmt_usd(usd: f64) -> String {
    if usd >= 1.0 {
        return format!("${usd:.2}");
    }
    if usd >= 0.01 {
        return format!("${usd:.3}");
    }
    format!("${usd:.4}")
}

pub fn format_until_reset(resets_at_secs: u64, now_millis: u64) -> String {
    let target_ms = resets_at_secs.saturating_mul(1000);
    if target_ms <= now_millis {
        return "0 min".to_owned();
    }
    let minutes = (target_ms - now_millis + 30_000) / 60_000;
    if minutes >= 1440 {
        return format!("{} d {} h", minutes / 1440, (minutes % 1440) / 60);
    }
    if minutes >= 60 {
        return format!("{} h {} min", minutes / 60, minutes % 60);
    }
    format!("{minutes} min")
}

pub fn format_time_hm(ts_ms: u64) -> String {
    let local_secs = (ts_ms / 1000) as i64 + local_utc_offset_secs();
    let day_secs = local_secs.rem_euclid(86_400);
    let hour = day_secs / 3600;
    let minute = (day_secs % 3600) / 60;
    format!("{hour:02}:{minute:02}")
}

pub fn format_date_time(ts_ms: u64) -> String {
    let (year, month, day) = local_ymd(ts_ms);
    format!("{day:02}.{month:02}.{year} {}", format_time_hm(ts_ms))
}

pub fn format_month_label_lang(month_key: &str, en: bool) -> String {
    let Some((y_str, m_str)) = month_key.split_once('-') else {
        return month_key.to_owned();
    };
    let Ok(month) = m_str.parse::<u32>() else {
        return month_key.to_owned();
    };
    let name = match (month, en) {
        (1, true) => "January",
        (2, true) => "February",
        (3, true) => "March",
        (4, true) => "April",
        (5, true) => "May",
        (6, true) => "June",
        (7, true) => "July",
        (8, true) => "August",
        (9, true) => "September",
        (10, true) => "October",
        (11, true) => "November",
        (12, true) => "December",
        (1, false) => "Januar",
        (2, false) => "Februar",
        (3, false) => "März",
        (4, false) => "April",
        (5, false) => "Mai",
        (6, false) => "Juni",
        (7, false) => "Juli",
        (8, false) => "August",
        (9, false) => "September",
        (10, false) => "Oktober",
        (11, false) => "November",
        (12, false) => "Dezember",
        _ => return month_key.to_owned(),
    };
    format!("{name} {y_str}")
}

pub fn local_midnight_ms(ts_ms: u64) -> u64 {
    let offset = local_utc_offset_secs();
    let local_secs = (ts_ms / 1000) as i64 + offset;
    let midnight_local = local_secs.div_euclid(86_400) * 86_400;
    let midnight_utc = midnight_local - offset;
    midnight_utc.max(0) as u64 * 1000
}

pub fn local_day_key(ts_ms: u64) -> String {
    let (year, month, day) = local_ymd(ts_ms);
    format!("{year:04}-{month:02}-{day:02}")
}

pub fn local_month_key(ts_ms: u64) -> String {
    let (year, month, _) = local_ymd(ts_ms);
    format!("{year:04}-{month:02}")
}

pub fn prime_local_utc_offset() {
    let _ = local_utc_offset_secs();
}

fn local_utc_offset_secs() -> i64 {
    static OFFSET: OnceLock<i64> = OnceLock::new();
    *OFFSET.get_or_init(|| {
        #[cfg(windows)]
        {
            let Ok(out) = Command::new("powershell")
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-Command",
                    "[int][TimeZoneInfo]::Local.GetUtcOffset([DateTimeOffset]::Now).TotalSeconds",
                ])
                .output()
            else {
                return 0;
            };
            return String::from_utf8_lossy(&out.stdout)
                .trim()
                .parse::<i64>()
                .unwrap_or(0);
        }
        #[cfg(not(windows))]
        {
            let Ok(out) = Command::new("date").arg("+%z").output() else {
                return 0;
            };
            let s = String::from_utf8_lossy(&out.stdout);
            let trimmed = s.trim();
            if trimmed.len() != 5 {
                return 0;
            }
            let sign = match trimmed.as_bytes()[0] {
                b'-' => -1_i64,
                b'+' => 1_i64,
                _ => return 0,
            };
            let Ok(hours) = trimmed[1..3].parse::<i64>() else {
                return 0;
            };
            let Ok(mins) = trimmed[3..5].parse::<i64>() else {
                return 0;
            };
            sign * (hours * 3600 + mins * 60)
        }
    })
}

fn local_ymd(ts_ms: u64) -> (i64, u32, u32) {
    let local_secs = (ts_ms / 1000) as i64 + local_utc_offset_secs();
    let z = local_secs.div_euclid(86_400) + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    if month <= 2 {
        year += 1;
    }
    (year, month, day)
}

fn price_for_model(model: Option<&str>, provider: &str) -> Option<Price> {
    if matches!(provider, "ollama" | "local") {
        return None;
    }
    let default_model = match provider {
        "claude" => Some("sonnet"),
        "codex" => Some("gpt-5"),
        "antigravity" => Some("gemini-pro"),
        "kimi" => Some("kimi-k3.1-pro"),
        _ => None,
    };
    for candidate in [model, default_model].into_iter().flatten() {
        let lower = candidate.to_ascii_lowercase();
        if let Some(price) = match_price(&lower) {
            return Some(price);
        }
    }
    None
}

fn match_price(m: &str) -> Option<Price> {
    let p = |input: f64, output: f64, cache: f64| Price {
        input,
        output,
        cache,
    };
    if m == "fable" || m.contains("fable-5-2") || m.contains("fable-5.2") {
        return Some(p(8.0, 40.0, 0.2));
    }
    if m.contains("fable-5-1") || m.contains("fable-5.1") {
        return Some(p(10.0, 50.0, 0.25));
    }
    if m.contains("fable") {
        return Some(p(10.0, 50.0, 1.0));
    }
    if m.contains("opus-5-5") || m.contains("opus-5.5") {
        return Some(p(4.0, 20.0, 0.2));
    }
    if m.contains("opus-4-0")
        || m.contains("opus-4-1")
        || m.contains("opus-4-2")
        || m.contains("opus-4-3")
        || m.contains("opus-4-4")
        || m.contains("claude-3-opus")
        || m.ends_with("claude-opus-4")
    {
        return Some(p(15.0, 75.0, 1.5));
    }
    if m.contains("opus") {
        return Some(p(5.0, 25.0, 0.5));
    }
    if m.contains("sonnet-5-5") || m.contains("sonnet-5.5") {
        return Some(p(2.0, 10.0, 0.1));
    }
    if m.contains("sonnet-5") {
        return Some(p(2.0, 10.0, 0.2));
    }
    if m.contains("sonnet") {
        return Some(p(3.0, 15.0, 0.3));
    }
    if m.contains("haiku-5-5") || m.contains("haiku-5.5") {
        return Some(p(0.1, 0.5, 0.01));
    }
    if m.contains("haiku-3-5") || m.contains("haiku-3.5") {
        return Some(p(0.8, 4.0, 0.08));
    }
    if m.contains("haiku") {
        return Some(p(1.0, 5.0, 0.1));
    }
    if m.contains("gpt-6") || m.contains("gpt6") {
        return Some(p(2.0, 16.0, 0.2));
    }
    if m.contains("nano") {
        return Some(p(0.05, 0.4, 0.005));
    }
    if m.contains("gpt-5") && m.contains("mini") || m.contains("codex-mini") {
        return Some(p(0.25, 2.0, 0.025));
    }
    if m.contains("gpt-5.2")
        || m.contains("gpt-5.3")
        || m.contains("gpt-5.4")
        || m.contains("gpt-5.5")
    {
        return Some(p(1.75, 14.0, 0.175));
    }
    if m.contains("gpt-5") || m.contains("codex") {
        return Some(p(1.25, 10.0, 0.125));
    }
    if m.contains("o4-mini") {
        return Some(p(1.1, 4.4, 0.275));
    }
    if m == "o3" || m.contains("o3-") {
        return Some(p(2.0, 8.0, 0.5));
    }
    if m.contains("gpt-4.1") {
        return Some(p(2.0, 8.0, 0.5));
    }
    if m.contains("gpt-4o") {
        return Some(p(2.5, 10.0, 1.25));
    }
    if m.contains("gemini") && m.contains("flash-lite") {
        return Some(p(0.1, 0.4, 0.01));
    }
    if m.contains("gemini") && m.contains("flash") {
        return Some(p(0.3, 2.5, 0.03));
    }
    if m.contains("gemini-3") || m.contains("gemini-4") {
        return Some(p(2.0, 12.0, 0.2));
    }
    if m.contains("gemini") {
        return Some(p(1.25, 10.0, 0.125));
    }
    if m.contains("kimi") && m.contains("k3.1") {
        return Some(p(2.0, 10.0, 0.2));
    }
    if m.contains("kimi") {
        return Some(p(3.0, 15.0, 0.3));
    }
    None
}

pub fn api_cost_usd(usage: &MessageUsage, model: Option<&str>, provider: &str) -> f64 {
    if matches!(provider, "ollama" | "local") {
        return 0.0;
    }
    if let Some(reported) = usage.cost_usd
        && reported > 0.0
    {
        return reported;
    }
    let input = usage.input_tokens.unwrap_or(0);
    let output = usage.output_tokens.unwrap_or(0);
    let raw_cached = usage.cached_tokens.unwrap_or(0);
    if input == 0 && output == 0 && raw_cached == 0 {
        return 0.0;
    }
    let Some(price) = price_for_model(model, provider) else {
        return 0.0;
    };
    let separate_cache = provider == "antigravity" || raw_cached > input;
    let cached = if separate_cache {
        raw_cached
    } else {
        raw_cached.min(input)
    };
    let fresh = if separate_cache {
        input
    } else {
        input.saturating_sub(cached)
    };
    (fresh as f64 * price.input + cached as f64 * price.cache + output as f64 * price.output) / 1e6
}

fn positive_delta_u64(current: u64, previous: Option<u64>) -> u64 {
    match previous {
        Some(prev) if current >= prev => current - prev,
        _ => current,
    }
}

fn positive_delta_f64(current: f64, previous: Option<f64>) -> f64 {
    match previous {
        Some(prev) if current >= prev => current - prev,
        _ => current,
    }
}

pub fn extract_usage_entries(data: &PersistedData) -> Vec<UsageEntry> {
    let mut entries = Vec::new();
    for session in &data.sessions {
        let mut prev_by_provider: HashMap<String, PrevSnapshot> = HashMap::new();
        for msg in &session.messages {
            if msg.role != "assistant" {
                continue;
            }
            let Some(provider) = msg.provider.as_deref() else {
                continue;
            };
            let Some(usage) = msg.usage.as_ref() else {
                continue;
            };
            let prev = prev_by_provider.get(provider).copied();
            let raw_input = usage.input_tokens.unwrap_or(0);
            let raw_output = usage.output_tokens.unwrap_or(0);
            let raw_cached = usage.cached_tokens.unwrap_or(0);
            let raw_cost = usage.cost_usd.unwrap_or(0.0);

            let cum_tokens = matches!(provider, "codex" | "antigravity");
            let cum_cost = matches!(provider, "claude" | "codex" | "antigravity");

            let delta_in = if cum_tokens {
                positive_delta_u64(raw_input, prev.map(|p| p.input))
            } else {
                raw_input
            };
            let delta_out = if cum_tokens {
                positive_delta_u64(raw_output, prev.map(|p| p.output))
            } else {
                raw_output
            };
            let delta_cached = if cum_tokens {
                positive_delta_u64(raw_cached, prev.map(|p| p.cached))
            } else {
                raw_cached
            };
            let delta_cost = if raw_cost > 0.0 {
                Some(if cum_cost {
                    positive_delta_f64(raw_cost, prev.map(|p| p.cost))
                } else {
                    raw_cost
                })
            } else {
                None
            };

            let separate_cache = provider == "antigravity" || delta_cached > delta_in;
            let cached_input = if separate_cache {
                delta_cached
            } else {
                delta_cached.min(delta_in)
            };
            let fresh_input = if separate_cache {
                delta_in
            } else {
                delta_in.saturating_sub(cached_input)
            };

            let effective_usage = MessageUsage {
                input_tokens: Some(if separate_cache {
                    fresh_input
                } else {
                    fresh_input + cached_input
                }),
                output_tokens: Some(delta_out),
                cached_tokens: Some(cached_input),
                cost_usd: delta_cost,
                ..Default::default()
            };
            let model = msg.model.as_deref().or(session.options.model.as_deref());
            let cost = api_cost_usd(&effective_usage, model, provider);
            let timestamp = if msg.created_at > 0 {
                msg.created_at
            } else if session.updated_at > 0 {
                session.updated_at
            } else {
                session.created_at
            };

            prev_by_provider.insert(
                provider.to_owned(),
                PrevSnapshot {
                    input: raw_input,
                    output: raw_output,
                    cached: raw_cached,
                    cost: raw_cost,
                },
            );
            entries.push(UsageEntry {
                provider: provider.to_owned(),
                timestamp,
                fresh_input,
                cached_input,
                output: delta_out,
                cost,
            });
        }
    }
    // Also include historical multiRuns turns (matches 0f74578:shared/usage-stats.ts).
    for run in &data.multi_runs {
        let run_ts = run["updatedAt"]
            .as_u64()
            .or_else(|| run["createdAt"].as_u64())
            .unwrap_or(0);
        let Some(turns) = run["turns"].as_array() else {
            continue;
        };
        for turn in turns {
            let Some(msg) = turn.get("message") else {
                continue;
            };
            let Ok(parsed_msg) =
                serde_json::from_value::<crate::state::models::Message>(msg.clone())
            else {
                continue;
            };
            let Some(provider) = parsed_msg.provider.as_deref() else {
                continue;
            };
            let Some(usage) = parsed_msg.usage.as_ref() else {
                continue;
            };
            let raw_input = usage.input_tokens.unwrap_or(0);
            let raw_output = usage.output_tokens.unwrap_or(0);
            let raw_cached = usage.cached_tokens.unwrap_or(0);
            let separate_cache = provider == "antigravity" || raw_cached > raw_input;
            let cached_input = if separate_cache {
                raw_cached
            } else {
                raw_cached.min(raw_input)
            };
            let fresh_input = if separate_cache {
                raw_input
            } else {
                raw_input.saturating_sub(cached_input)
            };
            let cost = api_cost_usd(usage, parsed_msg.model.as_deref(), provider);
            let timestamp = if parsed_msg.created_at > 0 {
                parsed_msg.created_at
            } else {
                run_ts
            };
            entries.push(UsageEntry {
                provider: provider.to_owned(),
                timestamp,
                fresh_input,
                cached_input,
                output: raw_output,
                cost,
            });
        }
    }
    entries
}

pub fn aggregate_by_provider(
    entries: &[UsageEntry],
    month_filter: Option<&str>,
    since_ms: Option<u64>,
) -> HashMap<&'static str, ProviderUsageSummary> {
    let mut acc: HashMap<&'static str, ProviderUsageSummary> = PROVIDER_ORDER
        .iter()
        .map(|&p| (p, ProviderUsageSummary::default()))
        .collect();
    for entry in entries {
        if let Some(since) = since_ms
            && entry.timestamp < since
        {
            continue;
        }
        if let Some(month) = month_filter
            && local_month_key(entry.timestamp) != month
        {
            continue;
        }
        let Some(key) = PROVIDER_ORDER
            .iter()
            .copied()
            .find(|&p| p == entry.provider)
        else {
            continue;
        };
        if let Some(bucket) = acc.get_mut(key) {
            bucket.msgs += 1;
            bucket.fresh_input += entry.fresh_input;
            bucket.cached_input += entry.cached_input;
            bucket.output += entry.output;
            bucket.cost += entry.cost;
        }
    }
    acc
}

pub fn available_months(entries: &[UsageEntry], now_millis: u64) -> Vec<String> {
    let mut set: HashSet<String> = HashSet::new();
    set.insert(local_month_key(now_millis));
    for entry in entries {
        if entry.timestamp > 0 {
            set.insert(local_month_key(entry.timestamp));
        }
    }
    let mut list: Vec<String> = set.into_iter().collect();
    list.sort_by(|a, b| b.cmp(a));
    list
}

pub fn build_daily_series(
    entries: &[UsageEntry],
    report: Option<&UsageReport>,
    days_count: usize,
    now_millis: u64,
) -> Vec<DailyProviderUsage> {
    let mut day_keys: Vec<String> = Vec::with_capacity(days_count);
    let mut day_map: HashMap<String, HashMap<&'static str, u64>> = HashMap::new();
    for offset in (0..days_count).rev() {
        let ts = now_millis.saturating_sub((offset as u64) * 86_400_000);
        let key = local_day_key(ts);
        day_map.entry(key.clone()).or_insert_with(|| {
            day_keys.push(key);
            PROVIDER_ORDER.iter().map(|&p| (p, 0_u64)).collect()
        });
    }

    for entry in entries {
        let key = local_day_key(entry.timestamp);
        if let Some(row) = day_map.get_mut(&key)
            && let Some(&prov) = PROVIDER_ORDER.iter().find(|&&p| p == entry.provider)
        {
            *row.entry(prov).or_insert(0) += entry.fresh_input + entry.output;
        }
    }

    if let Some(rep) = report {
        for day in &rep.days {
            if let Some(row) = day_map.get_mut(&day.date) {
                let cli_claude = day.claude.input + day.claude.output;
                let cli_codex = day.codex.input.saturating_sub(day.codex.cached) + day.codex.output;
                let cli_kimi = day.kimi.input + day.kimi.output;
                if let Some(slot) = row.get_mut("claude") {
                    *slot = (*slot).max(cli_claude);
                }
                if let Some(slot) = row.get_mut("codex") {
                    *slot = (*slot).max(cli_codex);
                }
                if let Some(slot) = row.get_mut("kimi") {
                    *slot = (*slot).max(cli_kimi);
                }
            }
        }
    }

    day_keys
        .into_iter()
        .filter_map(|date| {
            let by_provider = day_map.remove(&date)?;
            let total = by_provider.values().sum();
            Some(DailyProviderUsage {
                date,
                by_provider,
                total,
            })
        })
        .collect()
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
            }
            .to_lowercase();
            if label.contains("24h")
                || label.contains("24 h")
                || label.contains("24 stunden")
                || label.contains("daily")
                || label.contains("täglich")
            {
                return false;
            }
            if label.contains("session") || label.contains("sitzung") {
                return true;
            }
            if !label.contains("week") && !label.contains("woche") {
                return false;
            }
            label.contains("fable")
                || (!label.contains("sonnet")
                    && !label.contains("opus")
                    && !label.contains("haiku"))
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
        .map(|m| {
            let label = match m.group.as_deref() {
                Some(g) if !g.is_empty() => format!("{g} · {}", m.label),
                _ => m.label.clone(),
            };
            let used = if provider == "antigravity" || m.kind == "remaining" {
                (100.0 - m.percent).clamp(0.0, 100.0)
            } else {
                m.percent.clamp(0.0, 100.0)
            };
            ActiveMeter {
                label,
                used,
                reset: m.reset,
                expired: false,
            }
        })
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
pub fn parse_cli_usage_meters(screen: &str) -> Vec<UsageMeter> {
    let lines: Vec<String> = screen.lines().map(clean_meter_line).collect();
    let mut out: Vec<UsageMeter> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut heading = String::new();

    for (i, line) in lines.iter().enumerate() {
        if line.is_empty() {
            continue;
        }
        if is_kimi_breakdown_line(line) {
            if let Some(prev) = out.last_mut() {
                prev.reset = Some(match &prev.reset {
                    Some(existing) if !existing.is_empty() => format!("{existing} · {line}"),
                    _ => line.clone(),
                });
            }
            continue;
        }
        let Some((pct_start, pct_end, percent)) = find_percent(line) else {
            if is_heading_line(line) {
                heading = title_case_heading(line);
            }
            continue;
        };

        let mut label = line[..pct_start]
            .trim_end_matches([':', '-', '–', '—', '·', ' '])
            .trim()
            .to_owned();
        let mut label_idx = i;
        let label_lower = label.to_lowercase();
        if label.is_empty()
            || label_lower.starts_with("used")
            || label_lower.starts_with("remaining")
            || label_lower.starts_with("left")
        {
            label.clear();
            let back_start = i.saturating_sub(4);
            for j in (back_start..i).rev() {
                let cand = &lines[j];
                if !cand.is_empty() && find_percent(cand).is_none() && !is_reset_line(cand) {
                    label = cand.clone();
                    label_idx = j;
                    break;
                }
            }
        }

        let mut reset: Option<String> = None;
        let search_end = (i + 2).min(lines.len().saturating_sub(1));
        for (offset, cand) in lines[label_idx..=search_end].iter().enumerate() {
            let line_idx = label_idx + offset;
            if line_idx > i && find_percent(cand).is_some() {
                break;
            }
            if let Some(found) = extract_reset_phrase(cand) {
                reset = Some(found);
                break;
            }
        }

        let rest = &line[pct_end..];
        let combined = format!("{label} {rest}").to_lowercase();
        let kind = if combined.contains("remaining")
            || combined.contains("left")
            || combined.contains("verbleib")
        {
            "remaining"
        } else {
            "used"
        };

        let key = format!("{heading}|{label}|{percent:.1}");
        if seen.contains(&key) {
            continue;
        }
        seen.insert(key);
        out.push(UsageMeter {
            label: if label.is_empty() {
                "–".to_owned()
            } else {
                label
            },
            percent,
            reset,
            group: if heading.is_empty() {
                None
            } else {
                Some(heading.clone())
            },
            kind: kind.to_owned(),
        });
    }
    out
}

fn is_kimi_breakdown_line(line: &str) -> bool {
    let lower = line.to_lowercase();
    lower.starts_with("kimi ") && lower.contains("code ") && lower.contains('%')
}

fn clean_meter_line(raw: &str) -> String {
    let mut cleaned = String::with_capacity(raw.len());
    let mut prev_space = true;
    for ch in raw.chars() {
        let strip = matches!(
            ch,
            '█' | '▌'
                | '▍'
                | '▎'
                | '▏'
                | '▉'
                | '▊'
                | '▋'
                | '░'
                | '▒'
                | '▓'
                | '■'
                | '□'
                | '●'
                | '○'
                | '◔'
                | '◑'
                | '◕'
                | '◐'
                | '◒'
                | '◓'
                | '│'
                | '┃'
                | '┆'
                | '╎'
                | '╭'
                | '╮'
                | '╰'
                | '╯'
                | '─'
                | '['
                | ']'
        );
        if strip || ch.is_whitespace() {
            if !prev_space {
                cleaned.push(' ');
                prev_space = true;
            }
        } else {
            cleaned.push(ch);
            prev_space = false;
        }
    }
    cleaned.trim().to_owned()
}

fn find_percent(line: &str) -> Option<(usize, usize, f64)> {
    let bytes = line.as_bytes();
    for (idx, &b) in bytes.iter().enumerate() {
        if b != b'%' {
            continue;
        }
        let mut end = idx;
        while end > 0 && bytes[end - 1].is_ascii_whitespace() {
            end -= 1;
        }
        let mut start = end;
        let mut seen_dot = false;
        while start > 0 {
            let prev = bytes[start - 1];
            if prev.is_ascii_digit() {
                start -= 1;
            } else if (prev == b'.' || prev == b',') && !seen_dot && start < end {
                seen_dot = true;
                start -= 1;
            } else {
                break;
            }
        }
        if start == end {
            continue;
        }
        let num_str = line[start..end].replace(',', ".");
        if let Ok(val) = num_str.parse::<f64>()
            && val <= 100.0
        {
            return Some((start, idx + 1, val.min(100.0)));
        }
    }
    None
}

fn is_heading_line(line: &str) -> bool {
    let len = line.chars().count();
    if !(3..40).contains(&len) {
        return false;
    }
    let upper_count = line.chars().filter(|c| c.is_uppercase()).count();
    upper_count >= 3 && line == line.to_uppercase()
}

fn title_case_heading(line: &str) -> String {
    line.split_whitespace()
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first, chars.as_str().to_lowercase()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn is_reset_line(line: &str) -> bool {
    let lower = line.to_lowercase();
    lower.contains("reset")
        || lower.contains("resit")
        || lower.contains("refresh")
        || lower.contains("quota available")
        || lower.contains("zurückgesetzt")
}

fn extract_reset_phrase(line: &str) -> Option<String> {
    let lower = line.to_lowercase();
    for needle in ["resets", "reset", "refreshes", "refresh", "quota available"] {
        if let Some(pos) = lower.find(needle) {
            let slice = &line[pos..];
            let trimmed = match slice.find('%') {
                Some(pct_idx) => {
                    let before = slice[..pct_idx].trim_end();
                    before
                        .trim_end_matches(|c: char| c.is_ascii_digit() || c == '.' || c == ',')
                        .trim()
                }
                None => slice.trim(),
            };
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

fn is_loading_screen(text: &str) -> bool {
    let lower = text.to_lowercase();
    lower.contains("refreshing usage")
        || lower.contains("scanning local sessions")
        || lower.contains("loading")
}

fn extract_partial_throttle(text: &str) -> (bool, Option<String>) {
    let lower = text.to_lowercase();
    let Some(pos) = lower.find("per-model breakdown unavailable") else {
        return (false, None);
    };
    let tail = &text[pos..];
    let line = tail.lines().next().unwrap_or("");
    let line_lower = line.to_lowercase();
    let until = line_lower.find("rate limited until ").map(|idx| {
        let rest = &line[idx + "rate limited until ".len()..];
        rest.split(')').next().unwrap_or(rest).trim().to_owned()
    });
    (true, until.filter(|s| !s.is_empty()))
}

fn has_more_pages(text: &str) -> bool {
    let lower = text.to_lowercase();
    let Some(of_pos) = lower.find(" of ") else {
        return false;
    };
    let after = &lower[of_pos + 4..];
    let Some(lines_pos) = after.find(" line") else {
        return false;
    };
    let Ok(total) = after[..lines_pos].trim().parse::<usize>() else {
        return false;
    };
    let before = &lower[..of_pos];
    let Some(open) = before.rfind('(') else {
        return false;
    };
    let range = &before[open + 1..];
    let parts: Vec<&str> = range.split(['–', '-']).collect();
    if parts.len() != 2 {
        return false;
    }
    let Ok(end) = parts[1].trim().parse::<usize>() else {
        return false;
    };
    end < total
}

// Drives an invisible PTY over term:create/term:write/term:kill and parses /usage screen output.
pub fn run_cli_usage_probe_blocking(
    backend: Arc<Backend>,
    probe_id: String,
    provider: String,
    cwd: String,
    buffer: Arc<Mutex<AnsiTerminalBuffer>>,
) -> CliUsage {
    let fail = |error: &str, raw: String| CliUsage {
        provider: provider.clone(),
        ok: false,
        meters: Vec::new(),
        raw,
        error: Some(error.to_owned()),
        at: now_ms(),
        partial: false,
        partial_until: None,
    };

    let created = backend.call(
        "term:create",
        &[
            Value::String(probe_id.clone()),
            Value::String(cwd),
            json!(120),
            json!(45),
            Value::String(provider.clone()),
            Value::Null,
        ],
    );
    let Ok(val) = created else {
        return fail("PTY konnte nicht gestartet werden.", String::new());
    };
    if val["mode"].as_str() == Some("missing") {
        return fail("CLI nicht gefunden.", String::new());
    }

    let read_screen = || -> String { buffer.lock().map(|b| b.screen_text()).unwrap_or_default() };

    // 1. Wait up to 15s for CLI prompt, auto-accepting trust / welcome prompts.
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(15) {
        std::thread::sleep(Duration::from_millis(160));
        let screen = read_screen();
        let lower = screen.to_lowercase();
        if lower.contains("trust this folder")
            || lower.contains("safety check")
            || lower.contains("no, exit")
        {
            let _ = backend.call(
                "term:write",
                &[
                    Value::String(probe_id.clone()),
                    Value::String("\x1b[B\r".to_owned()),
                ],
            );
            std::thread::sleep(Duration::from_millis(450));
            continue;
        }
        if lower.contains("press enter to continue") {
            let _ = backend.call(
                "term:write",
                &[
                    Value::String(probe_id.clone()),
                    Value::String("\r".to_owned()),
                ],
            );
            std::thread::sleep(Duration::from_millis(300));
            continue;
        }
        if provider == "kimi" {
            if lower.contains("welcome to kimi code")
                || lower.contains("send /help")
                || lower.contains("context:")
            {
                break;
            }
            continue;
        }
        if screen.contains('❯')
            || screen.contains('>')
            || lower.contains("shortcuts")
            || lower.contains("models & quota")
        {
            break;
        }
    }

    std::thread::sleep(Duration::from_millis(260));
    let steps: &[&[&str]] = match provider.as_str() {
        "claude" => &[&["\x1b", "/usage\r"]],
        "kimi" => &[&["\x1b", "/usage", "\r"]],
        _ => &[&["\x1b", "/usage\r"], &["\x1b", "/status\r"]],
    };

    for step in steps {
        for keys in *step {
            let _ = backend.call(
                "term:write",
                &[
                    Value::String(probe_id.clone()),
                    Value::String((*keys).to_owned()),
                ],
            );
            std::thread::sleep(Duration::from_millis(280));
        }

        let query_start = Instant::now();
        let mut meters = Vec::new();
        let mut text = String::new();
        while query_start.elapsed() < Duration::from_secs(9) {
            std::thread::sleep(Duration::from_millis(200));
            text = read_screen();
            let parsed = parse_cli_usage_meters(&text);
            if !quota_meters(&provider, &parsed).is_empty() {
                meters = parsed;
                break;
            }
        }

        if meters.is_empty() {
            continue;
        }

        // Let progressive breakdown finish loading before snapshotting.
        let settle_start = Instant::now();
        let mut stable = 0_u8;
        while settle_start.elapsed() < Duration::from_secs(7) && stable < 3 {
            std::thread::sleep(Duration::from_millis(280));
            let next_text = read_screen();
            let next_meters = parse_cli_usage_meters(&next_text);
            let loading = is_loading_screen(&next_text);
            let prev_q = quota_meters(&provider, &meters).len();
            let next_q = quota_meters(&provider, &next_meters).len();
            if !loading && next_q == prev_q {
                stable += 1;
            } else {
                stable = 0;
            }
            text = next_text;
            if next_q > 0 {
                meters = next_meters;
            }
        }

        let (partial, partial_until) = extract_partial_throttle(&text);
        let mut seen: HashSet<String> = meters
            .iter()
            .map(|m| {
                format!(
                    "{}|{}|{:.1}",
                    m.group.as_deref().unwrap_or(""),
                    m.label,
                    m.percent
                )
            })
            .collect();

        for _ in 0..8 {
            if !has_more_pages(&text) {
                break;
            }
            let _ = backend.call(
                "term:write",
                &[
                    Value::String(probe_id.clone()),
                    Value::String("\x1b[6~".to_owned()),
                ],
            );
            std::thread::sleep(Duration::from_millis(380));
            text = read_screen();
            for m in parse_cli_usage_meters(&text) {
                let k = format!(
                    "{}|{}|{:.1}",
                    m.group.as_deref().unwrap_or(""),
                    m.label,
                    m.percent
                );
                if seen.insert(k) {
                    meters.push(m);
                }
            }
        }

        let _ = backend.call("term:kill", &[Value::String(probe_id)]);
        let raw = text
            .lines()
            .map(str::trim_end)
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        return CliUsage {
            provider,
            ok: true,
            meters,
            raw,
            error: None,
            at: now_ms(),
            partial,
            partial_until,
        };
    }

    let final_raw = read_screen()
        .lines()
        .map(str::trim_end)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    let _ = backend.call("term:kill", &[Value::String(probe_id)]);
    fail("Keine Prozentwerte in der Ausgabe gefunden.", final_raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cli_usage_meters_and_filters_claude_daily_stats() {
        let screen = "\
Current session
[████░░░░░░] 34% used
Resets 15:00
Current week (all models)
[██████░░░░] 62% used
Resets Monday
Current week (Sonnet only)
[██░░░░░░░░] 20% used
Last 24 hours
18% used
";
        let all = parse_cli_usage_meters(screen);
        assert_eq!(all.len(), 4);
        assert_eq!(all[0].label, "Current session");
        assert!((all[0].percent - 34.0).abs() < 0.01);
        assert_eq!(all[0].reset.as_deref(), Some("Resets 15:00"));

        let filtered = quota_meters("claude", &all);
        let labels: Vec<&str> = filtered.iter().map(|m| m.label.as_str()).collect();
        assert_eq!(labels, vec!["Current session", "Current week (all models)"]);
    }

    #[test]
    fn computes_codex_meters_and_theoretical_api_cost() {
        let codex = CodexLimits {
            plan: Some("pro".to_owned()),
            primary: Some(crate::state::models::RateWindow {
                used_percent: 25.0,
                window_minutes: 300,
                resets_at: 2_000_000_000,
            }),
            secondary: Some(crate::state::models::RateWindow {
                used_percent: 40.0,
                window_minutes: 10_080,
                resets_at: 2_000_100_000,
            }),
            credits: None,
            at: 1_700_000_000_000,
        };
        let meters = current_meters("codex", None, Some(&codex), 1_700_000_000_000);
        assert_eq!(meters.len(), 2);
        assert_eq!(meters[0].label, "5 h");
        assert_eq!(meters[1].label, "Wochenlimit");

        let cost = api_cost_usd(
            &MessageUsage {
                input_tokens: Some(1_000_000),
                output_tokens: Some(100_000),
                cached_tokens: Some(0),
                cost_usd: None,
                ..Default::default()
            },
            Some("claude-sonnet-5-5"),
            "claude",
        );
        assert!((cost - 3.0).abs() < 0.001);
    }

    #[test]
    fn parses_kimi_plan_usage_filters_context_and_attaches_breakdown() {
        let screen = "\
╭ Usage ─────────────────────────────────────────────────────────────────╮
│ Session usage                                                          │
│   No token usage recorded yet.                                         │
│                                                                        │
│ Context window                                                         │
│   ░░░░░░░░░░░░░░░░░░░░      0%  (0 / 256k)                             │
│                                                                        │
│ Plan usage                                                             │
│   5h limit       ░░░░░░░░░░░░░░░░░░░░  0% used   resets in 1h 34m      │
│   Monthly limit  ███████████░░░░░░░░░  54% used  resets in 23d 15h 49m │
│                  kimi 29% · code 26%                                   │
╰────────────────────────────────────────────────────────────────────────╯
context: 0% (0/256k)
";
        let all = parse_cli_usage_meters(screen);
        let filtered = quota_meters("kimi", &all);
        assert_eq!(filtered.len(), 2);
        assert_eq!(filtered[0].label, "5h limit");
        assert!((filtered[0].percent - 0.0).abs() < 0.01);
        assert_eq!(filtered[0].reset.as_deref(), Some("resets in 1h 34m"));
        assert_eq!(filtered[1].label, "Monthly limit");
        assert!((filtered[1].percent - 54.0).abs() < 0.01);
        assert_eq!(
            filtered[1].reset.as_deref(),
            Some("resets in 23d 15h 49m · kimi 29% · code 26%")
        );

        let cli = CliUsage {
            provider: "kimi".to_owned(),
            ok: true,
            meters: all,
            raw: String::new(),
            error: None,
            at: 1_700_000_000_000,
            partial: false,
            partial_until: None,
        };
        let active = current_meters("kimi", Some(&cli), None, 1_700_000_000_000);
        assert_eq!(active.len(), 2);
        assert!((active[1].used - 54.0).abs() < 0.01);
    }
}
