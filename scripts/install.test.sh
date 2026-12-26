#!/bin/sh
set -eu

root="$(cd "$(dirname "$0")/.." && pwd)"
installer="$root/install.sh"

tmp="$(mktemp -d)"
srv_pid=""
cleanup() {
  if [ -n "$srv_pid" ]; then kill "$srv_pid" 2>/dev/null || true; wait "$srv_pid" 2>/dev/null || true; fi
  rm -rf "$tmp"
}
trap cleanup EXIT

fail() {
  echo "FAIL $*" >&2
  exit 1
}
pass() { echo "PASS $*"; }

if [ -n "${STUDIO_TEST_TARGET-}" ]; then
  target="$STUDIO_TEST_TARGET"
else
  case "$(uname -s)" in Darwin) os=apple-darwin ;; Linux) os=unknown-linux-gnu ;; *) fail "unsupported host OS" ;; esac
  case "$(uname -m)" in arm64 | aarch64) arch=aarch64 ;; x86_64 | amd64) arch=x86_64 ;; *) fail "unsupported host arch" ;; esac
  target="$arch-$os"
fi
asset="studio-$target.tar.gz"

pkg="$tmp/pkg"
mkdir -p "$pkg/web"
printf '#!/bin/sh\necho "studio 9.9.9"\n' >"$pkg/studio"
chmod +x "$pkg/studio"
echo '<html></html>' >"$pkg/web/index.html"
echo license >"$pkg/LICENSE"

site="$tmp/site"
mkdir -p "$site/latest/download" "$site/download/v9.9.9"
tar -czf "$site/latest/download/$asset" -C "$pkg" studio web LICENSE
sum() { if command -v shasum >/dev/null 2>&1; then shasum -a 256 "$1"; else sha256sum "$1"; fi; }
(cd "$site/latest/download" && sum "$asset" | awk '{print $1 "  " $2}' >SHA256SUMS)
cp "$site/latest/download/$asset" "$site/latest/download/SHA256SUMS" "$site/download/v9.9.9/"
good_tar="$tmp/good.tar.gz"
good_sums="$tmp/good.SHA256SUMS"
cp "$site/latest/download/$asset" "$good_tar"
cp "$site/latest/download/SHA256SUMS" "$good_sums"

port="$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1]); s.close()')"
python3 -m http.server "$port" --bind 127.0.0.1 --directory "$site" >"$tmp/server.log" 2>&1 &
srv_pid=$!
i=0
until curl -fs "http://127.0.0.1:$port/latest/download/SHA256SUMS" >/dev/null 2>&1; do
  i=$((i + 1))
  [ "$i" -lt 50 ] || fail "test server did not start"
  sleep 0.1
done

home="$tmp/home"
prefix="$tmp/prefix"
mkdir -p "$home"
run_install() {
  env HOME="$home" STUDIO_PREFIX="$prefix" STUDIO_BASE_URL="http://127.0.0.1:$port" "$@" sh "$installer"
}

run_install >"$tmp/out1" 2>&1 || { cat "$tmp/out1"; fail "latest install"; }
[ -x "$prefix/bin/studio" ] || fail "bin/studio not executable"
[ -f "$prefix/share/studio/web/index.html" ] || fail "web/index.html missing"
[ "$("$prefix/bin/studio" --version)" = "studio 9.9.9" ] || fail "version output"
grep -q 'Run: studio' "$tmp/out1" || fail "missing run hint"
grep -q 'export PATH=' "$tmp/out1" || fail "missing PATH hint"
pass "latest install"

echo stale >"$prefix/share/studio/web/stale.txt"
run_install STUDIO_VERSION=v9.9.9 >"$tmp/out2" 2>&1 || { cat "$tmp/out2"; fail "pinned reinstall"; }
[ ! -e "$prefix/share/studio/web/stale.txt" ] || fail "stale web file survived"
[ -f "$prefix/share/studio/web/index.html" ] || fail "web/index.html missing after reinstall"
[ ! -e "$prefix/share/studio/web.old" ] && [ ! -e "$prefix/share/studio/web.new" ] || fail "temp web dirs left behind"
[ "$("$prefix/bin/studio" --version)" = "studio 9.9.9" ] || fail "version after reinstall"
pass "pinned reinstall replaces web dir"

printf 'x' >>"$site/latest/download/$asset"
before="$(sum "$prefix/bin/studio")"
if run_install >"$tmp/out3" 2>&1; then fail "tampered tarball installed"; fi
grep -qi 'checksum mismatch' "$tmp/out3" || { cat "$tmp/out3"; fail "no checksum error"; }
[ "$(sum "$prefix/bin/studio")" = "$before" ] || fail "binary changed after failed install"
cp "$good_tar" "$site/latest/download/$asset"
pass "tampered tarball rejected, installed binary untouched"

echo "deadbeef  studio-other.tar.gz" >"$site/latest/download/SHA256SUMS"
if run_install >"$tmp/out4" 2>&1; then fail "install without checksum line"; fi
grep -q 'no checksum for' "$tmp/out4" || { cat "$tmp/out4"; fail "no missing-line error"; }
cp "$good_sums" "$site/latest/download/SHA256SUMS"
pass "missing SHA256SUMS line rejected"

if env HOME="$home" STUDIO_PREFIX="$prefix" STUDIO_BASE_URL="http://127.0.0.1:1" STUDIO_VERSION='latest; rm' sh "$installer" >"$tmp/out5" 2>&1; then
  fail "invalid STUDIO_VERSION accepted"
fi
grep -q 'invalid STUDIO_VERSION' "$tmp/out5" || { cat "$tmp/out5"; fail "no version error"; }
grep -q 'Downloading' "$tmp/out5" && fail "download started before version validation"
pass "invalid STUDIO_VERSION rejected before download"

shim="$tmp/shim"
mkdir -p "$shim"
cat >"$shim/uname" <<'SHIM'
#!/bin/sh
case "$1" in
  -s) echo "${FAKE_OS:?}" ;;
  -m) echo "${FAKE_ARCH:?}" ;;
esac
SHIM
chmod +x "$shim/uname"
for pair in "Plan9 x86_64" "Linux riscv64"; do
  set -- $pair
  if env PATH="$shim:$PATH" FAKE_OS="$1" FAKE_ARCH="$2" HOME="$home" STUDIO_PREFIX="$tmp/other" STUDIO_BASE_URL="http://127.0.0.1:$port" sh "$installer" >"$tmp/out6" 2>&1; then
    fail "unsupported platform $pair accepted"
  fi
  grep -q 'macOS and Linux' "$tmp/out6" || { cat "$tmp/out6"; fail "unclear error for $pair"; }
done
[ ! -e "$tmp/other" ] || fail "prefix touched on unsupported platform"
pass "unsupported OS/arch rejected"

cat >"$shim/sysctl" <<'SHIM'
#!/bin/sh
echo "${FAKE_ARM64}"
SHIM
chmod +x "$shim/sysctl"
if env PATH="$shim:$PATH" FAKE_OS=Darwin FAKE_ARCH=x86_64 FAKE_ARM64=0 HOME="$home" STUDIO_PREFIX="$tmp/other" STUDIO_BASE_URL="http://127.0.0.1:$port" sh "$installer" >"$tmp/out8" 2>&1; then
  fail "an Intel Mac was accepted"
fi
grep -q 'Apple Silicon' "$tmp/out8" || { cat "$tmp/out8"; fail "unclear error for an Intel Mac"; }
[ ! -e "$tmp/other" ] || fail "prefix touched on an Intel Mac"
pass "Intel Mac rejected with a clear message"
if [ "$target" = aarch64-apple-darwin ]; then
  env PATH="$shim:$PATH" FAKE_OS=Darwin FAKE_ARCH=x86_64 FAKE_ARM64=1 HOME="$home" STUDIO_PREFIX="$tmp/rosetta" STUDIO_BASE_URL="http://127.0.0.1:$port" sh "$installer" >"$tmp/out9" 2>&1 || { cat "$tmp/out9"; fail "Apple Silicon under Rosetta was rejected"; }
  [ -x "$tmp/rosetta/bin/studio" ] || fail "nothing installed under Rosetta"
  pass "Apple Silicon under Rosetta installs the arm64 build"
fi

cat >"$shim/getconf" <<'SHIM'
#!/bin/sh
echo "glibc ${FAKE_GLIBC}"
SHIM
chmod +x "$shim/getconf"
if env PATH="$shim:$PATH" FAKE_OS=Linux FAKE_ARCH=x86_64 FAKE_GLIBC=2.35 HOME="$home" STUDIO_PREFIX="$tmp/other" STUDIO_BASE_URL="http://127.0.0.1:$port" sh "$installer" >"$tmp/out7" 2>&1; then
  fail "glibc 2.35 accepted"
fi
grep -q 'glibc 2.39' "$tmp/out7" || { cat "$tmp/out7"; fail "unclear error for an old glibc"; }
[ ! -e "$tmp/other" ] || fail "prefix touched on an old glibc"
pass "old glibc rejected with a clear message"

app_run() {
  env HOME="$home" STUDIO_APP_DIR="$tmp/Applications" STUDIO_NO_OPEN=1 STUDIO_BASE_URL="http://127.0.0.1:$port" "$@" sh "$installer" --app
}

for pair in "Linux x86_64" "Darwin x86_64"; do
  set -- $pair
  if env PATH="$shim:$PATH" FAKE_OS="$1" FAKE_ARCH="$2" FAKE_ARM64=0 FAKE_GLIBC=2.39 HOME="$home" STUDIO_APP_DIR="$tmp/noapp" STUDIO_NO_OPEN=1 STUDIO_BASE_URL="http://127.0.0.1:$port" sh "$installer" --app >"$tmp/out10" 2>&1; then
    fail "--app accepted on $pair"
  fi
  grep -q 'Apple Silicon' "$tmp/out10" || { cat "$tmp/out10"; fail "unclear --app error for $pair"; }
done
[ ! -e "$tmp/noapp" ] || fail "app dir created on an unsupported platform"
pass "--app rejected on Linux and Intel Mac with a clear message"

if sh "$installer" --bogus >"$tmp/out11" 2>&1; then fail "unknown flag accepted"; else rc=$?; fi
[ "$rc" -eq 2 ] || fail "unknown flag exit code $rc, expected 2"
grep -q 'Usage' "$tmp/out11" || fail "no usage for unknown flag"
pass "unknown flag exits 2 with usage"

if [ "$target" != aarch64-apple-darwin ]; then
  echo "SKIP --app install tests (need an Apple Silicon macOS host)"
else
  app_asset="legos-studio-aarch64-apple-darwin.app.tar.gz"
  fake="$tmp/fakeapp"
  mkdir -p "$fake/Legos Studio.app/Contents/MacOS"
  printf '#!/bin/sh\necho legos 9.9.9\n' >"$fake/Legos Studio.app/Contents/MacOS/legos-studio"
  chmod +x "$fake/Legos Studio.app/Contents/MacOS/legos-studio"
  echo '<plist></plist>' >"$fake/Legos Studio.app/Contents/Info.plist"
  tar -czf "$site/latest/download/$app_asset" -C "$fake" "Legos Studio.app"
  (cd "$site/latest/download" && sum "$app_asset" | awk '{print $1 "  " $2}' >>SHA256SUMS)
  cp "$site/latest/download/$app_asset" "$site/download/v9.9.9/"
  cp "$site/latest/download/SHA256SUMS" "$site/download/v9.9.9/"
  app_bin="$tmp/Applications/Legos Studio.app/Contents/MacOS/legos-studio"

  app_run >"$tmp/out12" 2>&1 || { cat "$tmp/out12"; fail "--app install"; }
  [ -x "$app_bin" ] || fail "app not installed or not executable"
  [ "$("$app_bin")" = "legos 9.9.9" ] || fail "installed app output"
  grep -q "Installed $tmp/Applications/Legos Studio.app" "$tmp/out12" || fail "missing install location"
  [ ! -e "$home/.local/bin/studio" ] || fail "--app installed the CLI"
  pass "--app installs the app"

  echo stale >"$tmp/Applications/Legos Studio.app/Contents/stale.txt"
  app_run STUDIO_VERSION=v9.9.9 >"$tmp/out13" 2>&1 || { cat "$tmp/out13"; fail "--app reinstall"; }
  [ ! -e "$tmp/Applications/Legos Studio.app/Contents/stale.txt" ] || fail "stale app file survived"
  [ -x "$app_bin" ] || fail "app missing after reinstall"
  ls "$tmp/Applications" | grep -qv '^Legos Studio.app$' && fail "temp dirs left in the app dir"
  pass "--app reinstall replaces the old app cleanly"

  echo stale >"$tmp/Applications/Legos Studio.app/Contents/stale.txt"
  printf 'x' >>"$site/latest/download/$app_asset"
  if app_run >"$tmp/out14" 2>&1; then fail "tampered app tarball installed"; fi
  grep -qi 'checksum mismatch' "$tmp/out14" || { cat "$tmp/out14"; fail "no checksum error for the app"; }
  [ -e "$tmp/Applications/Legos Studio.app/Contents/stale.txt" ] || fail "installed app changed after failed install"
  pass "tampered app tarball rejected, installed app untouched"
fi

sh -n "$installer" || fail "sh -n"
if command -v shellcheck >/dev/null 2>&1; then
  shellcheck -S warning "$installer" || fail "shellcheck"
  pass "sh -n and shellcheck"
else
  pass "sh -n (shellcheck not installed, skipped)"
fi
