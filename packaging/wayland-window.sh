#!/usr/bin/env bash
# Whether a Wayland client has shown its window, from its own protocol log.
#
# Usage: packaging/wayland-window.sh <window title> <log of an app run with WAYLAND_DEBUG=1>
#
# A compositor offers no list of windows to ask, as xwininfo does on X11, so the log
# has to tell: the window has the title, and its surface was handed a frame. The
# surface matters. Without decorations from the compositor (weston, GNOME) the app
# draws its title bar and borders on surfaces of their own and shows those first, so
# a frame on just any surface does not mean that the editor was drawn. An error dialog
# (#187) writes to the same log, so title and frame have to belong to one window.
set -euo pipefail

awk -v title="set_title(\"$1\")" '
  # xdg_wm_base#9.get_xdg_surface(new id xdg_surface#14, wl_surface#13); older
  # versions of libwayland write @ for #.
  /get_xdg_surface\(/ {
    window = $0
    sub(/.*wl_surface[@#]/, "", window)
    sub(/\).*/, "", window)
    titled = drawn = 0
  }
  index($0, title) { titled = 1 }
  window && /wl_surface[@#][0-9]+\.attach\(wl_buffer/ {
    surface = $0
    sub(/\.attach\(.*/, "", surface)
    sub(/.*wl_surface[@#]/, "", surface)
    if (surface == window) drawn = 1
  }
  titled && drawn { shown = 1 }
  END { exit !shown }
' "$2"
