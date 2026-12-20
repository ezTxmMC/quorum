use crate::state::catalog::PROVIDER_ORDER;
use crate::state::models::{ChatSession, MessageUsage, PersistedData, UsageReport};
use std::collections::{HashMap, HashSet};
use std::process::Command;
use std::sync::OnceLock;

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

pub fn session_chat_tokens(session: &ChatSession) -> u64 {
    let mut prev_by_provider: HashMap<&str, (u64, u64)> = HashMap::new();
    let mut total = 0_u64;
    for msg in &session.messages {
        let Some(usage) = msg.usage.as_ref() else {
            continue;
        };
        let provider = msg.provider.as_deref().unwrap_or(session.provider.as_str());
        let raw_in = usage.input_tokens.unwrap_or(0);
        let raw_out = usage.output_tokens.unwrap_or(0);
        if matches!(provider, "codex" | "antigravity") {
            let prev = prev_by_provider.get(provider).copied();
            total += positive_delta_u64(raw_in, prev.map(|p| p.0))
                + positive_delta_u64(raw_out, prev.map(|p| p.1));
            prev_by_provider.insert(provider, (raw_in, raw_out));
        } else {
            total += raw_in + raw_out;
        }
    }
    total
}
