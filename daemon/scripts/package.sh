#!/bin/sh
# Packages a built daemon plus web/dist into dist/studio-<target>.tar.gz and its .sha256. Usage: package.sh <target> [out-dir]; BIN overrides the binary path.
set -eu
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
TARGET=${1:?usage: package.sh <target> [out-dir]}
OUT=${2:-$ROOT/dist}
case "$TARGET" in
aarch64-apple-darwin | x86_64-apple-darwin | x86_64-unknown-linux-gnu | aarch64-unknown-linux-gnu) ;;
*) echo "unsupported target: $TARGET" >&2; exit 1 ;;
esac
if [ -z "${BIN:-}" ]; then
  BIN=$ROOT/daemon/target/$TARGET/release/studio
  [ -f "$BIN" ] || BIN=$ROOT/daemon/target/release/studio
fi
[ -f "$BIN" ] || { echo "missing binary: $BIN" >&2; exit 1; }
[ -f "$ROOT/web/dist/index.html" ] || { echo "missing web/dist/index.html (run npm run build in web/)" >&2; exit 1; }

NAME=studio-$TARGET.tar.gz
STAGE=$(mktemp -d)
trap 'rm -rf "$STAGE"' EXIT
cp "$BIN" "$STAGE/studio"
chmod 755 "$STAGE/studio"
cp -R "$ROOT/web/dist" "$STAGE/web"
cp "$ROOT/LICENSE" "$STAGE/LICENSE"
mkdir -p "$OUT"
tar -czf "$OUT/$NAME" -C "$STAGE" studio web LICENSE
if command -v shasum >/dev/null 2>&1; then SUM=$(shasum -a 256 "$OUT/$NAME"); else SUM=$(sha256sum "$OUT/$NAME"); fi
echo "${SUM%% *}  $NAME" > "$OUT/$NAME.sha256"
echo "$OUT/$NAME"
echo "$OUT/$NAME.sha256"
