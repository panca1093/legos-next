#!/bin/sh
set -eu

usage() {
  cat <<'USAGE'
Install the Legos Studio node binary and web client, or the native macOS app.

Usage: curl -fsSL https://raw.githubusercontent.com/panca1093/legos-next/main/install.sh | sh
       sh install.sh [--app] [--help]

  --app            install the native app "Legos Studio.app" (macOS Apple Silicon
                   only) instead of the CLI, and open it; the app bundles its own
                   studio node. Same as STUDIO_APP=1.

Environment:
  STUDIO_VERSION   release tag to install, e.g. v0.1.0 (default: latest)
  STUDIO_PREFIX    install prefix (default: $HOME/.local)
                   binary: <prefix>/bin/studio, web client: <prefix>/share/studio/web
  STUDIO_BASE_URL  releases URL (default: https://github.com/panca1093/legos-next/releases)
  STUDIO_APP_DIR   with --app, where to put Legos Studio.app (default: /Applications,
                   or $HOME/Applications when that is not writable)
  STUDIO_NO_OPEN   with --app, set to 1 to skip opening the app after installing
USAGE
}

die() {
  echo "error: $*" >&2
  exit 1
}

install_app() {
  name="Legos Studio.app"
  [ -d "$tmp/x/$name/Contents/MacOS" ] || die "archive has no $name/Contents/MacOS"

  if [ -n "${STUDIO_APP_DIR-}" ]; then
    dest="$STUDIO_APP_DIR"
  elif [ -w /Applications ]; then
    dest=/Applications
  else
    dest="$HOME/Applications"
  fi
  mkdir -p "$dest"

  if [ -e "$dest/$name" ] && pgrep -f "$dest/$name/Contents/MacOS" >/dev/null 2>&1; then
    die "Legos Studio or its server is running; quit it, with Quit and Stop Background Work if its menu has that, and run the installer again"
  fi

  echo "==> Installing to $dest"
  rm -rf "$dest/$name.new" "$dest/$name.old"
  cp -R "$tmp/x/$name" "$dest/$name.new"
  xattr -dr com.apple.quarantine "$dest/$name.new" 2>/dev/null || true
  [ -e "$dest/$name" ] && mv "$dest/$name" "$dest/$name.old"
  mv "$dest/$name.new" "$dest/$name"
  rm -rf "$dest/$name.old"

  echo "==> Installed $dest/$name"
  [ "${STUDIO_NO_OPEN-}" = 1 ] || open "$dest/$name"
}

main() {
  app="${STUDIO_APP-}"
  for arg in "$@"; do
    case "$arg" in
      -h | --help) usage; exit 0 ;;
      --app) app=1 ;;
      *) usage >&2; exit 2 ;;
    esac
  done

  version="${STUDIO_VERSION-}"
  prefix="${STUDIO_PREFIX:-$HOME/.local}"
  base="${STUDIO_BASE_URL:-https://github.com/panca1093/legos-next/releases}"

  case "$version" in
    "") ;;
    v[0-9]*)
      case "$version" in
        *[!0-9A-Za-z.+-]*) die "invalid STUDIO_VERSION '$version' (expected a tag like v0.1.0)" ;;
      esac ;;
    *) die "invalid STUDIO_VERSION '$version' (expected a tag like v0.1.0)" ;;
  esac

  case "$(uname -s)" in
    Darwin) os=apple-darwin ;;
    Linux) os=unknown-linux-gnu ;;
    *) die "unsupported OS '$(uname -s)': only macOS and Linux are supported" ;;
  esac
  case "$(uname -m)" in
    arm64 | aarch64) arch=aarch64 ;;
    x86_64 | amd64) arch=x86_64 ;;
    *) die "unsupported architecture '$(uname -m)': only arm64/aarch64 and x86_64 are supported (macOS and Linux)" ;;
  esac
  [ "$app" != 1 ] || [ "$os" = apple-darwin ] || die "the native app is macOS Apple Silicon only"
  if [ "$os" = unknown-linux-gnu ]; then
    glibc="$(getconf GNU_LIBC_VERSION 2>/dev/null | awk '{print $2}')"
    [ -n "$glibc" ] || die "the Linux build needs glibc (musl, as on Alpine, is not supported)"
    gmajor="${glibc%%.*}"
    gminor="${glibc#*.}"
    gminor="${gminor%%.*}"
    if [ "$gmajor" -lt 2 ] || { [ "$gmajor" -eq 2 ] && [ "$gminor" -lt 39 ]; }; then
      die "the Linux build needs glibc 2.39 or newer (Ubuntu 24.04+, Debian 13+, Fedora 40+); this system has $glibc"
    fi
  fi
  if [ "$os" = apple-darwin ]; then
    [ "$(sysctl -n hw.optional.arm64 2>/dev/null || true)" = 1 ] && arch=aarch64
    [ "$arch" = aarch64 ] || die "Intel Macs are not supported: the macOS build is Apple Silicon only"
  fi
  target="$arch-$os"
  asset="studio-$target.tar.gz"
  [ "$app" != 1 ] || asset="legos-studio-$target.app.tar.gz"

  if [ -z "$version" ]; then
    url_dir="$base/latest/download"
  else
    url_dir="$base/download/$version"
  fi

  if command -v curl >/dev/null 2>&1; then
    fetch() { curl -fsSL -o "$2" "$1"; }
  elif command -v wget >/dev/null 2>&1; then
    fetch() { wget -qO- "$1" >"$2"; }
  else
    die "curl or wget is required"
  fi

  if command -v shasum >/dev/null 2>&1; then
    sha256() { shasum -a 256 "$1" | awk '{print $1}'; }
  elif command -v sha256sum >/dev/null 2>&1; then
    sha256() { sha256sum "$1" | awk '{print $1}'; }
  else
    die "shasum or sha256sum is required"
  fi

  [ "$app" != 1 ] && [ "$(id -u)" -eq 0 ] && echo "warning: running as root; the install goes under $prefix" >&2

  tmp="$(mktemp -d)"
  trap 'rm -rf "$tmp"' EXIT

  echo "==> Downloading $asset (${version:-latest})"
  fetch "$url_dir/$asset" "$tmp/$asset" || die "download failed: $url_dir/$asset"
  fetch "$url_dir/SHA256SUMS" "$tmp/SHA256SUMS" || die "download failed: $url_dir/SHA256SUMS"

  echo "==> Verifying checksum"
  want="$(awk -v f="$asset" '$2 == f {print $1; exit}' "$tmp/SHA256SUMS")"
  [ -n "$want" ] || die "no checksum for $asset in SHA256SUMS"
  got="$(sha256 "$tmp/$asset")"
  [ "$want" = "$got" ] || die "checksum mismatch for $asset (expected $want, got $got)"

  echo "==> Extracting"
  mkdir "$tmp/x"
  tar -xzf "$tmp/$asset" -C "$tmp/x"
  if [ "$app" = 1 ]; then
    install_app
    exit 0
  fi
  [ -x "$tmp/x/studio" ] || die "archive has no executable studio"
  [ -f "$tmp/x/web/index.html" ] || die "archive has no web/index.html"

  echo "==> Installing to $prefix"
  mkdir -p "$prefix/bin" "$prefix/share/studio"
  cp "$tmp/x/studio" "$prefix/bin/studio.new"
  chmod 755 "$prefix/bin/studio.new"
  [ "$(uname -s)" = Darwin ] && xattr -d com.apple.quarantine "$prefix/bin/studio.new" 2>/dev/null || true
  mv -f "$prefix/bin/studio.new" "$prefix/bin/studio"

  share="$prefix/share/studio"
  rm -rf "$share/web.new" "$share/web.old"
  cp -R "$tmp/x/web" "$share/web.new"
  [ -e "$share/web" ] && mv "$share/web" "$share/web.old"
  mv "$share/web.new" "$share/web"
  rm -rf "$share/web.old"

  installed="$("$prefix/bin/studio" --version)"
  echo "==> Installed $installed"
  echo "    binary: $prefix/bin/studio"
  echo "    web:    $share/web"

  case ":$PATH:" in
    *":$prefix/bin:"*) ;;
    *)
      echo
      echo "$prefix/bin is not on your PATH. Add it:"
      echo "  export PATH=\"$prefix/bin:\$PATH\""
      ;;
  esac
  echo
  echo "Run: studio"
}

main "$@"
