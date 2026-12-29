#!/usr/bin/env bash
# bash, because the sh of Ubuntu cannot stop or clean up everything after Ctrl-C.
# The checks of this repo, the same on your computer and on GitHub.
# Usage: scripts/check.sh          server, web and documents together
#        scripts/check.sh server|web|docs
#        scripts/check.sh journeys [name ...]   the browser journeys of web/journeys with the fake engine; needs Chrome
#        scripts/check.sh app      trial build of the app for this system, thrown away afterwards
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"

packages() {
  installed=$1/node_modules/.package-lock.json
  if [ ! "$installed" -nt "$1/package-lock.json" ] || [ ! "$installed" -nt "$1/package.json" ]; then
    npm ci --prefix "$1"
  fi
}

server() {
  cd server
  cargo fmt --check
  cargo clippy --locked --all-targets -- -D warnings
  scripts/build-fakeengine.sh
  cargo test --locked
  # After cargo: the Ctrl-C test of this script expects cargo to be the first program here.
  node ../scripts/check-layers.mjs
  sh ../scripts/install.test.sh
}

journeys() {
  packages web
  (cd server && cargo build --locked && scripts/build-fakeengine.sh)
  npm --prefix web run build
  npm --prefix web run journeys -- "$@"
  # The sample data for looking at screens still fits the server.
  verify=.agents/skills/verify-legos/scripts/verify-env.mjs
  trap 'node $verify cleanup --run-id "check-$$" >/dev/null 2>&1 || :; rm -rf "${TMPDIR:-/tmp}/legos-verify-evidence-check-$$"' EXIT
  trap 'exit 130' INT TERM
  node $verify launch --run-id "check-$$" --sample >/dev/null
  echo "sample data: ok"
}

docs() {
  node scripts/check-docs.mjs
}

web() {
  node --test scripts/ci.test.mjs scripts/check-docs.test.mjs scripts/check-layers.test.mjs scripts/copy.test.mjs scripts/repeats.test.mjs scripts/pr-text.test.mjs scripts/test-gaps.test.mjs
  packages web
  npm --prefix web test
  npm --prefix web run lint
  npm --prefix web run api:lint
  npm --prefix web run build
}

app() {
  case "$(uname -s)-$(uname -m)" in
    Darwin-arm64) app_mac ;;
    Linux-*) app_linux ;;
    *) echo "trial app build: skipped, there is none for this system" ;;
  esac
}

# Deletes what the trial build makes, and puts back a server binary that was already there.
throw_away_afterwards() {
  sidecar=$1
  bundle=$2
  out=$(mktemp -d)
  [ ! -e "$sidecar" ] || cp -p "$sidecar" "$out/sidecar"
  trap 'rm -rf "$sidecar" ${bundle:+"$bundle"}; [ ! -e "$out/sidecar" ] || mv "$out/sidecar" "$sidecar"; rm -rf "$out"' EXIT
  trap 'exit 130' INT TERM
}

app_linux() {
  throw_away_afterwards "src-tauri/binaries/studio-$(rustc -vV | sed -n 's/^host: //p')" ""
  packages web
  cargo build --locked --manifest-path server/Cargo.toml
  mkdir -p src-tauri/binaries
  cp "${CARGO_TARGET_DIR:-$ROOT/server/target}/debug/studio" "$sidecar"
  npm --prefix web run tauri -- build --debug --no-bundle
  echo "trial app build: compiles on Linux; the Mac app is not checked"
}

app_mac() {
  version=$(node -p 'require("./src-tauri/tauri.conf.json").version')
  target=${CARGO_TARGET_DIR:-$ROOT/src-tauri/target}
  bundle="$target/debug/bundle/macos/Legos Studio.app"
  throw_away_afterwards src-tauri/binaries/studio-aarch64-apple-darwin "$bundle"
  packages web
  cargo build --locked --manifest-path server/Cargo.toml
  STUDIO_BIN="${CARGO_TARGET_DIR:-$ROOT/server/target}/debug/studio" LEGOS_APP_DEBUG=1 LEGOS_APP_OUT="$out" scripts/build-app.sh
  cargo test --locked --manifest-path src-tauri/Cargo.toml
  hdiutil verify -quiet "$out/legos-studio-aarch64-apple-darwin.dmg"
  inside=$(HOME="$out" "$bundle/Contents/MacOS/studio" version)
  case "$inside" in *"$version"*) ;; *) echo "the app is $version, but the server inside says: $inside" >&2; exit 1 ;; esac
  echo "trial app build $version: ok, removed again"
}

case "${1:-all}" in
  server) server ;;
  web) web ;;
  docs) docs ;;
  journeys) shift; journeys "$@" ;;
  app) app ;;
  all)
    log=$(mktemp)
    server=
    trap 'rm -f "$log"; [ -z "$server" ] || kill -- "-$server" 2>/dev/null || kill "$server" 2>/dev/null || :' EXIT
    trap 'exit 130' INT TERM
    # set -m gives the server part its own process group, so that Ctrl-C can stop all of it.
    set -m
    "$ROOT/scripts/check.sh" server >"$log" 2>&1 &
    server=$!
    set +m
    failed=
    "$ROOT/scripts/check.sh" web || failed="web"
    "$ROOT/scripts/check.sh" docs || failed="$failed docs"
    wait "$server" || failed="$failed server"
    server=
    cat "$log"
    [ -z "$failed" ] || { echo "failed: ${failed# }" >&2; exit 1; }
    echo "documents, server and web: ok"
    ;;
  *) echo "usage: scripts/check.sh [server|web|docs|journeys|app]" >&2; exit 2 ;;
esac
