#!/usr/bin/env bash
set -euo pipefail

# Builds native Linux release packages matching Quorum beta.2 naming:
#   release/Quorum-<RELEASE_TAG>-linux-x86_64.AppImage
#   release/Quorum-<RELEASE_TAG>-linux-amd64.deb

RELEASE_TAG="${RELEASE_TAG:?RELEASE_TAG must be set}"
VERSION_CLEAN="${RELEASE_TAG#v}"
ROOT_DIR="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$ROOT_DIR"

TARGET_DIR="${CARGO_TARGET_DIR:-native/target}"
if [[ -z "${GPUI_BIN:-}" ]]; then
  if [[ -f "$TARGET_DIR/release/quorum-gpui" ]]; then
    GPUI_BIN="$TARGET_DIR/release/quorum-gpui"
  elif [[ -f "native/quorum-gpui/target/release/quorum-gpui" ]]; then
    GPUI_BIN="native/quorum-gpui/target/release/quorum-gpui"
  else
    GPUI_BIN="$TARGET_DIR/release/quorum-gpui"
  fi
fi
CLI_BIN="${CLI_BIN:-native/bin/quorum-cli}"
REQUIRE_DEB="${REQUIRE_DEB:-1}"

for req in "$GPUI_BIN" "$CLI_BIN" dist-service/quorum-service.mjs dist-electron/chat-worker.js \
  native/bin/quorum-chat-host native/bin/quorum-3d-engine native/bin/quorum-updater build/icon.png; do
  if [[ ! -f "$req" ]]; then
    echo "Missing required build artifact: $req" >&2
    exit 1
  fi
done

mkdir -p release

# Bundle Node only when it links solely against base Linux runtime libraries (true for official nodejs.org builds).
BUNDLE_NODE_PATH=""
if [[ "${BUNDLE_NODE:-1}" == "1" ]]; then
  NODE_CANDIDATE="$(command -v node || true)"
  if [[ -n "$NODE_CANDIDATE" && -f "$NODE_CANDIDATE" ]]; then
    REAL_NODE="$(readlink -f "$NODE_CANDIDATE")"
    if ! ldd "$REAL_NODE" 2>/dev/null | grep -Eq 'lib(icu|absl|uv|simdjson|ada|brotli|cares|nghttp2|ssl|crypto|zstd|ffi)\.so'; then
      BUNDLE_NODE_PATH="$REAL_NODE"
      echo "==> Bundling portable Node runtime: $BUNDLE_NODE_PATH"
    else
      echo "==> Skipping Node bundle (distro-linked system node); runtime will use host node"
    fi
  fi
fi

populate_resources() {
  local dest="$1"
  mkdir -p "$dest/dist-service" "$dest/dist-electron" "$dest/native/bin" "$dest/python"
  printf '{"name":"quorum","version":"%s"}\n' "$VERSION_CLEAN" > "$dest/package.json"
  cp dist-service/quorum-service.mjs "$dest/dist-service/"
  cp dist-electron/chat-worker.js "$dest/dist-electron/"
  cp native/bin/quorum-chat-host native/bin/quorum-3d-engine native/bin/quorum-updater "$dest/native/bin/"
  chmod 0755 "$dest/native/bin/quorum-chat-host" "$dest/native/bin/quorum-3d-engine" "$dest/native/bin/quorum-updater"
  if [[ -n "$BUNDLE_NODE_PATH" ]]; then
    cp "$BUNDLE_NODE_PATH" "$dest/native/bin/node"
    chmod 0755 "$dest/native/bin/node"
  fi
  cp python/*.py python/requirements.txt "$dest/python/"
}

install_icons() {
  local share_dir="$1"
  for size in 16 32 48 64 128 256 512; do
    if [[ -f "build/icons/${size}x${size}.png" ]]; then
      mkdir -p "$share_dir/icons/hicolor/${size}x${size}/apps"
      cp "build/icons/${size}x${size}.png" "$share_dir/icons/hicolor/${size}x${size}/apps/de.eztxm.quorum.png"
    fi
  done
}

APPIMAGETOOL_BIN="${APPIMAGETOOL:-$(command -v appimagetool || true)}"
if [[ -z "$APPIMAGETOOL_BIN" ]]; then
  APPIMAGETOOL_BIN="${RUNNER_TEMP:-/tmp}/appimagetool-x86_64.AppImage"
  if [[ ! -x "$APPIMAGETOOL_BIN" ]]; then
    echo "==> Downloading appimagetool 1.9.1..."
    curl -fsSL --retry 3 \
      -o "$APPIMAGETOOL_BIN" \
      "https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage"
    chmod 0755 "$APPIMAGETOOL_BIN"
  fi
fi

HAS_DPKG_DEB=0
if command -v dpkg-deb >/dev/null 2>&1; then
  HAS_DPKG_DEB=1
elif [[ "$REQUIRE_DEB" == "1" ]]; then
  echo "dpkg-deb not found; cannot build .deb package" >&2
  exit 1
else
  echo "==> Skipping .deb build (dpkg-deb not installed locally)"
fi

APPDIR="$(mktemp -d "${RUNNER_TEMP:-/tmp}/quorum-appdir.XXXXXX")"
DEB_ROOT=""
if [[ "$HAS_DPKG_DEB" == "1" ]]; then
  DEB_ROOT="$(mktemp -d "${RUNNER_TEMP:-/tmp}/quorum-deb.XXXXXX")"
fi
trap 'rm -rf "$APPDIR" "${DEB_ROOT:-}"' EXIT

build_appimage() {
  mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/lib/quorum" "$APPDIR/usr/share/applications"
  cp "$GPUI_BIN" "$APPDIR/usr/bin/quorum"
  cp "$CLI_BIN" "$APPDIR/usr/bin/quorum-cli"
  chmod 0755 "$APPDIR/usr/bin/quorum" "$APPDIR/usr/bin/quorum-cli"
  populate_resources "$APPDIR/usr/lib/quorum"
  install_icons "$APPDIR/usr/share"

  cat > "$APPDIR/de.eztxm.quorum.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=Quorum
Comment=Native GPUI workspace for AI chats, workflows and 3D Studio
Exec=quorum %U
Icon=de.eztxm.quorum
Categories=Development;
StartupWMClass=de.eztxm.quorum
Terminal=false
DESKTOP
  cp "$APPDIR/de.eztxm.quorum.desktop" "$APPDIR/usr/share/applications/de.eztxm.quorum.desktop"
  cp build/icon.png "$APPDIR/de.eztxm.quorum.png"
  ln -sf de.eztxm.quorum.png "$APPDIR/.DirIcon"

  cat > "$APPDIR/AppRun" <<'APPRUN'
#!/usr/bin/env bash
set -euo pipefail
HERE="$(dirname "$(readlink -f "$0")")"
export QUORUM_RESOURCES="$HERE/usr/lib/quorum"
if [[ -x "$HERE/usr/lib/quorum/native/bin/node" ]]; then
  export QUORUM_NODE="$HERE/usr/lib/quorum/native/bin/node"
fi
INVOKED="$(basename "${ARGV0:-$0}")"
if [[ "$INVOKED" == "quorum-cli" ]]; then
  exec "$HERE/usr/bin/quorum-cli" "$@"
fi
if [[ "${1:-}" == "--cli" ]]; then
  shift
  exec "$HERE/usr/bin/quorum-cli" "$@"
fi
exec "$HERE/usr/bin/quorum" "$@"
APPRUN
  chmod 0755 "$APPDIR/AppRun"

  local appimage_out="$ROOT_DIR/release/Quorum-${RELEASE_TAG}-linux-x86_64.AppImage"
  rm -f "$appimage_out"
  ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "$APPIMAGETOOL_BIN" --no-appstream "$APPDIR" "$appimage_out"
  chmod 0755 "$appimage_out"
  echo "==> Created $appimage_out"
}

build_deb() {
  mkdir -p "$DEB_ROOT/DEBIAN" "$DEB_ROOT/opt/Quorum" "$DEB_ROOT/usr/bin" "$DEB_ROOT/usr/share/applications"

  cp "$GPUI_BIN" "$DEB_ROOT/opt/Quorum/quorum"
  cp "$CLI_BIN" "$DEB_ROOT/opt/Quorum/quorum-cli"
  chmod 0755 "$DEB_ROOT/opt/Quorum/quorum" "$DEB_ROOT/opt/Quorum/quorum-cli"
  populate_resources "$DEB_ROOT/opt/Quorum"
  install_icons "$DEB_ROOT/usr/share"

  ln -sf /opt/Quorum/quorum "$DEB_ROOT/usr/bin/quorum"
  ln -sf /opt/Quorum/quorum-cli "$DEB_ROOT/usr/bin/quorum-cli"

  cat > "$DEB_ROOT/usr/share/applications/de.eztxm.quorum.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=Quorum
Comment=Native GPUI workspace for AI chats, workflows and 3D Studio
Exec=/usr/bin/quorum %U
Icon=de.eztxm.quorum
Categories=Development;
StartupWMClass=de.eztxm.quorum
Terminal=false
DESKTOP

  local installed_kb deb_version deb_out
  installed_kb="$(du -sk "$DEB_ROOT/opt" "$DEB_ROOT/usr" | awk '{sum+=$1} END {print sum}')"
  deb_version="$(printf '%s' "$VERSION_CLEAN" | sed -E 's/[^0-9A-Za-z.+~-]/./g')"
  cat > "$DEB_ROOT/DEBIAN/control" <<CONTROL
Package: quorum
Version: ${deb_version}
Section: devel
Priority: optional
Architecture: amd64
Maintainer: ezTxmMC <contact@eztxm.de>
Installed-Size: ${installed_kb}
Depends: libxcb1, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, libfontconfig1, libvulkan1 | libgl1
Homepage: https://github.com/ezTxmMC/quorum
Description: Native GPUI workspace for AI chats, workflows and 3D Studio
 Quorum unifies Claude Code, Codex, Antigravity, Kimi Code, Ollama and
 local AI workflows in a fast native Rust/GPUI desktop application.
CONTROL

  cat > "$DEB_ROOT/DEBIAN/postinst" <<'POSTINST'
#!/bin/sh
set -e
if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database -q /usr/share/applications || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor || true
fi
POSTINST
  cat > "$DEB_ROOT/DEBIAN/postrm" <<'POSTRM'
#!/bin/sh
set -e
if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database -q /usr/share/applications || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor || true
fi
POSTRM
  chmod 0755 "$DEB_ROOT/DEBIAN/postinst" "$DEB_ROOT/DEBIAN/postrm"

  local -a comp_args=(-Zgzip -z6)
  if dpkg-deb --help 2>&1 | grep -qw zstd; then
    comp_args=(-Zzstd -z3)
  fi

  deb_out="$ROOT_DIR/release/Quorum-${RELEASE_TAG}-linux-amd64.deb"
  rm -f "$deb_out"
  dpkg-deb --root-owner-group "${comp_args[@]}" --build "$DEB_ROOT" "$deb_out"
  echo "==> Created $deb_out"
}

# Build AppImage and .deb concurrently.
build_appimage &
appimage_pid=$!

deb_pid=""
if [[ "$HAS_DPKG_DEB" == "1" ]]; then
  build_deb &
  deb_pid=$!
fi

status=0
wait "$appimage_pid" || status=$?
if [[ -n "$deb_pid" ]]; then
  wait "$deb_pid" || status=$?
fi
exit "$status"
