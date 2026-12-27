#!/usr/bin/env bash
# Collect the release binary, the icons and the files of packaging/linux (#15) in an
# AppDir, make one AppImage of it with linuxdeploy (#43), and pack that into the .tar.gz
# that is released. An archive keeps the file executable (#189, ADR-0089).
#
# linuxdeploy is downloaded when needed. It is an AppImage too, and with
# APPIMAGE_EXTRACT_AND_RUN it also runs in a container without FUSE. It needs no plugin
# for a GPU, because iced draws without one here.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"
# shellcheck source=packaging/tool-versions.env
. packaging/tool-versions.env
export APPIMAGE_EXTRACT_AND_RUN=1

ARCH="$(uname -m)"
VERSION="$(sed -n 's/^version = "\([^"]*\)"$/\1/p' Cargo.toml | head -n 1)"
[ -n "$VERSION" ] || { echo "workspace version missing from Cargo.toml" >&2; exit 1; }
APPID="io.github.PierreFouquet.NotepadExtra"
BIN="$ROOT/target/release/notepad-extra"
[ -x "$BIN" ] || { echo "release binary missing — run 'cargo build --release -p notepad-iced' first" >&2; exit 1; }

# --- fill the AppDir, with the same layout as the .deb and .rpm ---
# An AppImage from an earlier build goes first, so that a failure below leaves none.
rm -f "$ROOT"/target/appimage/*.AppImage "$ROOT"/target/appimage/*.AppImage.tar.gz
APPDIR="$ROOT/target/appimage/AppDir"
rm -rf "$APPDIR"
install -Dm755 "$BIN"                                       "$APPDIR/usr/bin/notepad-extra"
install -Dm644 "$ROOT/packaging/linux/$APPID.desktop"       "$APPDIR/usr/share/applications/$APPID.desktop"
install -Dm644 "$ROOT/packaging/linux/$APPID.metainfo.xml"  "$APPDIR/usr/share/metainfo/$APPID.metainfo.xml"
install -Dm644 "$ROOT/LICENSE"                              "$APPDIR/usr/share/licenses/notepad-extra/LICENSE"
install -Dm644 "$ROOT/packaging/THIRD-PARTY-LICENSES.txt"   "$APPDIR/usr/share/licenses/notepad-extra/THIRD-PARTY-LICENSES.txt"
install -Dm644 "$ROOT/packaging/linux/notepad-extra.1"      "$APPDIR/usr/share/man/man1/notepad-extra.1"
for pair in 32x32:32x32 64x64:64x64 128x128:128x128 "128x128@2x:256x256"; do
  src="${pair%%:*}"; dst="${pair##*:}"
  install -Dm644 "$ROOT/icons/$src.png" "$APPDIR/usr/share/icons/hicolor/$dst/apps/$APPID.png"
done

# --- the tools, downloaded when needed, for this machine's CPU ---
TOOLS="$ROOT/target/appimage/tools"; mkdir -p "$TOOLS"
# fetch <file> <url> <sha256>
fetch() {
  [ -x "$1" ] && return
  echo "==> fetching $2"
  curl -fsSL --retry 5 -o "$1" "$2"
  echo "$3  $1" | sha256sum --check --quiet
  chmod +x "$1"
}
LD="$TOOLS/linuxdeploy-$LINUXDEPLOY-$ARCH.AppImage"
sha256="LINUXDEPLOY_SHA256_$ARCH"
fetch "$LD" "https://github.com/linuxdeploy/linuxdeploy/releases/download/$LINUXDEPLOY/linuxdeploy-$ARCH.AppImage" "${!sha256}"
# The part of the AppImage that starts it on the user's machine. linuxdeploy would
# download the newest one by itself.
export LDAI_RUNTIME_FILE="$TOOLS/runtime-$APPIMAGE_RUNTIME-$ARCH"
sha256="APPIMAGE_RUNTIME_SHA256_$ARCH"
fetch "$LDAI_RUNTIME_FILE" "https://github.com/AppImage/type2-runtime/releases/download/$APPIMAGE_RUNTIME/runtime-$ARCH" "${!sha256}"

# --- build (linuxdeploy writes the AppImage into the current folder) ---
cd "$ROOT/target/appimage"
export LDAI_OUTPUT="notepad-extra-$VERSION-$ARCH.AppImage"
"$LD" --appdir "$APPDIR" \
  -d "$APPDIR/usr/share/applications/$APPID.desktop" \
  -i "$APPDIR/usr/share/icons/hicolor/256x256/apps/$APPID.png" \
  --output appimage

# --- pack it: tar records the mode, and unpacking restores it (#189) ---
tar -czf "$LDAI_OUTPUT.tar.gz" --mode=0755 --owner=0 --group=0 --numeric-owner "$LDAI_OUTPUT"
echo "==> AppImage:"; ls -1 "$ROOT/target/appimage/"*.AppImage.tar.gz
