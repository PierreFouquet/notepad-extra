# shellcheck shell=bash
# What packaging/smoke-linux.sh and smoke-desktop.sh both look for. Each reads this file.

TITLE="Untitled — Notepad Extra" # the window of a start without a file
# What a crash, or an app that gives up, writes. A test in crates/iced/src/main.rs holds
# this, and the same pattern in smoke-macos.sh and smoke-windows.ps1, to what the app writes.
CRASH='panicked at|^notepad-extra: '
# The lines of the Wayland protocol in the app's log, which push the explanation of a
# failure out of its last lines: `[1234.567] …`, or `[12:34:56.789012] …` from libwayland
# 1.26 on.
WAYLAND_LINES='^\[[ 0-9:]+\.[0-9]+\]'

# end_of_log < log: the last lines that are not of the Wayland protocol. If there are none,
# all of the log, because the protocol then says how far the app got (#591).
end_of_log() {
  local log own
  log="$(cat)"
  if own="$(grep -vE "$WAYLAND_LINES|^$" <<<"$log")"; then
    tail -n 20 <<<"$own"
  else
    echo "$log"
  fi
}
