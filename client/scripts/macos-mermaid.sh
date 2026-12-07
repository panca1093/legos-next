#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."
version=v0.3.1
case "$(uname -m)" in
  arm64) target=aarch64-apple-darwin; checksum=562d0250cb8588adefe398a23e4bbdf67f242849ea8d888c38268bcc3edf3223 ;;
  x86_64) target=x86_64-apple-darwin; checksum=ad035258822b60ee6bb3c086c3c7325dafe314bfab16a3bb99d692c18fad59cd ;;
  *) echo "Unsupported architecture for the bundled Mermaid renderer" >&2; exit 1 ;;
esac
cache="$PWD/build/mermaid-renderer/$version/$target"
if [ ! -x "$cache/mmdr" ]; then
  mkdir -p "$cache"
  staging="$(mktemp -d "$cache/download.XXXXXX")"
  trap 'rm -rf "$staging"' EXIT
  curl --fail --silent --show-error --location --max-time 90 \
    "https://github.com/1jehuang/mermaid-rs-renderer/releases/download/$version/mmdr-$target.tar.gz" -o "$staging/mmdr.tar.gz"
  printf '%s  %s\n' "$checksum" "$staging/mmdr.tar.gz" | shasum -a 256 -c >&2
  tar -xOzf "$staging/mmdr.tar.gz" ./mmdr > "$staging/mmdr"
  chmod 755 "$staging/mmdr"
  mv "$staging/mmdr" "$cache/mmdr"
fi
printf '%s\n' "$cache/mmdr"
