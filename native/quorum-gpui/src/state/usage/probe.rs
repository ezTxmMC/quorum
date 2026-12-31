use super::quota::{is_long_term_window, quota_meters};
use crate::state::backend::Backend;
use crate::state::models::{CliUsage, UsageMeter};
use crate::state::store::now_ms;
use crate::ui::ansi::AnsiTerminalBuffer;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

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

fn extract_antigravity_bucket_reset(bucket: &Value) -> Option<String> {
    if let Some(desc) = bucket["description"].as_str() {
        let lower = desc.to_ascii_lowercase();
        if let Some(pos) = lower.find("refresh in ") {
            let tail = desc[pos + "refresh in ".len()..]
                .trim()
                .trim_end_matches('.');
            if !tail.is_empty() {
                return Some(format!("Refreshes in {tail}"));
            }
        }
        if let Some(phrase) = extract_reset_phrase(desc) {
            return Some(phrase);
        }
    }
    bucket["reset_time"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|rt| format!("Resets {rt}"))
}

pub fn parse_antigravity_usage_json(stdout: &str) -> Option<(Vec<UsageMeter>, String)> {
    let start = stdout.find('{')?;
    let val: Value = serde_json::from_str(&stdout[start..]).ok()?;
    let groups = val["command"]["data"]["groups"].as_array()?;
    let mut meters = Vec::new();

    for group in groups {
        let group_name = group["name"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        let Some(buckets) = group["buckets"].as_array() else {
            continue;
        };
        let mut group_meters: Vec<(bool, UsageMeter)> = Vec::new();
        for bucket in buckets {
            let Some(frac) = bucket["remaining_fraction"].as_f64() else {
                continue;
            };
            if !frac.is_finite() {
                continue;
            }
            let window = bucket["window"].as_str().unwrap_or("");
            let label = bucket["name"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map_or_else(
                    || {
                        if window.eq_ignore_ascii_case("weekly") {
                            "Weekly Limit Remaining".to_owned()
                        } else {
                            "Five Hour Limit Remaining".to_owned()
                        }
                    },
                    ToOwned::to_owned,
                );
            let long_term = if window.eq_ignore_ascii_case("weekly") {
                true
            } else if window.eq_ignore_ascii_case("5h") {
                false
            } else {
                is_long_term_window(&label, None)
            };
            group_meters.push((
                long_term,
                UsageMeter {
                    label,
                    percent: (frac * 100.0).clamp(0.0, 100.0),
                    reset: extract_antigravity_bucket_reset(bucket),
                    group: group_name.clone(),
                    kind: "remaining".to_owned(),
                },
            ));
        }
        // Order short-term (5h) before weekly within each quota group.
        group_meters.sort_by_key(|(long_term, _)| *long_term);
        meters.extend(group_meters.into_iter().map(|(_, m)| m));
    }

    if meters.is_empty() {
        return None;
    }
    let raw = val["response"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map_or_else(|| stdout[start..].trim().to_owned(), ToOwned::to_owned);
    Some((meters, raw))
}

fn has_antigravity_file_token() -> bool {
    let Some(home) = std::env::var_os("HOME").filter(|h| !h.is_empty()) else {
        return false;
    };
    let token_path = Path::new(&home)
        .join(".gemini")
        .join("antigravity-cli")
        .join("antigravity-oauth-token-unified");
    std::fs::metadata(token_path).is_ok_and(|meta| meta.is_file() && meta.len() > 0)
}

fn try_probe_antigravity_usage_json(cli_bin: Option<&str>, cwd: &str) -> Option<CliUsage> {
    let bin = cli_bin
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("agy");
    let mut cmd = Command::new(bin);
    cmd.args(["usage", "--json"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if has_antigravity_file_token() {
        cmd.env("AGY_CLI_FORCE_FILE_TOKEN_STORAGE", "1");
    }
    if !cwd.is_empty() && Path::new(cwd).is_dir() {
        cmd.current_dir(cwd);
    }
    let mut child = cmd.spawn().ok()?;
    let mut stdout_pipe = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut buf = String::new();
        let _ = stdout_pipe.read_to_string(&mut buf);
        buf
    });

    let deadline = Instant::now() + Duration::from_secs(12);
    let exited_ok = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break false;
                }
                std::thread::sleep(Duration::from_millis(80));
            }
            Err(_) => {
                let _ = child.kill();
                break false;
            }
        }
    };
    let stdout = reader.join().unwrap_or_default();
    if !exited_ok {
        return None;
    }
    let (meters, raw) = parse_antigravity_usage_json(&stdout)?;
    Some(CliUsage {
        provider: "antigravity".to_owned(),
        ok: true,
        meters,
        raw,
        error: None,
        at: now_ms(),
        partial: false,
        partial_until: None,
    })
}

// Queries structured JSON when supported (Antigravity `agy usage --json`) and otherwise drives an
// invisible PTY over term:create/term:write/term:kill to parse /usage screen output.
pub fn run_cli_usage_probe_blocking(
    backend: &Backend,
    probe_id: String,
    provider: String,
    cwd: String,
    cli_bin: Option<&str>,
    buffer: &Mutex<AnsiTerminalBuffer>,
) -> CliUsage {
    if provider == "antigravity"
        && let Some(structured) = try_probe_antigravity_usage_json(cli_bin, &cwd)
    {
        return structured;
    }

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

    let read_screen = || -> String { buffer.lock().map_or_default(|b| b.screen_text()) };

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
            let yes_selected = lower.contains("> yes, i trust") || lower.contains("❯ yes, i trust");
            let keys = if yes_selected { "\r" } else { "\x1b[B\r" };
            let _ = backend.call(
                "term:write",
                &[
                    Value::String(probe_id.clone()),
                    Value::String(keys.to_owned()),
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
