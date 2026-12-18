// Fullscreen animated layout & widgets renderer for the Node `quorum --tui`.
import { PROVIDERS, type ModeId } from '../../shared/catalog';
import type { ChatSession, Message, ProviderId } from '../../shared/types';
import {
  BOLD,
  ITALIC,
  RESET,
  bg,
  brandGradient,
  fg,
  lerpRgb,
  padCell,
  paintRow,
  parseHexRgb,
  pulseGlyph,
  spinnerGlyph,
  truncatePlain,
  visibleLen,
  type Palette,
} from './ansi.ts';
import { renderMarkdownAnsi } from './markdown.ts';

export type NodeFocus = 'sidebar' | 'chat' | 'composer' | 'drawer';
export type NodeOverlay =
  | { kind: 'palette'; query: string; selected: number }
  | { kind: 'picker'; section: number; query: string; selected: number }
  | { kind: 'help' }
  | null;

export interface LiveToolItem {
  id: string;
  name: string;
  hint: string;
  done: boolean;
  isError: boolean;
}

export interface NodeTuiRenderModel {
  readonly width: number;
  readonly height: number;
  readonly tick: number;
  readonly palette: Palette;
  readonly cwd: string;
  readonly version: string;
  readonly provider: ProviderId;
  readonly model?: string;
  readonly mode: ModeId;
  readonly focus: NodeFocus;
  readonly sidebarWidth: number;
  readonly sidebarIndex: number;
  readonly sidebarQuery: string;
  readonly sidebarSearching: boolean;
  readonly sessions: ChatSession[];
  readonly activeChatId: string;
  readonly activeTitle: string;
  readonly messages: Message[];
  readonly liveThinking: string;
  readonly liveText: string;
  readonly liveTools: LiveToolItem[];
  readonly running: boolean;
  readonly showThinking: boolean;
  readonly scroll: number;
  readonly followBottom: boolean;
  readonly input: string;
  readonly cursor: number;
  readonly slashSuggestions: ReadonlyArray<{ cmd: string; hint: string }>;
  readonly slashIndex: number;
  readonly drawerWidth: number;
  readonly drawerTab: 'files' | 'git';
  readonly drawerFiles: ReadonlyArray<{ name: string; isDir: boolean }>;
  readonly drawerGit: ReadonlyArray<{ status: string; path: string }>;
  readonly drawerDiff: string;
  readonly overlay: NodeOverlay;
  readonly paletteItems: ReadonlyArray<{ id: string; group: string; label: string; shortcut: string }>;
  readonly pickerItems: ReadonlyArray<{ label: string; sub: string; colorHex?: string }>;
  readonly toast: { text: string; tone: 'ok' | 'info' | 'warn' | 'bad' } | null;
}

export interface RenderOutput {
  rows: string[];
  maxScroll: number;
  cursor?: { x: number; y: number };
}

export function renderNodeTui(m: NodeTuiRenderModel): RenderOutput {
  const { width, height, palette: pal } = m;
  if (width < 36 || height < 10) {
    const msg = paintRow(`${fg(pal.warn)} Terminal zu klein (min. 36×10)`, width, pal.base);
    return { rows: Array.from({ length: height }, (_, i) => (i === 0 ? msg : paintRow('', width, pal.base))), maxScroll: 0 };
  }

  const rows: string[] = [];
  rows.push(renderTopBar(m));

  const bodyH = height - 2;
  const sideW = m.sidebarWidth >= 14 ? Math.min(Math.round(m.sidebarWidth), Math.floor(width / 3)) : 0;
  const drawW = m.drawerWidth >= 18 ? Math.min(Math.round(m.drawerWidth), Math.floor(width / 3)) : 0;
  const chatW = Math.max(20, width - sideW - drawW);

  const sideLines = sideW > 0 ? renderSidebar(m, sideW, bodyH) : [];
  const drawerLines = drawW > 0 ? renderDrawer(m, drawW, bodyH) : [];
  const chatRes = renderChatColumn(m, chatW, bodyH, sideW);

  for (let y = 0; y < bodyH; y++) {
    let composed = '';
    if (sideW > 0) {
      composed += sideLines[y] ?? padCell('', sideW, pal.island);
    }
    composed += chatRes.lines[y] ?? padCell('', chatW, pal.island);
    if (drawW > 0) {
      composed += drawerLines[y] ?? padCell('', drawW, pal.island);
    }
    rows.push(composed);
  }

  rows.push(renderStatusBar(m));

  if (m.toast) {
    overlayToast(rows, m);
  }
  if (m.overlay) {
    overlayModal(rows, m);
  }

  return {
    rows,
    maxScroll: chatRes.maxScroll,
    cursor: m.overlay ? undefined : chatRes.cursor,
  };
}

function renderTopBar(m: NodeTuiRenderModel): string {
  const pal = m.palette;
  const phase = m.tick * 0.03;
  const prov = PROVIDERS[m.provider];
  const provRgb = parseHexRgb(prov.color);
  const runPart = m.running
    ? `  ${fg(pal.accent)}${BOLD}${spinnerGlyph(m.tick)} Arbeitet …${RESET}`
    : '';
  const content =
    `${fg(brandGradient(phase))}${BOLD} ◆ ${fg(brandGradient(phase + 0.14))}QUORUM${RESET}` +
    `${fg(pal.subtle)} v${m.version}  │  ${RESET}` +
    `${fg(provRgb)}● ${fg(pal.text)}${BOLD}${prov.name}${RESET}` +
    `${m.model ? `${fg(pal.muted)} · ${m.model}` : ''}` +
    `${fg(pal.accent)} [${m.mode}]${RESET}` +
    runPart;
  return paintRow(content, m.width, pal.island);
}

function renderStatusBar(m: NodeTuiRenderModel): string {
  const pal = m.palette;
  const cwdShort = truncatePlain(m.cwd, Math.max(12, Math.floor(m.width * 0.28)));
  const content =
    `${fg(pal.muted)} 📁 ${cwdShort} ${fg(pal.border)}│ ` +
    `${fg(pal.accent)}Ctrl+K${fg(pal.subtle)} Palette  ` +
    `${fg(pal.accent)}Ctrl+B${fg(pal.subtle)} Sidebar  ` +
    `${fg(pal.accent)}Ctrl+G${fg(pal.subtle)} Dateien/Git  ` +
    `${fg(pal.accent)}Ctrl+M${fg(pal.subtle)} Modell  ` +
    `${fg(pal.accent)}F1${fg(pal.subtle)} Hilfe  ` +
    `${fg(pal.accent)}Ctrl+Q${fg(pal.subtle)} Ende`;
  return paintRow(content, m.width, pal.surface);
}

function renderSidebar(m: NodeTuiRenderModel, w: number, h: number): string[] {
  const pal = m.palette;
  const focused = m.focus === 'sidebar';
  const bCol = focused ? pal.accent : pal.border;
  const innerW = Math.max(4, w - 2);
  const out: string[] = [];

  const title = ` Chats (${m.sessions.length}) `;
  out.push(
    `${bg(pal.island)}${fg(bCol)}╭─${fg(focused ? pal.accent : pal.text)}${BOLD}${truncatePlain(title, innerW - 2)}${RESET}${bg(pal.island)}${fg(bCol)}${'─'.repeat(Math.max(0, innerW - visibleLen(title) - 1))}╮${RESET}`,
  );

  const searchText = m.sidebarSearching
    ? `${fg(pal.accent)}⌕ ${fg(pal.text)}${m.sidebarQuery}▏`
    : m.sidebarQuery
      ? `${fg(pal.accent)}⌕ ${fg(pal.text)}${m.sidebarQuery}`
      : `${fg(pal.subtle)}⌕ Suchen (/) · Ctrl+N`;
  out.push(boxRow(searchText, innerW, bCol, pal.surface));
  out.push(boxRow(`${fg(pal.border)}${'─'.repeat(innerW)}`, innerW, bCol, pal.island));

  const listH = Math.max(1, h - 5);
  const start = Math.max(0, m.sidebarIndex - Math.max(0, listH - 2));

  for (let row = 0; row < listH; row++) {
    const idx = start + row;
    const sess = m.sessions[idx];
    if (!sess) {
      const hint = idx === 0 && m.sessions.length === 0 ? `${fg(pal.subtle)} Noch keine Chats` : '';
      out.push(boxRow(hint, innerW, bCol, pal.island));
      continue;
    }
    const isActive = sess.id === m.activeChatId;
    const isCursor = focused && idx === m.sidebarIndex;
    const rowBg = isCursor ? pal.elevated : isActive ? pal.surface : pal.island;
    const pColor = parseHexRgb(PROVIDERS[sess.provider]?.color ?? '#7c8cff');
    const dot = isActive && m.running ? `${fg(pal.accent)}${pulseGlyph(m.tick)}` : `${fg(pColor)}●`;
    const pin = sess.pinned ? '★ ' : '';
    const rawTitle = sess.title.trim() || 'Neuer Chat';
    const label = truncatePlain(`${pin}${rawTitle}`, innerW - 4);
    const bar = isActive ? `${fg(pal.accent)}▌` : ' ';
    const line = `${bar}${dot} ${fg(isActive || isCursor ? pal.text : pal.muted)}${isActive ? BOLD : ''}${label}`;
    out.push(boxRow(line, innerW, bCol, rowBg));
  }

  out.push(boxRow(`${fg(pal.accent)}Enter${fg(pal.subtle)}:Öffnen ${fg(pal.accent)}p${fg(pal.subtle)}:Pin`, innerW, bCol, pal.island));
  out.push(`${bg(pal.island)}${fg(bCol)}╰${'─'.repeat(innerW)}╯${RESET}`);
  return out;
}

function renderDrawer(m: NodeTuiRenderModel, w: number, h: number): string[] {
  const pal = m.palette;
  const focused = m.focus === 'drawer';
  const bCol = focused ? pal.accent : pal.border;
  const innerW = Math.max(6, w - 2);
  const out: string[] = [];

  const tabBar =
    (m.drawerTab === 'files'
      ? `${bg(pal.accent)}${fg(pal.accentFg)}${BOLD} 1:Dateien ${RESET}`
      : `${bg(pal.surface)}${fg(pal.muted)} 1:Dateien ${RESET}`) +
    ' ' +
    (m.drawerTab === 'git'
      ? `${bg(pal.accent)}${fg(pal.accentFg)}${BOLD} 2:Git ${RESET}`
      : `${bg(pal.surface)}${fg(pal.muted)} 2:Git ${RESET}`);

  out.push(
    `${bg(pal.island)}${fg(bCol)}╭─${fg(focused ? pal.accent : pal.text)}${BOLD} Kontext ${RESET}${bg(pal.island)}${fg(bCol)}${'─'.repeat(Math.max(0, innerW - 10))}╮${RESET}`,
  );
  out.push(boxRow(tabBar, innerW, bCol, pal.island));
  out.push(boxRow(`${fg(pal.border)}${'─'.repeat(innerW)}`, innerW, bCol, pal.island));

  const contentH = Math.max(1, h - 4);
  const items: string[] = [];
  if (m.drawerTab === 'files') {
    for (const f of m.drawerFiles) {
      const icon = f.isDir ? `${fg(pal.accent)}▸ ` : '  ';
      items.push(`${icon}${fg(f.isDir ? pal.accent : pal.text)}${truncatePlain(f.name, innerW - 3)}`);
    }
    if (items.length === 0) {
      items.push(`${fg(pal.subtle)} Keine Dateien.`);
    }
  } else {
    if (m.drawerGit.length === 0) {
      items.push(`${fg(pal.ok)} ✓ Sauberes Arbeitsverzeichnis`);
    } else {
      for (const g of m.drawerGit.slice(0, Math.max(4, Math.floor(contentH / 2)))) {
        const col = g.status.includes('?') ? pal.accent : g.status.includes('D') ? pal.bad : pal.warn;
        items.push(`${fg(col)}${BOLD} ${g.status.trim().padEnd(2)} ${RESET}${fg(pal.text)}${truncatePlain(g.path, innerW - 5)}`);
      }
      if (m.drawerDiff.trim()) {
        items.push(`${fg(pal.border)}${'─'.repeat(innerW)}`);
        for (const dl of m.drawerDiff.split('\n').slice(0, 40)) {
          const col = dl.startsWith('+') && !dl.startsWith('+++')
            ? pal.ok
            : dl.startsWith('-') && !dl.startsWith('---')
              ? pal.bad
              : dl.startsWith('@@')
                ? pal.accent
                : pal.muted;
          items.push(`${fg(col)}${truncatePlain(dl, innerW)}`);
        }
      }
    }
  }

  for (let row = 0; row < contentH; row++) {
    out.push(boxRow(items[row] ?? '', innerW, bCol, pal.island));
  }
  out.push(`${bg(pal.island)}${fg(bCol)}╰${'─'.repeat(innerW)}╯${RESET}`);
  return out;
}

function renderChatColumn(
  m: NodeTuiRenderModel,
  w: number,
  h: number,
  xOffset: number,
): { lines: string[]; maxScroll: number; cursor?: { x: number; y: number } } {
  const pal = m.palette;
  const innerW = Math.max(10, w - 2);
  const inputLines = Math.max(1, Math.min(4, m.input.split('\n').length));
  const compH = inputLines + 2;
  const msgH = Math.max(4, h - compH);

  const chatBorder = m.running
    ? brandGradient(m.tick * 0.03)
    : m.focus === 'chat'
      ? pal.accent
      : pal.border;

  const lines: string[] = [];
  const headerTitle = ` ${truncatePlain(m.activeTitle || 'Neuer Chat', Math.max(8, innerW - 14))} `;
  lines.push(
    `${bg(pal.island)}${fg(chatBorder)}╭─${fg(pal.text)}${BOLD}${headerTitle}${RESET}${bg(pal.island)}${fg(chatBorder)}${'─'.repeat(Math.max(0, innerW - visibleLen(headerTitle) - 1))}╮${RESET}`,
  );

  const viewportH = Math.max(1, msgH - 2);
  const hasAnyContent = m.messages.length > 0 || Boolean(m.liveText) || Boolean(m.liveThinking) || m.liveTools.length > 0;
  let maxScroll = 0;

  if (!hasAnyContent) {
    const hero = buildAnimatedHero(m, innerW, viewportH);
    for (let y = 0; y < viewportH; y++) {
      lines.push(boxRow(hero[y] ?? '', innerW, chatBorder, pal.island));
    }
  } else {
    const stream = buildChatStream(m, innerW - 2);
    maxScroll = Math.max(0, stream.length - viewportH);
    const effectiveScroll = m.followBottom ? maxScroll : Math.min(m.scroll, maxScroll);
    for (let y = 0; y < viewportH; y++) {
      let rowContent = stream[effectiveScroll + y] ?? '';
      if (y === viewportH - 1 && !m.followBottom && maxScroll > 0 && innerW > 22) {
        rowContent = `${' '.repeat(Math.max(0, innerW - 16))}${bg(pal.accent)}${fg(pal.accentFg)}${BOLD} ↓ Ende (End) ${RESET}`;
      }
      lines.push(boxRow(rowContent, innerW, chatBorder, pal.island));
    }
  }
  lines.push(`${bg(pal.island)}${fg(chatBorder)}╰${'─'.repeat(innerW)}╯${RESET}`);

  // Composer box with flowing animated Run Beam during active runs!
  const compFocused = m.focus === 'composer';
  const compBorder = m.running
    ? brandGradient(m.tick * 0.04)
    : compFocused
      ? pal.accent
      : pal.border;
  const topBorder = m.running
    ? buildRunBeamBorder(innerW, m.tick, pal)
    : `${bg(pal.surface)}${fg(compBorder)}╭─${fg(pal.accent)}${BOLD} Eingabe ${RESET}${bg(pal.surface)}${fg(compBorder)}${'─'.repeat(Math.max(0, innerW - 10))}╮${RESET}`;
  lines.push(topBorder);

  const rawInputLines = m.input ? m.input.split('\n') : [''];
  const visibleInput = rawInputLines.slice(-inputLines);
  for (let i = 0; i < inputLines; i++) {
    const text = visibleInput[i] ?? '';
    const display =
      i === 0 && !m.input
        ? `${fg(pal.subtle)}Nachricht schreiben … (/ Befehle · Enter Senden · Alt+Enter Zeile)`
        : `${fg(pal.text)}${truncatePlain(text, innerW - 1)}`;
    lines.push(boxRow(` ${display}`, innerW, compBorder, pal.surface));
  }

  const tok = m.input.trim() ? Math.ceil(m.input.trim().length / 4) : 0;
  const footerText = m.running
    ? ' Esc: Stopp '
    : tok > 0
      ? ` ~${tok} tok · Enter: Senden `
      : ' / Befehle · Ctrl+M Modell · Ctrl+K Palette ';
  const fillCount = Math.max(0, innerW - visibleLen(footerText) - 1);
  lines.push(
    `${bg(pal.surface)}${fg(compBorder)}╰${'─'.repeat(fillCount)}${fg(pal.subtle)}${footerText}${fg(compBorder)}─╯${RESET}`,
  );

  // Slash autocomplete floating directly above composer
  if (m.slashSuggestions.length > 0 && msgH > 4) {
    const popRows = Math.min(6, m.slashSuggestions.length);
    const popW = Math.min(innerW - 2, 48);
    const startY = Math.max(1, msgH - popRows - 2);
    lines[startY] = boxRow(
      `${fg(pal.accent)}╭─ Vorschläge (Tab / Enter) ${'─'.repeat(Math.max(0, popW - 29))}╮`,
      innerW,
      chatBorder,
      pal.elevated,
    );
    for (let s = 0; s < popRows; s++) {
      const item = m.slashSuggestions[s];
      const active = s === m.slashIndex;
      const rowBg = active ? pal.accent : pal.elevated;
      const rowFg = active ? pal.accentFg : pal.text;
      const hintFg = active ? pal.accentFg : pal.muted;
      const rowStr = `${bg(rowBg)}${fg(rowFg)}${BOLD} ${item.cmd.padEnd(11)} ${RESET}${bg(rowBg)}${fg(hintFg)}${truncatePlain(item.hint, Math.max(6, popW - 15))}`;
      lines[startY + 1 + s] = boxRow(rowStr, innerW, pal.accent, rowBg);
    }
  }

  let cursor: { x: number; y: number } | undefined;
  if (compFocused) {
    const before = m.input.slice(0, m.cursor);
    const lineIdx = Math.min(inputLines - 1, before.split('\n').length - 1);
    const lastSeg = before.split('\n').pop() ?? '';
    cursor = {
      x: xOffset + 2 + Math.min(innerW - 2, visibleLen(lastSeg)),
      y: 1 + msgH + 1 + lineIdx,
    };
  }

  return { lines, maxScroll, cursor };
}

function buildRunBeamBorder(innerW: number, tick: number, pal: Palette): string {
  const label = ` ${spinnerGlyph(tick)} Läuft `;
  const trackW = Math.max(4, innerW - visibleLen(label) - 1);
  const head = (tick * 2) % Math.max(1, trackW);
  let beam = '';
  for (let i = 0; i < trackW; i++) {
    const dist = Math.abs(i - head);
    const col = dist === 0 ? brandGradient(tick * 0.05) : dist <= 2 ? lerpRgb(pal.accent, pal.border, dist * 0.35) : pal.border;
    beam += `${fg(col)}━`;
  }
  return `${bg(pal.surface)}${fg(pal.accent)}╭─${BOLD}${label}${RESET}${bg(pal.surface)}${beam}${fg(pal.accent)}╮${RESET}`;
}

function buildAnimatedHero(m: NodeTuiRenderModel, innerW: number, viewH: number): string[] {
  const pal = m.palette;
  const phase = m.tick * 0.025;
  const art = [
    '    ▄▄██████▄▄    ',
    '  ▄██▀▀    ▀▀██▄  ',
    ' ██▀   ▄▄▄▄   ▀██ ',
    ' ██   ██████   ██ ',
    ' ██▄   ▀▀▀▀   ▄██ ',
    '  ▀██▄▄    ▄▄██▀  ',
    '    ▀▀██████▀▀▀██ ',
  ];
  const center = (line: string): string => {
    const pad = Math.max(0, Math.floor((innerW - visibleLen(line)) / 2));
    return `${' '.repeat(pad)}${line}`;
  };

  const out: string[] = [];
  const topPad = Math.max(0, Math.floor((viewH - 13) / 2));
  for (let i = 0; i < topPad; i++) {
    out.push('');
  }
  art.forEach((row, idx) => {
    out.push(center(`${fg(brandGradient(phase + idx * 0.08))}${BOLD}${row}${RESET}`));
  });
  out.push('');
  const word = 'Q U O R U M   T U I';
  let shimmer = '';
  for (let i = 0; i < word.length; i++) {
    shimmer += `${fg(brandGradient(phase + i * 0.04))}${BOLD}${word[i]}`;
  }
  out.push(center(`${shimmer}${RESET}`));
  out.push(center(`${fg(pal.muted)}${PROVIDERS[m.provider].name} · ${truncatePlain(m.cwd, innerW - 20)}${RESET}`));
  out.push('');
  out.push(
    center(
      `${bg(pal.accent)}${fg(pal.accentFg)} Ctrl+K ${RESET}${fg(pal.muted)} Befehle  ` +
        `${bg(pal.elevated)}${fg(pal.text)} Ctrl+M ${RESET}${fg(pal.muted)} Modell  ` +
        `${bg(pal.elevated)}${fg(pal.text)} Ctrl+B ${RESET}${fg(pal.muted)} Chats  ` +
        `${bg(pal.elevated)}${fg(pal.text)} Ctrl+G ${RESET}${fg(pal.muted)} Git`,
    ),
  );
  return out;
}

function buildChatStream(m: NodeTuiRenderModel, width: number): string[] {
  const pal = m.palette;
  const out: string[] = [];

  for (const msg of m.messages) {
    if (out.length > 0) {
      out.push('');
    }
    if (msg.role === 'user') {
      out.push(`  ${fg(pal.accent)}${BOLD}▸ Du${RESET}`);
      for (const blk of msg.blocks) {
        if (blk.kind === 'text') {
          for (const line of renderMarkdownAnsi(blk.text, width - 4, pal)) {
            out.push(`  ${fg(pal.accent)}│ ${RESET}${line}`);
          }
        }
      }
      continue;
    }
    const prov = PROVIDERS[msg.provider ?? m.provider];
    const pColor = parseHexRgb(prov.color);
    out.push(
      `  ${fg(pColor)}● ${fg(pal.text)}${BOLD}${prov.name}${RESET}${msg.model ? `${fg(pal.subtle)} · ${msg.model}${RESET}` : ''}`,
    );
    for (const blk of msg.blocks) {
      if (blk.kind === 'thinking') {
        if (m.showThinking) {
          out.push(`  ${fg(pal.subtle)}${ITALIC}╭─ Gedankengang (t zum Einklappen)${RESET}`);
          for (const tl of renderMarkdownAnsi(blk.text, width - 6, pal)) {
            out.push(`  ${fg(pal.subtle)}│ ${ITALIC}${tl}${RESET}`);
          }
        } else {
          out.push(`  ${fg(pal.subtle)}${ITALIC}◈ Gedankengang (${blk.text.length} Zeichen · t öffnen)${RESET}`);
        }
      } else if (blk.kind === 'text') {
        for (const line of renderMarkdownAnsi(blk.text, width - 3, pal)) {
          out.push(`  ${line}`);
        }
      }
    }
  }

  if (m.running || m.liveText || m.liveThinking || m.liveTools.length > 0) {
    if (out.length > 0) {
      out.push('');
    }
    const prov = PROVIDERS[m.provider];
    const pColor = parseHexRgb(prov.color);
    out.push(
      `  ${fg(pColor)}● ${fg(pal.text)}${BOLD}${prov.name}${RESET}` +
        `${m.running ? `  ${fg(pal.accent)}${spinnerGlyph(m.tick)}${RESET}` : ''}`,
    );
    if (m.liveThinking) {
      if (m.showThinking) {
        for (const tl of renderMarkdownAnsi(m.liveThinking, width - 6, pal)) {
          out.push(`  ${fg(pal.subtle)}│ ${ITALIC}${tl}${RESET}`);
        }
      } else {
        out.push(`  ${fg(pal.subtle)}${ITALIC}◈ Denkt nach (${m.liveThinking.length} Zeichen · t öffnen) …${RESET}`);
      }
    }
    for (const tool of m.liveTools) {
      const sym = !tool.done ? spinnerGlyph(m.tick) : tool.isError ? '✗' : '✓';
      const col = !tool.done ? pal.accent : tool.isError ? pal.bad : pal.ok;
      out.push(`  ${fg(col)}${sym} ${fg(pal.text)}${BOLD}${tool.name}${RESET}${fg(pal.muted)}${truncatePlain(tool.hint, width - tool.name.length - 8)}${RESET}`);
    }
    if (m.liveText) {
      for (const line of renderMarkdownAnsi(m.liveText, width - 3, pal)) {
        out.push(`  ${line}`);
      }
    }
  }

  return out;
}

function overlayToast(rows: string[], m: NodeTuiRenderModel): void {
  if (!m.toast) {
    return;
  }
  const pal = m.palette;
  const col = m.toast.tone === 'ok' ? pal.ok : m.toast.tone === 'warn' ? pal.warn : m.toast.tone === 'bad' ? pal.bad : pal.accent;
  const label = ` ${m.toast.text} `;
  const boxW = Math.min(m.width - 4, visibleLen(label) + 4);
  const startX = Math.max(1, m.width - boxW - 1);
  if (rows.length > 3) {
    rows[2] = spliceLine(rows[2], startX, `${bg(pal.elevated)}${fg(col)}╭${'─'.repeat(boxW - 2)}╮${RESET}`);
    rows[3] = spliceLine(rows[3], startX, `${bg(pal.elevated)}${fg(col)}│${padCell(label, boxW - 2, pal.elevated)}${bg(pal.elevated)}${fg(col)}│${RESET}`);
  }
  if (rows.length > 4) {
    rows[4] = spliceLine(rows[4], startX, `${bg(pal.elevated)}${fg(col)}╰${'─'.repeat(boxW - 2)}╯${RESET}`);
  }
}

function overlayModal(rows: string[], m: NodeTuiRenderModel): void {
  if (!m.overlay) {
    return;
  }
  const pal = m.palette;
  const modalW = Math.min(72, m.width - 6);
  const innerW = Math.max(20, modalW - 2);
  let title = '';
  const body: string[] = [];

  if (m.overlay.kind === 'help') {
    title = ' Quorum TUI — Tastenkürzel (Esc) ';
    const pairs: Array<[string, string]> = [
      ['Ctrl+K', 'Befehlspalette & Chat-Schnellwechsel'],
      ['Ctrl+M / F2', 'Anbieter, Modell & Berechtigungsmodus'],
      ['Ctrl+B', 'Chats-Seitenleiste ein-/ausblenden'],
      ['Ctrl+G', 'Dateien & Git-Diff Seitenpanel'],
      ['Ctrl+N', 'Neuer Chat'],
      ['Tab / Shift+Tab', 'Fokus zwischen Panels wechseln'],
      ['PgUp / PgDn / Maus', 'Chat scrollen (End = nach unten)'],
      ['t (im Chat)', 'Gedankengänge auf-/zuklappen'],
      ['Esc', 'Menü schließen oder Lauf stoppen'],
      ['Ctrl+Q / Ctrl+D', 'Beenden'],
    ];
    for (const [k, d] of pairs) {
      body.push(`${fg(pal.accent)}${BOLD} ${k.padEnd(18)}${RESET}${fg(pal.text)} ${d}`);
    }
  } else if (m.overlay.kind === 'palette') {
    const selectedIdx = m.overlay.selected;
    title = ' ⌘ Befehlspalette (↑/↓ · Enter · Esc) ';
    body.push(`${fg(pal.accent)} ⌕ ${fg(pal.text)}${m.overlay.query || `${fg(pal.subtle)}Suchen …`}▏`);
    body.push(`${fg(pal.border)}${'─'.repeat(innerW)}`);
    const start = Math.max(0, selectedIdx - 8);
    m.paletteItems.slice(start, start + 10).forEach((item, idx) => {
      const active = start + idx === selectedIdx;
      const rBg = active ? pal.accent : pal.elevated;
      const rFg = active ? pal.accentFg : pal.text;
      const sFg = active ? pal.accentFg : pal.muted;
      body.push(
        padCell(
          `${fg(sFg)} ${item.group.padEnd(8)} ${fg(rFg)}${active ? BOLD : ''}${truncatePlain(item.label, innerW - 22)} ${fg(sFg)}${item.shortcut}`,
          innerW,
          rBg,
        ),
      );
    });
  } else if (m.overlay.kind === 'picker') {
    const activeSection = m.overlay.section;
    const selectedIdx = m.overlay.selected;
    title = ' Modell, Anbieter & Modus (Tab: Bereich · Enter · Esc) ';
    const tabs = ['1:Anbieter', '2:Modelle', '3:Modus']
      .map((label, idx) =>
        idx === activeSection
          ? `${bg(pal.accent)}${fg(pal.accentFg)}${BOLD} ${label} ${RESET}`
          : `${bg(pal.surface)}${fg(pal.muted)} ${label} ${RESET}`,
      )
      .join(' ');
    body.push(` ${tabs}`);
    body.push(`${fg(pal.border)}${'─'.repeat(innerW)}`);
    const start = Math.max(0, selectedIdx - 8);
    m.pickerItems.slice(start, start + 10).forEach((item, idx) => {
      const active = start + idx === selectedIdx;
      const rBg = active ? pal.accent : pal.elevated;
      const rFg = active ? pal.accentFg : pal.text;
      const sFg = active ? pal.accentFg : pal.muted;
      const dot = item.colorHex ? `${fg(active ? pal.accentFg : parseHexRgb(item.colorHex))}● ` : '  ';
      body.push(
        padCell(
          ` ${dot}${fg(rFg)}${active ? BOLD : ''}${truncatePlain(item.label, 28)} ${fg(sFg)}${truncatePlain(item.sub, innerW - 34)}`,
          innerW,
          rBg,
        ),
      );
    });
  }

  const modalH = Math.min(m.height - 4, body.length + 2);
  const startY = Math.max(1, Math.floor((m.height - modalH) / 2));
  const startX = Math.max(1, Math.floor((m.width - modalW) / 2));

  rows[startY] = spliceLine(
    rows[startY],
    startX,
    `${bg(pal.elevated)}${fg(pal.accent)}╭─${BOLD}${truncatePlain(title, innerW - 2)}${RESET}${bg(pal.elevated)}${fg(pal.accent)}${'─'.repeat(Math.max(0, innerW - visibleLen(title) - 1))}╮${RESET}`,
  );
  for (let i = 0; i < modalH - 2; i++) {
    rows[startY + 1 + i] = spliceLine(
      rows[startY + 1 + i],
      startX,
      boxRow(body[i] ?? '', innerW, pal.accent, pal.elevated),
    );
  }
  rows[startY + modalH - 1] = spliceLine(
    rows[startY + modalH - 1],
    startX,
    `${bg(pal.elevated)}${fg(pal.accent)}╰${'─'.repeat(innerW)}╯${RESET}`,
  );
}

function boxRow(content: string, innerW: number, borderCol: { r: number; g: number; b: number }, fillBg: { r: number; g: number; b: number }): string {
  return `${bg(fillBg)}${fg(borderCol)}│${padCell(content, innerW, fillBg)}${bg(fillBg)}${fg(borderCol)}│${RESET}`;
}

function spliceLine(baseRow: string, startCol: number, overlay: string): string {
  // Position overlay with ANSI horizontal cursor jump so underlying styled columns remain intact without rebuilding cells.
  return `${baseRow}\x1b[${startCol + 1}G${overlay}`;
}
