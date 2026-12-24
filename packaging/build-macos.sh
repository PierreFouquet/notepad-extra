#!/usr/bin/env bash
# Build the macOS .app (cargo-bundle), sign it and wrap it in a compressed .dmg
# (issue #43). Run on macOS. cargo-bundle reads [package.metadata.bundle] in
# crates/iced/Cargo.toml.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
# shellcheck source=packaging/tool-versions.env
. packaging/tool-versions.env

cargo install cargo-bundle --version "$CARGO_BUNDLE" --locked

echo "==> cargo bundle (.app)"
cargo fetch --locked # stop here if Cargo.lock is out of step: cargo bundle has no --locked
cargo bundle --release --package notepad-iced --format osx
APP="$ROOT/target/release/bundle/osx/Notepad Extra.app"
[ -d "$APP" ] || { echo "expected app bundle not found at: $APP" >&2; exit 1; }
# cargo-bundle builds an app without an icon when the icon paths match nothing.
[ -s "$APP/Contents/Resources/Notepad Extra.icns" ] || { echo "the app bundle has no icon" >&2; exit 1; }

cp "$ROOT/LICENSE" "$APP/Contents/Resources/LICENSE" # (#198)

# Seal the whole bundle (#188). The linker signs only the executable, and only on
# Apple silicon, so a downloaded copy of an app left like that is "damaged" to
# Gatekeeper, with no way to open it from the Finder or System Settings. The
# signature is ad hoc ("-"): it names no developer, so Gatekeeper still blocks the
# first launch, but as an app from an unidentified developer, which the user can
# allow. Only a Developer ID signature and notarization would remove that step.
echo "==> codesign (ad hoc)"
codesign --force --sign - "$APP"
codesign --verify --deep --strict --verbose=2 "$APP"

VERSION="$(grep -m1 'version = ' "$ROOT/Cargo.toml" | grep -oE '[0-9]+\.[0-9]+\.[0-9]+')"
DMG="$ROOT/target/release/bundle/osx/notepad-extra-${VERSION}-$(uname -m).dmg"
echo "==> hdiutil (.dmg)"
# The image holds the app next to a link to /Applications, so that installing is
# one drag instead of running the app from the mounted image.
STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT
ditto "$APP" "$STAGE/Notepad Extra.app"
ln -s /Applications "$STAGE/Applications"
rm -f "$ROOT"/target/release/bundle/osx/*.dmg # an older version's as well
hdiutil create -volname "Notepad Extra" -srcfolder "$STAGE" -format UDZO "$DMG"
echo "==> dmg: $DMG"
