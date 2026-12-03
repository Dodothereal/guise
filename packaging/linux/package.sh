#!/usr/bin/env bash
# Package a compiled Linux binary as .tar.gz, .deb and AppImage.
#   packaging/linux/package.sh <path-to-guise-binary> <version> <out-dir>
set -euo pipefail
BIN="$1"; VERSION="$2"; OUT="$3"
HERE="$(cd "$(dirname "$0")" && pwd)"; ROOT="$(cd "$HERE/../.." && pwd)"
mkdir -p "$OUT"
NAME="Guise-$VERSION-linux-x86_64"

# Plain archive.
STAGE="$(mktemp -d)/$NAME"; mkdir -p "$STAGE"
install -m 755 "$BIN" "$STAGE/guise"
install -m 644 "$HERE/guise.desktop" "$STAGE/guise.desktop"
install -m 644 "$ROOT/assets/icon/icon-256.png" "$STAGE/guise.png"
install -m 644 "$ROOT/LICENSE" "$ROOT/README.md" "$STAGE/"
tar -C "$(dirname "$STAGE")" -czf "$OUT/$NAME.tar.gz" "$NAME"

# Debian package.
DEB="$(mktemp -d)/guise_${VERSION}_amd64"
install -Dm 755 "$BIN" "$DEB/usr/bin/guise"
install -Dm 644 "$HERE/guise.desktop" "$DEB/usr/share/applications/guise.desktop"
install -Dm 644 "$ROOT/assets/icon/icon-256.png" "$DEB/usr/share/icons/hicolor/256x256/apps/guise.png"
install -Dm 644 "$ROOT/assets/icon/icon-512.png" "$DEB/usr/share/icons/hicolor/512x512/apps/guise.png"
install -Dm 644 "$ROOT/LICENSE" "$DEB/usr/share/doc/guise/copyright"
mkdir -p "$DEB/DEBIAN"
cat > "$DEB/DEBIAN/control" <<CONTROL
Package: guise
Version: $VERSION
Section: web
Priority: optional
Architecture: amd64
Depends: libc6 (>= 2.31), libgl1, libxkbcommon0
Recommends: google-chrome-stable | chromium | chromium-browser | microsoft-edge-stable | brave-browser
Maintainer: Guise <noreply@github.com>
Homepage: https://github.com/Dodothereal/guise
Description: Isolated, persistent browser profiles
 Run as many Chromium-based browser profiles as you like, each with its own
 storage, extensions, fingerprint and proxy.
CONTROL
dpkg-deb --build --root-owner-group "$DEB" "$OUT/guise_${VERSION}_amd64.deb"

# AppImage.
APPDIR="$(mktemp -d)/Guise.AppDir"
install -Dm 755 "$BIN" "$APPDIR/usr/bin/guise"
install -Dm 644 "$HERE/guise.desktop" "$APPDIR/guise.desktop"
install -Dm 644 "$ROOT/assets/icon/icon-256.png" "$APPDIR/guise.png"
install -Dm 644 "$ROOT/assets/icon/icon-256.png" "$APPDIR/usr/share/icons/hicolor/256x256/apps/guise.png"
cat > "$APPDIR/AppRun" <<'APPRUN'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
exec "$HERE/usr/bin/guise" "$@"
APPRUN
chmod +x "$APPDIR/AppRun"
TOOL="$(mktemp -d)/appimagetool"
curl -fsSL -o "$TOOL" https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage
chmod +x "$TOOL"
ARCH=x86_64 "$TOOL" --appimage-extract-and-run "$APPDIR" "$OUT/$NAME.AppImage"
ls -la "$OUT"
