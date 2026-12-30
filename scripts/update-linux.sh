#!/usr/bin/env bash
# Quorum – Update-Skript für Linux (AppImage)
#
#   1. beendet die laufende App (erst sanft, dann hart)
#   2. ersetzt das installierte AppImage atomar (+ Startmenü-Eintrag sowie `quorum` & `quorum-cli` im PATH)
#   3. startet die App optional im Vordergrund (oder mit --no-run nur installieren)
#
# Aufruf:
#   scripts/update-linux.sh                  # neuestes AppImage aus ./release
#   scripts/update-linux.sh /pfad/Quorum.AppImage
#   scripts/update-linux.sh --build          # vorher Release-AppImage lokal bauen
#   scripts/update-linux.sh --no-run         # nur installieren, nicht starten
#
# Umgebungsvariable: QUORUM_DIR (Installationsordner, Standard ~/.local/share/quorum)

set -euo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
INSTALL_DIR="${QUORUM_DIR:-$HOME/.local/share/quorum}"
TARGET="$INSTALL_DIR/Quorum.AppImage"
BIN_LINK="$HOME/.local/bin/quorum"
CLI_BIN_LINK="$HOME/.local/bin/quorum-cli"
LEGACY_DIR="$HOME/.local/share/ai-hub"
OLD_BIN_LINK="$HOME/.local/bin/ai-hub"
DESKTOP_FILE="$HOME/.local/share/applications/de.eztxm.quorum.desktop"
OLD_DESKTOP_FILE="$HOME/.local/share/applications/ai-hub.desktop"

BUILD=0
RUN=1
SOURCE=""
for arg in "$@"; do
  case "$arg" in
    --build)  BUILD=1 ;;
    --no-run) RUN=0 ;;
    -h|--help) sed -n '2,15p' "${BASH_SOURCE[0]}"; exit 0 ;;
    *) SOURCE="$arg" ;;
  esac
done

say() { printf '\033[1;34m==>\033[0m %s\n' "$*"; }
die() { printf '\033[1;31mFehler:\033[0m %s\n' "$*" >&2; exit 1; }

# --- 0. Quelle bestimmen ----------------------------------------------------------------------------------------
if [[ "$BUILD" == 1 ]]; then
  say "Baue neues AppImage (release) …"
  (
    cd "$REPO"
    node scripts/build-all.mjs release --icons
    RELEASE_TAG="1.0.0-local" REQUIRE_DEB=0 bash scripts/packaging/linux.sh
  )
fi

if [[ -z "$SOURCE" ]]; then
  SOURCE="$(ls -t "$REPO"/release/*.AppImage 2>/dev/null | head -n1 || true)"
fi
[[ -n "$SOURCE" && -f "$SOURCE" ]] || die "Kein AppImage gefunden. Erst bauen (--build) oder Pfad angeben."
SOURCE_REAL="$(readlink -f -- "$SOURCE")"
say "Neue Version: $SOURCE"

# --- 1. Laufende Quorum-AppImage-Prozesse ermitteln -------------------------------------------------------------
# Scannt /proc direkt (statt pgrep -f), prüft argv[0]/argv[1] und ignoriert Zombies sowie dieses Skript.
is_pid_alive() {
  local stat_file="/proc/$1/stat"
  [[ -r "$stat_file" ]] || return 1
  local raw state
  raw="$(cat "$stat_file" 2>/dev/null || true)"
  [[ -n "$raw" ]] || return 1
  state="${raw##*) }"
  state="${state:0:1}"
  [[ "$state" != "Z" && "$state" != "X" ]]
}

find_pids() {
  local mode="${1:-all}"
  local self="$$"
  local parent="$PPID"
  local subshell="${BASHPID:-$$}"
  local proc pid argv0 argv1
  for proc in /proc/[0-9]*; do
    pid="${proc#/proc/}"
    [[ "$pid" == "$self" || "$pid" == "$parent" || "$pid" == "$subshell" ]] && continue
    is_pid_alive "$pid" || continue
    [[ -r "$proc/cmdline" ]] || continue
    argv0=""
    argv1=""
    { IFS= read -r -d '' argv0 || true; IFS= read -r -d '' argv1 || true; } < "$proc/cmdline" 2>/dev/null || continue
    [[ -n "$argv0" ]] || continue
    case "$argv0" in
      *quorum-updater*) continue ;;
    esac
    case "$mode" in
      app)
        case "$argv0" in
          *"/.mount_Quorum"*|*"/.mount_AI"*"Hub"*)
            printf '%s\n' "$pid"
            ;;
        esac
        ;;
      *)
        case "$argv0" in
          *"$TARGET"|*"/Quorum"*".AppImage"|*"/AI-Hub"*".AppImage"|*"/.mount_Quorum"*|*"/.mount_AI"*"Hub"*)
            printf '%s\n' "$pid"
            ;;
          */binfmt-bypass)
            case "$argv1" in
              *"$TARGET"|*"/Quorum"*".AppImage"|*"/AI-Hub"*".AppImage")
                printf '%s\n' "$pid"
                ;;
            esac
            ;;
        esac
        ;;
    esac
  done | sort -un
}

stop_app() {
  local app_pids all_pids
  all_pids="$(find_pids all || true)"
  [[ -z "$all_pids" ]] && return 0
  say "Beende laufende Quorum-Prozesse …"
  # Erst die App-Prozesse im FUSE-Mount sanft beenden, damit SQLite sauber flusht, bevor FUSE abgebaut wird.
  app_pids="$(find_pids app || true)"
  if [[ -n "$app_pids" ]]; then
    # shellcheck disable=SC2086
    kill -TERM $app_pids 2>/dev/null || true
    for _ in $(seq 1 20); do
      [[ -z "$(find_pids all || true)" ]] && return 0
      sleep 0.2
    done
  fi
  all_pids="$(find_pids all || true)"
  [[ -z "$all_pids" ]] && return 0
  # shellcheck disable=SC2086
  kill -TERM $all_pids 2>/dev/null || true
  for _ in $(seq 1 25); do
    [[ -z "$(find_pids all || true)" ]] && return 0
    sleep 0.2
  done
  all_pids="$(find_pids all || true)"
  [[ -z "$all_pids" ]] && return 0
  say "Prozesse reagieren nicht – erzwinge Beenden."
  # shellcheck disable=SC2086
  kill -KILL $all_pids 2>/dev/null || true
  sleep 0.5
}

# --- 2. Aktuell installiertes AppImage ermitteln (BEVOR die App beendet wird) -----------------------------------
declare -a OLD=()
add_old() {
  local p="${1:-}"
  [[ -n "$p" && -f "$p" ]] || return 0
  p="$(readlink -f -- "$p" 2>/dev/null || true)"
  [[ -n "$p" && "$p" != "$SOURCE_REAL" ]] || return 0
  local q
  if (( ${#OLD[@]} > 0 )); then
    for q in "${OLD[@]}"; do
      [[ "$q" == "$p" ]] && return 0
    done
  fi
  OLD+=("$p")
}

while IFS= read -r pid; do
  [[ -n "$pid" && -r "/proc/$pid/environ" ]] || continue
  app_env="$(tr '\0' '\n' < "/proc/$pid/environ" 2>/dev/null | sed -n 's/^APPIMAGE=//p' | head -n1 || true)"
  add_old "$app_env"
done < <(find_pids all || true)

add_old "$(readlink -f -- "$BIN_LINK" 2>/dev/null || true)"
add_old "$(readlink -f -- "$OLD_BIN_LINK" 2>/dev/null || true)"
for desk in "$HOME"/.local/share/applications/appimagekit_*Quorum*.desktop "$DESKTOP_FILE" "$OLD_DESKTOP_FILE"; do
  [[ -f "$desk" ]] || continue
  exec_path="$(sed -n 's/^Exec="\{0,1\}\([^"%]*\.AppImage\).*/\1/p' "$desk" 2>/dev/null | head -n1 || true)"
  add_old "$exec_path"
done
add_old "$TARGET"
add_old "$LEGACY_DIR/Quorum.AppImage"
add_old "$LEGACY_DIR/AI-Hub.AppImage"

stop_app

# --- 3. Atomar ersetzen & User-Bin-Links aktualisieren ----------------------------------------------------------
NEW_PATH="$TARGET"
if (( ${#OLD[@]} > 0 )); then
  NEW_PATH="${OLD[0]}"
fi
mkdir -p "$(dirname "$NEW_PATH")" "$(dirname "$BIN_LINK")" "$HOME/.local/share/applications" "$HOME/.local/share/icons/hicolor/512x512/apps"
if [[ -f "$REPO/build/icon.png" ]]; then
  cp -f -- "$REPO/build/icon.png" "$HOME/.local/share/icons/hicolor/512x512/apps/de.eztxm.quorum.png"
fi

# Eventuelle weitere veraltete Kopien aufräumen (nicht aber NEW_PATH selbst, das gleich atomar ersetzt wird).
if (( ${#OLD[@]} > 0 )); then
  for f in "${OLD[@]}"; do
    [[ -n "$f" && "$f" != "$NEW_PATH" ]] || continue
    say "Entferne veraltetes AppImage: $f"
    rm -f -- "$f" || die "Konnte $f nicht löschen."
  done
fi

say "Installiere neue Version nach: $NEW_PATH"
STAGED="${NEW_PATH}.new.$$"
cp -f -- "$SOURCE" "$STAGED"
chmod 0755 "$STAGED"
mv -f -- "$STAGED" "$NEW_PATH"
TARGET="$NEW_PATH"

if [[ ! -e "$BIN_LINK" || -L "$BIN_LINK" ]]; then
  ln -sf -- "$TARGET" "$BIN_LINK"
fi
if [[ ! -e "$CLI_BIN_LINK" || -L "$CLI_BIN_LINK" ]]; then
  ln -sf -- "$TARGET" "$CLI_BIN_LINK"
fi
rm -f -- "$OLD_BIN_LINK" "$OLD_DESKTOP_FILE" "$HOME/.local/share/applications/quorum.desktop"

# Wenn AppImageLauncher diesen Pfad bereits verwaltet, keinen doppelten Starter anlegen.
HAS_AIL_STARTER=0
for desk in "$HOME"/.local/share/applications/appimagekit_*Quorum*.desktop; do
  if [[ -f "$desk" ]] && grep -Fq -- "$TARGET" "$desk" 2>/dev/null; then
    HAS_AIL_STARTER=1
    break
  fi
done
if [[ "$HAS_AIL_STARTER" == 0 ]]; then
  cat > "$DESKTOP_FILE" <<EOF
[Desktop Entry]
Type=Application
Name=Quorum
Comment=Alle Modelle. Ein Tisch. – Claude Code, GPT Codex, Antigravity, Kimi Code, OpenCode und Ollama
Exec="$TARGET" %U
Icon=de.eztxm.quorum
Terminal=false
Categories=Development;
StartupWMClass=de.eztxm.quorum
EOF
else
  rm -f -- "$DESKTOP_FILE"
fi
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$HOME/.local/share/applications" >/dev/null 2>&1 || true
say "Installiert: $TARGET (verlinkt nach $BIN_LINK und $CLI_BIN_LINK)"

[[ "$RUN" == 1 ]] || { say "Fertig (ohne Start)."; exit 0; }

# --- 4. Starten und an das Terminal binden ----------------------------------------------------------------------
APP_PID=""
cleanup() {
  trap - EXIT HUP INT TERM
  if [[ -n "$APP_PID" ]] && kill -0 "$APP_PID" 2>/dev/null; then
    say "Beende Quorum …"
    kill -TERM -- "-$APP_PID" 2>/dev/null || kill -TERM "$APP_PID" 2>/dev/null || true
    for _ in $(seq 1 25); do kill -0 "$APP_PID" 2>/dev/null || break; sleep 0.2; done
    kill -KILL -- "-$APP_PID" 2>/dev/null || true
  fi
  stop_app
}
trap cleanup EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM

say "Starte Quorum (Schließen dieses Terminals oder Strg+C beendet die App) …"
env -u APPDIR -u APPIMAGE -u ARGV0 -u OWD -u TARGET_APPIMAGE -u REDIRECT_APPIMAGE \
  -u QUORUM_RESOURCES -u QUORUM_NODE -u QUORUM_APP_PID \
  setsid "$TARGET" &
APP_PID=$!
wait "$APP_PID" || true
