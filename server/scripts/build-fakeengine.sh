#!/bin/sh
# Builds the scripted fake ACP engine (server/testdata/fakeengine, a standalone Go module) into server/target/fakeengine.
set -e
HERE=$(cd "$(dirname "$0")/.." && pwd)
mkdir -p "$HERE/target"
cd "$HERE/testdata/fakeengine"
env -u GOROOT go build -o "$HERE/target/fakeengine" .
