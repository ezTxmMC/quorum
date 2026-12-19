import type { Block, Message } from './types';

type ToolBlock = Extract<Block, { kind: 'tool' }>;

/** running = arbeitet im Vordergrund, background = läuft im Hintergrund weiter, waiting = wartet (z. B. Swarm-Worker / Subagent im Leerlauf), ended = Hintergrund-Agent ohne gemeldetes Ergebnis, als der Lauf endete. */
export type AgentStatus = 'running' | 'background' | 'waiting' | 'done' | 'failed' | 'stopped' | 'ended';

export type AgentKind = 'swarm' | 'subagent' | 'workflow' | 'agent';

export interface AgentInfo {
  /** ID des Werkzeugaufrufs, der den Agenten gestartet hat. */
  id: string;
  tool: string;
  kind?: AgentKind;
  /** Art des Agenten (z. B. „Explore“, „browser“, „swarm“, „workflow“), wenn der Anbieter sie nennt. */
  type?: string;
  title: string;
  rosterName?: string;
  model?: string;
  workspace?: string;
  forkedFrom?: string;
  prompt?: string;
  status: AgentStatus;
  background: boolean;
  /** Vom Anbieter vergebene Kennung, über die spätere Aufrufe (Ergebnis abholen, stoppen) den Agenten ansprechen. */
  agentId?: string;
  /** Übergeordneter Agent bei verschachtelten Agenten. */
  parent?: string;
  depth: number;
  steps: ToolBlock[];
  /** Was der Agent gerade tut bzw. zuletzt getan hat. */
  activity?: string;
  result?: string;
  messageId: string;
}

export interface SwarmOverview {
  title?: string;
  workers: AgentInfo[];
  boardMessages: number;
}

const AGENT_NAME = /^(task|agent|subagent|sub_agent|spawn_agent|spawn_subagent|invoke_subagent|browser_subagent|create_subagent|use_subagent|delegate|delegate_task|dispatch_agent|run_agent|launch_agent|call_agent|agent_tool|new_task)$/i;
const WORKFLOW_NAME = /^(run_workflow|workflow)$/i;
const SWARM_NAME = /^(swarm|swarm_add|swarm_spawn|swarm_status|swarm_kill|swarm_model|swarm_title|swarm_models)$/i;
const SWARM_BOARD_NAME = /^(swarm_post|swarm_board|board_post|post_board|post_message)$/i;
const RESULT_NAME = /^(taskoutput|task_output|agentoutput|agentoutputtool|agent_output|wait|wait_agent|get_agent_result|check_agent|listagents|list_agents)$/i;
const STOP_NAME = /^(taskstop|task_stop|killshell|kill_shell|close_agent|stop_agent|cancel_agent|kill_agent)$/i;
const HELPER_NAME = /^(define_subagent|subagenthandback|subagent_handback|manage_subagents|send_message|sendmessage)$/i;
const NOT_AN_AGENT = /bash|shell|command|exec|edit|write|read|grep|glob|search|fetch/i;
const AGENT_INPUT_KEYS = ['prompt', 'Prompt', 'description', 'Description', 'subagent_type', 'agent_type', 'TypeName', 'Role', 'agent', 'instructions', 'message', 'Task', 'TaskName', 'task', 'brief', 'Script'];
const LAUNCHED = /async agent launched|agent (was |has been )?(launched|started|spawned)|running in the background|started in the background|spawn(ed)? (successfully|agent)|launched successfully|workflow launched in background|subagent launched|conversationid/i;
const STILL_RUNNING = /\b(still running|not (yet )?(complete|completed|finished|done)|in[_ ]progress|status["':\s]+running|timed out waiting)\b/i;
const FINISHED_NOTE = /\b(completed|finished|done|failed|stopped|killed)\b/i;
const AGENT_ID = /(?:conversation[_ ]?id|conversationId|agent[_ ]?id|agentId|task[_ ]?id|taskId|task id|thread[_ ]?id|receiver_thread_ids?)["'\]:=\s[]+([\w-]{6,})/i;
const TITLE_CAP = 90;

/** Werkzeugname ohne Server-/Namensraum-Präfix („mcp__x__task“, „collab:spawn_agent“, „default_api:swarm“). */
function baseName(name: string): string {
  return name.split(/__|[:./]/).filter(Boolean).pop() ?? name;
}

function record(tool: ToolBlock): Record<string, unknown> {
  return tool.input && typeof tool.input === 'object' && !Array.isArray(tool.input) ? (tool.input as Record<string, unknown>) : {};
}

function text(value: unknown): string | undefined {
  return typeof value === 'string' && value.trim() ? value.trim() : undefined;
}

function clip(value: string, max = TITLE_CAP): string {
  const flat = value.replace(/\s+/g, ' ').trim();
  return flat.length > max ? `${flat.slice(0, max)}…` : flat;
}

function swarmActionOf(name: string, input: Record<string, unknown>): string | undefined {
  const lower = name.toLowerCase();
  if (lower === 'swarm') return text(input.action ?? input.Action)?.toLowerCase();
  if (lower === 'swarm_add' || lower === 'swarm_spawn') return 'add';
  if (lower === 'swarm_status') return 'status';
  if (lower === 'swarm_kill') return 'kill';
  if (lower === 'swarm_model') return 'model';
  if (lower === 'swarm_title') return 'title';
  if (lower === 'swarm_models') return 'models';
  return undefined;
}

/**
 * Ein Werkzeugaufruf startet einen Agenten, wenn mindestens eines zutrifft: andere Aufrufe hängen an ihm (parentId),
 * die Eingabe nennt einen Agententyp, es handelt sich um einen Antigravity-Swarm-`add`-Aufruf oder einen Workflow,
 * oder der Name ist ein bekannter Agenten-Starter und die Eingabe sieht nach einem Auftrag aus.
 */
export function isAgentTool(tool: ToolBlock, hasChildren: boolean): boolean {
  const name = baseName(tool.name);
  const input = record(tool);
  if (SWARM_NAME.test(name)) {
    const action = swarmActionOf(name, input);
    return action === 'add' || action === 'spawn';
  }
  if (RESULT_NAME.test(name) || STOP_NAME.test(name) || HELPER_NAME.test(name) || SWARM_BOARD_NAME.test(name)) {
    return false;
  }
  if (hasChildren || WORKFLOW_NAME.test(name)) {
    return true;
  }
  if (text(input.subagent_type) || text(input.agent_type) || text(input.TypeName)) {
    return true;
  }
  if (AGENT_NAME.test(name)) {
    return tool.input === undefined || AGENT_INPUT_KEYS.some((key) => input[key] !== undefined);
  }
  return !NOT_AN_AGENT.test(name) && !!text(input.prompt ?? input.Prompt) && !!text(input.description ?? input.Description ?? input.Role) && /agent/i.test(name);
}

function titleOf(tool: ToolBlock): string {
  const input = record(tool);
  const prompt = text(input.Prompt) ?? text(input.prompt) ?? text(input.instructions) ?? text(input.message) ?? text(input.Task) ?? text(input.task) ?? text(input.brief);
  const firstLine = prompt?.split('\n').find((line) => line.trim());
  const title =
    text(input.Role) ??
    text(input.role) ??
    text(input.Description) ??
    text(input.description) ??
    text(input.TaskName) ??
    text(input.title) ??
    text(input.name) ??
    text(input.ScriptPath) ??
    firstLine ??
    text(input.TypeName) ??
    text(input.subagent_type) ??
    baseName(tool.name);
  return clip(title, TITLE_CAP);
}

function typeOf(tool: ToolBlock): string | undefined {
  const name = baseName(tool.name);
  if (WORKFLOW_NAME.test(name)) {
    return 'workflow';
  }
  const input = record(tool);
  const named = text(input.TypeName) ?? text(input.subagent_type) ?? text(input.agent_type) ?? text(input.agent);
  if (named) {
    return named;
  }
  return /browser/i.test(tool.name) ? 'browser' : undefined;
}

function summary(tool: ToolBlock): string {
  const input = record(tool);
  const value = ['description', 'Description', 'command', 'cmd', 'CommandLine', 'pattern', 'query', 'file_path', 'path', 'Path', 'url', 'prompt', 'Prompt'].map((key) => text(input[key])).find(Boolean);
  return value ? `${tool.name}: ${value.replace(/\s+/g, ' ').slice(0, 120)}` : tool.name;
}

function isBackground(tool: ToolBlock): boolean {
  if (tool.isError) {
    return false;
  }
  const name = baseName(tool.name);
  return record(tool).run_in_background === true || /spawn/i.test(name) || /^invoke_subagent$/i.test(name) || WORKFLOW_NAME.test(name) || (tool.output !== undefined && LAUNCHED.test(tool.output.slice(0, 400)));
}

function agentIdOf(tool: ToolBlock): string | undefined {
  const fromOutput = tool.output ? AGENT_ID.exec(tool.output.slice(0, 700))?.[1] : undefined;
  const receivers = record(tool).agents;
  return fromOutput ?? (Array.isArray(receivers) && typeof receivers[0] === 'string' ? receivers[0] : undefined);
}

function parseStatusWord(raw: string | undefined): AgentStatus | undefined {
  switch (raw?.trim().toLowerCase()) {
    case 'working':
    case 'running':
    case 'active':
    case 'in_progress':
    case 'busy':
      return 'running';
    case 'waiting':
    case 'idle':
    case 'asleep':
    case 'sleeping':
    case 'ready':
    case 'paused':
      return 'waiting';
    case 'done':
    case 'completed':
    case 'finished':
    case 'complete':
      return 'done';
    case 'failed':
    case 'error':
    case 'errored':
    case 'crashed':
      return 'failed';
    case 'stopped':
    case 'killed':
    case 'cancelled':
    case 'canceled':
    case 'terminated':
      return 'stopped';
    default:
      return undefined;
  }
}

function mapLiveness(status: AgentStatus, anyLive: boolean): AgentStatus {
  if (!anyLive && (status === 'running' || status === 'background')) {
    return 'ended';
  }
  return status;
}

function matchesSwarmTarget(rosterName: string, target: string): boolean {
  if (target.toLowerCase() === 'all') return true;
  if (rosterName.toLowerCase() === target.toLowerCase()) return true;
  const prefix = `${target.toLowerCase()}-`;
  const lower = rosterName.toLowerCase();
  if (lower.startsWith(prefix)) {
    const suffix = lower.slice(prefix.length);
    return suffix.length > 0 && /^\d+$/.test(suffix);
  }
  return false;
}

interface ParsedSwarmRow {
  name: string;
  status: AgentStatus;
  model?: string;
  killed: boolean;
}

function parseSwarmStatusOutput(output: string): ParsedSwarmRow[] {
  const trimmed = output.trim();
  if (!trimmed) return [];
  const rows: ParsedSwarmRow[] = [];

  const jsonStart = trimmed.search(/[[{]/);
  if (jsonStart >= 0) {
    try {
      const parsed = JSON.parse(trimmed.slice(jsonStart)) as Record<string, unknown> | unknown[];
      const arr = Array.isArray(parsed)
        ? parsed
        : Array.isArray(parsed.members)
          ? parsed.members
          : Array.isArray(parsed.workers)
            ? parsed.workers
            : null;
      if (arr) {
        for (const item of arr) {
          if (!item || typeof item !== 'object') continue;
          const rec = item as Record<string, unknown>;
          const name = text(rec.name ?? rec.roster_name ?? rec.rosterName ?? rec.id);
          if (!name || name.toLowerCase() === 'coordinator') continue;
          const rawState = text(rec.state ?? rec.status);
          const status = parseStatusWord(rawState);
          if (!status) continue;
          rows.push({
            name,
            status,
            model: text(rec.model ?? rec.modelName),
            killed: rawState?.toLowerCase() === 'killed',
          });
        }
        if (rows.length > 0) return rows;
      }
    } catch {
      // Fall through to plain-text parsing.
    }
  }

  for (const line of trimmed.split('\n')) {
    const cleaned = line.trim().replace(/^[-*•·|\s]+/, '').trim();
    if (!cleaned || cleaned.startsWith('---')) continue;
    const match = /\b(working|running|waiting|idle|killed|stopped|failed|done)\b/i.exec(cleaned);
    if (!match) continue;
    const status = parseStatusWord(match[1]);
    if (!status) continue;
    const firstTok = cleaned.split(/[\s:|([\],]/)[0]?.replace(/^@/, '') ?? '';
    if (!firstTok || firstTok.length > 32 || !/^[a-z0-9][a-z0-9_-]*$/i.test(firstTok)) continue;
    if (/^(coordinator|member|name|model|state|status|swarm|roster)$/i.test(firstTok)) continue;
    const open = cleaned.indexOf('(');
    const close = cleaned.lastIndexOf(')');
    const paren = open >= 0 && close > open + 1 ? cleaned.slice(open + 1, close).trim() : undefined;
    const model = paren && !parseStatusWord(paren) ? clip(paren, 40) : undefined;
    rows.push({
      name: firstTok,
      status,
      model,
      killed: match[1].toLowerCase() === 'killed',
    });
  }
  return rows;
}

function parseManageSubagentsList(output: string): { id: string; role?: string; type?: string; status: AgentStatus }[] {
  const start = output.indexOf('[');
  const end = output.lastIndexOf(']');
  if (start < 0 || end <= start) return [];
  try {
    const arr = JSON.parse(output.slice(start, end + 1)) as unknown[];
    if (!Array.isArray(arr)) return [];
    const out: { id: string; role?: string; type?: string; status: AgentStatus }[] = [];
    for (const item of arr) {
      if (!item || typeof item !== 'object') continue;
      const rec = item as Record<string, unknown>;
      const id = text(rec.conversationId ?? rec.conversation_id ?? rec.id);
      if (!id) continue;
      out.push({
        id,
        role: text(rec.role ?? rec.Role),
        type: text(rec.type ?? rec.TypeName),
        status: parseStatusWord(text(rec.state ?? rec.status)) ?? 'waiting',
      });
    }
    return out;
  } catch {
    return [];
  }
}

interface Follow {
  status: AgentStatus;
  result?: string;
}

/** Sucht nach dem Start eines Hintergrund-Agenten die Aufrufe und Meldungen, die ihn über seine Kennung ansprechen. */
function followUp(agentId: string, later: Block[]): Follow | undefined {
  let found: Follow | undefined;
  for (const block of later) {
    if (block.kind === 'tool') {
      const name = baseName(block.name);
      const inputJson = JSON.stringify(block.input ?? '');
      if (name.toLowerCase() === 'manage_subagents') {
        const rec = record(block);
        const action = text(rec.Action ?? rec.action)?.toLowerCase();
        if (action === 'kill_all' || (action === 'kill' && inputJson.includes(agentId))) {
          found = { status: 'stopped' };
          continue;
        }
        if (action === 'list' && block.output) {
          const hit = parseManageSubagentsList(block.output).find((entry) => entry.id === agentId);
          if (hit) found = { status: hit.status, result: found?.result };
        }
        continue;
      }
      if (inputJson.includes(agentId)) {
        if (STOP_NAME.test(name)) {
          found = { status: 'stopped' };
        }
        if (RESULT_NAME.test(name) && block.output !== undefined && !STILL_RUNNING.test(block.output.slice(0, 300))) {
          found = { status: block.isError ? 'failed' : 'done', result: block.output };
        }
      }
    }
    if ((block.kind === 'text' || block.kind === 'inject') && block.text.includes(agentId) && FINISHED_NOTE.test(block.text)) {
      found = found ?? { status: /failed/i.test(block.text) ? 'failed' : /killed|stopped/i.test(block.text) ? 'stopped' : 'done' };
    }
  }
  return found;
}

function statusOf(tool: ToolBlock, live: boolean, background: boolean, follow: Follow | undefined): AgentStatus {
  if (tool.isError) {
    return 'failed';
  }
  if (tool.running) {
    return live ? 'running' : 'stopped';
  }
  if (background) {
    return follow?.status ?? (live ? 'background' : 'ended');
  }
  return tool.output === undefined ? 'stopped' : 'done';
}

function descendants(id: string, children: Map<string, ToolBlock[]>): ToolBlock[] {
  return (children.get(id) ?? []).flatMap((child) => [child, ...descendants(child.id, children)]);
}

function spawnSwarmWorkers(tool: ToolBlock, messageId: string, live: boolean): AgentInfo[] {
  const input = record(tool);
  const baseRoster = text(input.name ?? input.Name) ?? 'worker';
  const brief = text(input.brief ?? input.Brief ?? input.prompt ?? input.Prompt);
  const model = text(input.model ?? input.Model);
  const workspace = text(input.workspace ?? input.Workspace);
  const forkedFrom = text(input.fork ?? input.Fork);
  const status: AgentStatus = tool.isError ? 'failed' : tool.running ? (live ? 'running' : 'stopped') : (live ? 'running' : 'ended');

  const rawTasks = Array.isArray(input.tasks) ? input.tasks.map((t) => text(t)).filter((t): t is string => Boolean(t)) : [];
  const rawN = typeof input.n === 'number' && Number.isFinite(input.n) ? Math.max(1, Math.min(32, Math.floor(input.n))) : 1;

  const specs: { roster: string; title: string; prompt?: string }[] = rawTasks.length > 0
    ? rawTasks.map((slice, idx) => ({
        roster: `${baseRoster}-${idx + 1}`,
        title: clip(`${baseRoster}-${idx + 1} · ${slice}`),
        prompt: brief ? `${slice}\n\n${brief}` : slice,
      }))
    : rawN > 1
      ? Array.from({ length: rawN }, (_, idx) => ({
          roster: `${baseRoster}-${idx + 1}`,
          title: brief ? clip(`${baseRoster}-${idx + 1} · ${brief.split('\n')[0]}`) : `${baseRoster}-${idx + 1}`,
          prompt: brief,
        }))
      : [{
          roster: baseRoster,
          title: brief ? clip(brief.split('\n')[0]) : baseRoster,
          prompt: brief,
        }];

  return specs.map((spec, idx) => ({
    id: idx === 0 ? `swarm:${tool.id}:${spec.roster}` : `swarm:${tool.id}:${spec.roster}:${idx}`,
    tool: tool.name,
    kind: 'swarm' as const,
    type: 'swarm',
    title: spec.title,
    rosterName: spec.roster,
    model,
    workspace,
    forkedFrom,
    prompt: spec.prompt,
    status,
    background: true,
    depth: 0,
    steps: [],
    activity: tool.isError ? (tool.output ? clip(tool.output, 100) : undefined) : forkedFrom ? `Geforkt von @${forkedFrom}` : 'Auf dem Swarm-Board gestartet',
    result: tool.isError ? tool.output : undefined,
    messageId,
  }));
}

/** Erkennt einen aktiven Antigravity-Swarm (Titel, Worker-Roster, Live-Status, Modellwechsel, Kills). */
export function detectSwarm(messages: Message[], liveMessageIds: ReadonlySet<string>): SwarmOverview | undefined {
  const anyLive = liveMessageIds.size > 0;
  let seen = false;
  let title: string | undefined;
  let boardMessages = 0;
  const workers: AgentInfo[] = [];

  for (const message of messages) {
    const live = liveMessageIds.has(message.id) || anyLive;
    for (const block of message.blocks) {
      if (block.kind !== 'tool') continue;
      const name = baseName(block.name);
      const input = record(block);

      if (SWARM_NAME.test(name)) {
        seen = true;
        const action = swarmActionOf(name, input);
        if (action === 'title') {
          const t = text(input.title ?? input.Title);
          if (t) title = clip(t);
        } else if (action === 'add' || action === 'spawn') {
          for (const worker of spawnSwarmWorkers(block, message.id, live)) {
            const idx = workers.findIndex((w) => w.rosterName?.toLowerCase() === worker.rosterName?.toLowerCase());
            if (idx >= 0) workers[idx] = worker;
            else workers.push(worker);
          }
        } else if (action === 'model') {
          const nextModel = text(input.model ?? input.Model);
          const target = text(input.name ?? input.Name) ?? 'all';
          if (nextModel) {
            for (const worker of workers) {
              if (worker.rosterName && matchesSwarmTarget(worker.rosterName, target) && worker.status !== 'stopped') {
                worker.model = nextModel;
                worker.activity = `Modell gewechselt → ${nextModel}`;
              }
            }
          }
        } else if (action === 'kill') {
          const target = text(input.name ?? input.Name);
          if (target) {
            for (const worker of workers) {
              if (worker.rosterName && matchesSwarmTarget(worker.rosterName, target)) {
                worker.status = 'stopped';
                worker.activity = 'Beendet (killed)';
              }
            }
          }
        } else if (action === 'status' && block.output) {
          for (const row of parseSwarmStatusOutput(block.output)) {
            const mapped = mapLiveness(row.status, anyLive);
            const existing = workers.find((w) => w.rosterName?.toLowerCase() === row.name.toLowerCase());
            if (existing) {
              existing.status = mapped;
              if (row.model) existing.model = row.model;
              if (row.killed) existing.activity = 'Beendet (killed)';
            } else {
              workers.push({
                id: `swarm:discovered:${row.name}`,
                tool: block.name,
                kind: 'swarm',
                type: 'swarm',
                title: row.name,
                rosterName: row.name,
                model: row.model,
                status: mapped,
                background: true,
                depth: 0,
                steps: [],
                activity: row.killed ? 'Beendet (killed)' : undefined,
                messageId: message.id,
              });
            }
          }
        }
        continue;
      }

      if (SWARM_BOARD_NAME.test(name)) {
        seen = true;
        boardMessages += 1;
        const body = text(input.message ?? input.Message ?? input.body ?? input.content ?? input.text) ?? '';
        for (const worker of workers) {
          if (worker.rosterName && body.toLowerCase().includes(`@${worker.rosterName.toLowerCase()}`)) {
            worker.activity = clip(body, 100);
          }
        }
      }
    }
  }

  return seen || workers.length > 0 ? { title, workers, boardMessages } : undefined;
}

/** Alle Agenten (inkl. Antigravity-Swarm-Worker, Subagenten und Workflows) eines Verlaufs mit Status, Schritten und Ergebnis. */
export function detectAgents(messages: Message[], liveMessageIds: ReadonlySet<string>): AgentInfo[] {
  const blocks = messages.flatMap((message) => message.blocks.map((block) => ({ block, messageId: message.id })));
  const tools = blocks.filter((entry): entry is { block: ToolBlock; messageId: string } => entry.block.kind === 'tool');
  const children = new Map<string, ToolBlock[]>();
  for (const { block } of tools) {
    if (block.parentId) {
      children.set(block.parentId, [...(children.get(block.parentId) ?? []), block]);
    }
  }
  const agentIds = new Set(
    tools
      .filter(({ block }) => !SWARM_NAME.test(baseName(block.name)) && isAgentTool(block, children.has(block.id)))
      .map(({ block }) => block.id),
  );
  const byId = new Map(tools.map(({ block }) => [block.id, block]));

  function parentAgent(tool: ToolBlock): string | undefined {
    for (let parent = tool.parentId; parent; parent = byId.get(parent)?.parentId) {
      if (agentIds.has(parent)) {
        return parent;
      }
    }
    return undefined;
  }

  function depthOf(tool: ToolBlock): number {
    const parent = parentAgent(tool);
    return parent ? depthOf(byId.get(parent)!) + 1 : 0;
  }

  const seenAgentIds = new Set<string>();
  const detected: AgentInfo[] = tools
    .filter(({ block }) => agentIds.has(block.id))
    .map(({ block, messageId }) => {
      const live = liveMessageIds.has(messageId);
      const background = isBackground(block);
      const agentId = agentIdOf(block);
      if (agentId) seenAgentIds.add(agentId);
      const position = blocks.findIndex((entry) => entry.block === block);
      const follow = background && agentId ? followUp(agentId, blocks.slice(position + 1).map((entry) => entry.block)) : undefined;
      const steps = descendants(block.id, children);
      const status = statusOf(block, live, background, follow);
      const lastStep = [...steps].reverse().find((step) => step.running) ?? steps.at(-1);
      const base = baseName(block.name);
      const kind: AgentKind = WORKFLOW_NAME.test(base) ? 'workflow' : /subagent/i.test(base) ? 'subagent' : 'agent';
      const rec = record(block);
      return {
        id: block.id,
        tool: block.name,
        kind,
        type: typeOf(block),
        title: titleOf(block),
        rosterName: text(rec.Role ?? rec.role),
        model: text(rec.Model ?? rec.model),
        workspace: text(rec.Workspace ?? rec.workspace),
        prompt: text(rec.Prompt) ?? text(rec.prompt) ?? text(rec.instructions) ?? text(rec.Description),
        status,
        background,
        agentId,
        parent: parentAgent(block),
        depth: depthOf(block),
        steps,
        activity: lastStep ? summary(lastStep) : undefined,
        result: follow?.result ?? (background && status !== 'failed' ? undefined : block.output),
        messageId,
      };
    });

  // Subagenten aus `manage_subagents(Action="list")` ergänzen, falls deren Start außerhalb des Fensters liegt.
  const anyLive = liveMessageIds.size > 0;
  for (const { block, messageId } of tools) {
    if (baseName(block.name).toLowerCase() !== 'manage_subagents') continue;
    const action = text(record(block).Action ?? record(block).action)?.toLowerCase();
    if (action !== 'list' || !block.output) continue;
    for (const item of parseManageSubagentsList(block.output)) {
      if (seenAgentIds.has(item.id)) continue;
      seenAgentIds.add(item.id);
      detected.push({
        id: `subagent:${item.id}`,
        tool: block.name,
        kind: 'subagent',
        type: item.type,
        title: item.role ?? clip(item.id, 24),
        rosterName: item.role,
        status: mapLiveness(item.status, anyLive),
        background: true,
        agentId: item.id,
        depth: 0,
        steps: [],
        messageId,
      });
    }
  }

  const swarm = detectSwarm(messages, liveMessageIds);
  if (swarm && swarm.workers.length > 0) {
    return [...swarm.workers, ...detected];
  }
  return detected;
}

export function isActive(agent: AgentInfo): boolean {
  return agent.status === 'running' || agent.status === 'background';
}
