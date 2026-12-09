#!/bin/sh
# Usage: e2e/studio-start.sh [dist-dir]
# Installs the packaged release (dist/studio-<target>.tar.gz, made by daemon/scripts/package.sh) into an empty HOME with install.sh, then starts `studio` with no arguments.
set -eu

root="$(cd "$(dirname "$0")/.." && pwd)"
dist="${1:-$root/dist}"

tmp="$(mktemp -d)"
srv_pid=""
studio_pid=""
cleanup() {
  for pid in "$studio_pid" "$srv_pid"; do
    if [ -n "$pid" ]; then kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true; fi
  done
  rm -rf "$tmp"
}
trap cleanup EXIT

fail() {
  echo "FAIL $*" >&2
  [ -f "$tmp/studio.log" ] && sed 's/^/  studio: /' "$tmp/studio.log" >&2
  exit 1
}
pass() { echo "PASS $*"; }

case "$(uname -s)" in Darwin) os=apple-darwin ;; Linux) os=unknown-linux-gnu ;; *) fail "unsupported host OS" ;; esac
case "$(uname -m)" in arm64 | aarch64) arch=aarch64 ;; x86_64 | amd64) arch=x86_64 ;; *) fail "unsupported host arch" ;; esac
asset="studio-$arch-$os.tar.gz"
[ -f "$dist/$asset" ] && [ -f "$dist/$asset.sha256" ] || fail "missing $dist/$asset(.sha256); run daemon/scripts/package.sh first"

free_port() { python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1]); s.close()'; }
wait_for() {
  i=0
  until curl -fs "$1" >/dev/null 2>&1; do
    i=$((i + 1))
    [ "$i" -lt 150 ] || fail "$1 did not come up"
    sleep 0.2
  done
}

site="$tmp/site"
mkdir -p "$site/latest/download"
cp "$dist/$asset" "$site/latest/download/$asset"
cp "$dist/$asset.sha256" "$site/latest/download/SHA256SUMS"
site_port="$(free_port)"
python3 -m http.server "$site_port" --bind 127.0.0.1 --directory "$site" >"$tmp/site.log" 2>&1 &
srv_pid=$!
wait_for "http://127.0.0.1:$site_port/latest/download/SHA256SUMS"

home="$tmp/home"
mkdir -p "$home"
HOME="$home" STUDIO_PREFIX="$home/.local" STUDIO_BASE_URL="http://127.0.0.1:$site_port" sh "$root/install.sh" >"$tmp/install.log" 2>&1 || {
  cat "$tmp/install.log" >&2
  fail "install.sh failed"
}
bin="$home/.local/bin/studio"
[ -x "$bin" ] && [ -f "$home/.local/share/studio/web/index.html" ] || fail "binary or web client not installed"
case "$(HOME="$home" "$bin" --version)" in "studio "[0-9]*) ;; *) fail "unexpected --version output" ;; esac
pass "install.sh installed the real release into an empty HOME"

start() {
  HOME="$home" "$bin" --port "$port" >"$tmp/studio.log" 2>&1 &
  studio_pid=$!
  wait_for "http://127.0.0.1:$port/api/v1/health"
}
stop() {
  kill "$studio_pid" 2>/dev/null || true
  wait "$studio_pid" 2>/dev/null || true
  studio_pid=""
}

port="$(free_port)"
[ ! -e "$home/.legos" ] || fail "data dir exists before the first start"
start
grep -q 'Pairing code' "$tmp/studio.log" || fail "first start printed no pairing code"
grep -q "Studio is running at http://127.0.0.1:$port" "$tmp/studio.log" || fail "first start printed no address"
[ -f "$home/.legos/config.toml" ] && [ -f "$home/.legos/legos-rs.db" ] || fail "first start did not create a fresh data dir and database"
curl -fs "http://127.0.0.1:$port/" | grep -qi '<html' || fail "web client is not served at /"
pass "studio with no arguments creates a fresh node, prints a pairing code and serves the web client"

stop
start
grep -q 'Pairing code' "$tmp/studio.log" && fail "second start printed a pairing code again"
grep -q 'studio pair' "$tmp/studio.log" || fail "second start did not say how to pair another device"
curl -fs "http://127.0.0.1:$port/" | grep -qi '<html' || fail "web client is not served after a restart"
pass "a restart keeps the node and does not pair again"
