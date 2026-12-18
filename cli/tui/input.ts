// Raw stdin parser for keyboard shortcuts, bracketed paste and SGR mouse events.

export type TuiEvent =
  | { kind: 'key'; name: string; ctrl: boolean; alt: boolean; shift: boolean; char?: string }
  | { kind: 'paste'; text: string }
  | { kind: 'mouse'; action: 'down' | 'wheel_up' | 'wheel_down'; x: number; y: number };

const SGR_MOUSE_RE = /^\x1b\[<(\d+);(\d+);(\d+)([Mm])/;

export function parseInputChunk(raw: string): TuiEvent[] {
  const events: TuiEvent[] = [];
  let i = 0;

  while (i < raw.length) {
    if (raw.startsWith('\x1b[200~', i)) {
      const end = raw.indexOf('\x1b[201~', i + 6);
      if (end !== -1) {
        events.push({ kind: 'paste', text: raw.slice(i + 6, end) });
        i = end + 6;
        continue;
      }
    }

    if (raw[i] === '\x1b') {
      const mouseMatch = SGR_MOUSE_RE.exec(raw.slice(i));
      if (mouseMatch) {
        const btn = Number.parseInt(mouseMatch[1], 10);
        const x = Number.parseInt(mouseMatch[2], 10) - 1;
        const y = Number.parseInt(mouseMatch[3], 10) - 1;
        const pressed = mouseMatch[4] === 'M';
        if (btn === 64) {
          events.push({ kind: 'mouse', action: 'wheel_up', x, y });
        } else if (btn === 65) {
          events.push({ kind: 'mouse', action: 'wheel_down', x, y });
        } else if (pressed && (btn & 3) === 0) {
          events.push({ kind: 'mouse', action: 'down', x, y });
        }
        i += mouseMatch[0].length;
        continue;
      }

      const seq = parseEscapeSequence(raw, i);
      if (seq) {
        events.push(seq.event);
        i += seq.length;
        continue;
      }

      if (i + 1 < raw.length && raw[i + 1] === '\r') {
        events.push({ kind: 'key', name: 'enter', ctrl: false, alt: true, shift: false });
        i += 2;
        continue;
      }

      if (i + 1 < raw.length && raw.charCodeAt(i + 1) >= 32 && raw.charCodeAt(i + 1) < 127) {
        const ch = raw[i + 1];
        events.push({ kind: 'key', name: ch.toLowerCase(), ctrl: false, alt: true, shift: false, char: ch });
        i += 2;
        continue;
      }

      events.push({ kind: 'key', name: 'escape', ctrl: false, alt: false, shift: false });
      i += 1;
      continue;
    }

    const code = raw.charCodeAt(i);
    if (code === 13) {
      events.push({ kind: 'key', name: 'enter', ctrl: false, alt: false, shift: false });
      i += 1;
      continue;
    }
    if (code === 10) {
      events.push({ kind: 'key', name: 'j', ctrl: true, alt: false, shift: false });
      i += 1;
      continue;
    }
    if (code === 9) {
      events.push({ kind: 'key', name: 'tab', ctrl: false, alt: false, shift: false });
      i += 1;
      continue;
    }
    if (code === 127 || code === 8) {
      events.push({ kind: 'key', name: 'backspace', ctrl: false, alt: false, shift: false });
      i += 1;
      continue;
    }
    if (code >= 1 && code <= 26) {
      const letter = String.fromCharCode(code + 96);
      events.push({ kind: 'key', name: letter, ctrl: true, alt: false, shift: false });
      i += 1;
      continue;
    }

    const cp = raw.codePointAt(i) ?? 32;
    const ch = String.fromCodePoint(cp);
    if (cp >= 32) {
      events.push({ kind: 'key', name: ch, ctrl: false, alt: false, shift: false, char: ch });
    }
    i += ch.length;
  }

  return events;
}

const FIXED_SEQS: ReadonlyArray<readonly [string, string, boolean]> = [
  ['\x1b[A', 'up', false],
  ['\x1b[B', 'down', false],
  ['\x1b[C', 'right', false],
  ['\x1b[D', 'left', false],
  ['\x1b[H', 'home', false],
  ['\x1b[F', 'end', false],
  ['\x1b[1~', 'home', false],
  ['\x1b[4~', 'end', false],
  ['\x1b[3~', 'delete', false],
  ['\x1b[5~', 'pageup', false],
  ['\x1b[6~', 'pagedown', false],
  ['\x1b[Z', 'tab', true],
  ['\x1bOP', 'f1', false],
  ['\x1bOQ', 'f2', false],
  ['\x1bOR', 'f3', false],
  ['\x1bOS', 'f4', false],
  ['\x1b[11~', 'f1', false],
  ['\x1b[12~', 'f2', false],
  ['\x1b[13~', 'f3', false],
  ['\x1b[14~', 'f4', false],
  ['\x1b[15~', 'f5', false],
  ['\x1b[17~', 'f6', false],
  ['\x1b[18~', 'f7', false],
  ['\x1b[19~', 'f8', false],
  ['\x1b[20~', 'f9', false],
  ['\x1b[1;5C', 'ctrl_right', false],
  ['\x1b[1;5D', 'ctrl_left', false],
  ['\x1b[13;2u', 'shift_enter', false],
];

function parseEscapeSequence(raw: string, offset: number): { event: TuiEvent; length: number } | null {
  for (const [prefix, name, shift] of FIXED_SEQS) {
    if (!raw.startsWith(prefix, offset)) {
      continue;
    }
    if (name === 'ctrl_right') {
      return {
        event: { kind: 'key', name: 'right', ctrl: true, alt: false, shift: false },
        length: prefix.length,
      };
    }
    if (name === 'ctrl_left') {
      return {
        event: { kind: 'key', name: 'left', ctrl: true, alt: false, shift: false },
        length: prefix.length,
      };
    }
    if (name === 'shift_enter') {
      return {
        event: { kind: 'key', name: 'enter', ctrl: false, alt: false, shift: true },
        length: prefix.length,
      };
    }
    return {
      event: { kind: 'key', name, ctrl: false, alt: false, shift },
      length: prefix.length,
    };
  }
  return null;
}
