#!/bin/sh
# Starts daemon-rs on :8000 against the Go fakeengine (build it first with scripts/build-fakeengine.sh).
cd "$(dirname "$0")/.."
mkdir -p storage run
[ -f .env ] || cp .env.example .env
echo fixture > run/probe.txt
export ENGINE_CWD="$PWD/run" ENGINE_COMMAND="${ENGINE_COMMAND:-$PWD/target/fakeengine}"
export APP_KEY="${APP_KEY:-base64:$(head -c32 /dev/urandom | base64)}"
exec "${BIN:-./target/debug/daemon-rs}"
