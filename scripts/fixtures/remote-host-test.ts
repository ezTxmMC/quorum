import assert from 'node:assert/strict';
import { createServer } from 'node:net';
import { RemoteHost } from '../../electron/remote/server';
import type { RemoteCommand, RemoteHostStatus, RemoteSnapshot, RemoteTrustedDevice } from '../../shared/remote';

function pickFreePort(): Promise<number> {
  return new Promise((resolve, reject) => {
    const probe = createServer();
    probe.once('error', reject);
    probe.listen(0, '127.0.0.1', () => {
      const address = probe.address();
      if (!address || typeof address === 'string') {
        probe.close();
        reject(new Error('No TCP port assigned'));
        return;
      }
      const { port } = address;
      probe.close(() => resolve(port));
    });
  });
}

function nextMessage(
  ws: WebSocket,
  predicate?: (msg: Record<string, unknown>) => boolean,
): Promise<Record<string, unknown>> {
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error('WebSocket timeout waiting for message')), 5000);
    const handler = (event: MessageEvent) => {
      const parsed = JSON.parse(String(event.data)) as Record<string, unknown>;
      if (predicate && !predicate(parsed)) {
        return;
      }
      clearTimeout(timer);
      ws.removeEventListener('message', handler);
      resolve(parsed);
    };
    ws.addEventListener('message', handler);
    ws.addEventListener(
      'error',
      () => {
        clearTimeout(timer);
        reject(new Error('WebSocket error'));
      },
      { once: true },
    );
  });
}

function openWs(url: string): Promise<WebSocket> {
  return new Promise((resolve, reject) => {
    const ws = new WebSocket(url);
    const timer = setTimeout(() => reject(new Error('WebSocket open timeout')), 5000);
    ws.addEventListener(
      'open',
      () => {
        clearTimeout(timer);
        resolve(ws);
      },
      { once: true },
    );
    ws.addEventListener(
      'error',
      () => {
        clearTimeout(timer);
        reject(new Error('WebSocket failed to open'));
      },
      { once: true },
    );
  });
}

async function waitFor<T>(check: () => T | undefined, label: string): Promise<T> {
  const deadline = Date.now() + 5000;
  while (Date.now() < deadline) {
    const value = check();
    if (value !== undefined) {
      return value;
    }
    await new Promise((r) => setTimeout(r, 25));
  }
  throw new Error(`Timed out waiting for ${label}`);
}

async function main(): Promise<void> {
  const port = await pickFreePort();
  let latestStatus: RemoteHostStatus | undefined;
  let trusted: RemoteTrustedDevice[] = [];
  let storedPasswordHash: string | undefined;
  const receivedCommands: RemoteCommand[] = [];

  const host = new RemoteHost({
    onStatus: (status) => {
      latestStatus = status;
    },
    onCommand: (command) => {
      receivedCommands.push(command);
    },
    onTrustedDevicesChange: (devices) => {
      trusted = devices;
    },
    onPasswordHashChange: (passwordHash) => {
      storedPasswordHash = passwordHash;
    },
  });

  const now = Date.now();
  const sampleSnapshot: RemoteSnapshot = {
    hostName: 'Test-Desktop',
    updatedAt: now,
    sessions: [
      {
        id: 's1',
        title: 'Test Chat 1',
        cwd: '/tmp/project-a',
        provider: 'claude',
        model: 'claude-sonnet-4-6',
        modelLabel: 'Claude Sonnet 4.6',
        chatMode: 'agent',
        permissionMode: 'default',
        effort: 'high',
        updatedAt: now,
        createdAt: now,
        messageCount: 1,
        running: false,
        compacting: false,
        queuedCount: 0,
      },
      {
        id: 's2',
        title: 'Test Chat 2',
        cwd: '/tmp/project-b',
        provider: 'antigravity',
        model: 'gemini-3-pro',
        modelLabel: 'Gemini 3 Pro',
        chatMode: 'plan',
        permissionMode: 'default',
        effort: 'xhigh',
        updatedAt: now - 1000,
        createdAt: now - 1000,
        messageCount: 1,
        running: true,
        compacting: false,
        queuedCount: 1,
        goal: {
          objective: 'Alle Tests grün machen',
          status: 'active',
          iteration: 2,
          maxIterations: 12,
          verifyCmd: 'npm test',
        },
      },
    ],
    details: {
      s1: {
        id: 's1',
        messages: [
          {
            id: 'm1',
            role: 'user',
            blocks: [{ kind: 'text', text: 'Hallo aus Chat 1' }],
            createdAt: now,
          },
        ],
        queued: [],
      },
      s2: {
        id: 's2',
        messages: [
          {
            id: 'm2',
            role: 'user',
            blocks: [{ kind: 'text', text: 'Hallo aus Chat 2' }],
            createdAt: now,
          },
        ],
        queued: [{ id: 'q1', text: 'Danach Tests ausführen' }],
      },
    },
    providers: [],
    projects: ['/tmp/project-a', '/tmp/project-b'],
    limits: [],
    hostSettings: {
      systemPrompt: 'Immer präzise antworten.',
      providerSystemPrompts: { claude: 'Nutze Pureline.' },
    },
  };

  try {
    host.configure({ enabled: true, port, trustedDevices: [] });
    host.pushState(sampleSnapshot);

    await waitFor(() => (latestStatus?.listening ? latestStatus : undefined), 'server listening');

    // 1. Direct LAN connection with interactive 6-digit code confirmation.
    const ws1 = await openWs(`ws://127.0.0.1:${port}`);
    const pendingPromise = nextMessage(ws1, (m) => m.type === 'pair_pending');
    ws1.send(JSON.stringify({ type: 'hello', deviceName: 'Pixel 9' }));
    const pendingMsg = await pendingPromise;
    assert.match(String(pendingMsg.confirmCode), /^\d{6}$/);

    const pendingEntry = await waitFor(
      () => latestStatus?.pendingPairs.find((p) => p.confirmCode === pendingMsg.confirmCode),
      'pending pair on host',
    );

    const authOkPromise = nextMessage(ws1, (m) => m.type === 'auth_ok');
    const statePromise = nextMessage(ws1, (m) => m.type === 'state');
    assert.equal(host.approvePair(pendingEntry.requestId), true);

    const authOk = await authOkPromise;
    const token = String(authOk.token);
    assert.ok(token.length >= 16, 'persistent device token issued');
    const deviceId = String(authOk.deviceId);
    assert.equal(trusted.length, 1);

    const stateMsg = await statePromise;
    const projected = stateMsg.state as {
      selectedSessionId: string;
      selectedDetail: { id: string; messages: { id: string }[] };
      hostSettings?: { systemPrompt?: string; providerSystemPrompts?: Record<string, string> };
      sessions: { id: string; goal?: { objective: string; status: string } }[];
    };
    assert.equal(projected.selectedSessionId, 's1');
    assert.equal(projected.selectedDetail.id, 's1');
    assert.equal(projected.hostSettings?.systemPrompt, 'Immer präzise antworten.');
    assert.equal(projected.hostSettings?.providerSystemPrompts?.claude, 'Nutze Pureline.');
    assert.equal(projected.sessions[1]?.goal?.objective, 'Alle Tests grün machen');

    // 2. Switching selected session projects the requested session detail.
    const switchedPromise = nextMessage(ws1, (m) => m.type === 'state');
    ws1.send(JSON.stringify({ type: 'select_session', sessionId: 's2' }));
    const switchedState = (await switchedPromise).state as {
      selectedSessionId: string;
      selectedDetail: { id: string; queued: { id: string }[] };
    };
    assert.equal(switchedState.selectedSessionId, 's2');
    assert.equal(switchedState.selectedDetail.queued.length, 1);

    // 2b. Re-calling configure with identical settings (e.g. store:adopt after pairing)
    // must keep existing clients connected without restarting the server.
    host.configure({ enabled: true, port, trustedDevices: trusted });
    const pongPromise = nextMessage(ws1, (m) => m.type === 'pong');
    ws1.send(JSON.stringify({ type: 'ping' }));
    const pongMsg = await pongPromise;
    assert.equal(pongMsg.type, 'pong');

    // 2c. Pushing a snapshot while a selected deferred session is still hydrating must not
    // overwrite the client's selectedSessionId back to sessions[0].
    host.pushState({
      ...sampleSnapshot,
      details: { s1: sampleSnapshot.details.s1 },
    });
    const deferredState = (await nextMessage(ws1, (m) => m.type === 'state')).state as {
      selectedSessionId: string;
      selectedDetail: unknown;
    };
    assert.equal(deferredState.selectedSessionId, 's2');
    assert.equal(deferredState.selectedDetail, null);
    host.pushState(sampleSnapshot);
    await nextMessage(ws1, (m) => m.type === 'state');

    // 3. Command forwarding from mobile to Desktop (including parity commands).
    ws1.send(
      JSON.stringify({
        type: 'command',
        command: { type: 'send_message', sessionId: 's2', text: 'Hallo vom Handy' },
      }),
    );
    const forwarded = await waitFor(() => receivedCommands[0], 'forwarded command');
    assert.equal(forwarded.type, 'send_message');
    if (forwarded.type === 'send_message') {
      assert.equal(forwarded.text, 'Hallo vom Handy');
      assert.equal(forwarded.sessionId, 's2');
    }
    ws1.send(
      JSON.stringify({
        type: 'command',
        command: { type: 'start_goal', sessionId: 's2', objective: 'Deploy prüfen', maxIterations: 8 },
      }),
    );
    const goalCmd = await waitFor(() => receivedCommands[1], 'forwarded goal command');
    assert.equal(goalCmd.type, 'start_goal');
    if (goalCmd.type === 'start_goal') {
      assert.equal(goalCmd.objective, 'Deploy prüfen');
      assert.equal(goalCmd.maxIterations, 8);
    }
    ws1.close();

    // 4. Quick pairing code grants access immediately.
    const quickCode = host.status().pairingCode;
    const ws2 = await openWs(`ws://127.0.0.1:${port}`);
    const quickAuthPromise = nextMessage(ws2, (m) => m.type === 'auth_ok');
    ws2.send(JSON.stringify({ type: 'hello', deviceName: 'Galaxy S25', code: quickCode }));
    await quickAuthPromise;
    ws2.close();

    // 5. Token reconnect works, then revoke blocks it.
    const ws3 = await openWs(`ws://127.0.0.1:${port}`);
    const tokenAuthPromise = nextMessage(ws3, (m) => m.type === 'auth_ok');
    ws3.send(JSON.stringify({ type: 'hello', deviceName: 'Pixel 9', token }));
    await tokenAuthPromise;
    ws3.close();

    host.revokeDevice(deviceId);
    assert.equal(trusted.length, 1);
    const ws4 = await openWs(`ws://127.0.0.1:${port}`);
    const rePairPromise = nextMessage(ws4, (m) => m.type === 'pair_pending');
    ws4.send(JSON.stringify({ type: 'hello', deviceName: 'Pixel 9', token }));
    await rePairPromise;
    ws4.close();

    // 6. Argon2id password login works without pairing code and rejects wrong passwords.
    assert.equal(host.status().hasPassword, false);
    const setRes = await host.setPassword('quorum-secret-42');
    assert.equal(setRes.status.hasPassword, true);
    assert.ok(storedPasswordHash?.startsWith('$argon2id$v=19$'), 'password stored as Argon2id PHC hash');
    assert.ok(!storedPasswordHash?.includes('quorum-secret-42'), 'plaintext password never stored');

    const ws5 = await openWs(`ws://127.0.0.1:${port}`);
    const pwAuthPromise = nextMessage(ws5, (m) => m.type === 'auth_ok');
    ws5.send(JSON.stringify({ type: 'hello', deviceName: 'Nothing Phone', password: 'quorum-secret-42' }));
    const pwAuth = await pwAuthPromise;
    assert.ok(String(pwAuth.token).length >= 16, 'password login issues persistent device token');
    ws5.close();

    const ws6 = await openWs(`ws://127.0.0.1:${port}`);
    const pwDeniedPromise = nextMessage(ws6, (m) => m.type === 'auth_denied');
    ws6.send(JSON.stringify({ type: 'hello', deviceName: 'Intruder', password: 'wrong-password' }));
    const pwDenied = await pwDeniedPromise;
    assert.match(String(pwDenied.reason), /Falsches Remote-Passwort/);
    ws6.close();

    const clearRes = await host.setPassword(null);
    assert.equal(clearRes.status.hasPassword, false);
    assert.equal(storedPasswordHash, undefined);
    const ws7 = await openWs(`ws://127.0.0.1:${port}`);
    const noPwDeniedPromise = nextMessage(ws7, (m) => m.type === 'auth_denied');
    ws7.send(JSON.stringify({ type: 'hello', deviceName: 'Nothing Phone', password: 'quorum-secret-42' }));
    const noPwDenied = await noPwDeniedPromise;
    assert.match(String(noPwDenied.reason), /kein Remote-Passwort/);
    ws7.close();
  } finally {
    await host.dispose();
  }
}

await main();
