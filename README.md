# Quorum

Quorum is a native Rust (**GPUI**) desktop workspace for multi-provider AI chats, coding agents, workflows, 3D Studio, and Quorum Remote.

- **App ID:** `de.eztxm.quorum`
- **Author:** `ezTxmMC <contact@eztxm.de>`
- **Coding Style:** [Pureline 2.0 (Rust)](https://github.com/Myronide/pureline-style)

## Getting started

Install **Node.js 24+** and stable **Rust / Cargo**. On Linux, GPUI requires Wayland/X11, Vulkan, XKB, and fontconfig development libraries (`libwayland-dev`, `libxkbcommon-dev`, `libxkbcommon-x11-dev`, `libxcb1-dev`, `libvulkan-dev`, `libfontconfig1-dev`).

```sh
npm ci
npm run dev
```

`npm run dev` builds the Node provider service (`dist-service/quorum-service.mjs`), chat worker (`dist-electron/chat-worker.js`), and launches `native/quorum-gpui`.

## Architecture

| Component | Path | Role |
| --- | --- | --- |
| Native Desktop UI | `native/quorum-gpui` | GPUI 0.3.0 desktop application (Chat, 3D Studio, Remote, Workflows, Terminal, Usage & Limits, Settings) |
| Fullscreen Terminal CLI | `native/quorum-cli` | Standalone Rust Ratatui fullscreen animated TUI & headless remote-server CLI (zero GUI dependencies) |
| Core Library & 3D Engine | `native/quorum-core` | SQLite profile store (`quorum.sqlite`), `quorum-3d-engine`, chat job supervision, service RPC bridge |
| Chat Host Supervisor | `native/chat-host` | Durable per-chat supervisor process with event journal |
| Linux Updater | `native/updater` | Standalone Rust GUI updater (`eframe`) |
| Quorum Remote Relay | `native/quorum-relay` | WebSocket relay server for remote desktop connections |
| Quorum Remote Android | `mobile/quorum-remote` | Rust + Android client (`dev.quorum.remote`) |
| Provider & Terminal Service | `desktop/service.ts` | Node RPC service bridging CLI runners, PTYs, Git, and Remote Host |
| CLI & Node TUI | `cli/`, `bin/quorum.mjs`, `bin/quorum-cli.mjs` | Fullscreen animated Node TUI (`--tui`), one-shot runner (`-p`), plans CLI, and native `quorum-cli` launcher |

## Providers & Usage Limits

Quorum supports **Claude Code**, **GPT Codex**, **Antigravity**, **Kimi Code** (`@moonshot-ai/kimi-code`), **OpenCode**, **ACP**, **Ollama**, local GGUF runtimes, and custom OpenAI/Anthropic-compatible APIs.

- **Live Usage & Limits** are available in **Settings → Nutzung** and directly in the chat composer for **GPT Codex**, **Claude Code**, **Antigravity**, and **Kimi Code**.
- **Sandboxed provider variants** use `bubblewrap` on Linux only.

## Command line & Remote-Server TUI

```sh
# Standalone native Rust fullscreen TUI (zero GUI/Wayland/Vulkan deps)
npm run cli:dev
npm run build:cli-native
node bin/quorum-cli.mjs .                              # Fullscreen animated Quorum TUI
node bin/quorum-cli.mjs zip . --name snapshot          # Isolated .quorum sandbox ZIP export
node bin/quorum-cli.mjs goal "Fix all tests" --verify "npm test" .  # Autonomous goal loop until verified
node bin/quorum-cli.mjs --connect 192.168.1.50:4889    # Connect directly to remote Quorum host
node bin/quorum-cli.mjs --host --daemon --port 4889    # Headless Remote Host for SSH servers

# Pure Node fullscreen animated TUI & scriptable runner
npm run build:cli
node bin/quorum.mjs --tui .
node bin/quorum.mjs zip . --name snapshot
node bin/quorum.mjs goal "Fix all tests" --verify "npm test" .
node bin/quorum.mjs -P acp -m kimi -p "Explain this project" .
```

Quorum stores its profile, SQLite database, tools, and sandboxes in `~/.quorum` (automatically and non-destructively migrated from legacy `ai-hub` directories on first start). Set `QUORUM_DATA_DIR` to override the profile directory.

## Development checks

```sh
npm run lint
npm run typecheck
npm test
npm run test:integration
npm run gpui:clippy
npm run gpui:test
```

All Rust crates enforce Pureline 2.0 (`cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked`).
