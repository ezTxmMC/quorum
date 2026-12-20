//! Subagent, workflow, and Antigravity Swarm detection from chat message streams.
use serde_json::Value;
use std::collections::{HashMap, HashSet};

const TITLE_CAP: usize = 90;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentStatus {
    Running,
    Background,
    Waiting,
    Done,
    Failed,
    Stopped,
    Ended,
}

impl AgentStatus {
    pub fn is_active(self) -> bool {
        matches!(self, Self::Running | Self::Background)
    }

    pub fn label_de(self) -> &'static str {
        match self {
            Self::Running => "läuft",
            Self::Background => "Hintergrund",
            Self::Waiting => "wartet",
            Self::Done => "fertig",
            Self::Failed => "Fehler",
            Self::Stopped => "gestoppt",
            Self::Ended => "beendet",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentKind {
    SwarmWorker,
    Subagent,
    Workflow,
    Agent,
}

#[derive(Clone, Debug)]
pub struct ToolInputBlock<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub input: &'a Value,
    pub output: Option<&'a str>,
    pub running: bool,
    pub is_error: bool,
    pub parent_id: Option<&'a str>,
}

#[derive(Clone, Debug)]
pub enum MessageItem<'a> {
    Tool(ToolInputBlock<'a>),
    Text(&'a str),
}

#[derive(Clone, Debug)]
pub struct AgentMessageRef<'a> {
    pub id: &'a str,
    pub items: Vec<MessageItem<'a>>,
}

#[derive(Clone, Debug)]
pub struct AgentStepSummary {
    pub id: String,
    pub name: String,
    pub summary: String,
    pub running: bool,
    pub is_error: bool,
}

#[derive(Clone, Debug)]
pub struct DetectedAgent {
    pub id: String,
    pub tool: String,
    pub kind: AgentKind,
    pub agent_type: Option<String>,
    pub title: String,
    pub roster_name: Option<String>,
    pub model: Option<String>,
    pub workspace: Option<String>,
    pub forked_from: Option<String>,
    pub prompt: Option<String>,
    pub status: AgentStatus,
    pub background: bool,
    pub agent_id: Option<String>,
    pub parent: Option<String>,
    pub depth: usize,
    pub steps: Vec<AgentStepSummary>,
    pub activity: Option<String>,
    pub result: Option<String>,
    pub message_id: String,
}

#[derive(Clone, Debug, Default)]
pub struct SwarmOverview {
    pub title: Option<String>,
    pub workers: Vec<DetectedAgent>,
    pub board_messages: usize,
    pub active_count: usize,
    pub waiting_count: usize,
    pub done_count: usize,
}

#[derive(Clone, Debug, Default)]
pub struct AgentsSummary {
    pub swarm: Option<SwarmOverview>,
    pub agents: Vec<DetectedAgent>,
    pub total_tools: usize,
    pub active_count: usize,
    pub waiting_count: usize,
}

impl AgentsSummary {
    pub fn has_agents_or_swarm(&self) -> bool {
        self.swarm.is_some() || !self.agents.is_empty()
    }

    pub fn total_agent_count(&self) -> usize {
        self.agents.len() + self.swarm.as_ref().map_or(0, |s| s.workers.len())
    }
}

struct FlatEntry<'a> {
    message_id: &'a str,
    item: &'a MessageItem<'a>,
}

/// Strips MCP/namespace prefixes (`mcp__srv__task`, `collab:spawn_agent`, `default_api:swarm`).
pub fn tool_base_name(name: &str) -> &str {
    let mut best = name;
    for part in name.split("__") {
        if !part.is_empty() {
            best = part;
        }
    }
    for sep in [':', '.', '/'] {
        if let Some((_, tail)) = best.rsplit_once(sep)
            && !tail.is_empty()
        {
            best = tail;
        }
    }
    best
}

fn non_empty_str(val: &Value) -> Option<&str> {
    val.as_str().map(str::trim).filter(|s| !s.is_empty())
}

fn field_str<'a>(input: &'a Value, keys: &[&str]) -> Option<&'a str> {
    let obj = input.as_object()?;
    for &key in keys {
        if let Some(found) = obj.get(key).and_then(non_empty_str) {
            return Some(found);
        }
    }
    None
}

fn clip_text(raw: &str, max_chars: usize) -> String {
    let flat: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = flat.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        return format!("{head}…");
    }
    head
}

fn is_swarm_tool_name(base_lower: &str) -> bool {
    matches!(
        base_lower,
        "swarm"
            | "swarm_add"
            | "swarm_spawn"
            | "swarm_status"
            | "swarm_kill"
            | "swarm_model"
            | "swarm_title"
            | "swarm_models"
    )
}

fn is_swarm_board_tool_name(base_lower: &str) -> bool {
    matches!(
        base_lower,
        "swarm_post" | "swarm_board" | "board_post" | "post_board" | "post_message"
    )
}

fn is_result_tool_name(base_lower: &str) -> bool {
    matches!(
        base_lower,
        "taskoutput"
            | "task_output"
            | "agentoutput"
            | "agentoutputtool"
            | "agent_output"
            | "wait"
            | "wait_agent"
            | "get_agent_result"
            | "check_agent"
            | "listagents"
            | "list_agents"
    )
}

fn is_stop_tool_name(base_lower: &str) -> bool {
    matches!(
        base_lower,
        "taskstop"
            | "task_stop"
            | "killshell"
            | "kill_shell"
            | "close_agent"
            | "stop_agent"
            | "cancel_agent"
            | "kill_agent"
    )
}

fn is_non_spawn_agent_helper(base_lower: &str) -> bool {
    matches!(
        base_lower,
        "define_subagent"
            | "subagenthandback"
            | "subagent_handback"
            | "manage_subagents"
            | "send_message"
            | "sendmessage"
    ) || is_result_tool_name(base_lower)
        || is_stop_tool_name(base_lower)
        || is_swarm_tool_name(base_lower)
        || is_swarm_board_tool_name(base_lower)
}

fn is_workflow_tool_name(base_lower: &str) -> bool {
    matches!(base_lower, "run_workflow" | "workflow")
}

fn is_known_agent_starter(base_lower: &str) -> bool {
    matches!(
        base_lower,
        "task"
            | "agent"
            | "subagent"
            | "sub_agent"
            | "spawn_agent"
            | "spawn_subagent"
            | "invoke_subagent"
            | "browser_subagent"
            | "create_subagent"
            | "use_subagent"
            | "delegate"
            | "delegate_task"
            | "dispatch_agent"
            | "run_agent"
            | "launch_agent"
            | "call_agent"
            | "agent_tool"
            | "new_task"
    )
}

fn has_not_agent_keyword(base_lower: &str) -> bool {
    [
        "bash", "shell", "command", "exec", "edit", "write", "read", "grep", "glob", "search",
        "fetch",
    ]
    .iter()
    .any(|kw| base_lower.contains(kw))
}

fn has_agent_assignment_input(input: &Value) -> bool {
    let Some(obj) = input.as_object() else {
        return input.is_null();
    };
    const KEYS: [&str; 16] = [
        "prompt",
        "Prompt",
        "description",
        "Description",
        "subagent_type",
        "agent_type",
        "TypeName",
        "Role",
        "agent",
        "instructions",
        "message",
        "Task",
        "TaskName",
        "task",
        "brief",
        "Script",
    ];
    KEYS.iter().any(|k| obj.contains_key(*k))
}

/// Returns true if a tool block starts a subagent, workflow, or nested agent container.
pub fn is_agent_tool(tool: &ToolInputBlock<'_>, has_children: bool) -> bool {
    let base_lower = tool_base_name(tool.name).to_ascii_lowercase();
    if is_non_spawn_agent_helper(&base_lower) {
        return false;
    }
    if has_children {
        return true;
    }
    if is_workflow_tool_name(&base_lower) {
        return true;
    }
    if field_str(tool.input, &["subagent_type", "agent_type", "TypeName"]).is_some() {
        return true;
    }
    if is_known_agent_starter(&base_lower) {
        return has_agent_assignment_input(tool.input);
    }
    !has_not_agent_keyword(&base_lower)
        && base_lower.contains("agent")
        && field_str(tool.input, &["prompt", "Prompt"]).is_some()
        && field_str(tool.input, &["description", "Description", "Role"]).is_some()
}

fn is_swarm_add(base_lower: &str, input: &Value) -> bool {
    if matches!(base_lower, "swarm_add" | "swarm_spawn") {
        return true;
    }
    if base_lower != "swarm" {
        return false;
    }
    field_str(input, &["action", "Action"])
        .is_some_and(|a| a.eq_ignore_ascii_case("add") || a.eq_ignore_ascii_case("spawn"))
}

fn swarm_action<'a>(base_lower: &str, input: &'a Value) -> Option<&'a str> {
    match base_lower {
        "swarm" => field_str(input, &["action", "Action"]),
        "swarm_add" | "swarm_spawn" => Some("add"),
        "swarm_status" => Some("status"),
        "swarm_kill" => Some("kill"),
        "swarm_model" => Some("model"),
        "swarm_title" => Some("title"),
        "swarm_models" => Some("models"),
        _ => None,
    }
}

fn title_of_agent(tool: &ToolInputBlock<'_>) -> String {
    let prompt = field_str(
        tool.input,
        &[
            "Prompt",
            "prompt",
            "instructions",
            "message",
            "Task",
            "task",
            "brief",
        ],
    );
    let first_line = prompt.and_then(|p| p.lines().find(|l| !l.trim().is_empty()));
    let raw = field_str(
        tool.input,
        &[
            "Role",
            "role",
            "Description",
            "description",
            "TaskName",
            "title",
            "name",
            "ScriptPath",
        ],
    )
    .or(first_line)
    .or_else(|| field_str(tool.input, &["TypeName", "subagent_type", "agent_type"]))
    .unwrap_or_else(|| tool_base_name(tool.name));
    clip_text(raw, TITLE_CAP)
}

fn type_of_agent(tool: &ToolInputBlock<'_>, base_lower: &str) -> Option<String> {
    if is_workflow_tool_name(base_lower) {
        return Some("workflow".to_owned());
    }
    if let Some(named) = field_str(
        tool.input,
        &["TypeName", "subagent_type", "agent_type", "agent"],
    ) {
        return Some(named.to_owned());
    }
    if base_lower.contains("browser") {
        return Some("browser".to_owned());
    }
    None
}

fn step_summary(tool: &ToolInputBlock<'_>) -> String {
    let val = field_str(
        tool.input,
        &[
            "description",
            "Description",
            "command",
            "cmd",
            "CommandLine",
            "pattern",
            "query",
            "file_path",
            "path",
            "Path",
            "url",
            "prompt",
            "Prompt",
        ],
    );
    match val {
        Some(v) => format!("{}: {}", tool.name, clip_text(v, 110)),
        None => tool.name.to_owned(),
    }
}

fn output_looks_launched(output: &str) -> bool {
    let head = output
        .chars()
        .take(400)
        .collect::<String>()
        .to_ascii_lowercase();
    [
        "async agent launched",
        "agent launched",
        "agent was launched",
        "agent has been launched",
        "agent started",
        "agent spawned",
        "running in the background",
        "started in the background",
        "spawned successfully",
        "launched successfully",
        "workflow launched in background",
        "subagent launched",
        "started subagent",
        "conversationid",
    ]
    .iter()
    .any(|needle| head.contains(needle))
}

fn output_says_still_running(output: &str) -> bool {
    let head = output
        .chars()
        .take(320)
        .collect::<String>()
        .to_ascii_lowercase();
    [
        "still running",
        "not yet complete",
        "not complete",
        "not finished",
        "in_progress",
        "in progress",
        "status: running",
        "\"status\":\"running\"",
        "\"status\": \"running\"",
        "timed out waiting",
    ]
    .iter()
    .any(|needle| head.contains(needle))
}

fn extract_labeled_id(text: &str) -> Option<String> {
    let head: String = text.chars().take(700).collect();
    let lower = head.to_ascii_lowercase();
    const LABELS: [&str; 9] = [
        "conversationid",
        "conversation_id",
        "agent_id",
        "agentid",
        "task_id",
        "taskid",
        "task id",
        "thread_id",
        "receiver_thread_ids",
    ];
    for label in LABELS {
        let Some(pos) = lower.find(label) else {
            continue;
        };
        let rest = &head[pos + label.len()..];
        let trimmed = rest.trim_start_matches(|c: char| {
            matches!(c, '"' | '\'' | ']' | ':' | '=' | ' ' | '[' | '\t')
        });
        let id: String = trimmed
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        if id.len() >= 6 {
            return Some(id);
        }
    }
    None
}

fn agent_id_of(tool: &ToolInputBlock<'_>) -> Option<String> {
    if let Some(out) = tool.output
        && let Some(id) = extract_labeled_id(out)
    {
        return Some(id);
    }
    if let Some(arr) = tool.input.get("agents").and_then(Value::as_array)
        && let Some(first) = arr.first().and_then(non_empty_str)
    {
        return Some(first.to_owned());
    }
    None
}

fn is_background_agent(tool: &ToolInputBlock<'_>, base_lower: &str) -> bool {
    if tool.is_error {
        return false;
    }
    if tool
        .input
        .get("run_in_background")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return true;
    }
    if base_lower.contains("spawn")
        || base_lower == "invoke_subagent"
        || is_workflow_tool_name(base_lower)
    {
        return true;
    }
    tool.output.is_some_and(output_looks_launched)
}

fn parse_status_word(raw: &str) -> Option<AgentStatus> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "working" | "running" | "active" | "in_progress" | "busy" => Some(AgentStatus::Running),
        "waiting" | "idle" | "asleep" | "sleeping" | "ready" | "paused" => {
            Some(AgentStatus::Waiting)
        }
        "done" | "completed" | "finished" | "complete" => Some(AgentStatus::Done),
        "failed" | "error" | "errored" | "crashed" => Some(AgentStatus::Failed),
        "stopped" | "killed" | "cancelled" | "canceled" | "terminated" => {
            Some(AgentStatus::Stopped)
        }
        _ => None,
    }
}

fn map_state_for_liveness(raw: AgentStatus, live: bool) -> AgentStatus {
    if !live
        && matches!(
            raw,
            AgentStatus::Running | AgentStatus::Background | AgentStatus::Waiting
        )
    {
        return AgentStatus::Ended;
    }
    raw
}

fn manage_subagents_action(input: &Value) -> &str {
    field_str(input, &["Action", "action"])
        .map(|s| s.trim_matches('"').trim())
        .unwrap_or("")
}

fn is_valid_subagents_list_output(output: &str) -> bool {
    let trimmed = output.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("no active subagent") || lower.contains("0 active subagent") {
        return true;
    }
    if let (Some(start), Some(end)) = (trimmed.find('['), trimmed.rfind(']'))
        && end > start
    {
        return matches!(
            serde_json::from_str::<Value>(&trimmed[start..=end]),
            Ok(Value::Array(_))
        );
    }
    false
}

fn matches_swarm_target(roster_name: &str, target: &str) -> bool {
    if target.eq_ignore_ascii_case("all") {
        return true;
    }
    if roster_name.eq_ignore_ascii_case(target) {
        return true;
    }
    let prefix = format!("{}-", target.to_ascii_lowercase());
    let lower = roster_name.to_ascii_lowercase();
    if let Some(suffix) = lower.strip_prefix(&prefix) {
        return !suffix.is_empty() && suffix.chars().all(|c| c.is_ascii_digit());
    }
    false
}

fn is_valid_roster_token(token: &str) -> bool {
    let trimmed = token.trim();
    if trimmed.is_empty() || trimmed.len() > 32 {
        return false;
    }
    let Some(first) = trimmed.chars().next() else {
        return false;
    };
    if !first.is_ascii_alphanumeric() {
        return false;
    }
    if matches!(
        trimmed.to_ascii_lowercase().as_str(),
        "coordinator" | "member" | "name" | "model" | "state" | "status" | "swarm" | "roster"
    ) {
        return false;
    }
    trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

struct ParsedStatusRow {
    name: String,
    status: AgentStatus,
    model: Option<String>,
    killed: bool,
}

fn parse_swarm_status_output(output: &str) -> Vec<ParsedStatusRow> {
    let mut rows = Vec::new();
    let trimmed = output.trim();
    if trimmed.is_empty() {
        return rows;
    }

    // 1. JSON array or object with `members` / `workers` array.
    if let Some(json_start) = trimmed.find(['[', '{'])
        && let Ok(val) = serde_json::from_str::<Value>(&trimmed[json_start..])
    {
        let arr = val
            .as_array()
            .or_else(|| val.get("members").and_then(Value::as_array))
            .or_else(|| val.get("workers").and_then(Value::as_array));
        if let Some(items) = arr {
            for item in items {
                let Some(name) = field_str(item, &["name", "roster_name", "rosterName", "id"])
                else {
                    continue;
                };
                if name.eq_ignore_ascii_case("coordinator") {
                    continue;
                }
                let raw_state = field_str(item, &["state", "status"]).unwrap_or("");
                let Some(status) = parse_status_word(raw_state) else {
                    continue;
                };
                let model = field_str(item, &["model", "modelName"]).map(ToOwned::to_owned);
                rows.push(ParsedStatusRow {
                    name: name.to_owned(),
                    status,
                    model,
                    killed: raw_state.eq_ignore_ascii_case("killed"),
                });
            }
            if !rows.is_empty() {
                return rows;
            }
        }
    }

    // 2. Plain text lines: e.g.
    //    "- worker-1  working  Gemini Neon (High)"
    //    "frontend (Gemini Neon (High)): waiting"
    //    "audit-1 | killed | Gemini Carbon"
    for line in trimmed.lines() {
        let cleaned = line
            .trim()
            .trim_start_matches(['-', '*', '•', '·', '|', ' '])
            .trim();
        if cleaned.is_empty() || cleaned.starts_with("---") {
            continue;
        }
        let lower = cleaned.to_ascii_lowercase();
        let found_state = [
            ("working", AgentStatus::Running, false),
            ("running", AgentStatus::Running, false),
            ("waiting", AgentStatus::Waiting, false),
            ("idle", AgentStatus::Waiting, false),
            ("killed", AgentStatus::Stopped, true),
            ("stopped", AgentStatus::Stopped, false),
            ("failed", AgentStatus::Failed, false),
            ("done", AgentStatus::Done, false),
        ]
        .into_iter()
        .find(|(word, _, _)| has_word_boundary(&lower, word));

        let Some((state_word, status, killed)) = found_state else {
            continue;
        };

        let first_tok = cleaned
            .split(|c: char| c.is_whitespace() || matches!(c, ':' | '|' | '(' | '[' | ','))
            .next()
            .unwrap_or("")
            .trim_start_matches('@');
        if !is_valid_roster_token(first_tok) {
            continue;
        }

        // Extract optional model in parentheses or after the status token / pipe.
        let model = extract_model_hint(cleaned, first_tok, state_word);
        rows.push(ParsedStatusRow {
            name: first_tok.to_owned(),
            status,
            model,
            killed,
        });
    }
    rows
}

fn has_word_boundary(haystack_lower: &str, needle: &str) -> bool {
    let bytes = haystack_lower.as_bytes();
    let nlen = needle.len();
    for (idx, _) in haystack_lower.match_indices(needle) {
        let left_ok = idx == 0 || !bytes[idx - 1].is_ascii_alphanumeric();
        let right = idx + nlen;
        let right_ok = right >= bytes.len() || !bytes[right].is_ascii_alphanumeric();
        if left_ok && right_ok {
            return true;
        }
    }
    false
}

fn extract_model_hint(line: &str, name: &str, state_word: &str) -> Option<String> {
    if line.contains('|') {
        for part in line.split('|').skip(1) {
            let p = part.trim();
            if p.is_empty()
                || p.eq_ignore_ascii_case(name)
                || p.eq_ignore_ascii_case(state_word)
                || parse_status_word(p).is_some()
            {
                continue;
            }
            return Some(clip_text(p, 40));
        }
    }
    if let Some(open) = line.find('(')
        && let Some(close) = line.rfind(')')
        && close > open + 1
    {
        let inside = line[open + 1..close].trim();
        if !inside.is_empty() && parse_status_word(inside).is_none() {
            return Some(clip_text(inside, 40));
        }
    }
    None
}

fn parse_manage_subagents_list(
    output: &str,
) -> Vec<(String, Option<String>, Option<String>, AgentStatus)> {
    let mut out = Vec::new();
    let Some(start) = output.find('[') else {
        return out;
    };
    let Some(end) = output.rfind(']') else {
        return out;
    };
    if end <= start {
        return out;
    }
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(&output[start..=end]) else {
        return out;
    };
    for item in items {
        let Some(cid) = field_str(&item, &["conversationId", "conversation_id", "id"]) else {
            continue;
        };
        let role = field_str(&item, &["role", "Role"]).map(ToOwned::to_owned);
        let typ = field_str(&item, &["type", "TypeName"]).map(ToOwned::to_owned);
        let state = field_str(&item, &["state", "status"])
            .and_then(parse_status_word)
            .unwrap_or(AgentStatus::Waiting);
        out.push((cid.to_owned(), role, typ, state));
    }
    out
}

fn collect_descendants<'a>(
    parent_id: &str,
    children: &HashMap<&'a str, Vec<&'a ToolInputBlock<'a>>>,
) -> Vec<AgentStepSummary> {
    let mut out = Vec::new();
    let Some(direct) = children.get(parent_id) else {
        return out;
    };
    for child in direct {
        out.push(AgentStepSummary {
            id: child.id.to_owned(),
            name: child.name.to_owned(),
            summary: step_summary(child),
            running: child.running,
            is_error: child.is_error,
        });
        out.extend(collect_descendants(child.id, children));
    }
    out
}

struct FollowResult {
    status: AgentStatus,
    result: Option<String>,
    observed_live: bool,
}

fn follow_up_agent(
    agent_id: &str,
    is_subagent: bool,
    later: &[FlatEntry<'_>],
    live_message_ids: &HashSet<&str>,
) -> Option<FollowResult> {
    let mut found: Option<FollowResult> = None;
    for entry in later {
        let entry_live = live_message_ids.contains(entry.message_id);
        match entry.item {
            MessageItem::Tool(tool) => {
                let base_lower = tool_base_name(tool.name).to_ascii_lowercase();
                let input_json = tool.input.to_string();
                if base_lower == "manage_subagents" {
                    if !is_subagent || tool.is_error {
                        continue;
                    }
                    let action = manage_subagents_action(tool.input);
                    if action.eq_ignore_ascii_case("kill_all")
                        || (action.eq_ignore_ascii_case("kill") && input_json.contains(agent_id))
                    {
                        found = Some(FollowResult {
                            status: AgentStatus::Stopped,
                            result: None,
                            observed_live: false,
                        });
                        continue;
                    }
                    if action.eq_ignore_ascii_case("list")
                        && let Some(out) = tool.output
                        && is_valid_subagents_list_output(out)
                    {
                        let mut listed = false;
                        for (cid, _, _, st) in parse_manage_subagents_list(out) {
                            if cid == agent_id {
                                listed = true;
                                found = Some(FollowResult {
                                    status: map_state_for_liveness(st, entry_live),
                                    result: found.as_ref().and_then(|f| f.result.clone()),
                                    observed_live: entry_live,
                                });
                            }
                        }
                        if !listed
                            && !matches!(
                                found.as_ref().map(|f| f.status),
                                Some(
                                    AgentStatus::Done | AgentStatus::Failed | AgentStatus::Stopped
                                )
                            )
                        {
                            found = Some(FollowResult {
                                status: AgentStatus::Ended,
                                result: found.as_ref().and_then(|f| f.result.clone()),
                                observed_live: false,
                            });
                        }
                    }
                    continue;
                }
                if !input_json.contains(agent_id) {
                    continue;
                }
                if is_stop_tool_name(&base_lower) {
                    found = Some(FollowResult {
                        status: AgentStatus::Stopped,
                        result: None,
                        observed_live: false,
                    });
                } else if is_result_tool_name(&base_lower)
                    && let Some(out) = tool.output
                    && !output_says_still_running(out)
                {
                    found = Some(FollowResult {
                        status: if tool.is_error {
                            AgentStatus::Failed
                        } else {
                            AgentStatus::Done
                        },
                        result: Some(out.to_owned()),
                        observed_live: false,
                    });
                }
            }
            MessageItem::Text(text) => {
                if !text.contains(agent_id) {
                    continue;
                }
                let lower = text.to_ascii_lowercase();
                if [
                    "completed",
                    "finished",
                    "done",
                    "failed",
                    "stopped",
                    "killed",
                ]
                .iter()
                .any(|kw| has_word_boundary(&lower, kw))
                {
                    found.get_or_insert_with(|| FollowResult {
                        status: if has_word_boundary(&lower, "failed") {
                            AgentStatus::Failed
                        } else if has_word_boundary(&lower, "killed")
                            || has_word_boundary(&lower, "stopped")
                        {
                            AgentStatus::Stopped
                        } else {
                            AgentStatus::Done
                        },
                        result: None,
                        observed_live: false,
                    });
                }
            }
        }
    }
    found
}

fn spawn_swarm_workers_from_add(
    tool: &ToolInputBlock<'_>,
    message_id: &str,
    live: bool,
) -> Vec<DetectedAgent> {
    let base_name = field_str(tool.input, &["name", "Name"]).unwrap_or("worker");
    let brief =
        field_str(tool.input, &["brief", "Brief", "prompt", "Prompt"]).map(ToOwned::to_owned);
    let model = field_str(tool.input, &["model", "Model"]).map(ToOwned::to_owned);
    let workspace = field_str(tool.input, &["workspace", "Workspace"]).map(ToOwned::to_owned);
    let forked_from = field_str(tool.input, &["fork", "Fork"]).map(ToOwned::to_owned);

    let base_status = if tool.is_error {
        AgentStatus::Failed
    } else if tool.running {
        if live {
            AgentStatus::Running
        } else {
            AgentStatus::Stopped
        }
    } else if live {
        AgentStatus::Running
    } else {
        AgentStatus::Ended
    };

    let tasks: Vec<String> = tool
        .input
        .get("tasks")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(non_empty_str)
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default();

    let count = tool
        .input
        .get("n")
        .and_then(Value::as_u64)
        .unwrap_or(1)
        .clamp(1, 32) as usize;

    let specs: Vec<(String, String, Option<String>)> = if !tasks.is_empty() {
        tasks
            .into_iter()
            .enumerate()
            .map(|(idx, slice)| {
                let roster = format!("{base_name}-{}", idx + 1);
                let title = clip_text(&format!("{roster} · {slice}"), TITLE_CAP);
                let full_prompt = match &brief {
                    Some(b) => Some(format!("{slice}\n\n{b}")),
                    None => Some(slice),
                };
                (roster, title, full_prompt)
            })
            .collect()
    } else if count > 1 {
        (1..=count)
            .map(|idx| {
                let roster = format!("{base_name}-{idx}");
                let title = match &brief {
                    Some(b) => clip_text(
                        &format!("{roster} · {}", b.lines().next().unwrap_or(b)),
                        TITLE_CAP,
                    ),
                    None => roster.clone(),
                };
                (roster, title, brief.clone())
            })
            .collect()
    } else {
        let roster = base_name.to_owned();
        let title = match &brief {
            Some(b) => clip_text(b.lines().next().unwrap_or(b), TITLE_CAP),
            None => roster.clone(),
        };
        vec![(roster, title, brief)]
    };

    specs
        .into_iter()
        .enumerate()
        .map(|(idx, (roster, title, prompt))| {
            let id = if idx == 0 {
                format!("swarm:{}:{}", tool.id, roster)
            } else {
                format!("swarm:{}:{}:{}", tool.id, roster, idx)
            };
            let activity = if tool.is_error {
                tool.output.map(|o| clip_text(o, 100))
            } else if let Some(ref f) = forked_from {
                Some(format!("Geforkt von @{f}"))
            } else {
                Some("Auf dem Swarm-Board gestartet".to_owned())
            };
            DetectedAgent {
                id,
                tool: tool.name.to_owned(),
                kind: AgentKind::SwarmWorker,
                agent_type: Some("swarm".to_owned()),
                title,
                roster_name: Some(roster),
                model: model.clone(),
                workspace: workspace.clone(),
                forked_from: forked_from.clone(),
                prompt,
                status: base_status,
                background: true,
                agent_id: None,
                parent: None,
                depth: 0,
                steps: Vec::new(),
                activity,
                result: if tool.is_error {
                    tool.output.map(ToOwned::to_owned)
                } else {
                    None
                },
                message_id: message_id.to_owned(),
            }
        })
        .collect()
}

/// Detects Antigravity Swarm workers, subagents, workflows, and nested agents in a chat transcript.
pub fn detect_agents(
    messages: &[AgentMessageRef<'_>],
    live_message_ids: &HashSet<&str>,
) -> AgentsSummary {
    let mut flat: Vec<FlatEntry<'_>> = Vec::new();
    let mut tools: Vec<(&str, &ToolInputBlock<'_>, usize)> = Vec::new();
    let mut children: HashMap<&str, Vec<&ToolInputBlock<'_>>> = HashMap::new();
    let mut by_id: HashMap<&str, &ToolInputBlock<'_>> = HashMap::new();

    for msg in messages {
        for item in &msg.items {
            let pos = flat.len();
            flat.push(FlatEntry {
                message_id: msg.id,
                item,
            });
            if let MessageItem::Tool(tb) = item {
                tools.push((msg.id, tb, pos));
                by_id.insert(tb.id, tb);
                if let Some(pid) = tb.parent_id
                    && !pid.is_empty()
                {
                    children.entry(pid).or_default().push(tb);
                }
            }
        }
    }

    let total_tools = tools.len();

    // Pass 1: Antigravity Swarm state machine (`swarm`, board posts, mentions).
    let mut swarm_seen = false;
    let mut swarm_title: Option<String> = None;
    let mut swarm_workers: Vec<DetectedAgent> = Vec::new();
    let mut swarm_board_messages: usize = 0;

    for (msg_id, tb, _) in &tools {
        let base_lower = tool_base_name(tb.name).to_ascii_lowercase();
        let live = live_message_ids.contains(msg_id);

        if is_swarm_tool_name(&base_lower) {
            swarm_seen = true;
            match swarm_action(&base_lower, tb.input)
                .map(str::to_ascii_lowercase)
                .as_deref()
            {
                Some("title") => {
                    if let Some(t) = field_str(tb.input, &["title", "Title"]) {
                        swarm_title = Some(clip_text(t, TITLE_CAP));
                    }
                }
                Some("add") | Some("spawn") => {
                    let spawned = spawn_swarm_workers_from_add(tb, msg_id, live);
                    for worker in spawned {
                        if let Some(existing) = swarm_workers.iter_mut().find(|w| {
                            w.roster_name
                                .as_deref()
                                .zip(worker.roster_name.as_deref())
                                .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
                        }) {
                            *existing = worker;
                        } else {
                            swarm_workers.push(worker);
                        }
                    }
                }
                Some("model") => {
                    let next_model = field_str(tb.input, &["model", "Model"]);
                    let target = field_str(tb.input, &["name", "Name"]).unwrap_or("all");
                    if let Some(m) = next_model {
                        for worker in &mut swarm_workers {
                            if let Some(ref roster) = worker.roster_name
                                && matches_swarm_target(roster, target)
                                && worker.status != AgentStatus::Stopped
                            {
                                worker.model = Some(m.to_owned());
                                worker.activity = Some(format!("Modell gewechselt → {m}"));
                            }
                        }
                    }
                }
                Some("kill") => {
                    if let Some(target) = field_str(tb.input, &["name", "Name"]) {
                        for worker in &mut swarm_workers {
                            if let Some(ref roster) = worker.roster_name
                                && matches_swarm_target(roster, target)
                            {
                                worker.status = AgentStatus::Stopped;
                                worker.activity = Some("Beendet (killed)".to_owned());
                            }
                        }
                    }
                }
                Some("status") => {
                    if let Some(out) = tb.output {
                        for row in parse_swarm_status_output(out) {
                            let mapped = map_state_for_liveness(row.status, live);
                            if let Some(existing) = swarm_workers.iter_mut().find(|w| {
                                w.roster_name
                                    .as_deref()
                                    .is_some_and(|r| r.eq_ignore_ascii_case(&row.name))
                            }) {
                                existing.status = mapped;
                                if let Some(m) = row.model {
                                    existing.model = Some(m);
                                }
                                if row.killed {
                                    existing.activity = Some("Beendet (killed)".to_owned());
                                }
                            } else {
                                swarm_workers.push(DetectedAgent {
                                    id: format!("swarm:discovered:{}", row.name),
                                    tool: tb.name.to_owned(),
                                    kind: AgentKind::SwarmWorker,
                                    agent_type: Some("swarm".to_owned()),
                                    title: row.name.clone(),
                                    roster_name: Some(row.name),
                                    model: row.model,
                                    workspace: None,
                                    forked_from: None,
                                    prompt: None,
                                    status: mapped,
                                    background: true,
                                    agent_id: None,
                                    parent: None,
                                    depth: 0,
                                    steps: Vec::new(),
                                    activity: if row.killed {
                                        Some("Beendet (killed)".to_owned())
                                    } else {
                                        None
                                    },
                                    result: None,
                                    message_id: (*msg_id).to_owned(),
                                });
                            }
                        }
                    }
                }
                _ => {}
            }
            continue;
        }

        if is_swarm_board_tool_name(&base_lower) {
            swarm_seen = true;
            swarm_board_messages = swarm_board_messages.saturating_add(1);
            let msg_text = field_str(tb.input, &["message", "Message", "body", "content", "text"])
                .unwrap_or("");
            for worker in &mut swarm_workers {
                if let Some(ref roster) = worker.roster_name
                    && msg_text
                        .to_ascii_lowercase()
                        .contains(&format!("@{}", roster.to_ascii_lowercase()))
                {
                    worker.activity = Some(clip_text(msg_text, 100));
                    if live && worker.status == AgentStatus::Ended {
                        worker.status = AgentStatus::Running;
                    }
                }
            }
        }
    }

    // Pass 2: Standard Subagents, Antigravity invoke_subagent, Workflows, and nested Agent tools.
    let agent_tool_ids: HashSet<&str> = tools
        .iter()
        .filter(|(_, tb, _)| {
            let base_lower = tool_base_name(tb.name).to_ascii_lowercase();
            !is_swarm_add(&base_lower, tb.input) && is_agent_tool(tb, children.contains_key(tb.id))
        })
        .map(|(_, tb, _)| tb.id)
        .collect();

    let find_parent_agent = |tb: &ToolInputBlock<'_>| -> Option<String> {
        let mut cursor = tb.parent_id;
        while let Some(pid) = cursor {
            if agent_tool_ids.contains(pid) {
                return Some(pid.to_owned());
            }
            cursor = by_id.get(pid).and_then(|parent| parent.parent_id);
        }
        None
    };

    let mut agents: Vec<DetectedAgent> = Vec::new();
    let mut seen_conv_ids: HashSet<String> = HashSet::new();

    for (msg_id, tb, pos) in &tools {
        if !agent_tool_ids.contains(tb.id) {
            continue;
        }
        let base_lower = tool_base_name(tb.name).to_ascii_lowercase();
        let live = live_message_ids.contains(msg_id);
        let background = is_background_agent(tb, &base_lower);
        let agent_id = agent_id_of(tb);
        if let Some(ref cid) = agent_id {
            seen_conv_ids.insert(cid.clone());
        }
        let is_subagent = base_lower.contains("subagent");
        let follow = if background {
            agent_id.as_deref().and_then(|aid| {
                follow_up_agent(aid, is_subagent, &flat[pos + 1..], live_message_ids)
            })
        } else {
            None
        };
        let status = if tb.is_error {
            AgentStatus::Failed
        } else if tb.running {
            if live {
                AgentStatus::Running
            } else {
                AgentStatus::Stopped
            }
        } else if background {
            match &follow {
                Some(f) => map_state_for_liveness(f.status, live || f.observed_live),
                None if live => AgentStatus::Background,
                None => AgentStatus::Ended,
            }
        } else if tb.output.is_none() {
            AgentStatus::Stopped
        } else {
            AgentStatus::Done
        };

        let steps = collect_descendants(tb.id, &children);
        let activity = steps
            .iter()
            .rev()
            .find(|s| s.running)
            .or_else(|| steps.last())
            .map(|s| s.summary.clone());

        let parent = find_parent_agent(tb);
        let mut depth = 0usize;
        let mut cur_parent = parent.as_deref();
        while let Some(pid) = cur_parent {
            depth += 1;
            cur_parent = by_id
                .get(pid)
                .and_then(|p| p.parent_id)
                .filter(|gp| agent_tool_ids.contains(gp));
        }

        let kind = if is_workflow_tool_name(&base_lower) {
            AgentKind::Workflow
        } else if base_lower.contains("subagent") {
            AgentKind::Subagent
        } else {
            AgentKind::Agent
        };

        let result = follow.as_ref().and_then(|f| f.result.clone()).or_else(|| {
            if background && status != AgentStatus::Failed {
                None
            } else {
                tb.output.map(ToOwned::to_owned)
            }
        });

        agents.push(DetectedAgent {
            id: tb.id.to_owned(),
            tool: tb.name.to_owned(),
            kind,
            agent_type: type_of_agent(tb, &base_lower),
            title: title_of_agent(tb),
            roster_name: field_str(tb.input, &["Role", "role"]).map(ToOwned::to_owned),
            model: field_str(tb.input, &["Model", "model"]).map(ToOwned::to_owned),
            workspace: field_str(tb.input, &["Workspace", "workspace"]).map(ToOwned::to_owned),
            forked_from: None,
            prompt: field_str(
                tb.input,
                &[
                    "Prompt",
                    "prompt",
                    "instructions",
                    "Description",
                    "description",
                ],
            )
            .map(ToOwned::to_owned),
            status,
            background,
            agent_id,
            parent,
            depth,
            steps,
            activity,
            result,
            message_id: (*msg_id).to_owned(),
        });
    }

    // Pass 3: Discover and track Antigravity subagents reported by `manage_subagents`
    // even if their original `invoke_subagent` call was compacted away.
    let mut discovered_idx_by_cid: HashMap<String, usize> = HashMap::new();
    for (msg_id, tb, _) in &tools {
        let base_lower = tool_base_name(tb.name).to_ascii_lowercase();
        if base_lower != "manage_subagents" || tb.is_error {
            continue;
        }
        let action = manage_subagents_action(tb.input);
        let msg_live = live_message_ids.contains(msg_id);

        if action.eq_ignore_ascii_case("kill_all") {
            for &idx in discovered_idx_by_cid.values() {
                if !matches!(
                    agents[idx].status,
                    AgentStatus::Done | AgentStatus::Failed | AgentStatus::Stopped
                ) {
                    agents[idx].status = AgentStatus::Stopped;
                }
            }
            continue;
        }
        if action.eq_ignore_ascii_case("kill") {
            let input_json = tb.input.to_string();
            for (cid, &idx) in &discovered_idx_by_cid {
                if input_json.contains(cid.as_str()) {
                    agents[idx].status = AgentStatus::Stopped;
                }
            }
            continue;
        }
        if !action.eq_ignore_ascii_case("list") {
            continue;
        }
        let Some(out) = tb.output else {
            continue;
        };
        if !is_valid_subagents_list_output(out) {
            continue;
        }
        let rows = parse_manage_subagents_list(out);
        let listed_cids: HashSet<&str> = rows.iter().map(|(cid, ..)| cid.as_str()).collect();
        for (cid, &idx) in &discovered_idx_by_cid {
            if !listed_cids.contains(cid.as_str())
                && matches!(
                    agents[idx].status,
                    AgentStatus::Running | AgentStatus::Background | AgentStatus::Waiting
                )
            {
                agents[idx].status = AgentStatus::Ended;
            }
        }
        for (cid, role, typ, state) in rows {
            let mapped = map_state_for_liveness(state, msg_live);
            if let Some(&idx) = discovered_idx_by_cid.get(&cid) {
                agents[idx].status = mapped;
                agents[idx].message_id = (*msg_id).to_owned();
                if agents[idx].roster_name.is_none()
                    && let Some(r) = role
                {
                    agents[idx].title = r.clone();
                    agents[idx].roster_name = Some(r);
                }
                if agents[idx].agent_type.is_none() && typ.is_some() {
                    agents[idx].agent_type = typ;
                }
                continue;
            }
            if seen_conv_ids.contains(&cid) {
                continue;
            }
            seen_conv_ids.insert(cid.clone());
            let idx = agents.len();
            discovered_idx_by_cid.insert(cid.clone(), idx);
            agents.push(DetectedAgent {
                id: format!("subagent:{cid}"),
                tool: tb.name.to_owned(),
                kind: AgentKind::Subagent,
                agent_type: typ,
                title: role.clone().unwrap_or_else(|| clip_text(&cid, 24)),
                roster_name: role,
                model: None,
                workspace: None,
                forked_from: None,
                prompt: None,
                status: mapped,
                background: true,
                agent_id: Some(cid),
                parent: None,
                depth: 0,
                steps: Vec::new(),
                activity: None,
                result: None,
                message_id: (*msg_id).to_owned(),
            });
        }
    }

    // Apply `send_message` activity updates to matching agents or swarm workers.
    for (_, tb, _) in &tools {
        let base_lower = tool_base_name(tb.name).to_ascii_lowercase();
        if !matches!(base_lower.as_str(), "send_message" | "sendmessage") {
            continue;
        }
        let Some(recipient) = field_str(tb.input, &["Recipient", "recipient", "to"]) else {
            continue;
        };
        let snippet =
            field_str(tb.input, &["Message", "message", "content"]).map(|m| clip_text(m, 100));
        let Some(text) = snippet else {
            continue;
        };
        for agent in &mut agents {
            if agent.agent_id.as_deref() == Some(recipient)
                || agent
                    .roster_name
                    .as_deref()
                    .is_some_and(|r| r.eq_ignore_ascii_case(recipient))
            {
                agent.activity = Some(format!("Nachricht: {text}"));
            }
        }
        for worker in &mut swarm_workers {
            if worker
                .roster_name
                .as_deref()
                .is_some_and(|r| r.eq_ignore_ascii_case(recipient))
            {
                worker.activity = Some(format!("Nachricht: {text}"));
            }
        }
    }

    let swarm = if swarm_seen || !swarm_workers.is_empty() {
        let active_count = swarm_workers
            .iter()
            .filter(|w| w.status.is_active())
            .count();
        let waiting_count = swarm_workers
            .iter()
            .filter(|w| w.status == AgentStatus::Waiting)
            .count();
        let done_count = swarm_workers
            .iter()
            .filter(|w| w.status == AgentStatus::Done)
            .count();
        Some(SwarmOverview {
            title: swarm_title,
            workers: swarm_workers,
            board_messages: swarm_board_messages,
            active_count,
            waiting_count,
            done_count,
        })
    } else {
        None
    };

    let active_count = agents.iter().filter(|a| a.status.is_active()).count()
        + swarm.as_ref().map_or(0, |s| s.active_count);
    let waiting_count = agents
        .iter()
        .filter(|a| a.status == AgentStatus::Waiting)
        .count()
        + swarm.as_ref().map_or(0, |s| s.waiting_count);

    AgentsSummary {
        swarm,
        agents,
        total_tools,
        active_count,
        waiting_count,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use serde_json::json;

    fn mk_tool<'a>(
        id: &'a str,
        name: &'a str,
        input: &'a Value,
        output: Option<&'a str>,
        running: bool,
        is_error: bool,
        parent_id: Option<&'a str>,
    ) -> MessageItem<'a> {
        MessageItem::Tool(ToolInputBlock {
            id,
            name,
            input,
            output,
            running,
            is_error,
            parent_id,
        })
    }

    #[test]
    fn detects_antigravity_swarm_lifecycle_fanout_model_status_and_kill() {
        let in_title = json!({ "action": "title", "title": "Auth & API Refactor" });
        let in_add_one = json!({
            "action": "add",
            "name": "backend",
            "model": "Gemini Neon (High)",
            "workspace": "share",
            "brief": "Rewrite token rotation and verify tests."
        });
        let in_add_sharded = json!({
            "action": "add",
            "name": "audit",
            "tasks": ["auth module", "billing module"],
            "brief": "Audit security invariants"
        });
        let in_model =
            json!({ "action": "model", "name": "audit", "model": "Gemini Carbon (High)" });
        let in_status = json!({ "action": "status" });
        let in_kill = json!({ "action": "kill", "name": "audit-2" });
        let in_models_query = json!({ "action": "models" });
        let status_out = "\
coordinator (Gemini Neon (High)): working\n\
- backend (Gemini Neon (High)): working\n\
- audit-1 (Gemini Carbon (High)): waiting\n\
- audit-2 (Gemini Carbon (High)): working\n";

        let msgs = vec![AgentMessageRef {
            id: "m-live",
            items: vec![
                mk_tool(
                    "s1",
                    "default_api:swarm",
                    &in_title,
                    Some("ok"),
                    false,
                    false,
                    None,
                ),
                mk_tool(
                    "s2",
                    "swarm",
                    &in_models_query,
                    Some("models..."),
                    false,
                    false,
                    None,
                ),
                mk_tool(
                    "s3",
                    "swarm",
                    &in_add_one,
                    Some("spawned backend"),
                    false,
                    false,
                    None,
                ),
                mk_tool(
                    "s4",
                    "swarm",
                    &in_add_sharded,
                    Some("spawned audit-1, audit-2"),
                    false,
                    false,
                    None,
                ),
                mk_tool(
                    "s5",
                    "swarm",
                    &in_model,
                    Some("switched"),
                    false,
                    false,
                    None,
                ),
                mk_tool(
                    "s6",
                    "swarm",
                    &in_status,
                    Some(status_out),
                    false,
                    false,
                    None,
                ),
                mk_tool(
                    "s7",
                    "swarm",
                    &in_kill,
                    Some("killed audit-2"),
                    false,
                    false,
                    None,
                ),
            ],
        }];

        let live: HashSet<&str> = ["m-live"].into_iter().collect();
        let summary = detect_agents(&msgs, &live);
        let swarm = summary.swarm.expect("expected swarm overview");
        assert_eq!(swarm.title.as_deref(), Some("Auth & API Refactor"));
        assert_eq!(swarm.workers.len(), 3);
        assert_eq!(swarm.workers[0].roster_name.as_deref(), Some("backend"));
        assert_eq!(swarm.workers[0].status, AgentStatus::Running);
        assert_eq!(swarm.workers[0].workspace.as_deref(), Some("share"));
        assert_eq!(swarm.workers[1].roster_name.as_deref(), Some("audit-1"));
        assert_eq!(swarm.workers[1].status, AgentStatus::Waiting);
        assert_eq!(
            swarm.workers[1].model.as_deref(),
            Some("Gemini Carbon (High)")
        );
        assert_eq!(swarm.workers[2].roster_name.as_deref(), Some("audit-2"));
        assert_eq!(swarm.workers[2].status, AgentStatus::Stopped);
        assert_eq!(swarm.active_count, 1);
        assert_eq!(swarm.waiting_count, 1);
        assert_eq!(summary.active_count, 1);
    }

    #[test]
    fn detects_antigravity_invoke_subagent_manage_subagents_and_workflows() {
        let in_inv = json!({
            "TypeName": "research",
            "Role": "Codebase Researcher",
            "Prompt": "Inspect all auth routes",
            "Model": "flash",
            "Workspace": "inherit"
        });
        let out_inv = "Subagent launched. conversationId: 3ef2ec75-3b35-49af-9912-5d7d07be0fbc";
        let in_list = json!({ "Action": "list" });
        let out_list = r#"You have 2 active subagent(s):
[{"role":"Codebase Researcher","type":"research","conversationId":"3ef2ec75-3b35-49af-9912-5d7d07be0fbc","state":"idle"},{"role":"UI Auditor","type":"research","conversationId":"ebe22178-18dd-4812-b070-1e02551c1e25","state":"running"}]"#;
        let in_wf = json!({
            "Description": "Deep multi-agent audit",
            "ScriptPath": "/tmp/audit.py"
        });
        let out_wf = "Workflow launched in background. Task ID: wf123456";
        let in_def = json!({
            "Name": "auditor",
            "Description": "Custom auditor",
            "SystemPrompt": "Audit code"
        });

        let msgs = vec![AgentMessageRef {
            id: "m-live",
            items: vec![
                mk_tool(
                    "d1",
                    "define_subagent",
                    &in_def,
                    Some("ok"),
                    false,
                    false,
                    None,
                ),
                mk_tool(
                    "i1",
                    "invoke_subagent",
                    &in_inv,
                    Some(out_inv),
                    false,
                    false,
                    None,
                ),
                mk_tool(
                    "w1",
                    "run_workflow",
                    &in_wf,
                    Some(out_wf),
                    false,
                    false,
                    None,
                ),
                mk_tool(
                    "l1",
                    "manage_subagents",
                    &in_list,
                    Some(out_list),
                    false,
                    false,
                    None,
                ),
            ],
        }];

        let live: HashSet<&str> = ["m-live"].into_iter().collect();
        let summary = detect_agents(&msgs, &live);
        assert!(summary.swarm.is_none());
        // define_subagent is excluded; invoke_subagent + run_workflow + 1 newly discovered subagent = 3
        assert_eq!(summary.agents.len(), 3);
        assert_eq!(summary.agents[0].title, "Codebase Researcher");
        assert_eq!(summary.agents[0].status, AgentStatus::Waiting);
        assert_eq!(summary.agents[0].agent_type.as_deref(), Some("research"));
        assert_eq!(summary.agents[1].kind, AgentKind::Workflow);
        assert_eq!(summary.agents[1].status, AgentStatus::Background);
        assert_eq!(summary.agents[2].title, "UI Auditor");
        assert_eq!(summary.agents[2].status, AgentStatus::Running);
        assert_eq!(summary.active_count, 2);
        assert_eq!(summary.waiting_count, 1);
    }

    #[test]
    fn detects_nested_claude_task_agents_with_parent_ids() {
        let in_parent = json!({ "description": "Explore repo", "prompt": "Find auth", "subagent_type": "Explore" });
        let in_child = json!({ "pattern": "auth" });
        let msgs = vec![AgentMessageRef {
            id: "m1",
            items: vec![
                mk_tool("t1", "Task", &in_parent, None, true, false, None),
                mk_tool(
                    "c1",
                    "Grep",
                    &in_child,
                    Some("3 hits"),
                    false,
                    false,
                    Some("t1"),
                ),
            ],
        }];
        let live: HashSet<&str> = ["m1"].into_iter().collect();
        let summary = detect_agents(&msgs, &live);
        assert_eq!(summary.agents.len(), 1);
        assert_eq!(summary.agents[0].status, AgentStatus::Running);
        assert_eq!(summary.agents[0].steps.len(), 1);
        assert_eq!(summary.agents[0].activity.as_deref(), Some("Grep: auth"));
    }

    #[test]
    fn demotes_finished_turn_subagents_and_tracks_manage_subagents_kill_all() {
        let in_inv = json!({
            "TypeName": "research",
            "Role": "Backend & Data Compat Auditor",
            "Prompt": "Audit backend"
        });
        let out_inv = "Subagent launched. conversationId: 2380c488-263c-4573-af12-bc158394c53c";
        let in_list = json!({ "Action": "list" });
        let out_list = r#"You have 2 active subagent(s):
[{"role":"Backend & Data Compat Auditor","type":"research","conversationId":"2380c488-263c-4573-af12-bc158394c53c","state":"running"},{"role":"Views & Bug Auditor","type":"research","conversationId":"9980c488-263c-4573-af12-bc158394c53d","state":"running"}]"#;
        let in_kill_all = json!({ "Action": "kill_all" });
        let in_read = json!({ "Path": "/tmp/foo.rs" });

        // 1. Even if a turn with `invoke_subagent` + `manage_subagents(list)` ends WITHOUT kill_all,
        //    the subagents must NOT remain "Running" when idle or during an unrelated follow-up prompt.
        let msgs_without_kill = vec![
            AgentMessageRef {
                id: "m-old",
                items: vec![
                    mk_tool(
                        "i1",
                        "invoke_subagent",
                        &in_inv,
                        Some(out_inv),
                        false,
                        false,
                        None,
                    ),
                    mk_tool(
                        "l1",
                        "manage_subagents",
                        &in_list,
                        Some(out_list),
                        false,
                        false,
                        None,
                    ),
                ],
            },
            AgentMessageRef {
                id: "m-new",
                items: vec![mk_tool(
                    "r1",
                    "read_file",
                    &in_read,
                    Some("ok"),
                    false,
                    false,
                    None,
                )],
            },
        ];

        // Idle chat: no active or waiting agents.
        let idle = HashSet::new();
        let summary_idle = detect_agents(&msgs_without_kill, &idle);
        assert_eq!(summary_idle.active_count, 0);
        assert_eq!(summary_idle.waiting_count, 0);
        assert_eq!(summary_idle.agents.len(), 2);
        assert_eq!(summary_idle.agents[0].status, AgentStatus::Ended);
        assert_eq!(summary_idle.agents[1].status, AgentStatus::Ended);

        // Unrelated newer prompt streaming: old turn's subagents must NOT resurrect as Running!
        let new_live: HashSet<&str> = ["m-new"].into_iter().collect();
        let summary_new_turn = detect_agents(&msgs_without_kill, &new_live);
        assert_eq!(summary_new_turn.active_count, 0);
        assert_eq!(summary_new_turn.waiting_count, 0);
        assert_eq!(summary_new_turn.agents[0].status, AgentStatus::Ended);
        assert_eq!(summary_new_turn.agents[1].status, AgentStatus::Ended);

        // 2. When `manage_subagents(Action="kill_all")` runs (even during a still-live turn),
        //    BOTH Pass-2 (`invoke_subagent`) and Pass-3 (list-discovered) subagents become Stopped.
        let msgs_with_kill = vec![AgentMessageRef {
            id: "m-live",
            items: vec![
                mk_tool(
                    "i1",
                    "invoke_subagent",
                    &in_inv,
                    Some(out_inv),
                    false,
                    false,
                    None,
                ),
                mk_tool(
                    "l1",
                    "manage_subagents",
                    &in_list,
                    Some(out_list),
                    false,
                    false,
                    None,
                ),
                mk_tool(
                    "k1",
                    "manage_subagents",
                    &in_kill_all,
                    Some("Successfully killed 2 subagent(s)"),
                    false,
                    false,
                    None,
                ),
            ],
        }];
        let live: HashSet<&str> = ["m-live"].into_iter().collect();
        let summary_killed = detect_agents(&msgs_with_kill, &live);
        assert_eq!(summary_killed.active_count, 0);
        assert_eq!(summary_killed.waiting_count, 0);
        assert_eq!(summary_killed.agents.len(), 2);
        assert_eq!(summary_killed.agents[0].status, AgentStatus::Stopped);
        assert_eq!(summary_killed.agents[1].status, AgentStatus::Stopped);
    }

    #[test]
    fn finished_swarm_turn_does_not_stay_active_or_waiting_on_later_prompts() {
        let in_add = json!({ "action": "add", "name": "backend", "brief": "Work" });
        let in_status = json!({ "action": "status" });
        let status_out = "- backend: working\n- audit-1: waiting\n";
        let in_read = json!({ "Path": "/tmp/a.rs" });
        let msgs = vec![
            AgentMessageRef {
                id: "m-swarm",
                items: vec![
                    mk_tool("s1", "swarm", &in_add, Some("ok"), false, false, None),
                    mk_tool(
                        "s2",
                        "swarm",
                        &in_status,
                        Some(status_out),
                        false,
                        false,
                        None,
                    ),
                ],
            },
            AgentMessageRef {
                id: "m-followup",
                items: vec![mk_tool(
                    "r1",
                    "read_file",
                    &in_read,
                    Some("ok"),
                    false,
                    false,
                    None,
                )],
            },
        ];

        let idle = HashSet::new();
        let summary_idle = detect_agents(&msgs, &idle);
        assert_eq!(summary_idle.active_count, 0);
        assert_eq!(summary_idle.waiting_count, 0);

        let followup_live: HashSet<&str> = ["m-followup"].into_iter().collect();
        let summary_followup = detect_agents(&msgs, &followup_live);
        assert_eq!(summary_followup.active_count, 0);
        assert_eq!(summary_followup.waiting_count, 0);
    }
}
