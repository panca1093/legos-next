#!/bin/sh
# Builds daemon-go/testdata/fakeengine into daemon/target/fakeengine via a go build overlay (daemon-go/ stays untouched).
set -e
HERE=$(cd "$(dirname "$0")/.." && pwd)
D="$HERE/../daemon-go"
mkdir -p "$HERE/target"
cat > "$HERE/target/fake_main.go" <<'GO'
package main

import "factory/testdata/fakeengine"

func main() { fakeengine.Run() }
GO
printf '{"Replace":{"%s/cmd/fakeengine/main.go":"%s/target/fake_main.go"}}' "$D" "$HERE" > "$HERE/target/overlay.json"
cd "$D"
env -u GOROOT go build -overlay "$HERE/target/overlay.json" -o "$HERE/target/fakeengine" ./cmd/fakeengine
