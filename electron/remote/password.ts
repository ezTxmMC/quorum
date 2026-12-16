import { randomBytes, timingSafeEqual } from 'node:crypto';
import { argon2idAsync } from '@noble/hashes/argon2.js';

const ARGON2_MEMORY_KIB = 65_536;
const ARGON2_PASSES = 3;
const ARGON2_PARALLELISM = 1;
const ARGON2_TAG_LENGTH = 32;
const ARGON2_SALT_BYTES = 16;

export const MIN_REMOTE_PASSWORD_LENGTH = 4;
export const MAX_REMOTE_PASSWORD_LENGTH = 256;

async function deriveArgon2id(
  password: string,
  salt: Uint8Array,
  memory: number,
  passes: number,
  parallelism: number,
  tagLength: number,
): Promise<Buffer> {
  // Pure-JS RFC 9106 Argon2id, da Electron BoringSSL statt OpenSSL 3.2+ nutzt und Node crypto.argon2 dort ERR_CRYPTO_ARGON2_NOT_SUPPORTED wirft.
  const derived = await argon2idAsync(password, salt, {
    m: memory,
    t: passes,
    p: parallelism,
    dkLen: tagLength,
  });
  return Buffer.from(derived);
}

function toBase64NoPad(buf: Uint8Array): string {
  return Buffer.from(buf).toString('base64').replace(/=+$/g, '');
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
  const salt = randomBytes(ARGON2_SALT_BYTES);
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
    return timingSafeEqual(actual, expected);
  } catch {
    return false;
  }
}
