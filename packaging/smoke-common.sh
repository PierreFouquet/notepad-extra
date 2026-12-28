# shellcheck shell=bash
# What packaging/smoke-linux.sh and smoke-desktop.sh both look for. Each reads this file.

TITLE="Untitled — Notepad Extra" # the window of a start without a file
# What a crash, or an app that gives up, writes. A test in crates/iced/src/packaging.rs holds
# this, and the same pattern in smoke-macos.sh and smoke-windows.ps1, to what the app writes.
CRASH='panicked at|^notepad-extra: '
# The lines of the Wayland protocol in the app's log, which push the explanation of a
# failure out of its last lines: `[1234.567] …`, or `[12:34:56.789012] …` from libwayland
# 1.26 on.
WAYLAND_LINES='^\[[ 0-9:]+\.[0-9]+\]'

# What apt needs before each try of an install in a container: a new index, and the end of
# what a stopped try left. dpkg alone cannot finish a package that lacks a part of what it
# needs, so its error does not count, and `--fix-broken` fetches what is missing (#559).
APT_READY='export DEBIAN_FRONTEND=noninteractive; dpkg --configure -a; apt-get update && apt-get install -y --no-install-recommends --fix-broken'

# end_of_log < log: the lines of the Wayland protocol, which say how far the app got (#591),
# and below them the last lines that the app wrote itself.
end_of_log() {
  local log
  log="$(cat)"
  grep -aE "$WAYLAND_LINES" <<<"$log" || true
  grep -avE "$WAYLAND_LINES|^$" <<<"$log" | tail -n 20 || true
}
