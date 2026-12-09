#!/bin/sh
# Usage: e2e/app-install.sh [dist-dir]
# Installs the packaged app (dist/legos-studio-aarch64-apple-darwin.app.tar.gz, made by scripts/build-app.sh) with `install.sh --app` into a temp directory and checks the bundle. It does not open the app.
set -eu

root="$(cd "$(dirname "$0")/.." && pwd)"
dist="${1:-$root/dist}"
[ "$(uname -s)" = Darwin ] && [ "$(uname -m)" = arm64 ] || { echo "SKIP the native app is macOS Apple Silicon only"; exit 0; }
tar_name="legos-studio-aarch64-apple-darwin.app.tar.gz"
[ -f "$dist/$tar_name" ] && [ -f "$dist/$tar_name.sha256" ] || { echo "FAIL missing $dist/$tar_name(.sha256); run scripts/build-app.sh first" >&2; exit 1; }

tmp="$(mktemp -d)"
srv_pid=""
cleanup() {
  if [ -n "$srv_pid" ]; then kill "$srv_pid" 2>/dev/null || true; wait "$srv_pid" 2>/dev/null || true; fi
  rm -rf "$tmp"
}
trap cleanup EXIT
fail() { echo "FAIL $*" >&2; exit 1; }
pass() { echo "PASS $*"; }

site="$tmp/site/latest/download"
mkdir -p "$site" "$tmp/home"
cp "$dist/$tar_name" "$site/"
cp "$dist/$tar_name.sha256" "$site/SHA256SUMS"
port="$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1]); s.close()')"
python3 -m http.server "$port" --bind 127.0.0.1 --directory "$tmp/site" >"$tmp/server.log" 2>&1 &
srv_pid=$!
i=0
until curl -fs "http://127.0.0.1:$port/latest/download/SHA256SUMS" >/dev/null 2>&1; do
  i=$((i + 1)); [ "$i" -lt 50 ] || fail "test server did not start"; sleep 0.1
done

HOME="$tmp/home" STUDIO_APP_DIR="$tmp/Applications" STUDIO_NO_OPEN=1 STUDIO_BASE_URL="http://127.0.0.1:$port" sh "$root/install.sh" --app >"$tmp/install.log" 2>&1 || { cat "$tmp/install.log" >&2; fail "install.sh --app failed"; }
app="$tmp/Applications/Legos Studio.app"
[ -x "$app/Contents/MacOS/legos-studio" ] && [ -x "$app/Contents/MacOS/studio" ] || fail "app or its node sidecar is missing"
codesign --verify --deep --strict "$app" 2>"$tmp/codesign.log" || { cat "$tmp/codesign.log" >&2; fail "the installed app has a broken signature"; }
case "$("$app/Contents/MacOS/studio" --version)" in "studio "[0-9]*) ;; *) fail "the bundled node does not run" ;; esac
if xattr "$app" | grep -q com.apple.quarantine; then fail "the installed app is quarantined"; fi
pass "install.sh --app installs a signed app with a working node sidecar"
