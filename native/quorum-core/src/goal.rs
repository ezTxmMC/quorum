//! Autonomous goal-driven loop protocol: keeps an AI working until the exact objective is verified.
use serde::{Deserialize, Serialize};
use std::{
    io::Read,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub const DEFAULT_GOAL_MAX_ITERATIONS: u32 = 12;
pub const MAX_CONSECUTIVE_ERRORS: u32 = 3;
pub const DEFAULT_VERIFY_TIMEOUT_SECS: u64 = 120;
const MAX_VERIFY_CAPTURE_BYTES: usize = 64 * 1024;
const MAX_PROMPT_VERIFY_CHARS: usize = 4_000;

pub const GOAL_ACHIEVED_TAG: &str = "<quorum:goal-achieved>";
pub const GOAL_BLOCKED_PREFIX: &str = "<quorum:goal-blocked";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GoalStatus {
    #[default]
    Active,
    Achieved,
    Stopped,
    Blocked,
    MaxReached,
    Failed,
}

impl GoalStatus {
    pub fn is_active(self) -> bool {
        self == Self::Active
    }

    pub fn label_de(self) -> &'static str {
        match self {
            Self::Active => "Aktiv",
            Self::Achieved => "Erreicht",
            Self::Stopped => "Gestoppt",
            Self::Blocked => "Blockiert",
            Self::MaxReached => "Rundenlimit",
            Self::Failed => "Fehlgeschlagen",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoalState {
    pub objective: String,
    #[serde(default)]
    pub verify_cmd: Option<String>,
    #[serde(default)]
    pub status: GoalStatus,
    #[serde(default = "default_iteration")]
    pub iteration: u32,
    #[serde(default = "default_max_iterations")]
    pub max_iterations: u32,
    #[serde(default)]
    pub consecutive_errors: u32,
    #[serde(default)]
    pub last_note: Option<String>,
    #[serde(default)]
    pub started_at: u64,
    #[serde(default)]
    pub updated_at: u64,
}

fn default_iteration() -> u32 {
    1
}

fn default_max_iterations() -> u32 {
    DEFAULT_GOAL_MAX_ITERATIONS
}

impl GoalState {
    pub fn new(objective: String, verify_cmd: Option<String>, max_iterations: u32) -> Self {
        let now = now_ms();
        let cleaned_verify = verify_cmd
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        Self {
            objective: objective.trim().to_owned(),
            verify_cmd: cleaned_verify,
            status: GoalStatus::Active,
            iteration: 1,
            max_iterations,
            consecutive_errors: 0,
            last_note: None,
            started_at: now,
            updated_at: now,
        }
    }

    pub fn format_progress(&self) -> String {
        if self.max_iterations == 0 {
            return format!("Runde {}/∞", self.iteration);
        }
        format!("Runde {}/{}", self.iteration, self.max_iterations)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GoalVerdict {
    Achieved { summary: Option<String> },
    Blocked { reason: String },
    Continue,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifyOutput {
    pub command: String,
    pub ok: bool,
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub output: String,
    pub duration_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GoalStepDecision {
    Continue {
        prompt: String,
        visible_message: String,
    },
    Finished {
        status: GoalStatus,
        summary: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GoalCommand {
    Start {
        objective: String,
        max_iterations: Option<u32>,
        verify_cmd: Option<String>,
    },
    Stop,
    Resume,
    Status,
    Clear,
    Usage,
}

pub fn parse_goal_slash_args(raw: &str) -> GoalCommand {
    let tokens = split_shell_words(raw);
    let Some(first) = tokens.first().map(String::as_str) else {
        return GoalCommand::Usage;
    };
    if tokens.len() == 1 {
        match first.to_ascii_lowercase().as_str() {
            "stop" | "cancel" | "pause" => return GoalCommand::Stop,
            "resume" | "continue" | "weiter" => return GoalCommand::Resume,
            "status" => return GoalCommand::Status,
            "clear" | "reset" | "off" => return GoalCommand::Clear,
            "help" | "--help" | "-h" => return GoalCommand::Usage,
            _ => {}
        }
    }

    let mut max_iterations: Option<u32> = None;
    let mut verify_cmd: Option<String> = None;
    let mut objective_parts: Vec<String> = Vec::new();
    let mut idx = 0usize;

    while idx < tokens.len() {
        let token = &tokens[idx];
        if (token == "--max" || token == "--max-iterations")
            && let Some(val) = tokens.get(idx + 1)
        {
            if let Ok(parsed) = val.parse::<u32>() {
                max_iterations = Some(parsed);
                idx += 2;
                continue;
            }
        } else if let Some(val) = token
            .strip_prefix("--max=")
            .or_else(|| token.strip_prefix("--max-iterations="))
        {
            if let Ok(parsed) = val.parse::<u32>() {
                max_iterations = Some(parsed);
                idx += 1;
                continue;
            }
        } else if token == "--unlimited" || token == "--infinite" {
            max_iterations = Some(0);
            idx += 1;
            continue;
        } else if (token == "--verify" || token == "--check")
            && let Some(val) = tokens.get(idx + 1)
        {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                verify_cmd = Some(trimmed.to_owned());
            }
            idx += 2;
            continue;
        } else if let Some(val) = token
            .strip_prefix("--verify=")
            .or_else(|| token.strip_prefix("--check="))
        {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                verify_cmd = Some(trimmed.to_owned());
            }
            idx += 1;
            continue;
        }
        objective_parts.push(token.clone());
        idx += 1;
    }

    let objective = objective_parts.join(" ").trim().to_owned();
    if objective.is_empty() {
        return GoalCommand::Usage;
    }
    GoalCommand::Start {
        objective,
        max_iterations,
        verify_cmd,
    }
}

fn split_shell_words(input: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        if let Some(q) = quote {
            if ch == '\\' && q == '"' && chars.peek().is_some() {
                if let Some(escaped) = chars.next() {
                    current.push(escaped);
                }
                continue;
            }
            if ch == q {
                quote = None;
                continue;
            }
            current.push(ch);
            continue;
        }

        if ch == '"' || ch == '\'' {
            quote = Some(ch);
            continue;
        }
        if ch.is_whitespace() {
            if !current.is_empty() {
                out.push(std::mem::take(&mut current));
            }
            continue;
        }
        current.push(ch);
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

/// Removes fenced code blocks (` ``` `) so documentation snippets cannot falsely terminate a goal.
pub fn strip_fenced_code_blocks(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_fence = false;
    for line in text.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if !in_fence {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

pub fn parse_goal_verdict(assistant_text: &str) -> GoalVerdict {
    let prose = strip_fenced_code_blocks(assistant_text);
    let lower = prose.to_ascii_lowercase();

    if let Some(pos) = lower.rfind(GOAL_BLOCKED_PREFIX) {
        let tail = &prose[pos..];
        let reason = extract_blocked_reason(tail);
        return GoalVerdict::Blocked { reason };
    }

    if let Some(pos) = lower.rfind("<quorum:goal-achieved>") {
        let after = &prose[pos + "<quorum:goal-achieved>".len()..];
        let lower_after = &lower[pos + "<quorum:goal-achieved>".len()..];
        let summary = lower_after
            .find("</quorum:goal-achieved>")
            .map(|end| after[..end].trim().to_owned())
            .filter(|s| !s.is_empty());
        return GoalVerdict::Achieved { summary };
    }

    GoalVerdict::Continue
}

fn extract_blocked_reason(tag_tail: &str) -> String {
    if let Some(close_bracket) = tag_tail.find('>') {
        let header = &tag_tail[..close_bracket];
        let lower_header = header.to_ascii_lowercase();
        if let Some(attr_pos) = lower_header.find("reason=") {
            let value_part = header[attr_pos + "reason=".len()..].trim_start();
            if let Some(quote) = value_part.chars().next().filter(|&c| c == '"' || c == '\'') {
                let inner = &value_part[quote.len_utf8()..];
                if let Some(end_q) = inner.find(quote) {
                    let reason = inner[..end_q].trim();
                    if !reason.is_empty() {
                        return reason.to_owned();
                    }
                }
            }
        }
        let body = &tag_tail[close_bracket + 1..];
        let lower_body = body.to_ascii_lowercase();
        if let Some(end_tag) = lower_body.find("</quorum:goal-blocked>") {
            let reason = body[..end_tag].trim();
            if !reason.is_empty() {
                return reason.to_owned();
            }
        }
    }
    "KI meldet eine Blockade ohne Begründung.".to_owned()
}

pub fn visible_initial_goal_message(state: &GoalState) -> String {
    let mut text = format!("🎯 Ziel ({}): {}", state.format_progress(), state.objective);
    if let Some(cmd) = &state.verify_cmd {
        text.push_str(&format!("\nPrüfbefehl: `{cmd}`"));
    }
    text
}

pub fn visible_followup_goal_message(
    state: &GoalState,
    verify_result: Option<&VerifyOutput>,
    prior_error: Option<&str>,
) -> String {
    if let Some(v) = verify_result
        && !v.ok
    {
        let status = if v.timed_out {
            "Timeout".to_owned()
        } else {
            format!("Exit {}", v.exit_code.unwrap_or(-1))
        };
        return format!(
            "🎯 Ziel ({}) — Prüfbefehl fehlgeschlagen ({status}): `{}` — weiterarbeiten",
            state.format_progress(),
            v.command
        );
    }
    if let Some(err) = prior_error {
        return format!(
            "🎯 Ziel ({}) — Fehler beheben & fortsetzen: {err}",
            state.format_progress()
        );
    }
    format!(
        "🎯 Ziel ({}) — Weiterarbeiten bis das genaue Ziel erreicht ist",
        state.format_progress()
    )
}

pub fn build_initial_goal_prompt(state: &GoalState) -> String {
    let verify_clause = match &state.verify_cmd {
        Some(cmd) => format!(
            "\n- Zusätzliche Pflichtprüfung: Der Befehl `{cmd}` muss im Arbeitsverzeichnis mit Exit-Code 0 bestehen. Quorum führt diesen Befehl automatisch als Abnahmeprüfung aus."
        ),
        None => String::new(),
    };
    let cap_label = if state.max_iterations == 0 {
        "unbegrenzt".to_owned()
    } else {
        format!("maximal {} Runden", state.max_iterations)
    };

    format!(
        "[QUORUM ZIELMODUS · Runde 1 ({cap_label})]\n\
Exaktes Ziel:\n\
{}\n\
\n\
Regeln für den Zielmodus:\n\
- Arbeite eigenständig, gründlich und Schritt für Schritt weiter, bis das exakte Ziel vollständig erreicht und verifiziert ist.\n\
- Beende nicht vorschnell mit Teillösungen oder offenen TODOs.{verify_clause}\n\
- Schreibe exakt `{GOAL_ACHIEVED_TAG}` auf eine eigene letzte Zeile, sobald das Ziel zu 100% erreicht und geprüft ist.\n\
- Wenn du wegen fehlender Zugangsdaten, externer Rechte oder einer notwendigen Nutzerentscheidung wirklich nicht weiterkommst, schreibe `<quorum:goal-blocked reason=\"kurze Begründung\">`.\n\
- Solange noch Arbeit offen ist, schreibe KEINEN Abschluss-Tag – Quorum führt automatisch die nächste Runde aus.",
        state.objective
    )
}

pub fn build_followup_goal_prompt(
    state: &GoalState,
    verify_result: Option<&VerifyOutput>,
    prior_error: Option<&str>,
) -> String {
    let progress = state.format_progress();
    if let Some(v) = verify_result
        && !v.ok
    {
        let status = if v.timed_out {
            "Timeout".to_owned()
        } else {
            format!("Exit-Code {}", v.exit_code.unwrap_or(-1))
        };
        let excerpt = truncate_tail(&v.output, MAX_PROMPT_VERIFY_CHARS);
        return format!(
            "[QUORUM ZIELMODUS · {progress} · Abnahmeprüfung fehlgeschlagen]\n\
Exaktes Ziel: {}\n\
\n\
Der Pflicht-Prüfbefehl `{}` ist fehlgeschlagen ({status}):\n\
```text\n\
{excerpt}\n\
```\n\
\n\
Analysiere die Ursache, behebe alle Fehler sauber und prüfe erneut. Schreibe `{GOAL_ACHIEVED_TAG}` erst wieder, wenn das Ziel und der Prüfbefehl vollständig bestehen.",
            state.objective, v.command
        );
    }

    if let Some(err) = prior_error {
        return format!(
            "[QUORUM ZIELMODUS · {progress} · Wiederaufnahme nach Fehler]\n\
Exaktes Ziel: {}\n\
\n\
Der vorherige Lauf endete mit einem Fehler: {err}\n\
Setze die Arbeit am exakten Ziel direkt fort, verifiziere das Ergebnis und gib `{GOAL_ACHIEVED_TAG}` aus, sobald alles vollständig erreicht ist (oder `<quorum:goal-blocked reason=\"…\">`, falls wirklich blockiert).",
            state.objective
        );
    }

    let verify_hint = state
        .verify_cmd
        .as_deref()
        .map(|cmd| format!(" Stelle sicher, dass `{cmd}` erfolgreich durchläuft."))
        .unwrap_or_default();

    format!(
        "[QUORUM ZIELMODUS · {progress} · Fortsetzung]\n\
Exaktes Ziel: {}\n\
\n\
Das Ziel wurde noch nicht als erreicht markiert. Prüfe genau, was noch fehlt oder verifiziert werden muss, und arbeite direkt weiter.{verify_hint}\n\
Schreibe `{GOAL_ACHIEVED_TAG}` auf eine eigene letzte Zeile, sobald das exakte Ziel zu 100% erreicht und geprüft ist (oder `<quorum:goal-blocked reason=\"…\">` bei echter Blockade).",
        state.objective
    )
}

pub fn evaluate_goal_turn(
    state: &mut GoalState,
    assistant_text: &str,
    run_ok: bool,
    run_error: Option<&str>,
    verify_result: Option<&VerifyOutput>,
) -> GoalStepDecision {
    state.updated_at = now_ms();

    if !run_ok {
        state.consecutive_errors = state.consecutive_errors.saturating_add(1);
        let err_msg = run_error.unwrap_or("Lauf fehlgeschlagen").to_owned();
        if state.consecutive_errors >= MAX_CONSECUTIVE_ERRORS {
            state.status = GoalStatus::Failed;
            let summary = format!(
                "Ziel nach {} Fehlern in Folge gestoppt: {err_msg}",
                state.consecutive_errors
            );
            state.last_note = Some(summary.clone());
            return GoalStepDecision::Finished {
                status: GoalStatus::Failed,
                summary,
            };
        }
        if state.max_iterations > 0 && state.iteration >= state.max_iterations {
            state.status = GoalStatus::MaxReached;
            let summary = format!(
                "Rundenlimit ({}) nach Fehler erreicht: {err_msg}",
                state.max_iterations
            );
            state.last_note = Some(summary.clone());
            return GoalStepDecision::Finished {
                status: GoalStatus::MaxReached,
                summary,
            };
        }
        state.iteration = state.iteration.saturating_add(1);
        state.last_note = Some(format!("Wiederholung nach Fehler: {err_msg}"));
        let prompt = build_followup_goal_prompt(state, None, Some(&err_msg));
        let visible_message = visible_followup_goal_message(state, None, Some(&err_msg));
        return GoalStepDecision::Continue {
            prompt,
            visible_message,
        };
    }

    state.consecutive_errors = 0;
    match parse_goal_verdict(assistant_text) {
        GoalVerdict::Blocked { reason } => {
            state.status = GoalStatus::Blocked;
            state.last_note = Some(reason.clone());
            GoalStepDecision::Finished {
                status: GoalStatus::Blocked,
                summary: format!("Ziel blockiert: {reason}"),
            }
        }
        GoalVerdict::Achieved { summary } => {
            if let Some(verify) = verify_result
                && !verify.ok
            {
                if state.max_iterations > 0 && state.iteration >= state.max_iterations {
                    state.status = GoalStatus::MaxReached;
                    let msg = format!(
                        "Rundenlimit ({}) erreicht – Prüfbefehl `{}` schlug fehl.",
                        state.max_iterations, verify.command
                    );
                    state.last_note = Some(msg.clone());
                    return GoalStepDecision::Finished {
                        status: GoalStatus::MaxReached,
                        summary: msg,
                    };
                }
                state.iteration = state.iteration.saturating_add(1);
                let note = if verify.timed_out {
                    format!("Prüfbefehl `{}`: Timeout", verify.command)
                } else {
                    format!(
                        "Prüfbefehl `{}` fehlgeschlagen (Exit {})",
                        verify.command,
                        verify.exit_code.unwrap_or(-1)
                    )
                };
                state.last_note = Some(note);
                let prompt = build_followup_goal_prompt(state, Some(verify), None);
                let visible_message = visible_followup_goal_message(state, Some(verify), None);
                return GoalStepDecision::Continue {
                    prompt,
                    visible_message,
                };
            }

            state.status = GoalStatus::Achieved;
            let done_msg = match (summary, verify_result) {
                (Some(s), Some(v)) if v.ok => {
                    format!(
                        "Ziel erreicht ({}, Verify OK): {s}",
                        state.format_progress()
                    )
                }
                (Some(s), _) => format!("Ziel erreicht ({}): {s}", state.format_progress()),
                (None, Some(v)) if v.ok => {
                    format!("Ziel erreicht ({}, Verify OK).", state.format_progress())
                }
                (None, _) => format!("Ziel erreicht ({}).", state.format_progress()),
            };
            state.last_note = Some(done_msg.clone());
            GoalStepDecision::Finished {
                status: GoalStatus::Achieved,
                summary: done_msg,
            }
        }
        GoalVerdict::Continue => {
            if state.max_iterations > 0 && state.iteration >= state.max_iterations {
                state.status = GoalStatus::MaxReached;
                let msg = format!(
                    "Rundenlimit ({}) erreicht – Ziel noch nicht abgeschlossen.",
                    state.max_iterations
                );
                state.last_note = Some(msg.clone());
                return GoalStepDecision::Finished {
                    status: GoalStatus::MaxReached,
                    summary: msg,
                };
            }
            state.iteration = state.iteration.saturating_add(1);
            state.last_note = Some(format!("Arbeite an {} …", state.format_progress()));
            let prompt = build_followup_goal_prompt(state, None, None);
            let visible_message = visible_followup_goal_message(state, None, None);
            GoalStepDecision::Continue {
                prompt,
                visible_message,
            }
        }
    }
}

/// Runs the user-configured verification shell command inside `cwd` with bounded capture and timeout.
pub fn run_verify_command(cmd: &str, cwd: &Path, timeout_secs: u64) -> VerifyOutput {
    let started = Instant::now();
    let mut command = if cfg!(target_os = "windows") {
        let mut c = Command::new("cmd");
        c.args(["/C", cmd]);
        c
    } else {
        let mut c = Command::new("sh");
        c.args(["-c", cmd]);
        c
    };
    command
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = match command.spawn() {
        Ok(c) => c,
        Err(err) => {
            return VerifyOutput {
                command: cmd.to_owned(),
                ok: false,
                exit_code: None,
                timed_out: false,
                output: format!("Befehl konnte nicht gestartet werden: {err}"),
                duration_ms: started.elapsed().as_millis() as u64,
            };
        }
    };

    let stdout_handle = child.stdout.take().map(spawn_bounded_reader);
    let stderr_handle = child.stderr.take().map(spawn_bounded_reader);

    let limit = Duration::from_secs(timeout_secs.max(1));
    let mut timed_out = false;
    let mut exit_code: Option<i32> = None;

    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                exit_code = status.code();
                break;
            }
            Ok(None) => {
                if started.elapsed() >= limit {
                    timed_out = true;
                    let _ = child.kill();
                    let _ = child.wait();
                    break;
                }
                thread::sleep(Duration::from_millis(25));
            }
            Err(_) => break,
        }
    }

    let stdout_text = stdout_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    let stderr_text = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();

    let combined = match (stdout_text.trim().is_empty(), stderr_text.trim().is_empty()) {
        (false, false) => format!("{}\n{}", stdout_text.trim_end(), stderr_text.trim_end()),
        (false, true) => stdout_text.trim_end().to_owned(),
        (true, false) => stderr_text.trim_end().to_owned(),
        (true, true) => String::new(),
    };

    VerifyOutput {
        command: cmd.to_owned(),
        ok: !timed_out && exit_code == Some(0),
        exit_code,
        timed_out,
        output: combined,
        duration_ms: started.elapsed().as_millis() as u64,
    }
}

fn spawn_bounded_reader<R: Read + Send + 'static>(mut reader: R) -> thread::JoinHandle<String> {
    thread::spawn(move || {
        let mut buf = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            match reader.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let remaining = MAX_VERIFY_CAPTURE_BYTES.saturating_sub(buf.len());
                    if remaining > 0 {
                        buf.extend_from_slice(&chunk[..n.min(remaining)]);
                    }
                }
            }
        }
        String::from_utf8_lossy(&buf).into_owned()
    })
}

fn truncate_tail(text: &str, max_chars: usize) -> String {
    let total = text.chars().count();
    if total <= max_chars {
        return text.to_owned();
    }
    let skip = total - max_chars;
    let tail: String = text.chars().skip(skip).collect();
    format!("…(gekürzt)…\n{tail}")
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_goal_markers_inside_fenced_code_blocks() {
        let text =
            "Ich erkläre den Tag:\n```markdown\n<quorum:goal-achieved>\n```\nArbeite noch weiter.";
        assert_eq!(parse_goal_verdict(text), GoalVerdict::Continue);

        let done = "Alles geprüft und grün.\n<quorum:goal-achieved>";
        assert_eq!(
            parse_goal_verdict(done),
            GoalVerdict::Achieved { summary: None }
        );

        let blocked = "Fehlender API-Schlüssel.\n<quorum:goal-blocked reason=\"Token fehlt\">";
        assert_eq!(
            parse_goal_verdict(blocked),
            GoalVerdict::Blocked {
                reason: "Token fehlt".to_owned()
            }
        );
    }

    #[test]
    fn parses_goal_slash_command_variants() {
        assert_eq!(parse_goal_slash_args("stop"), GoalCommand::Stop);
        assert_eq!(parse_goal_slash_args("resume"), GoalCommand::Resume);
        assert_eq!(parse_goal_slash_args("status"), GoalCommand::Status);
        assert_eq!(
            parse_goal_slash_args("--max 20 --verify \"cargo test\" Alle Tests grün machen"),
            GoalCommand::Start {
                objective: "Alle Tests grün machen".to_owned(),
                max_iterations: Some(20),
                verify_cmd: Some("cargo test".to_owned()),
            }
        );
        assert_eq!(
            parse_goal_slash_args("--unlimited Nachtlauf starten"),
            GoalCommand::Start {
                objective: "Nachtlauf starten".to_owned(),
                max_iterations: Some(0),
                verify_cmd: None,
            }
        );
    }

    #[test]
    fn verify_gate_keeps_loop_running_until_command_succeeds() {
        let mut goal = GoalState::new(
            "Tests reparieren".to_owned(),
            Some("cargo test".to_owned()),
            5,
        );

        // Round 1: AI does work without claiming completion yet -> continues to round 2.
        let step1 = evaluate_goal_turn(&mut goal, "Habe Modul A angepasst.", true, None, None);
        assert!(matches!(step1, GoalStepDecision::Continue { .. }));
        assert_eq!(goal.iteration, 2);
        assert_eq!(goal.status, GoalStatus::Active);

        // Round 2: AI claims achieved, but verify command fails -> rejected, continues to round 3.
        let failed_verify = VerifyOutput {
            command: "cargo test".to_owned(),
            ok: false,
            exit_code: Some(101),
            timed_out: false,
            output: "test foo FAILED".to_owned(),
            duration_ms: 42,
        };
        let step2 = evaluate_goal_turn(
            &mut goal,
            "Fertig!\n<quorum:goal-achieved>",
            true,
            None,
            Some(&failed_verify),
        );
        match step2 {
            GoalStepDecision::Continue { prompt, .. } => {
                assert!(prompt.contains("test foo FAILED"));
            }
            other => panic!("expected continue after failed verify, got {other:?}"),
        }
        assert_eq!(goal.iteration, 3);
        assert_eq!(goal.status, GoalStatus::Active);

        // Round 3: AI claims achieved and verify passes -> Achieved!
        let passed_verify = VerifyOutput {
            command: "cargo test".to_owned(),
            ok: true,
            exit_code: Some(0),
            timed_out: false,
            output: "ok".to_owned(),
            duration_ms: 25,
        };
        let step3 = evaluate_goal_turn(
            &mut goal,
            "Jetzt wirklich grün.\n<quorum:goal-achieved>",
            true,
            None,
            Some(&passed_verify),
        );
        assert!(matches!(
            step3,
            GoalStepDecision::Finished {
                status: GoalStatus::Achieved,
                ..
            }
        ));
        assert_eq!(goal.status, GoalStatus::Achieved);
    }

    #[test]
    fn stops_after_consecutive_errors_or_max_iterations() {
        let mut goal = GoalState::new("Aufgabe".to_owned(), None, 10);
        for _ in 0..2 {
            let step = evaluate_goal_turn(&mut goal, "", false, Some("network error"), None);
            assert!(matches!(step, GoalStepDecision::Continue { .. }));
        }
        let third = evaluate_goal_turn(&mut goal, "", false, Some("network error"), None);
        assert!(matches!(
            third,
            GoalStepDecision::Finished {
                status: GoalStatus::Failed,
                ..
            }
        ));

        let mut capped = GoalState::new("Kurz".to_owned(), None, 2);
        assert!(matches!(
            evaluate_goal_turn(&mut capped, "noch dabei", true, None, None),
            GoalStepDecision::Continue { .. }
        ));
        assert!(matches!(
            evaluate_goal_turn(&mut capped, "immer noch", true, None, None),
            GoalStepDecision::Finished {
                status: GoalStatus::MaxReached,
                ..
            }
        ));
    }

    #[test]
    fn executes_real_verify_command() {
        let dir = std::env::temp_dir();
        let ok = run_verify_command("echo quorum-ok", &dir, 10);
        assert!(ok.ok);
        assert_eq!(ok.exit_code, Some(0));
        assert!(ok.output.contains("quorum-ok"));

        let fail = run_verify_command("exit 3", &dir, 10);
        assert!(!fail.ok);
        assert_eq!(fail.exit_code, Some(3));
    }
}
