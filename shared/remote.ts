import type { ModeId } from './catalog';
import type { Block, ChatMode, ProviderId } from './types';

export interface RemoteTrustedDevice {
  id: string;
  name: string;
  token: string;
  pairedAt: number;
  lastSeenAt?: number;
}

export interface RemoteSettings {
  enabled?: boolean;
  /** Lokaler LAN-Port für direkte Verbindungen (Standard: 3847). */
  port?: number;
  /** Optionaler Relay-Server (z. B. ws://relay.example.com:8787/ws oder wss://…). */
  relayUrl?: string;
  /** Aktiviert die ausgehende Verbindung zum Relay-Server. */
  relayEnabled?: boolean;
  /** Dauerhafter Kopplungscode für den Relay-Server (wird bei Bedarf generiert). */
  relayCode?: string;
  /** Bereits bestätigte Geräte mit Session-Token. */
  trustedDevices?: RemoteTrustedDevice[];
  /** Optionaler Argon2id-Hash (PHC-Format) für direkten Passwort-Zugang ohne 6-stelligen Code. */
  passwordHash?: string;
}

export interface RemotePendingPair {
  requestId: string;
  deviceName: string;
  confirmCode: string;
  via: 'direct' | 'relay';
  createdAt: number;
}

export interface RemoteConnectedClient {
  id: string;
  deviceId: string;
  deviceName: string;
  via: 'direct' | 'relay';
  connectedAt: number;
  selectedSessionId?: string;
}

export interface RemoteHostStatus {
  enabled: boolean;
  listening: boolean;
  port: number;
  addresses: string[];
  hostName: string;
  /** Aktueller 6-stelliger Bestätigungscode für direkte Verbindungen. */
  pairingCode: string;
  /** Ob ein Argon2id-Remote-Passwort auf dem Host gesetzt ist. */
  hasPassword: boolean;
  relayEnabled: boolean;
  relayUrl: string;
  relayCode: string;
  relayConnected: boolean;
  relayError?: string;
  error?: string;
  clients: RemoteConnectedClient[];
  pendingPairs: RemotePendingPair[];
}

export interface RemotePasswordResult {
  status: RemoteHostStatus;
  passwordHash?: string;
}

export interface RemoteModelOption {
  id: string;
  label: string;
  group?: string;
  efforts: string[];
  speedTiers: { id: string; name: string }[];
  image?: boolean;
  imageEngine?: string;
  legacy?: boolean;
}

export interface RemoteProviderOption {
  id: ProviderId;
  name: string;
  vendor: string;
  color: string;
  installed: boolean;
  textOnly: boolean;
  supportsDirect: boolean;
  supportsUltracode: boolean;
  modes: { id: ModeId; label: string; hint: string }[];
  models: RemoteModelOption[];
}

export interface RemoteGoalSummary {
  objective: string;
  status: 'active' | 'achieved' | 'stopped' | 'blocked' | 'max-reached' | 'max_reached' | 'failed';
  iteration: number;
  maxIterations: number;
  verifyCmd?: string;
  lastNote?: string;
}

export interface RemoteHostSettingsSummary {
  systemPrompt?: string;
  providerSystemPrompts?: Record<string, string>;
}

export interface RemoteAgentPill {
  name: string;
  kind: 'swarm' | 'subagent' | 'workflow' | 'agent';
  status: string;
  model?: string;
  activity?: string;
}

export interface RemoteAgentsSummary {
  activeCount: number;
  waitingCount: number;
  totalCount: number;
  swarmTitle?: string;
  items: RemoteAgentPill[];
}

export interface RemoteSessionSummary {
  id: string;
  title: string;
  cwd: string;
  provider: ProviderId;
  model?: string;
  modelLabel: string;
  imageGen?: string;
  effort?: string;
  speed?: string;
  ultracode?: boolean;
  chatMode: ChatMode;
  permissionMode: ModeId;
  systemPrompt?: string;
  goal?: RemoteGoalSummary;
  agentsSummary?: RemoteAgentsSummary;
  pinned?: boolean;
  updatedAt: number;
  createdAt: number;
  messageCount: number;
  running: boolean;
  compacting: boolean;
  queuedCount: number;
  activity?: string;
}

export interface RemoteMessage {
  id: string;
  role: 'user' | 'assistant' | 'system';
  provider?: ProviderId;
  model?: string;
  blocks: Block[];
  createdAt: number;
  error?: string;
  usage?: { inputTokens?: number; outputTokens?: number; cachedTokens?: number; costUsd?: number; durationMs?: number };
  compaction?: { messages: number; tokensBefore: number; tokensAfter: number; auto?: boolean };
}

export interface RemoteQueuedItem {
  id: string;
  text: string;
}

export interface RemoteSessionDetail {
  id: string;
  messages: RemoteMessage[];
  queued: RemoteQueuedItem[];
  banner?: { kind: 'info' | 'error'; text: string };
}

export interface RemoteLimitItem {
  provider: ProviderId;
  label: string;
  percent: number;
  kind: 'used' | 'remaining';
  reset?: string;
}

export interface RemoteSnapshot {
  hostName: string;
  updatedAt: number;
  sessions: RemoteSessionSummary[];
  /** Voller Nachrichtenverlauf aller aktiven/angefragten Chats wird auf dem Host pro Client gefiltert. */
  details: Record<string, RemoteSessionDetail>;
  providers: RemoteProviderOption[];
  projects: string[];
  limits: RemoteLimitItem[];
  hostSettings?: RemoteHostSettingsSummary;
}

export type RemoteCommand =
  | { type: 'new_session'; cwd?: string; provider?: ProviderId; chatMode?: ChatMode }
  | { type: 'send_message'; sessionId: string; text: string; mode?: 'direct' | 'queue' }
  | { type: 'cancel_run'; sessionId: string }
  | { type: 'unqueue'; sessionId: string; itemId: string }
  | { type: 'send_queued_now'; sessionId: string; itemId: string }
  | { type: 'set_model'; sessionId: string; provider: ProviderId; model: string; imageGen?: string }
  | { type: 'set_effort'; sessionId: string; effort?: string }
  | { type: 'set_speed'; sessionId: string; speed?: string }
  | { type: 'set_ultracode'; sessionId: string; ultracode: boolean }
  | { type: 'set_permission_mode'; sessionId: string; mode: ModeId }
  | { type: 'set_chat_mode'; sessionId: string; chatMode: ChatMode }
  | { type: 'set_cwd'; sessionId: string; cwd: string }
  | { type: 'pin_session'; sessionId: string; pinned: boolean }
  | { type: 'delete_session'; sessionId: string }
  | { type: 'duplicate_session'; sessionId: string }
  | { type: 'rename_session'; sessionId: string; title: string }
  | { type: 'compact_session'; sessionId: string; focus?: string }
  | { type: 'start_goal'; sessionId: string; objective: string; maxIterations?: number; verifyCmd?: string }
  | { type: 'stop_goal'; sessionId: string }
  | { type: 'resume_goal'; sessionId: string }
  | { type: 'clear_goal'; sessionId: string }
  | { type: 'set_global_system_prompt'; prompt?: string }
  | { type: 'set_provider_system_prompt'; provider: ProviderId; prompt?: string }
  | { type: 'set_chat_system_prompt'; sessionId: string; prompt?: string }
  | { type: 'export_workspace_zip'; sessionId?: string }
  | { type: 'dismiss_banner'; sessionId: string };

export const DEFAULT_REMOTE_PORT = 3847;
