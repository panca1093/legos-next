#!/usr/bin/env bash
# Builds build/macos/Legos Studio.app: the client jar, a trimmed Java runtime and the app icon, ad-hoc signed.
# Needs JDK 25+ (JAVA_HOME) and Gradle 9.3 (GRADLE, or gradle on PATH).
set -euo pipefail

cd "$(dirname "$0")/.."
NAME="Legos Studio"
VERSION="$(sed -n 's/.*packageVersion = "\(.*\)".*/\1/p' build.gradle.kts)"
OUT="build/macos"
JAVA_HOME="${JAVA_HOME:-$(/usr/libexec/java_home 2>/dev/null || true)}"
[ -x "$JAVA_HOME/bin/jpackage" ] || { echo "Set JAVA_HOME to a JDK 25+ that has jpackage" >&2; exit 1; }
export JAVA_HOME

"${GRADLE:-gradle}" packageUberJarForCurrentOS -q
JAR="$(ls build/compose/jars/*.jar | head -1)"

rm -rf "$OUT" && mkdir -p "$OUT/input" "$OUT/Legos.iconset"
cp "$JAR" "$OUT/input/"
cp -p "$(bash scripts/macos-mermaid.sh)" "$OUT/input/mmdr"
for size in 16 32 128 256 512; do
  sips -z $size $size desktopApp/icons/icon.png --out "$OUT/Legos.iconset/icon_${size}x${size}.png" >/dev/null
  sips -z $((size * 2)) $((size * 2)) desktopApp/icons/icon.png --out "$OUT/Legos.iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$OUT/Legos.iconset" -o "$OUT/Legos.icns"

# jpackage fails when macOS 27 kills its `codesign --remove-signature` step; the bundle is complete by then, so we sign it below.
"$JAVA_HOME/bin/jpackage" --type app-image --dest "$OUT" --name "$NAME" --app-version "$VERSION" \
  --input "$OUT/input" --main-jar "$(basename "$JAR")" --main-class legos.studio.DesktopKt \
  --icon "$OUT/Legos.icns" --mac-package-identifier dev.legos.studio --mac-package-name "$NAME" \
  --add-modules java.base,java.desktop,java.logging,java.instrument,java.net.http,jdk.unsupported,jdk.crypto.ec \
  --java-options --enable-native-access=ALL-UNNAMED || true
APP="$OUT/$NAME.app"
[ -x "$APP/Contents/MacOS/$NAME" ] || { echo "jpackage did not produce $APP" >&2; exit 1; }

# codesign is also killed intermittently here, so each ad-hoc signature gets a few tries.
sign() {
  for _ in 1 2 3 4 5; do codesign --force -s - "$1" 2>/dev/null && return 0; sleep 1; done
  echo "codesign failed: $1" >&2; return 1
}
while IFS= read -r file; do sign "$file"; done < <(find "$APP/Contents" -type f \( -name '*.dylib' -o -perm -u+x \) ! -path '*/MacOS/*')
sign "$APP/Contents/runtime"
sign "$APP"
codesign --verify --deep --strict "$APP"
rm -rf "$OUT/input" "$OUT/Legos.iconset" "$OUT/Legos.icns"
echo "Built $APP"
