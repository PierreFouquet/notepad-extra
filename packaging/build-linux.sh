#!/usr/bin/env bash
# Build the native Linux packages for notepad-extra (issue #43). Resolves the
# workspace root itself, so it runs from anywhere. Shared by the packaging CI
# smoke jobs (#44) and the release workflow (#45) so both build identically.
#
# Usage: packaging/build-linux.sh [deb|rpm|appimage|all]   (default: all)
#
# Installs the pinned cargo-deb and cargo-generate-rpm (packaging/tool-versions.env,
# #145) unless they are there; the AppImage needs curl, to fetch linuxdeploy. The binary
# itself needs no system GUI-toolkit build deps — the whole point of the native rewrite
# (#25).
set -euo pipefail

FORMAT="${1:-all}"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
# shellcheck source=packaging/tool-versions.env
. packaging/tool-versions.env

echo "==> building release binary (notepad-iced → notepad-extra)"
cargo build --release --locked --package notepad-iced

# The tools are built from source: the prebuilt cargo-deb that taiki-e/install-action
# offers needs a newer glibc than the ubuntu-22.04 runner has, and that action does not
# know cargo-generate-rpm.
build_deb() {
  cargo install cargo-deb --version "$CARGO_DEB" --locked
  echo "==> cargo deb"
  cargo deb --package notepad-iced --no-build
  ls -1 "$ROOT"/target/debian/*.deb
}

build_rpm() {
  cargo install cargo-generate-rpm --version "$CARGO_GENERATE_RPM" --locked
  echo "==> cargo generate-rpm"
  # An older version's package would stay next to the new one.
  rm -f "$ROOT"/target/generate-rpm/*.rpm
  cargo generate-rpm -p crates/iced
  ls -1 "$ROOT"/target/generate-rpm/*.rpm
}

build_appimage() {
  echo "==> AppImage"
  bash "$ROOT/packaging/appimage/build-appimage.sh"
}

case "$FORMAT" in
  deb)      build_deb ;;
  rpm)      build_rpm ;;
  appimage) build_appimage ;;
  all)      build_deb; build_rpm; build_appimage ;;
  *) echo "unknown format '$FORMAT' (want: deb|rpm|appimage|all)" >&2; exit 2 ;;
esac
