#!/bin/sh
# Builds "Legos Studio.app" (Apple Silicon) with the studio daemon as sidecar, then dist/legos-studio-aarch64-apple-darwin.{dmg,app.tar.gz} and their .sha256, plus the tarball's updater .sig when TAURI_SIGNING_PRIVATE_KEY is set. STUDIO_BIN overrides the daemon binary path; LEGOS_CODESIGN_IDENTITY signs with a keychain identity instead of ad-hoc. LEGOS_APP_DEBUG=1 makes a faster debug build; LEGOS_APP_OUT replaces dist/.
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
T=aarch64-apple-darwin
APP_NAME="Legos Studio.app"
[ "$(uname -s)" = Darwin ] && [ "$(uname -m)" = arm64 ] || { echo "build-app.sh needs macOS on Apple Silicon" >&2; exit 1; }

[ -f "$ROOT/web/dist/index.html" ] || (cd "$ROOT/web" && npm ci && npm run build)

BIN=${STUDIO_BIN:-$ROOT/server/target/release/studio}
[ -f "$BIN" ] || (cd "$ROOT/server" && cargo build --release --locked)
[ -f "$BIN" ] || { echo "missing binary: $BIN" >&2; exit 1; }
mkdir -p "$ROOT/src-tauri/binaries"
cp "$BIN" "$ROOT/src-tauri/binaries/studio-$T"
chmod 755 "$ROOT/src-tauri/binaries/studio-$T"
HOST=$(dirname "$BIN")/legos-host
[ -f "$HOST" ] || { echo "missing binary: $HOST" >&2; exit 1; }

(cd "$ROOT/web" && npm run tauri -- build ${LEGOS_APP_DEBUG:+--debug} --bundles app)
PROFILE=${LEGOS_APP_DEBUG:+debug}
APP=${CARGO_TARGET_DIR:-$ROOT/src-tauri/target}/${PROFILE:-release}/bundle/macos/$APP_NAME
[ -d "$APP" ] || { echo "missing bundle: $APP" >&2; exit 1; }
# The terminal host is a bundle of its own with the identifier of the app: a copy of it keeps the folder permissions.
HELPER="$APP/Contents/Helpers/Legos Host.app/Contents"
mkdir -p "$HELPER/MacOS"
cp "$HOST" "$HELPER/MacOS/legos-host"
chmod 755 "$HELPER/MacOS/legos-host"
cat > "$HELPER/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
  <key>CFBundleIdentifier</key><string>$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$APP/Contents/Info.plist")</string>
  <key>CFBundleName</key><string>Legos Studio</string>
  <key>CFBundleExecutable</key><string>legos-host</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>LSUIElement</key><true/>
</dict></plist>
PLIST
# An ad-hoc signature changes with every build, so macOS asks for folder access again; a fixed identity keeps the grant.
codesign --force --deep --sign "${LEGOS_CODESIGN_IDENTITY:--}" "$APP"
codesign --verify --deep --strict "$APP"

OUT=${LEGOS_APP_OUT:-$ROOT/dist}
mkdir -p "$OUT"
DMG=legos-studio-$T.dmg
TAR=legos-studio-$T.app.tar.gz
STAGE=$(mktemp -d)
trap 'rm -rf "$STAGE"' EXIT
ditto "$APP" "$STAGE/$APP_NAME"
ln -s /Applications "$STAGE/Applications"
rm -f "$OUT/$DMG"
hdiutil create -volname "Legos Studio" -srcfolder "$STAGE" -ov -format UDZO "$OUT/$DMG"
COPYFILE_DISABLE=1 tar -czf "$OUT/$TAR" -C "$(dirname "$APP")" "$APP_NAME"
# The in-app updater only accepts a tarball signed by the key whose public half is in tauri.conf.json.
if [ -n "${TAURI_SIGNING_PRIVATE_KEY:-}" ]; then
  (cd "$ROOT/web" && npm run tauri -- signer sign "$OUT/$TAR")
  echo "$OUT/$TAR.sig"
fi
for f in "$DMG" "$TAR"; do
  (cd "$OUT" && shasum -a 256 "$f" > "$f.sha256")
  echo "$OUT/$f"
  echo "$OUT/$f.sha256"
done
