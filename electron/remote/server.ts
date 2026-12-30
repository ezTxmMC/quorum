import { randomBytes, randomInt, randomUUID } from 'node:crypto';
import { hostname, networkInterfaces } from 'node:os';
import {
  DEFAULT_REMOTE_PORT,
  type RemoteCommand,
  type RemoteConnectedClient,
  type RemoteHostStatus,
  type RemotePasswordResult,
  type RemotePendingPair,
  type RemoteSettings,
  type RemoteSnapshot,
  type RemoteTrustedDevice,
} from '../../shared/remote';
import { hashRemotePassword, isArgon2Hash, verifyRemotePassword } from './password';
import { type SimpleWsServer, startWsServer, type WsConnection } from './ws';

const PAIR_TTL_MS = 90_000;
const RELAY_RECONNECT_MS = 4_000;
const RELAY_PING_MS = 20_000;

function generateSixDigitCode(): string {
  return String(randomInt(100_000, 1_000_000));
}

function generateRelayCode(): string {
  const alphabet = 'ABCDEFGHJKLMNPQRSTUVWXYZ23456789';
  const bytes = randomBytes(8);
  let raw = '';
  for (const b of bytes) {
    raw += alphabet[b % alphabet.length];
  }
  return `${raw.slice(0, 4)}-${raw.slice(4, 8)}`;
}

function normalizeCode(raw: string | undefined): string {
  return (raw ?? '').replace(/[^a-zA-Z0-9]/g, '').toUpperCase();
}

function localLanAddresses(): string[] {
  const result: string[] = [];
  const interfaces = networkInterfaces();
  for (const entries of Object.values(interfaces)) {
    for (const entry of entries ?? []) {
      if (entry.family === 'IPv4' && !entry.internal) {
        result.push(entry.address);
      }
    }
  }
  return result;
}

interface ClientTransport {
  id: string;
  via: 'direct' | 'relay';
  send: (payload: Record<string, unknown>) => void;
  close: () => void;
}

interface AuthenticatedClient {
  transport: ClientTransport;
  deviceId: string;
  deviceName: string;
  connectedAt: number;
  selectedSessionId?: string;
}

interface PendingPairEntry {
  info: RemotePendingPair;
  transport: ClientTransport;
  timer: ReturnType<typeof setTimeout>;
}

export interface RemoteHostCallbacks {
  onStatus: (status: RemoteHostStatus) => void;
  onCommand: (command: RemoteCommand) => void;
  onTrustedDevicesChange: (devices: RemoteTrustedDevice[]) => void;
  onRelayCodeGenerated?: (code: string) => void;
  onPasswordHashChange?: (passwordHash: string | undefined) => void;
}

export class RemoteHost {
  private readonly callbacks: RemoteHostCallbacks;
  private readonly hostName = hostname() || 'Quorum Desktop';
  private settings: RemoteSettings = {};
  private pairingCode = generateSixDigitCode();
  private relayCode = generateRelayCode();
  private server: SimpleWsServer | null = null;
  private serverStartingPort: number | null = null;
  private listeningPort = DEFAULT_REMOTE_PORT;
  private serverError: string | undefined;
  private relayWs: WebSocket | null = null;
  private relayConnected = false;
  private relayError: string | undefined;
  private relayReconnectTimer: ReturnType<typeof setTimeout> | undefined;
  private relayPingTimer: ReturnType<typeof setInterval> | undefined;
  private disposed = false;

  private readonly clients = new Map<string, AuthenticatedClient>();
  private readonly pending = new Map<string, PendingPairEntry>();
  private readonly directTransports = new Map<string, ClientTransport>();
  private readonly relayTransports = new Map<string, ClientTransport>();
  private latestSnapshot: RemoteSnapshot | null = null;

  constructor(callbacks: RemoteHostCallbacks) {
    this.callbacks = callbacks;
  }

  configure(next: RemoteSettings | undefined): void {
    const incoming = next ?? {};
    const prevEnabled = Boolean(this.settings.enabled);
    const prevPort = this.settings.port || DEFAULT_REMOTE_PORT;
    const prevRelay = `${prevEnabled}|${Boolean(this.settings.relayEnabled)}|${(this.settings.relayUrl ?? '').trim()}|${normalizeCode(this.relayCode)}`;

    this.settings = incoming;
    if (incoming.relayCode && normalizeCode(incoming.relayCode).length >= 4) {
      this.relayCode = incoming.relayCode;
    } else if (incoming.enabled && incoming.relayEnabled) {
      this.callbacks.onRelayCodeGenerated?.(this.relayCode);
    }

    const enabled = Boolean(incoming.enabled);
    const port = incoming.port || DEFAULT_REMOTE_PORT;

    if (!enabled) {
      void this.stopServer();
      this.stopRelay();
      this.disconnectAll();
      this.emitStatus();
      return;
    }

    if (!prevEnabled || prevPort !== port || (!this.server && this.serverStartingPort !== port)) {
      void this.restartServer(port);
    }

    const nextRelay = `${enabled}|${Boolean(incoming.relayEnabled)}|${(incoming.relayUrl ?? '').trim()}|${normalizeCode(this.relayCode)}`;
    const wantsRelay = Boolean(incoming.relayEnabled && incoming.relayUrl?.trim());
    if (nextRelay !== prevRelay) {
      this.stopRelay();
      if (wantsRelay) {
        this.connectRelay();
      }
    } else if (wantsRelay && !this.relayWs && !this.relayReconnectTimer) {
      this.connectRelay();
    }

    this.emitStatus();
  }

  status(): RemoteHostStatus {
    const clients: RemoteConnectedClient[] = [...this.clients.values()].map((client) => ({
      id: client.transport.id,
      deviceId: client.deviceId,
      deviceName: client.deviceName,
      via: client.transport.via,
      connectedAt: client.connectedAt,
      selectedSessionId: client.selectedSessionId,
    }));
    const pendingPairs = [...this.pending.values()].map((entry) => entry.info);
    return {
      enabled: Boolean(this.settings.enabled),
      listening: this.server !== null,
      port: this.listeningPort,
      addresses: localLanAddresses(),
      hostName: this.hostName,
      pairingCode: this.pairingCode,
      hasPassword: isArgon2Hash(this.settings.passwordHash),
      relayEnabled: Boolean(this.settings.relayEnabled),
      relayUrl: this.settings.relayUrl ?? '',
      relayCode: this.relayCode,
      relayConnected: this.relayConnected,
      relayError: this.relayError,
      error: this.serverError,
      clients,
      pendingPairs,
    };
  }

  regenerateCode(): RemoteHostStatus {
    this.pairingCode = generateSixDigitCode();
    this.emitStatus();
    return this.status();
  }

  async setPassword(password: string | null): Promise<RemotePasswordResult> {
    const nextHash = password && password.length > 0 ? await hashRemotePassword(password) : undefined;
    this.settings = { ...this.settings, passwordHash: nextHash };
    this.callbacks.onPasswordHashChange?.(nextHash);
    const status = this.status();
    this.callbacks.onStatus(status);
    return { status, passwordHash: nextHash };
  }

  approvePair(requestId: string): boolean {
    const entry = this.pending.get(requestId);
    if (!entry) {
      return false;
    }
    clearTimeout(entry.timer);
    this.pending.delete(requestId);
    this.completePairing(entry.transport, entry.info.deviceName);
    return true;
  }

  denyPair(requestId: string): boolean {
    const entry = this.pending.get(requestId);
    if (!entry) {
      return false;
    }
    clearTimeout(entry.timer);
    this.pending.delete(requestId);
    entry.transport.send({ type: 'auth_denied', reason: 'Verbindung auf dem Desktop abgelehnt.' });
    entry.transport.close();
    this.emitStatus();
    return true;
  }

  revokeDevice(deviceId: string): void {
    const next = (this.settings.trustedDevices ?? []).filter((device) => device.id !== deviceId);
    this.settings = { ...this.settings, trustedDevices: next };
    this.callbacks.onTrustedDevicesChange(next);
    for (const [id, client] of this.clients) {
      if (client.deviceId !== deviceId) {
        continue;
      }
      client.transport.send({ type: 'auth_denied', reason: 'Gerätezugriff wurde auf dem Desktop widerrufen.' });
      client.transport.close();
      this.clients.delete(id);
    }
    this.emitStatus();
  }

  pushState(snapshot: RemoteSnapshot): void {
    this.latestSnapshot = snapshot;
    for (const client of this.clients.values()) {
      this.sendProjectedState(client, snapshot);
    }
  }

  async dispose(): Promise<void> {
    this.disposed = true;
    this.stopRelay();
    this.disconnectAll();
    await this.stopServer();
  }

  private emitStatus(): void {
    this.callbacks.onStatus(this.status());
  }

  private async restartServer(port: number): Promise<void> {
    this.serverStartingPort = port;
    await this.stopServer();
    this.serverError = undefined;
    try {
      const created = await startWsServer(
        '0.0.0.0',
        port,
        (conn) => this.handleDirectConnection(conn),
        () => ({ ok: true, app: 'quorum-remote-host', hostName: this.hostName }),
      );
      if (this.disposed || !this.settings.enabled || this.serverStartingPort !== port) {
        await created.close();
        return;
      }
      this.server = created;
      this.listeningPort = created.port;
    } catch (error) {
      this.serverError = error instanceof Error ? error.message : String(error);
    } finally {
      if (this.serverStartingPort === port) {
        this.serverStartingPort = null;
      }
    }
    this.emitStatus();
  }

  private async stopServer(): Promise<void> {
    const current = this.server;
    this.server = null;
    if (current) {
      await current.close();
    }
  }

  private handleDirectConnection(conn: WsConnection): void {
    const id = `lan-${randomUUID().slice(0, 8)}`;
    const transport: ClientTransport = {
      id,
      via: 'direct',
      send: (payload) => conn.send(JSON.stringify(payload)),
      close: () => conn.close(),
    };
    this.directTransports.set(id, transport);
    conn.onMessage((raw) => this.handleClientMessage(transport, raw));
    conn.onClose(() => {
      this.directTransports.delete(id);
      this.cleanupClient(id);
    });
  }

  private connectRelay(): void {
    const url = this.settings.relayUrl?.trim();
    if (!url || !this.settings.enabled || !this.settings.relayEnabled || this.disposed) {
      return;
    }
    this.relayError = undefined;
    let ws: WebSocket;
    try {
      ws = new WebSocket(url);
    } catch (error) {
      this.relayError = error instanceof Error ? error.message : String(error);
      this.scheduleRelayReconnect();
      this.emitStatus();
      return;
    }
    this.relayWs = ws;

    ws.addEventListener('open', () => {
      if (this.relayWs !== ws) {
        return;
      }
      try {
        ws.send(
          JSON.stringify({
            type: 'host_register',
            code: this.relayCode,
            host_name: this.hostName,
          }),
        );
      } catch {
        return;
      }
      clearInterval(this.relayPingTimer);
      this.relayPingTimer = setInterval(() => {
        if (this.relayWs !== ws || ws.readyState !== WebSocket.OPEN) {
          return;
        }
        try {
          ws.send(JSON.stringify({ type: 'ping' }));
        } catch {
          /* close event handles reconnect */
        }
      }, RELAY_PING_MS);
    });

    ws.addEventListener('message', (event) => {
      if (this.relayWs !== ws) {
        return;
      }
      const text = typeof event.data === 'string' ? event.data : String(event.data);
      let envelope: Record<string, unknown>;
      try {
        envelope = JSON.parse(text) as Record<string, unknown>;
      } catch {
        return;
      }
      this.handleRelayEnvelope(ws, envelope);
    });

    ws.addEventListener('error', () => {
      if (this.relayWs !== ws) {
        return;
      }
      this.relayError = 'Relay-Verbindung fehlgeschlagen.';
      this.emitStatus();
    });

    ws.addEventListener('close', () => {
      if (this.relayWs !== ws) {
        return;
      }
      clearInterval(this.relayPingTimer);
      this.relayPingTimer = undefined;
      this.relayWs = null;
      this.relayConnected = false;
      for (const id of [...this.relayTransports.keys()]) {
        this.relayTransports.delete(id);
        this.cleanupClient(id);
      }
      this.scheduleRelayReconnect();
      this.emitStatus();
    });
  }

  private handleRelayEnvelope(ws: WebSocket, envelope: Record<string, unknown>): void {
    const type = envelope.type;
    if (type === 'host_registered') {
      this.relayConnected = true;
      this.relayError = undefined;
      this.emitStatus();
      return;
    }
    if (type === 'relay_error') {
      this.relayError = String(envelope.message ?? 'Relay-Fehler');
      this.emitStatus();
      return;
    }
    if (type === 'relay_peer_joined') {
      const clientId = String(envelope.client_id ?? '');
      if (!clientId) {
        return;
      }
      const transportId = `relay-${clientId}`;
      const transport: ClientTransport = {
        id: transportId,
        via: 'relay',
        send: (payload) => {
          if (this.relayWs === ws && ws.readyState === WebSocket.OPEN) {
            try {
              ws.send(JSON.stringify({ type: 'relay_send', client_id: clientId, payload }));
            } catch {
              /* close event handles cleanup */
            }
          }
        },
        close: () => {
          this.relayTransports.delete(transportId);
          this.cleanupClient(transportId);
        },
      };
      this.relayTransports.set(transportId, transport);
      return;
    }
    if (type === 'relay_peer_left') {
      const transportId = `relay-${String(envelope.client_id ?? '')}`;
      this.relayTransports.delete(transportId);
      this.cleanupClient(transportId);
      return;
    }
    if (type === 'relay_message') {
      const transportId = `relay-${String(envelope.client_id ?? '')}`;
      const transport = this.relayTransports.get(transportId);
      if (!transport || typeof envelope.payload !== 'object' || envelope.payload === null) {
        return;
      }
      this.handleClientPayload(transport, envelope.payload as Record<string, unknown>);
    }
  }

  private scheduleRelayReconnect(): void {
    clearTimeout(this.relayReconnectTimer);
    if (this.disposed || !this.settings.enabled || !this.settings.relayEnabled || !this.settings.relayUrl?.trim()) {
      return;
    }
    this.relayReconnectTimer = setTimeout(() => this.connectRelay(), RELAY_RECONNECT_MS);
  }

  private stopRelay(): void {
    clearTimeout(this.relayReconnectTimer);
    this.relayReconnectTimer = undefined;
    clearInterval(this.relayPingTimer);
    this.relayPingTimer = undefined;
    this.relayConnected = false;
    this.relayError = undefined;
    const ws = this.relayWs;
    this.relayWs = null;
    if (ws) {
      try {
        ws.close();
      } catch {
        /* already closed */
      }
    }
    for (const id of [...this.relayTransports.keys()]) {
      this.relayTransports.delete(id);
      this.cleanupClient(id);
    }
  }

  private handleClientMessage(transport: ClientTransport, raw: string): void {
    let payload: Record<string, unknown>;
    try {
      payload = JSON.parse(raw) as Record<string, unknown>;
    } catch {
      return;
    }
    this.handleClientPayload(transport, payload);
  }

  private handleClientPayload(transport: ClientTransport, payload: Record<string, unknown>): void {
    const type = payload.type;
    if (type === 'ping') {
      transport.send({ type: 'pong' });
      return;
    }

    if (type === 'hello') {
      this.handleHello(transport, payload);
      return;
    }

    const client = this.clients.get(transport.id);
    if (!client) {
      transport.send({ type: 'auth_denied', reason: 'Nicht authentifiziert.' });
      return;
    }

    if (type === 'select_session') {
      const sessionId = typeof payload.sessionId === 'string' ? payload.sessionId : undefined;
      const changed = client.selectedSessionId !== sessionId;
      client.selectedSessionId = sessionId;
      if (this.latestSnapshot && sessionId && this.latestSnapshot.details[sessionId]) {
        this.sendProjectedState(client, this.latestSnapshot);
      }
      if (changed) {
        this.emitStatus();
      }
      return;
    }

    if (type === 'command' && typeof payload.command === 'object' && payload.command !== null) {
      const command = payload.command as RemoteCommand;
      this.callbacks.onCommand(command);
    }
  }

  private handleHello(transport: ClientTransport, payload: Record<string, unknown>): void {
    const deviceName = String(payload.deviceName ?? 'Android').slice(0, 64) || 'Android';
    const token = typeof payload.token === 'string' ? payload.token : '';
    const code = normalizeCode(typeof payload.code === 'string' ? payload.code : undefined);
    const password = typeof payload.password === 'string' ? payload.password : '';

    const trusted = (this.settings.trustedDevices ?? []).find((entry) => entry.token === token && token.length >= 16);
    if (trusted) {
      this.attachAuthenticated(transport, trusted);
      return;
    }

    // Optionaler direkter Passwort-Zugang (Argon2id) ohne 6-stelligen Code oder Desktop-Popup.
    if (password.length > 0) {
      const storedHash = this.settings.passwordHash;
      if (!isArgon2Hash(storedHash)) {
        transport.send({ type: 'auth_denied', reason: 'Auf dem Desktop ist kein Remote-Passwort eingerichtet.' });
        transport.close();
        return;
      }
      void this.verifyPasswordHello(transport, deviceName, password, storedHash);
      return;
    }

    // Direkter Abgleich mit dem angezeigten 6-stelligen Kopplungscode oder Relay-Code.
    const matchesDirectCode = code.length > 0 && code === normalizeCode(this.pairingCode);
    const matchesRelayCode = transport.via === 'relay' && code.length > 0 && code === normalizeCode(this.relayCode);
    if (matchesDirectCode || matchesRelayCode) {
      this.completePairing(transport, deviceName);
      return;
    }

    // Interaktive Code-Bestätigung auf dem Desktop (z. B. bei Verbindung per interner IP ohne vorab abgetippten Code).
    const requestId = randomUUID();
    const confirmCode = generateSixDigitCode();
    const info: RemotePendingPair = {
      requestId,
      deviceName,
      confirmCode,
      via: transport.via,
      createdAt: Date.now(),
    };
    const timer = setTimeout(() => {
      if (!this.pending.delete(requestId)) {
        return;
      }
      transport.send({ type: 'auth_denied', reason: 'Zeitüberschreitung bei der Bestätigung auf dem Desktop.' });
      transport.close();
      this.emitStatus();
    }, PAIR_TTL_MS);

    this.pending.set(requestId, { info, transport, timer });
    transport.send({
      type: 'pair_pending',
      requestId,
      confirmCode,
      hostName: this.hostName,
    });
    this.emitStatus();
  }

  private async verifyPasswordHello(
    transport: ClientTransport,
    deviceName: string,
    password: string,
    storedHash: string,
  ): Promise<void> {
    const valid = await verifyRemotePassword(password, storedHash);
    if (this.disposed || this.clients.has(transport.id)) {
      return;
    }
    const stillOpen =
      transport.via === 'direct' ? this.directTransports.has(transport.id) : this.relayTransports.has(transport.id);
    if (!stillOpen) {
      return;
    }
    if (!valid) {
      transport.send({ type: 'auth_denied', reason: 'Falsches Remote-Passwort.' });
      transport.close();
      return;
    }
    this.completePairing(transport, deviceName);
  }

  private completePairing(transport: ClientTransport, deviceName: string): void {
    const device: RemoteTrustedDevice = {
      id: randomUUID(),
      name: deviceName,
      token: randomBytes(24).toString('hex'),
      pairedAt: Date.now(),
      lastSeenAt: Date.now(),
    };
    const next = [...(this.settings.trustedDevices ?? []), device];
    this.settings = { ...this.settings, trustedDevices: next };
    this.callbacks.onTrustedDevicesChange(next);
    this.attachAuthenticated(transport, device);
  }

  private attachAuthenticated(transport: ClientTransport, device: RemoteTrustedDevice): void {
    const client: AuthenticatedClient = {
      transport,
      deviceId: device.id,
      deviceName: device.name,
      connectedAt: Date.now(),
      selectedSessionId: this.latestSnapshot?.sessions[0]?.id,
    };
    this.clients.set(transport.id, client);
    transport.send({
      type: 'auth_ok',
      token: device.token,
      deviceId: device.id,
      hostName: this.hostName,
    });
    if (this.latestSnapshot) {
      this.sendProjectedState(client, this.latestSnapshot);
    }
    this.emitStatus();
  }

  private sendProjectedState(client: AuthenticatedClient, snapshot: RemoteSnapshot): void {
    const requestedExists = Boolean(
      client.selectedSessionId && snapshot.sessions.some((s) => s.id === client.selectedSessionId),
    );
    const chosenId = requestedExists ? client.selectedSessionId : snapshot.sessions[0]?.id;
    const selectedDetail = chosenId ? snapshot.details[chosenId] : undefined;
    client.selectedSessionId = chosenId;
    client.transport.send({
      type: 'state',
      state: {
        hostName: snapshot.hostName,
        updatedAt: snapshot.updatedAt,
        sessions: snapshot.sessions,
        selectedSessionId: chosenId ?? null,
        selectedDetail: selectedDetail ?? null,
        providers: snapshot.providers,
        projects: snapshot.projects,
        limits: snapshot.limits,
        hostSettings: snapshot.hostSettings ?? null,
      },
    });
  }

  private cleanupClient(transportId: string): void {
    let changed = this.clients.delete(transportId);
    for (const [requestId, entry] of this.pending) {
      if (entry.transport.id !== transportId) {
        continue;
      }
      clearTimeout(entry.timer);
      this.pending.delete(requestId);
      changed = true;
    }
    if (changed) {
      this.emitStatus();
    }
  }

  private disconnectAll(): void {
    for (const entry of this.pending.values()) {
      clearTimeout(entry.timer);
      entry.transport.close();
    }
    this.pending.clear();
    for (const client of this.clients.values()) {
      client.transport.close();
    }
    this.clients.clear();
    for (const transport of this.directTransports.values()) {
      transport.close();
    }
    this.directTransports.clear();
  }
}
