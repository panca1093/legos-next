#!/bin/sh
# The checks of this repo, the same on your computer and on GitHub.
# Usage: scripts/check.sh          server and web together
#        scripts/check.sh server|web
#        scripts/check.sh app      trial build of the app for this system, thrown away afterwards
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"

packages() {
  [ "$1/node_modules/.package-lock.json" -nt "$1/package-lock.json" ] || npm ci --prefix "$1"
}

server() {
  cd daemon
  cargo fmt --check
  cargo clippy --locked --all-targets -- -D warnings
  scripts/build-fakeengine.sh
  cargo test --locked
}

web() {
  node --test scripts/ci.test.mjs
  packages web
  npm --prefix web run lint
  npm --prefix web run api:lint
  npm --prefix web run build
  packages prototype
  npm --prefix prototype run lint
}

app() {
  case "$(uname -s)-$(uname -m)" in
    Darwin-arm64) app_mac ;;
    Linux-*) app_linux ;;
    *) echo "trial app build: skipped, there is none for this system" ;;
  esac
}

app_linux() {
  sidecar=src-tauri/binaries/studio-$(rustc -vV | sed -n 's/^host: //p')
  trap 'rm -f "$sidecar"' EXIT
  packages web
  cargo build --locked --manifest-path daemon/Cargo.toml
  mkdir -p src-tauri/binaries
  cp "${CARGO_TARGET_DIR:-$ROOT/daemon/target}/debug/studio" "$sidecar"
  npm --prefix web run tauri -- build --debug --no-bundle
  echo "trial app build: compiles on Linux; the Mac app is not checked"
}

app_mac() {
  version=$(node -p 'require("./src-tauri/tauri.conf.json").version')
  target=${CARGO_TARGET_DIR:-$ROOT/src-tauri/target}
  bundle="$target/debug/bundle/macos/Legos Studio.app"
  sidecar=src-tauri/binaries/studio-aarch64-apple-darwin
  out=$(mktemp -d)
  [ ! -e "$sidecar" ] || cp "$sidecar" "$out/sidecar"
  trap 'rm -rf "$bundle" "$sidecar"; [ ! -e "$out/sidecar" ] || mv "$out/sidecar" "$sidecar"; rm -rf "$out"' EXIT
  packages web
  cargo build --locked --manifest-path daemon/Cargo.toml
  STUDIO_BIN="${CARGO_TARGET_DIR:-$ROOT/daemon/target}/debug/studio" LEGOS_APP_DEBUG=1 LEGOS_APP_OUT="$out" scripts/build-app.sh
  hdiutil verify -quiet "$out/legos-studio-aarch64-apple-darwin.dmg"
  inside=$(HOME="$out" "$bundle/Contents/MacOS/studio" version)
  case "$inside" in *"$version"*) ;; *) echo "the app is $version, but the server inside says: $inside" >&2; exit 1 ;; esac
  echo "trial app build $version: ok, removed again"
}

case "${1:-all}" in
  server) server ;;
  web) web ;;
  app) app ;;
  all)
    log=$(mktemp)
    trap 'rm -f "$log"' EXIT
    "$0" server >"$log" 2>&1 &
    server=$!
    failed=
    "$0" web || failed="web"
    wait "$server" || failed="$failed server"
    cat "$log"
    [ -z "$failed" ] || { echo "failed: $failed" >&2; exit 1; }
    echo "server and web: ok"
    ;;
  *) echo "usage: scripts/check.sh [server|web|app]" >&2; exit 2 ;;
esac
