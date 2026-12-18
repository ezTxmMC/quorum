// TrueColor ANSI Markdown renderer for the fullscreen Node TUI.
import { BOLD, ITALIC, RESET, STRIKE, UNDERLINE, bg, fg, truncatePlain, visibleLen, type Palette } from './ansi.ts';

const CODE_KEYWORDS = new Set([
  'fn', 'let', 'mut', 'pub', 'struct', 'enum', 'impl', 'use', 'match', 'if', 'else', 'for', 'while', 'return',
  'async', 'await', 'const', 'type', 'true', 'false', 'function', 'export', 'import', 'from', 'interface', 'class',
  'def', 'None', 'True', 'False', 'new', 'try', 'catch', 'throw',
]);

export function renderMarkdownAnsi(text: string, maxWidth: number, pal: Palette): string[] {
  const width = Math.max(16, maxWidth);
  const out: string[] = [];
  const lines = text.split(/\r?\n/);
  let i = 0;

  while (i < lines.length) {
    const raw = lines[i];
    const trimmed = raw.trim();

    if (trimmed.startsWith('```')) {
      const lang = trimmed.slice(3).trim() || 'code';
      i += 1;
      const code: string[] = [];
      while (i < lines.length && !lines[i].trimStart().startsWith('```')) {
        code.push(lines[i]);
        i += 1;
      }
      if (i < lines.length) {
        i += 1;
      }
      renderCodeBlock(out, lang, code, width, pal);
      continue;
    }

    if (!trimmed) {
      if (out.length > 0) {
        out.push('');
      }
      i += 1;
      continue;
    }

    if (/^([-*_])\1{2,}$/.test(trimmed.replace(/\s+/g, ''))) {
      out.push(`${fg(pal.border)}${'─'.repeat(Math.min(60, width))}${RESET}`);
      i += 1;
      continue;
    }

    const heading = /^(#{1,6})\s+(.+)$/.exec(trimmed);
    if (heading) {
      const level = heading[1].length;
      const prefix = level === 1 ? '▌ ' : level === 2 ? '▍ ' : '▪ ';
      const tone = level <= 2 ? pal.accent : pal.text;
      out.push(`${fg(pal.accent)}${BOLD}${prefix}${formatInline(heading[2], tone, pal, true)}${RESET}`);
      i += 1;
      continue;
    }

    if (trimmed.includes('|') && i + 1 < lines.length && /^\|?[\s:-]+\|[\s|:-]*$/.test(lines[i + 1].trim())) {
      const headers = splitCells(trimmed);
      i += 2;
      const rows: string[][] = [];
      while (i < lines.length && lines[i].trim().includes('|')) {
        rows.push(splitCells(lines[i].trim()));
        i += 1;
      }
      renderTable(out, headers, rows, width, pal);
      continue;
    }

    if (trimmed.startsWith('>')) {
      const body = trimmed.slice(1).trimStart();
      for (const seg of wrapPlain(body, width - 3)) {
        out.push(`${fg(pal.accent)}┃ ${formatInline(seg, pal.muted, pal, false)}${RESET}`);
      }
      i += 1;
      continue;
    }

    const listMatch = /^(\s*)([-*+]|\d+\.)\s+(.+)$/.exec(raw);
    if (listMatch) {
      const indent = ' '.repeat(Math.min(8, listMatch[1].length));
      const marker = listMatch[2].endsWith('.') ? listMatch[2] : '•';
      const prefixW = indent.length + marker.length + 1;
      const wrapped = wrapPlain(listMatch[3], width - prefixW);
      wrapped.forEach((seg, idx) => {
        const lead = idx === 0
          ? `${indent}${fg(pal.accent)}${BOLD}${marker}${RESET} `
          : ' '.repeat(prefixW);
        out.push(`${lead}${formatInline(seg, pal.text, pal, false)}${RESET}`);
      });
      i += 1;
      continue;
    }

    for (const seg of wrapPlain(raw, width)) {
      out.push(`${formatInline(seg, pal.text, pal, false)}${RESET}`);
    }
    i += 1;
  }

  return out.length > 0 ? out : [''];
}

function renderCodeBlock(out: string[], lang: string, code: string[], width: number, pal: Palette): void {
  const barLen = Math.max(4, width - lang.length - 6);
  out.push(
    `${fg(pal.border)}╭─ ${bg(pal.surface)}${fg(pal.accent)}${BOLD} ${lang} ${RESET}${fg(pal.border)} ${'─'.repeat(barLen)}╮${RESET}`,
  );
  const inner = Math.max(12, width - 4);
  for (const line of code) {
    out.push(`${bg(pal.codeBg)}${fg(pal.border)}│ ${highlightCode(truncatePlain(line, inner), pal)}${RESET}`);
  }
  out.push(`${fg(pal.border)}╰${'─'.repeat(Math.max(8, width - 2))}╯${RESET}`);
}

function highlightCode(line: string, pal: Palette): string {
  const bgSeq = bg(pal.codeBg);
  let out = '';
  let i = 0;
  while (i < line.length) {
    if (line.startsWith('//', i) || (line[i] === '#' && !line.slice(0, i).trim())) {
      out += `${bgSeq}${fg(pal.subtle)}${ITALIC}${line.slice(i)}`;
      break;
    }
    const ch = line[i];
    if (ch === '"' || ch === '\'' || ch === '`') {
      let end = i + 1;
      while (end < line.length) {
        if (line[end] === '\\' && end + 1 < line.length) {
          end += 2;
          continue;
        }
        if (line[end] === ch) {
          end += 1;
          break;
        }
        end += 1;
      }
      out += `${bgSeq}${fg(pal.codeStr)}${line.slice(i, end)}`;
      i = end;
      continue;
    }
    if (/[0-9]/.test(ch)) {
      let end = i + 1;
      while (end < line.length && /[0-9a-zA-Z._]/.test(line[end])) {
        end += 1;
      }
      out += `${bgSeq}${fg(pal.codeNum)}${line.slice(i, end)}`;
      i = end;
      continue;
    }
    if (/[a-zA-Z_]/.test(ch)) {
      let end = i + 1;
      while (end < line.length && /[a-zA-Z0-9_]/.test(line[end])) {
        end += 1;
      }
      const word = line.slice(i, end);
      const color = CODE_KEYWORDS.has(word)
        ? pal.codeKw
        : /^[A-Z][a-zA-Z0-9_]*[a-z]/.test(word)
          ? pal.codeType
          : pal.text;
      out += `${bgSeq}${fg(color)}${word}`;
      i = end;
      continue;
    }
    out += `${bgSeq}${fg(pal.text)}${ch}`;
    i += 1;
  }
  return out;
}

function renderTable(out: string[], headers: string[], rows: string[][], maxWidth: number, pal: Palette): void {
  const cols = Math.max(1, headers.length, ...rows.map((r) => r.length));
  const maxCol = Math.max(6, Math.floor((maxWidth - cols * 3 - 1) / cols));
  const widths = Array.from({ length: cols }, (_, c) => {
    let w = Math.min(maxCol, Math.max(4, visibleLen(headers[c] ?? '')));
    for (const r of rows) {
      w = Math.max(w, Math.min(maxCol, visibleLen(r[c] ?? '')));
    }
    return w;
  });

  const rule = (l: string, m: string, r: string) =>
    `${fg(pal.border)}${l}${widths.map((w) => '─'.repeat(w + 2)).join(m)}${r}${RESET}`;
  const formatRow = (cells: string[], header: boolean) => {
    const pieces = widths.map((w, idx) => {
      const text = truncatePlain(cells[idx] ?? '', w);
      const pad = ' '.repeat(Math.max(0, w - visibleLen(text)));
      const style = header ? `${fg(pal.accent)}${BOLD}` : fg(pal.text);
      return ` ${style}${text}${pad}${RESET} `;
    });
    return `${fg(pal.border)}│${RESET}${pieces.join(`${fg(pal.border)}│${RESET}`)}${fg(pal.border)}│${RESET}`;
  };

  out.push(rule('┌', '┬', '┐'));
  out.push(formatRow(headers, true));
  out.push(rule('├', '┼', '┤'));
  for (const row of rows) {
    out.push(formatRow(row, false));
  }
  out.push(rule('└', '┴', '┘'));
}

function formatInline(text: string, baseColor: { r: number; g: number; b: number }, pal: Palette, boldBase: boolean): string {
  const baseSeq = `${fg(baseColor)}${boldBase ? BOLD : ''}`;
  let out = baseSeq;
  let rest = text;

  while (rest.length > 0) {
    if (rest.startsWith('`')) {
      const end = rest.indexOf('`', 1);
      if (end > 0) {
        out += `${bg(pal.surface)}${fg(pal.codeType)}${BOLD} ${rest.slice(1, end)} ${RESET}${baseSeq}`;
        rest = rest.slice(end + 1);
        continue;
      }
    }
    if (rest.startsWith('**')) {
      const end = rest.indexOf('**', 2);
      if (end > 1) {
        out += `${BOLD}${rest.slice(2, end)}${RESET}${baseSeq}`;
        rest = rest.slice(end + 2);
        continue;
      }
    }
    if (rest.startsWith('~~')) {
      const end = rest.indexOf('~~', 2);
      if (end > 1) {
        out += `${fg(pal.subtle)}${STRIKE}${rest.slice(2, end)}${RESET}${baseSeq}`;
        rest = rest.slice(end + 2);
        continue;
      }
    }
    if (rest.startsWith('*') && !rest.startsWith('**')) {
      const end = rest.indexOf('*', 1);
      if (end > 1) {
        out += `${ITALIC}${rest.slice(1, end)}${RESET}${baseSeq}`;
        rest = rest.slice(end + 1);
        continue;
      }
    }
    if (rest.startsWith('[')) {
      const mid = rest.indexOf('](');
      const close = mid > 0 ? rest.indexOf(')', mid + 2) : -1;
      if (mid > 0 && close > mid) {
        out += `${fg(pal.accent)}${UNDERLINE}${rest.slice(1, mid)}${RESET}${baseSeq}`;
        rest = rest.slice(close + 1);
        continue;
      }
    }
    const next = rest.slice(1).search(/[`*~[]/);
    const take = next === -1 ? rest.length : next + 1;
    out += rest.slice(0, take);
    rest = rest.slice(take);
  }
  return out;
}

export function wrapPlain(text: string, maxCols: number): string[] {
  const limit = Math.max(8, maxCols);
  if (visibleLen(text) <= limit) {
    return [text];
  }
  const lines: string[] = [];
  let current = '';
  for (const token of text.split(/(\s+)/)) {
    if (!token) {
      continue;
    }
    if (current && visibleLen(current) + visibleLen(token) > limit) {
      lines.push(current.trimEnd());
      current = token.trimStart();
      continue;
    }
    if (visibleLen(token) > limit && !current) {
      let chunk = '';
      for (const ch of token) {
        if (visibleLen(chunk) + visibleLen(ch) > limit && chunk) {
          lines.push(chunk);
          chunk = '';
        }
        chunk += ch;
      }
      current = chunk;
      continue;
    }
    current += token;
  }
  if (current || lines.length === 0) {
    lines.push(current.trimEnd());
  }
  return lines;
}

function splitCells(line: string): string[] {
  return line
    .replace(/^\|/, '')
    .replace(/\|$/, '')
    .split('|')
    .map((cell) => cell.trim());
}
