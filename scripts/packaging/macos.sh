#!/usr/bin/env bash
set -euo pipefail

# Builds native macOS release packages matching Quorum beta.2 naming:
#   release/Quorum-<RELEASE_TAG>-mac-arm64.dmg
#   release/Quorum-<RELEASE_TAG>-mac-arm64.zip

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

for req in "$GPUI_BIN" "$CLI_BIN" dist-service/quorum-service.mjs dist-electron/chat-worker.js \
  native/bin/quorum-chat-host native/bin/quorum-3d-engine native/bin/quorum-updater build/icon.icns; do
  if [[ ! -f "$req" ]]; then
    echo "Missing required build artifact: $req" >&2
    exit 1
  fi
done

mkdir -p release
WORK_DIR="$(mktemp -d "${RUNNER_TEMP:-/tmp}/quorum-macos.XXXXXX")"
trap 'rm -rf "$WORK_DIR"' EXIT

APP_BUNDLE="$WORK_DIR/Quorum.app"
CONTENTS="$APP_BUNDLE/Contents"
MACOS_DIR="$CONTENTS/MacOS"
RES_DIR="$CONTENTS/Resources"

mkdir -p "$MACOS_DIR" "$RES_DIR/dist-service" "$RES_DIR/dist-electron" "$RES_DIR/native/bin" "$RES_DIR/python"

cp "$GPUI_BIN" "$MACOS_DIR/quorum"
cp "$CLI_BIN" "$MACOS_DIR/quorum-cli"
chmod 0755 "$MACOS_DIR/quorum" "$MACOS_DIR/quorum-cli"

cp build/icon.icns "$RES_DIR/icon.icns"
printf '{"name":"quorum","version":"%s"}\n' "$VERSION_CLEAN" > "$RES_DIR/package.json"
cp dist-service/quorum-service.mjs "$RES_DIR/dist-service/"
cp dist-electron/chat-worker.js "$RES_DIR/dist-electron/"
cp native/bin/quorum-chat-host native/bin/quorum-3d-engine native/bin/quorum-updater "$RES_DIR/native/bin/"
chmod 0755 "$RES_DIR/native/bin/quorum-chat-host" "$RES_DIR/native/bin/quorum-3d-engine" "$RES_DIR/native/bin/quorum-updater"
cp python/*.py python/requirements.txt "$RES_DIR/python/"

# Bundle Node 24 runtime so Finder-launched .app never depends on shell PATH.
NODE_BIN="$(command -v node || true)"
if [[ -n "$NODE_BIN" && -f "$NODE_BIN" ]]; then
  cp "$(realpath "$NODE_BIN" 2>/dev/null || readlink -f "$NODE_BIN" 2>/dev/null || echo "$NODE_BIN")" "$RES_DIR/native/bin/node"
  chmod 0755 "$RES_DIR/native/bin/node"
fi

cat > "$CONTENTS/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>en</string>
  <key>CFBundleDisplayName</key>
  <string>Quorum</string>
  <key>CFBundleExecutable</key>
  <string>quorum</string>
  <key>CFBundleIconFile</key>
  <string>icon.icns</string>
  <key>CFBundleIdentifier</key>
  <string>de.eztxm.quorum</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>Quorum</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>${VERSION_CLEAN}</string>
  <key>CFBundleVersion</key>
  <string>${VERSION_CLEAN}</string>
  <key>LSMinimumSystemVersion</key>
  <string>13.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>NSSupportsAutomaticGraphicsSwitching</key>
  <true/>
</dict>
</plist>
PLIST

# Ad-hoc sign so Apple Silicon accepts the native bundle out of the box.
codesign --force --deep --sign - "$APP_BUNDLE"

ZIP_OUT="$ROOT_DIR/release/Quorum-${RELEASE_TAG}-mac-arm64.zip"
DMG_OUT="$ROOT_DIR/release/Quorum-${RELEASE_TAG}-mac-arm64.dmg"
DMG_STAGE="$WORK_DIR/dmg-stage"

# Build ZIP and DMG concurrently.
(
  rm -f "$ZIP_OUT"
  ditto -c -k --keepParent "$APP_BUNDLE" "$ZIP_OUT"
  echo "==> Created $ZIP_OUT"
) &
zip_pid=$!

(
  mkdir -p "$DMG_STAGE"
  cp -R "$APP_BUNDLE" "$DMG_STAGE/"
  ln -s /Applications "$DMG_STAGE/Applications"
  rm -f "$DMG_OUT"
  hdiutil create -volname "Quorum" -srcfolder "$DMG_STAGE" -ov -format UDZO "$DMG_OUT"
  echo "==> Created $DMG_OUT"
) &
dmg_pid=$!

status=0
wait "$zip_pid" || status=$?
wait "$dmg_pid" || status=$?
exit "$status"
