#!/usr/bin/env bash
# Install the app from the built .dmg the way a user does, check that Gatekeeper
# would not call it damaged, and prove that it opens its window (issues #44, #188,
# ADR-0093). Run on macOS after packaging/build-macos.sh.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# The checks below find the app by its name, and the cleanup ends it.
! pgrep -x notepad-extra >/dev/null || { echo "close Notepad Extra first" >&2; exit 1; }
WORK="$(mktemp -d)"
OPENER=""
cleanup() {
  pkill -x notepad-extra 2>/dev/null || true
  [ -z "$OPENER" ] || kill "$OPENER" 2>/dev/null || true
  # An image that is still busy stays mounted, and its files cannot be removed. That
  # must not fail a smoke that has passed.
  # Only with something in it: an empty folder has no image mounted on it.
  [ -z "$(ls -A "$WORK/image" 2>/dev/null)" ] || diskutil eject "$WORK/image" >/dev/null 2>&1 ||
    hdiutil detach "$WORK/image" >/dev/null 2>&1 || true
  rm -rf "$WORK" || true
}
trap cleanup EXIT
fail() {
  echo "FAILED: $1" >&2
  [ ! -s "$WORK/stderr" ] || { echo "--- the app's stderr:" >&2; tail -n 20 "$WORK/stderr" >&2; }
  exit 1
}

DMGS=("$ROOT"/target/release/bundle/osx/*.dmg)
[ "${#DMGS[@]}" -eq 1 ] && [ -f "${DMGS[0]}" ] || fail "expected exactly one .dmg, found: ${DMGS[*]}"
mkdir "$WORK/image"
# macOS 27 deprecates hdiutil (#205). It is still tried where diskutil cannot attach the
# image, and what diskutil says then stays in the log.
diskutil image attach --mountOptions nobrowse --readOnly --mountPoint "$WORK/image" "${DMGS[0]}" >/dev/null ||
  hdiutil attach -nobrowse -readonly -mountpoint "$WORK/image" "${DMGS[0]}" >/dev/null
[ "$(readlink "$WORK/image/Applications")" = /Applications ] ||
  fail "the image has no link to /Applications"
APP="$WORK/Notepad Extra.app"
ditto "$WORK/image/Notepad Extra.app" "$APP"

# The check behind the "is damaged and can't be opened" dialog (ADR-0091). An app signed
# only by the linker fails it with "code has no resources but signature indicates they
# must be present".
codesign --verify --deep --strict --verbose=2 "$APP" || fail "the app's signature does not verify"
# The seal has to cover the bundle, not just the executable in it.
signature="$(codesign --display --verbose=2 "$APP" 2>&1)"
[[ "$signature" == *"Sealed Resources version=2"* ]] ||
  fail "the signature does not seal the bundle's resources"

# Open it as the Finder does. The copy carries no quarantine attribute, because the
# app names no developer and Gatekeeper would stop any runner at its first-launch
# dialog, which only a person can answer. In the background, because `open` waits for
# as long as macOS shows a dialog of its own instead of the app.
open --stderr "$WORK/stderr" "$APP" &
OPENER=$!
# The width of the app's widest window, as the window server sees it; the editor
# opens 1024 points wide, an error dialog (#187) is far narrower.
widest_window() {
  osascript -l JavaScript -e '
    ObjC.import("CoreGraphics");
    const list = ObjC.deepUnwrap(ObjC.castRefToObject(
      $.CGWindowListCopyWindowInfo($.kCGWindowListOptionOnScreenOnly, $.kCGNullWindowID)));
    Math.max(0, ...list.filter(w => w.kCGWindowOwnerName === "Notepad Extra")
      .map(w => w.kCGWindowBounds.Width));'
}
for _ in $(seq 40); do
  width="$(widest_window)"
  if [ "${width%.*}" -ge 800 ]; then
    sleep 3
    pgrep -x notepad-extra >/dev/null || fail "the app opened its window and then exited"
    # An app that crashed waits in its error dialog, and says why on stderr.
    [ -e "$WORK/stderr" ] || fail "open did not keep the app's stderr"
    ! grep -qE 'panicked at|^notepad-extra: ' "$WORK/stderr" || fail "the app ended in an error"
    echo "ok: the app from the .dmg verifies and opened its window ($width points wide)"
    exit 0
  fi
  sleep 0.5
done
pgrep -x notepad-extra >/dev/null || fail "the app is not running: it exited early, or macOS did not start it"
fail "the app is running but shows no editor window (widest: $width)"
