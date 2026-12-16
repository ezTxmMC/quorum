import * as crypto from 'node:crypto';

const ARGON2_MEMORY_KIB = 65_536;
const ARGON2_PASSES = 3;
const ARGON2_PARALLELISM = 1;
const ARGON2_TAG_LENGTH = 32;
const ARGON2_SALT_BYTES = 16;

export const MIN_REMOTE_PASSWORD_LENGTH = 4;
export const MAX_REMOTE_PASSWORD_LENGTH = 256;

interface Argon2Parameters {
  message: Buffer;
  nonce: Buffer;
  parallelism: number;
  tagLength: number;
  memory: number;
  passes: number;
}

type Argon2Callback = (err: Error | null, derivedKey: Buffer) => void;
type Argon2Fn = (algorithm: 'argon2id', parameters: Argon2Parameters, callback: Argon2Callback) => void;

function getArgon2(): Argon2Fn {
  const fn = (crypto as unknown as { argon2?: Argon2Fn }).argon2;
  if (typeof fn !== 'function') {
    throw new Error('Node crypto.argon2 ist in dieser Laufzeit nicht verfügbar.');
  }
  return fn;
}

function deriveArgon2id(password: string, salt: Buffer, memory: number, passes: number, parallelism: number, tagLength: number): Promise<Buffer> {
  const argon2 = getArgon2();
  return new Promise((resolve, reject) => {
    argon2(
      'argon2id',
      {
        message: Buffer.from(password, 'utf8'),
        nonce: salt,
        memory,
        passes,
        parallelism,
        tagLength,
      },
      (err, derivedKey) => {
        if (err) {
          reject(err);
          return;
        }
        resolve(derivedKey);
      },
    );
  });
}

function toBase64NoPad(buf: Buffer): string {
  return buf.toString('base64').replace(/=+$/g, '');
}

function fromBase64NoPad(encoded: string): Buffer | null {
  if (!/^[A-Za-z0-9+/]+$/.test(encoded)) {
    return null;
  }
  const pad = (4 - (encoded.length % 4)) % 4;
  return Buffer.from(encoded + '='.repeat(pad), 'base64');
}

export function isArgon2Hash(value: string | undefined): value is string {
  return typeof value === 'string' && value.startsWith('$argon2id$v=19$');
}

/** Hasht ein Remote-Passwort mit Argon2id im PHC-Format ($argon2id$v=19$m=...,t=...,p=...$salt$hash). */
export async function hashRemotePassword(password: string): Promise<string> {
  if (password.length < MIN_REMOTE_PASSWORD_LENGTH) {
    throw new Error(`Passwort muss mindestens ${MIN_REMOTE_PASSWORD_LENGTH} Zeichen lang sein.`);
  }
  if (password.length > MAX_REMOTE_PASSWORD_LENGTH) {
    throw new Error(`Passwort darf maximal ${MAX_REMOTE_PASSWORD_LENGTH} Zeichen lang sein.`);
  }
  const salt = crypto.randomBytes(ARGON2_SALT_BYTES);
  const hash = await deriveArgon2id(
    password,
    salt,
    ARGON2_MEMORY_KIB,
    ARGON2_PASSES,
    ARGON2_PARALLELISM,
    ARGON2_TAG_LENGTH,
  );
  return `$argon2id$v=19$m=${ARGON2_MEMORY_KIB},t=${ARGON2_PASSES},p=${ARGON2_PARALLELISM}$${toBase64NoPad(salt)}$${toBase64NoPad(hash)}`;
}

/** Prüft ein eingegebenes Passwort gegen einen gespeicherten Argon2id-PHC-Hash in konstanter Zeit. */
export async function verifyRemotePassword(password: string, storedHash: string): Promise<boolean> {
  if (!password || password.length > MAX_REMOTE_PASSWORD_LENGTH || !isArgon2Hash(storedHash)) {
    return false;
  }
  const parts = storedHash.split('$');
  if (parts.length !== 6 || parts[1] !== 'argon2id' || parts[2] !== 'v=19') {
    return false;
  }

  const paramMatch = /^m=(\d+),t=(\d+),p=(\d+)$/.exec(parts[3]);
  if (!paramMatch) {
    return false;
  }

  const memory = Number.parseInt(paramMatch[1], 10);
  const passes = Number.parseInt(paramMatch[2], 10);
  const parallelism = Number.parseInt(paramMatch[3], 10);
  if (memory < 8192 || memory > 524_288 || passes < 1 || passes > 20 || parallelism < 1 || parallelism > 16) {
    return false;
  }

  const salt = fromBase64NoPad(parts[4]);
  const expected = fromBase64NoPad(parts[5]);
  if (!salt || !expected || salt.length < 8 || expected.length < 16) {
    return false;
  }

  try {
    const actual = await deriveArgon2id(password, salt, memory, passes, parallelism, expected.length);
    if (actual.length !== expected.length) {
      return false;
    }
    return crypto.timingSafeEqual(actual, expected);
  } catch {
    return false;
  }
}
