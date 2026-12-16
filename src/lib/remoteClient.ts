import { create } from 'zustand';
import {
  DEFAULT_REMOTE_PORT,
  type RemoteCommand,
  type RemoteLimitItem,
  type RemoteProviderOption,
  type RemoteSessionDetail,
  type RemoteSessionSummary,
} from '@shared/remote';

export type RemoteClientMode =
  | { kind: 'direct'; host: string; port: number }
  | { kind: 'relay'; url: string; code: string };

export interface RemoteSavedHost {
  id: string;
  label: string;
  mode: RemoteClientMode;
  deviceName: string;
  token?: string;
  hostName?: string;
  lastConnectedAt?: number;
}

export type RemoteClientStatus =
  | { phase: 'disconnected' }
  | { phase: 'connecting'; label: string }
  | { phase: 'pending_confirm'; confirmCode: string; hostName: string }
  | { phase: 'connected'; hostName: string; via: 'direct' | 'relay' }
  | { phase: 'error'; message: string };

export interface RemoteClientState {
  hostName: string;
  updatedAt: number;
  sessions: RemoteSessionSummary[];
  selectedSessionId: string | null;
  selectedDetail: RemoteSessionDetail | null;
  providers: RemoteProviderOption[];
  projects: string[];
  limits: RemoteLimitItem[];
}

export interface RemoteConnectInput {
  profileId?: string;
  mode: RemoteClientMode;
  deviceName: string;
  code?: string;
  password?: string;
  token?: string;
}

const STORAGE_KEY = 'quorum.remote.client.profiles.v1';
const HEARTBEAT_MS = 20_000;
const INITIAL_BACKOFF_MS = 1_500;
const MAX_BACKOFF_MS = 8_000;

function normalizeCode(raw: string): string {
  return raw.replace(/[^a-zA-Z0-9]/g, '').toUpperCase();
}

function buildDirectWsUrl(host: string, port: number): string {
  const cleaned = host.trim().replace(/^wss?:\/\//i, '').replace(/\/+$/, '');
  if (!cleaned) {
    throw new Error('Bitte eine gültige IP-Adresse oder einen Hostnamen eingeben.');
  }
  const safePort = Number.isFinite(port) && port >= 1 && port <= 65535 ? Math.trunc(port) : DEFAULT_REMOTE_PORT;
  const bracketed = cleaned.includes(':') && !cleaned.startsWith('[') ? `[${cleaned}]` : cleaned;
  return `ws://${bracketed}:${safePort}/`;
}

function normalizeRelayUrl(raw: string): string {
  const trimmed = raw.trim();
  if (!trimmed) {
    throw new Error('Bitte eine Relay-Server-URL eingeben.');
  }
  if (/^wss?:\/\//i.test(trimmed)) {
    return trimmed;
  }
  if (/^https:\/\//i.test(trimmed)) {
    return trimmed.replace(/^https:\/\//i, 'wss://');
  }
  if (/^http:\/\//i.test(trimmed)) {
    return trimmed.replace(/^http:\/\//i, 'ws://');
  }
  return `wss://${trimmed}`;
}

function modeKey(mode: RemoteClientMode): string {
  if (mode.kind === 'direct') {
    return `direct:${mode.host.trim().toLowerCase()}:${mode.port}`;
  }
  return `relay:${mode.url.trim().toLowerCase()}:${normalizeCode(mode.code)}`;
}

function defaultLabel(mode: RemoteClientMode): string {
  if (mode.kind === 'direct') {
    return `${mode.host.trim()}:${mode.port}`;
  }
  return `Relay · ${mode.code.trim().toUpperCase()}`;
}

function loadSavedHosts(): RemoteSavedHost[] {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) {
      return [];
    }
    const parsed = JSON.parse(raw) as unknown;
    return Array.isArray(parsed) ? (parsed as RemoteSavedHost[]) : [];
  } catch {
    return [];
  }
}

function persistSavedHosts(hosts: RemoteSavedHost[]): void {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(hosts));
  } catch {
    /* ignore storage quota errors */
  }
}

interface RemoteClientStore {
  status: RemoteClientStatus;
  remote: RemoteClientState | null;
  activeHostId: string | null;
  savedHosts: RemoteSavedHost[];
  connect: (input: RemoteConnectInput) => void;
  connectSaved: (hostId: string) => void;
  disconnect: () => void;
  removeSavedHost: (hostId: string) => void;
  selectSession: (sessionId: string) => void;
  sendCommand: (command: RemoteCommand) => void;
}

class RemoteWsController {
  private ws: WebSocket | null = null;
  private generation = 0;
  private heartbeatTimer: ReturnType<typeof setInterval> | null = null;
  private reconnectTimer: ReturnType<typeof setTimeout> | null = null;
  private backoffMs = INITIAL_BACKOFF_MS;
  private currentHost: RemoteSavedHost | null = null;
  private currentUrl = '';
  private pendingCode: string | undefined;
  private pendingPassword: string | undefined;

  connect(input: RemoteConnectInput): void {
    let url: string;
    try {
      if (input.mode.kind === 'direct') {
        url = buildDirectWsUrl(input.mode.host, input.mode.port);
      } else {
        if (normalizeCode(input.mode.code).length < 4) {
          throw new Error('Bitte einen gültigen Relay-Code eingeben.');
        }
        url = normalizeRelayUrl(input.mode.url);
      }
    } catch (error) {
      useRemoteClient.setState({
        status: {
          phase: 'error',
          message: error instanceof Error ? error.message : 'Ungültige Verbindungsdaten.',
        },
      });
      return;
    }

    this.teardownSocket();
    const gen = ++this.generation;
    const deviceName = input.deviceName.trim() || 'Quorum Desktop';
    const key = modeKey(input.mode);
    const existingList = useRemoteClient.getState().savedHosts;
    const existing = existingList.find((entry) => entry.id === input.profileId || modeKey(entry.mode) === key);

    const hostEntry: RemoteSavedHost = {
      id: existing?.id ?? crypto.randomUUID(),
      label: existing?.hostName || existing?.label || defaultLabel(input.mode),
      mode: input.mode,
      deviceName,
      token: input.token ?? existing?.token,
      hostName: existing?.hostName,
      lastConnectedAt: existing?.lastConnectedAt,
    };

    const nextHosts = [hostEntry, ...existingList.filter((entry) => entry.id !== hostEntry.id)];
    persistSavedHosts(nextHosts);

    this.currentHost = hostEntry;
    this.currentUrl = url;
    this.pendingCode = input.code?.trim() || undefined;
    this.pendingPassword = input.password && input.password.length > 0 ? input.password : undefined;
    this.backoffMs = INITIAL_BACKOFF_MS;

    useRemoteClient.setState({
      savedHosts: nextHosts,
      activeHostId: hostEntry.id,
      remote: null,
      status: { phase: 'connecting', label: defaultLabel(input.mode) },
    });

    this.openSocket(gen);
  }

  disconnect(): void {
    this.generation += 1;
    this.teardownSocket();
    this.currentHost = null;
    this.pendingCode = undefined;
    this.pendingPassword = undefined;
    useRemoteClient.setState({
      status: { phase: 'disconnected' },
      remote: null,
      activeHostId: null,
    });
  }

  sendPayload(payload: Record<string, unknown>): void {
    const ws = this.ws;
    const host = this.currentHost;
    if (!ws || ws.readyState !== WebSocket.OPEN || !host) {
      return;
    }
    const wire = host.mode.kind === 'relay'
      ? { type: 'relay_send', payload }
      : payload;
    ws.send(JSON.stringify(wire));
  }

  private openSocket(gen: number): void {
    if (this.generation !== gen || !this.currentHost) {
      return;
    }
    const host = this.currentHost;
    const isRelay = host.mode.kind === 'relay';

    let ws: WebSocket;
    try {
      ws = new WebSocket(this.currentUrl);
    } catch (error) {
      this.handleFailure(gen, error instanceof Error ? error.message : 'Verbindung fehlgeschlagen.');
      return;
    }

    this.ws = ws;
    const helloCode = host.mode.kind === 'relay'
      ? this.pendingCode ?? host.mode.code
      : this.pendingCode;
    const helloPassword = this.pendingPassword;
    // Einmalige Anmeldedaten nach Versand sofort aus dem Speicher löschen.
    this.pendingCode = undefined;
    this.pendingPassword = undefined;

    const buildHello = () => ({
      type: 'hello',
      deviceName: host.deviceName,
      token: host.token ?? null,
      code: helloCode ?? null,
      password: helloPassword ?? null,
    });

    ws.addEventListener('open', () => {
      if (this.generation !== gen || this.ws !== ws) {
        return;
      }
      this.backoffMs = INITIAL_BACKOFF_MS;
      this.startHeartbeat(ws);

      if (host.mode.kind === 'relay') {
        ws.send(JSON.stringify({
          type: 'client_join',
          code: host.mode.code,
          device_name: host.deviceName,
        }));
      } else {
        ws.send(JSON.stringify(buildHello()));
      }
    });

    ws.addEventListener('message', (event) => {
      if (this.generation !== gen || this.ws !== ws) {
        return;
      }
      let message: Record<string, unknown>;
      try {
        message = JSON.parse(String(event.data)) as Record<string, unknown>;
      } catch {
        return;
      }

      const type = String(message.type ?? '');
      if (isRelay) {
        if (type === 'client_joined') {
          ws.send(JSON.stringify({ type: 'relay_send', payload: buildHello() }));
          return;
        }
        if (type === 'relay_error') {
          this.handleFailure(gen, String(message.message ?? 'Relay-Fehler.'));
          return;
        }
        if (type === 'relay_host_left') {
          this.handleFailure(gen, 'Desktop-Host ist nicht mehr mit dem Relay verbunden.');
          return;
        }
        if (type === 'relay_message' && typeof message.payload === 'object' && message.payload !== null) {
          this.handleHostMessage(gen, true, message.payload as Record<string, unknown>);
        }
        return;
      }

      this.handleHostMessage(gen, false, message);
    });

    ws.addEventListener('error', () => {
      if (this.generation !== gen || this.ws !== ws) {
        return;
      }
      this.handleFailure(gen, 'Verbindung zum Remote-Host fehlgeschlagen.');
    });

    ws.addEventListener('close', () => {
      if (this.generation !== gen || this.ws !== ws) {
        return;
      }
      this.stopHeartbeat();
      this.ws = null;
      const currentStatus = useRemoteClient.getState().status;
      if (currentStatus.phase === 'error' || currentStatus.phase === 'disconnected') {
        return;
      }
      this.handleFailure(gen, 'Verbindung wurde getrennt.');
    });
  }

  private handleHostMessage(gen: number, viaRelay: boolean, message: Record<string, unknown>): void {
    if (this.generation !== gen || !this.currentHost) {
      return;
    }
    const type = String(message.type ?? '');

    if (type === 'pair_pending') {
      useRemoteClient.setState({
        status: {
          phase: 'pending_confirm',
          confirmCode: String(message.confirmCode ?? '------'),
          hostName: String(message.hostName ?? 'Quorum Desktop'),
        },
      });
      return;
    }

    if (type === 'auth_ok') {
      const hostName = String(message.hostName ?? 'Quorum Desktop');
      const token = typeof message.token === 'string' ? message.token : this.currentHost.token;
      const updated: RemoteSavedHost = {
        ...this.currentHost,
        label: hostName,
        hostName,
        token,
        lastConnectedAt: Date.now(),
      };
      this.currentHost = updated;
      const savedHosts = useRemoteClient.getState().savedHosts.map((entry) => (
        entry.id === updated.id ? updated : entry
      ));
      persistSavedHosts(savedHosts);
      useRemoteClient.setState({
        savedHosts,
        status: {
          phase: 'connected',
          hostName,
          via: viaRelay ? 'relay' : 'direct',
        },
      });
      return;
    }

    if (type === 'auth_denied') {
      const reason = String(message.reason ?? 'Zugriff wurde abgelehnt.');
      const cleared: RemoteSavedHost = { ...this.currentHost, token: undefined };
      this.currentHost = cleared;
      const savedHosts = useRemoteClient.getState().savedHosts.map((entry) => (
        entry.id === cleared.id ? cleared : entry
      ));
      persistSavedHosts(savedHosts);
      this.teardownSocket();
      useRemoteClient.setState({
        savedHosts,
        remote: null,
        status: { phase: 'error', message: reason },
      });
      return;
    }

    if (type === 'state' && typeof message.state === 'object' && message.state !== null) {
      useRemoteClient.setState({
        remote: message.state as RemoteClientState,
      });
    }
  }

  private handleFailure(gen: number, message: string): void {
    if (this.generation !== gen) {
      return;
    }
    this.teardownSocket();
    useRemoteClient.setState({
      status: { phase: 'error', message },
    });

    // Nur automatisch neu verbinden, wenn bereits ein gültiges Device-Token vorliegt.
    if (!this.currentHost?.token) {
      return;
    }
    const delay = this.backoffMs;
    this.backoffMs = Math.min(this.backoffMs * 2, MAX_BACKOFF_MS);
    this.reconnectTimer = setTimeout(() => {
      if (this.generation !== gen || !this.currentHost) {
        return;
      }
      useRemoteClient.setState({
        status: { phase: 'connecting', label: this.currentHost.hostName || this.currentHost.label },
      });
      this.openSocket(gen);
    }, delay);
  }

  private startHeartbeat(ws: WebSocket): void {
    this.stopHeartbeat();
    this.heartbeatTimer = setInterval(() => {
      if (ws.readyState === WebSocket.OPEN) {
        this.sendPayload({ type: 'ping' });
      }
    }, HEARTBEAT_MS);
  }

  private stopHeartbeat(): void {
    if (this.heartbeatTimer) {
      clearInterval(this.heartbeatTimer);
      this.heartbeatTimer = null;
    }
  }

  private teardownSocket(): void {
    this.stopHeartbeat();
    if (this.reconnectTimer) {
      clearTimeout(this.reconnectTimer);
      this.reconnectTimer = null;
    }
    const ws = this.ws;
    this.ws = null;
    if (ws) {
      try {
        ws.close();
      } catch {
        /* already closed */
      }
    }
  }
}

const controller = new RemoteWsController();

export const useRemoteClient = create<RemoteClientStore>((set, get) => ({
  status: { phase: 'disconnected' },
  remote: null,
  activeHostId: null,
  savedHosts: loadSavedHosts(),

  connect: (input) => {
    controller.connect(input);
  },

  connectSaved: (hostId) => {
    const entry = get().savedHosts.find((item) => item.id === hostId);
    if (!entry) {
      return;
    }
    controller.connect({
      profileId: entry.id,
      mode: entry.mode,
      deviceName: entry.deviceName,
      token: entry.token,
    });
  },

  disconnect: () => {
    controller.disconnect();
  },

  removeSavedHost: (hostId) => {
    if (get().activeHostId === hostId) {
      controller.disconnect();
    }
    const next = get().savedHosts.filter((entry) => entry.id !== hostId);
    persistSavedHosts(next);
    set({ savedHosts: next });
  },

  selectSession: (sessionId) => {
    controller.sendPayload({ type: 'select_session', sessionId });
  },

  sendCommand: (command) => {
    controller.sendPayload({ type: 'command', command });
  },
}));
