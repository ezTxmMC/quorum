// ANSI 24-bit TrueColor primitives, Quorum brand shimmer gradients and diffed alternate-screen buffer.

export interface Rgb {
  readonly r: number;
  readonly g: number;
  readonly b: number;
}

export interface Palette {
  readonly dark: boolean;
  readonly base: Rgb;
  readonly island: Rgb;
  readonly surface: Rgb;
  readonly elevated: Rgb;
  readonly border: Rgb;
  readonly text: Rgb;
  readonly muted: Rgb;
  readonly subtle: Rgb;
  readonly accent: Rgb;
  readonly accentFg: Rgb;
  readonly ok: Rgb;
  readonly warn: Rgb;
  readonly bad: Rgb;
  readonly codeBg: Rgb;
  readonly codeKw: Rgb;
  readonly codeStr: Rgb;
  readonly codeNum: Rgb;
  readonly codeType: Rgb;
}

export const DARK_PALETTE: Palette = {
  dark: true,
  base: { r: 0x11, g: 0x13, b: 0x19 },
  island: { r: 0x17, g: 0x1a, b: 0x21 },
  surface: { r: 0x1e, g: 0x22, b: 0x2b },
  elevated: { r: 0x25, g: 0x2a, b: 0x36 },
  border: { r: 0x2d, g: 0x34, b: 0x45 },
  text: { r: 0xec, g: 0xf0, b: 0xf8 },
  muted: { r: 0x9e, g: 0xa8, b: 0xbd },
  subtle: { r: 0x6c, g: 0x76, b: 0x8c },
  accent: { r: 0x7c, g: 0x8c, b: 0xff },
  accentFg: { r: 0xff, g: 0xff, b: 0xff },
  ok: { r: 0x34, g: 0xd3, b: 0x99 },
  warn: { r: 0xfb, g: 0xbf, b: 0x24 },
  bad: { r: 0xf8, g: 0x71, b: 0x71 },
  codeBg: { r: 0x13, g: 0x16, b: 0x1d },
  codeKw: { r: 0xc0, g: 0x84, b: 0xfc },
  codeStr: { r: 0x4a, g: 0xde, b: 0x80 },
  codeNum: { r: 0xfb, g: 0x92, b: 0x3c },
  codeType: { r: 0x38, g: 0xbd, b: 0xf8 },
};

export const LIGHT_PALETTE: Palette = {
  dark: false,
  base: { r: 0xf4, g: 0xf6, b: 0xfa },
  island: { r: 0xff, g: 0xff, b: 0xff },
  surface: { r: 0xea, g: 0xee, b: 0xf5 },
  elevated: { r: 0xe1, g: 0xe7, b: 0xf2 },
  border: { r: 0xcf, g: 0xd6, b: 0xe3 },
  text: { r: 0x16, g: 0x1a, b: 0x24 },
  muted: { r: 0x4b, g: 0x55, b: 0x65 },
  subtle: { r: 0x64, g: 0x6b, b: 0x78 },
  accent: { r: 0x4f, g: 0x7b, b: 0xff },
  accentFg: { r: 0xff, g: 0xff, b: 0xff },
  ok: { r: 0x15, g: 0x80, b: 0x3d },
  warn: { r: 0xb4, g: 0x53, b: 0x09 },
  bad: { r: 0xc8, g: 0x1e, b: 0x1e },
  codeBg: { r: 0xee, g: 0xf2, b: 0xf8 },
  codeKw: { r: 0x6d, g: 0x28, b: 0xd9 },
  codeStr: { r: 0x15, g: 0x80, b: 0x3d },
  codeNum: { r: 0xc2, g: 0x41, b: 0x0c },
  codeType: { r: 0x03, g: 0x69, b: 0xa1 },
};

export const RESET = '\x1b[0m';
export const BOLD = '\x1b[1m';
export const ITALIC = '\x1b[3m';
export const UNDERLINE = '\x1b[4m';
export const STRIKE = '\x1b[9m';

export const fg = (c: Rgb): string => `\x1b[38;2;${c.r};${c.g};${c.b}m`;
export const bg = (c: Rgb): string => `\x1b[48;2;${c.r};${c.g};${c.b}m`;

export function parseHexRgb(hex: string): Rgb {
  const clean = hex.trim().replace(/^#/, '');
  if (clean.length !== 6) {
    return { r: 0x7c, g: 0x8c, b: 0xff };
  }
  const r = Number.parseInt(clean.slice(0, 2), 16);
  const g = Number.parseInt(clean.slice(2, 4), 16);
  const b = Number.parseInt(clean.slice(4, 6), 16);
  if (Number.isNaN(r) || Number.isNaN(g) || Number.isNaN(b)) {
    return { r: 0x7c, g: 0x8c, b: 0xff };
  }
  return { r, g, b };
}

export function lerpRgb(a: Rgb, b: Rgb, t: number): Rgb {
  const k = Math.max(0, Math.min(1, t));
  return {
    r: Math.round(a.r + (b.r - a.r) * k),
    g: Math.round(a.g + (b.g - a.g) * k),
    b: Math.round(a.b + (b.b - a.b) * k),
  };
}

export function brandGradient(phase: number): Rgb {
  const wave = Math.sin(phase * Math.PI * 2) * 0.5 + 0.5;
  const left: Rgb = { r: 0x4f, g: 0x7b, b: 0xff };
  const mid: Rgb = { r: 0x8a, g: 0x6b, b: 0xff };
  const right: Rgb = { r: 0xc9, g: 0xd3, b: 0xff };
  if (wave < 0.5) {
    return lerpRgb(left, mid, wave * 2);
  }
  return lerpRgb(mid, right, (wave - 0.5) * 2);
}

const SPINNER_FRAMES = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
const PULSE_FRAMES = ['●', '◉', '○', '◉'];

export const spinnerGlyph = (tick: number): string => SPINNER_FRAMES[tick % SPINNER_FRAMES.length];
export const pulseGlyph = (tick: number): string => PULSE_FRAMES[Math.floor(tick / 4) % PULSE_FRAMES.length];

const ANSI_STRIP_RE = /\x1b\[[0-9;]*m/g;

export function stripAnsi(text: string): string {
  return text.replace(ANSI_STRIP_RE, '');
}

export function visibleLen(text: string): number {
  let width = 0;
  for (const ch of stripAnsi(text)) {
    const code = ch.codePointAt(0) ?? 0;
    if (code >= 0x1100 && isWideCodePoint(code)) {
      width += 2;
      continue;
    }
    width += 1;
  }
  return width;
}

function isWideCodePoint(cp: number): boolean {
  return (
    (cp >= 0x1100 && cp <= 0x115f) ||
    (cp >= 0x2e80 && cp <= 0xa4cf) ||
    (cp >= 0xac00 && cp <= 0xd7a3) ||
    (cp >= 0xf900 && cp <= 0xfaff) ||
    (cp >= 0x1f300 && cp <= 0x1fbff)
  );
}

export function truncatePlain(text: string, maxCols: number): string {
  if (maxCols <= 0) {
    return '';
  }
  if (visibleLen(text) <= maxCols) {
    return text;
  }
  let out = '';
  let w = 0;
  const limit = Math.max(0, maxCols - 1);
  for (const ch of text) {
    const cw = (ch.codePointAt(0) ?? 0) >= 0x1100 && isWideCodePoint(ch.codePointAt(0) ?? 0) ? 2 : 1;
    if (w + cw > limit) {
      break;
    }
    out += ch;
    w += cw;
  }
  return `${out}…`;
}

export function clipAnsi(text: string, maxCols: number): string {
  if (maxCols <= 0) {
    return '';
  }
  let out = '';
  let w = 0;
  let i = 0;
  while (i < text.length) {
    if (text[i] === '\x1b' && text[i + 1] === '[') {
      const end = text.indexOf('m', i);
      if (end !== -1) {
        out += text.slice(i, end + 1);
        i = end + 1;
        continue;
      }
    }
    const cp = text.codePointAt(i) ?? 0;
    const ch = String.fromCodePoint(cp);
    const cw = cp >= 0x1100 && isWideCodePoint(cp) ? 2 : 1;
    if (w + cw > maxCols) {
      break;
    }
    out += ch;
    w += cw;
    i += ch.length;
  }
  return out;
}

export function padCell(text: string, width: number, fillBg?: Rgb): string {
  if (width <= 0) {
    return '';
  }
  const clipped = clipAnsi(text, width);
  const gap = Math.max(0, width - visibleLen(clipped));
  const bgSeq = fillBg ? bg(fillBg) : '';
  return `${bgSeq}${clipped}${bgSeq}${' '.repeat(gap)}${RESET}`;
}

export function paintRow(content: string, width: number, fillBg: Rgb): string {
  return padCell(content, width, fillBg);
}

export class ScreenPresenter {
  private prevRows: string[] = [];
  private prevWidth = 0;
  private prevHeight = 0;

  enter(): void {
    process.stdout.write('\x1b[?1049h\x1b[?25l\x1b[?1000h\x1b[?1006h\x1b[?2004h\x1b[2J');
    this.prevRows = [];
  }

  leave(): void {
    process.stdout.write('\x1b[?2004l\x1b[?1006l\x1b[?1000l\x1b[?25h\x1b[0m\x1b[?1049l');
  }

  present(rows: string[], width: number, height: number, cursor?: { x: number; y: number }): void {
    const fullRedraw = width !== this.prevWidth || height !== this.prevHeight;
    let out = '\x1b[?2026h\x1b[?25l';
    if (fullRedraw) {
      out += '\x1b[2J';
      this.prevRows = [];
      this.prevWidth = width;
      this.prevHeight = height;
    }

    for (let y = 0; y < height; y++) {
      const next = rows[y] ?? '';
      if (!fullRedraw && this.prevRows[y] === next) {
        continue;
      }
      out += `\x1b[${y + 1};1H${next}`;
      this.prevRows[y] = next;
    }

    if (cursor) {
      const cx = Math.max(1, Math.min(width, cursor.x + 1));
      const cy = Math.max(1, Math.min(height, cursor.y + 1));
      out += `\x1b[${cy};${cx}H\x1b[?25h`;
    }
    out += '\x1b[?2026l';
    process.stdout.write(out);
  }
}
