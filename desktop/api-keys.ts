import { createCipheriv, createDecipheriv, randomBytes } from 'node:crypto';
import { promises as fs } from 'node:fs';
import { join } from 'node:path';
import { dataDir } from '../electron/store';

interface EncryptedEntry {
  iv: string;
  tag: string;
  data: string;
}

interface KeyVault {
  v: 2;
  keys: Record<string, EncryptedEntry>;
}

const VALID_ID = /^[\w-]{1,100}$/;
const session = new Map<string, string>();
let masterKeyPromise: Promise<Buffer> | undefined;
let vaultPromise: Promise<KeyVault> | undefined;
let pending = Promise.resolve();

function vaultPath(): string {
  return join(dataDir(), 'api-keys.v2.json');
}

function secretPath(): string {
  return join(dataDir(), '.api-key-secret');
}

function envKeyFor(id: string): string | undefined {
  return process.env[`QUORUM_API_KEY_${id.toUpperCase().replace(/[^A-Z0-9]/g, '_')}`];
}

function loadMasterKey(): Promise<Buffer> {
  if (masterKeyPromise) {
    return masterKeyPromise;
  }
  const p = (async () => {
    const file = secretPath();
    try {
      const existing = (await fs.readFile(file, 'utf8')).trim();
      const buf = Buffer.from(existing, 'base64');
      if (buf.length === 32) {
        return buf;
      }
    } catch (error) {
      if ((error as NodeJS.ErrnoException)?.code !== 'ENOENT') {
        throw error;
      }
    }
    const fresh = randomBytes(32);
    const tmp = `${file}.tmp`;
    await fs.writeFile(tmp, fresh.toString('base64'), { mode: 0o600 });
    await fs.rename(tmp, file);
    return fresh;
  })();
  masterKeyPromise = p;
  p.catch(() => {
    if (masterKeyPromise === p) {
      masterKeyPromise = undefined;
    }
  });
  return p;
}

function loadVault(): Promise<KeyVault> {
  if (vaultPromise) {
    return vaultPromise;
  }
  const file = vaultPath();
  const p: Promise<KeyVault> = fs.readFile(file, 'utf8').then(
    async (text) => {
      let parsed: unknown;
      try {
        parsed = JSON.parse(text);
      } catch {
        parsed = undefined;
      }
      if (
        !parsed ||
        typeof parsed !== 'object' ||
        Array.isArray(parsed) ||
        (parsed as { v?: unknown }).v !== 2 ||
        typeof (parsed as { keys?: unknown }).keys !== 'object' ||
        (parsed as { keys?: unknown }).keys === null
      ) {
        await fs.rename(file, `${file}.corrupt-${Date.now()}`).catch(() => {});
        return { v: 2, keys: {} };
      }
      const out: Record<string, EncryptedEntry> = {};
      for (const [k, raw] of Object.entries((parsed as { keys: Record<string, unknown> }).keys)) {
        if (!raw || typeof raw !== 'object') continue;
        const entry = raw as Partial<EncryptedEntry>;
        if (typeof entry.iv === 'string' && typeof entry.tag === 'string' && typeof entry.data === 'string') {
          out[k] = { iv: entry.iv, tag: entry.tag, data: entry.data };
        }
      }
      return { v: 2, keys: out };
    },
    (error: NodeJS.ErrnoException) => {
      if (error?.code === 'ENOENT') {
        return { v: 2, keys: {} };
      }
      throw error;
    },
  );
  vaultPromise = p;
  p.catch(() => {
    if (vaultPromise === p) {
      vaultPromise = undefined;
    }
  });
  return p;
}

function encryptValue(plain: string, master: Buffer): EncryptedEntry {
  const iv = randomBytes(12);
  const cipher = createCipheriv('aes-256-gcm', master, iv);
  const encrypted = Buffer.concat([cipher.update(plain, 'utf8'), cipher.final()]);
  return {
    iv: iv.toString('base64'),
    tag: cipher.getAuthTag().toString('base64'),
    data: encrypted.toString('base64'),
  };
}

function decryptValue(entry: EncryptedEntry, master: Buffer): string | undefined {
  try {
    const decipher = createDecipheriv('aes-256-gcm', master, Buffer.from(entry.iv, 'base64'));
    decipher.setAuthTag(Buffer.from(entry.tag, 'base64'));
    const decrypted = Buffer.concat([decipher.update(Buffer.from(entry.data, 'base64')), decipher.final()]);
    return decrypted.toString('utf8');
  } catch {
    return undefined;
  }
}

export async function apiKey(id: string): Promise<string | undefined> {
  if (session.has(id)) {
    return session.get(id);
  }
  const fromEnv = envKeyFor(id);
  if (fromEnv) {
    return fromEnv;
  }
  try {
    const vault = await loadVault();
    const entry = vault.keys[id];
    if (!entry) {
      return undefined;
    }
    const master = await loadMasterKey();
    const plain = decryptValue(entry, master);
    if (plain) {
      session.set(id, plain);
    }
    return plain;
  } catch {
    return undefined;
  }
}

export function setApiKey(id: string, value: string): Promise<{ persistent: boolean }> {
  if (!VALID_ID.test(id)) {
    return Promise.reject(new Error('Ungültige Verbindungs-ID'));
  }
  const result = pending.then(async () => {
    let persistent = false;
    try {
      const [vault, master] = await Promise.all([loadVault(), loadMasterKey()]);
      const nextKeys = { ...vault.keys };
      if (value) {
        nextKeys[id] = encryptValue(value, master);
      } else {
        delete nextKeys[id];
      }
      const nextVault: KeyVault = { v: 2, keys: nextKeys };
      const file = vaultPath();
      const tmp = `${file}.tmp`;
      await fs.writeFile(tmp, JSON.stringify(nextVault), { mode: 0o600 });
      await fs.rename(tmp, file);
      vaultPromise = Promise.resolve(nextVault);
      persistent = true;
    } catch {
      persistent = false;
    }
    if (value) {
      session.set(id, value);
    } else {
      session.delete(id);
    }
    return { persistent };
  });
  pending = result.then(
    () => {},
    () => {},
  );
  return result;
}
