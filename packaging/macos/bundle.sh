#!/usr/bin/env bash
# Build Guise.app (and a .dmg) from a compiled binary.
#   packaging/macos/bundle.sh <path-to-guise-binary> <version> <out-dir>
set -euo pipefail
BIN="$1"; VERSION="$2"; OUT="$3"
HERE="$(cd "$(dirname "$0")" && pwd)"; ROOT="$(cd "$HERE/../.." && pwd)"
APP="$OUT/Guise.app"
rm -rf "$APP"; mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/guise"
chmod +x "$APP/Contents/MacOS/guise"
sed "s/__VERSION__/$VERSION/g" "$HERE/Info.plist" > "$APP/Contents/Info.plist"
cp "$ROOT/assets/icon/Guise.icns" "$APP/Contents/Resources/Guise.icns"
printf 'APPL????' > "$APP/Contents/PkgInfo"
# Ad-hoc signature: required for Apple silicon; not notarised.
codesign --force --deep --sign - "$APP"
DMG="$OUT/Guise-$VERSION-macos-universal.dmg"
STAGE="$(mktemp -d)"; cp -R "$APP" "$STAGE/"; ln -s /Applications "$STAGE/Applications"
hdiutil create -volname "Guise $VERSION" -srcfolder "$STAGE" -ov -format UDZO "$DMG" >/dev/null
rm -rf "$STAGE"
echo "$DMG"
