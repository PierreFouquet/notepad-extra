#!/usr/bin/env bash
# Start a real desktop in a container, open Notepad Extra from its menu entry, as a
# click in the menu does, and check that the editor's window appears (#190).
#
# Usage: packaging/smoke-desktop.sh <container image> <desktop> <x11|wayland>
#        e.g. packaging/smoke-desktop.sh debian:13 cinnamon x11
#
# smoke-linux.sh starts the packages on bare display servers, which shows that they
# declare what they need. A desktop adds what a bare server lacks: a window manager
# that decides where and whether a window appears, in most X11 sessions a settings daemon
# the toolkit reads the scale and theme from, and a launcher that starts the app without a
# terminal.
#
# The installed package is the .deb or .rpm built before (packaging/build-linux.sh).
# Needs on the host: docker. The desktop itself runs inside the container.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
APP_ID="io.github.PierreFouquet.NotepadExtra"
TITLE="Untitled — Notepad Extra"

# --- inside the container, as a normal user in its own D-Bus session ----------

# wait_until <seconds> <command...>: poll the command until it succeeds.
wait_until() {
  local tries=$(($1 * 4))
  shift
  for _ in $(seq "$tries"); do
    "$@" >/dev/null 2>&1 && return 0
    sleep 0.25
  done
  return 1
}

# The window manager has announced itself on the X server's root window.
x11_desktop_is_up() { xprop -root _NET_SUPPORTING_WM_CHECK | grep -q 'window id'; }
# The compositor has created its socket, under a name it chooses itself.
wayland_desktop_is_up() {
  local socket
  socket="$(find "$XDG_RUNTIME_DIR" -maxdepth 1 -type s -name 'wayland-*' | head -n 1)"
  [ -n "$socket" ] && export WAYLAND_DISPLAY="${socket##*/}"
}

x11_window_is_mapped() { xwininfo -name "$TITLE" | grep -q 'Map State: IsViewable'; }
wayland_window_is_mapped() { "$HERE/wayland-window.sh" "$TITLE" "$HOME/app.log"; }

inside() {
  local desktop="$1" backend="$2"
  export XDG_RUNTIME_DIR="$HOME/runtime" XDG_SESSION_TYPE="$backend" LIBGL_ALWAYS_SOFTWARE=1
  export LANG=C.UTF-8
  mkdir "$XDG_RUNTIME_DIR" && chmod 700 "$XDG_RUNTIME_DIR"

  # Cinnamon's compositor cannot run without a screen, but it can run in a window.
  if [ "$backend" = x11 ] || [ "$desktop" = cinnamon ]; then
    export DISPLAY=:1
    # -noreset: see smoke-linux.sh.
    Xvfb "$DISPLAY" -noreset -screen 0 1280x800x24 >"$HOME/xvfb.log" 2>&1 &
    wait_until 10 xprop -root || { echo "Xvfb did not start"; return 1; }
  fi
  if [ "$desktop" = sway ]; then
    export WLR_BACKENDS=headless WLR_RENDERER=pixman # sway has no option for these
  fi

  local start
  case "$desktop-$backend" in
    gnome-x11) export XDG_CURRENT_DESKTOP=GNOME; start="gnome-shell --x11" ;;
    gnome-wayland)
      export XDG_CURRENT_DESKTOP=GNOME
      start="gnome-shell --headless --virtual-monitor=1280x800"
      ;;
    kde-x11)
      export XDG_CURRENT_DESKTOP=KDE KDE_FULL_SESSION=true KDE_SESSION_VERSION=6
      start="startplasma-x11"
      ;;
    kde-wayland)
      export XDG_CURRENT_DESKTOP=KDE KDE_FULL_SESSION=true KDE_SESSION_VERSION=6
      start="kwin_wayland --virtual --width 1280 --height 800 --xwayland plasmashell"
      ;;
    cinnamon-x11) export XDG_CURRENT_DESKTOP=X-Cinnamon; start="cinnamon-session" ;;
    cinnamon-wayland) export XDG_CURRENT_DESKTOP=X-Cinnamon; start="cinnamon --wayland --nested" ;;
    xfce-x11) export XDG_CURRENT_DESKTOP=XFCE; start="xfce4-session" ;;
    mate-x11) export XDG_CURRENT_DESKTOP=MATE; start="mate-session" ;;
    lxqt-x11) export XDG_CURRENT_DESKTOP=LXQt; start="startlxqt" ;;
    sway-wayland) export XDG_CURRENT_DESKTOP=sway; start="sway" ;;
    *) echo "no $desktop session on $backend"; return 2 ;;
  esac
  # shellcheck disable=SC2086 # a command line of our own, split on purpose
  $start >"$HOME/desktop.log" 2>&1 &
  wait_until 45 "${backend}_desktop_is_up" || {
    echo "the $desktop desktop did not start"
    return 1
  }
  sleep 5 # the panel and any settings daemon follow the window manager

  # `gio launch` reads a menu entry the way the menus do, but starts one that they hide
  # as well. The app gets the environment of this script, which lacks what a session adds
  # to its own, and the variable that makes the Wayland client log its protocol.
  local entry="/usr/share/applications/$APP_ID.desktop"
  if grep -E '^(NoDisplay|Hidden)=true|^(Only|Not)ShowIn=' "$entry"; then
    echo "not every menu shows the app"
    return 1
  fi
  WAYLAND_DEBUG="$([ "$backend" = x11 ] || echo 1)" \
    gio launch "$entry" >"$HOME/app.log" 2>&1 &
  wait_until 20 "${backend}_window_is_mapped" || {
    echo "no editor window appeared"
    return 1
  }
  sleep 3
  # An app that crashed waits in its error dialog (#187), with its window still open
  # behind it, and says why on stderr.
  if ! pgrep -x notepad-extra >/dev/null || grep -qE 'panicked at|^notepad-extra: ' "$HOME/app.log"; then
    echo "the app opened its window and then ended in an error"
    return 1
  fi
}

if [ "${1:-}" = --inside ]; then
  shift
  inside "$@"
  exit
fi

# --- on the host ----------------------------------------------------------------

if [ $# -ne 3 ]; then
  echo "usage: $0 <container image> <desktop> <x11|wayland>" >&2
  exit 2
fi
IMAGE="$1" DESKTOP="$2" BACKEND="$3"

LOG="$(mktemp)"
# --init: the app's parent ends, and without an init to collect it a dead app stays in
# the process list, where it looks like a running one.
CONTAINER="$(docker run -d --rm --init --shm-size=1g -v "$HERE/../target:/target:ro" -v "$HERE:/packaging:ro" \
  "$IMAGE" sleep 1800)"
trap 'docker rm -f "$CONTAINER" >/dev/null 2>&1 || true; rm -f "$LOG"' EXIT
in_container() { docker exec "$CONTAINER" "$@"; }

# The file name of the one package in a build folder. Fails when an older build lies
# next to it, rather than test the wrong one.
built() {
  [ $# -eq 1 ] && [ -f "$1" ] || { echo "expected exactly one package, found: $*" >&2; exit 1; }
  basename "$1"
}

# The desktop's own packages, then the app. Without the recommended extras, which
# bring office suites and games but no part of the session.
if in_container test -e /usr/bin/apt-get; then
  package="$(built "$HERE"/../target/debian/*.deb)"
  case "$DESKTOP" in
    gnome) packages="gnome-shell python3-dbusmock" ;;
    kde) packages="plasma-workspace plasma-desktop kwin-x11 kwin-wayland xwayland" ;;
    cinnamon) packages="cinnamon cinnamon-session cinnamon-settings-daemon" ;;
    xfce) packages="xfce4-session xfwm4 xfce4-panel xfdesktop4 xfce4-settings" ;;
    mate) packages="mate-session-manager marco mate-panel mate-settings-daemon caja" ;;
    lxqt) packages="lxqt-session lxqt-panel pcmanfm-qt openbox lxqt-config" ;;
    sway) packages="sway" ;;
    *) echo "unknown desktop '$DESKTOP'" >&2; exit 2 ;;
  esac
  install="apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
    dbus procps libglib2.0-bin libcap2-bin libgl1-mesa-dri xvfb x11-utils $packages /target/debian/$package"
else
  package="$(built "$HERE"/../target/generate-rpm/*.rpm)"
  case "$DESKTOP" in
    gnome) packages="gnome-shell python3-dbusmock" ;;
    kde) packages="plasma-workspace plasma-desktop kwin xorg-x11-server-Xwayland" ;;
    *) echo "unknown desktop '$DESKTOP'" >&2; exit 2 ;;
  esac
  install="dnf install -y --refresh --nogpgcheck --setopt=install_weak_deps=False \
    dbus-daemon procps-ng glib2 mesa-dri-drivers $packages /target/generate-rpm/$package"
fi

# Three times at most, because the distribution's mirrors can be in the middle of an
# update (#200); `--refresh`, or dnf would keep the index it has.
attempt=1
until in_container sh -c "$install" >"$LOG" 2>&1; do
  if [ "$attempt" -eq 3 ]; then
    echo "FAILED: $DESKTOP and the package did not install in $IMAGE" >&2
    tail -n 20 "$LOG" >&2
    exit 1
  fi
  echo "$DESKTOP and the package did not install in $IMAGE, trying again in $((attempt * attempt)) min:" >&2
  tail -n 3 "$LOG" >&2
  sleep $((60 * attempt * attempt))
  attempt=$((attempt + 1))
done
in_container sh -c '
  set -e
  useradd -m smoke
  mkdir -p /tmp/.X11-unix /run/dbus && chmod 1777 /tmp/.X11-unix
  dbus-daemon --system --fork
  # KWin asks for a scheduling privilege that a container does not grant, and a file
  # with a capability that cannot be granted does not start at all.
  if [ -e /usr/bin/kwin_wayland ]; then setcap -r /usr/bin/kwin_wayland; fi'
# GNOME Shell on Wayland does not start without a login manager to ask about the
# session, and there is no systemd here to provide one.
if [ "$DESKTOP" = gnome ]; then
  docker exec -d "$CONTAINER" python3 -m dbusmock --system --template logind
  in_container gdbus wait --system --timeout 30 org.freedesktop.login1
fi

if docker exec -u smoke -e HOME=/home/smoke "$CONTAINER" \
  timeout 120 dbus-run-session -- bash /packaging/smoke-desktop.sh --inside "$DESKTOP" "$BACKEND" >"$LOG" 2>&1; then
  echo "ok: $DESKTOP on $BACKEND ($IMAGE) opened the editor from its menu entry"
else
  echo "FAILED: $DESKTOP on $BACKEND ($IMAGE)" >&2
  { grep -v '^dbus-daemon' "$LOG" || true; } | tail -n 10 >&2
  for log in app desktop xvfb; do
    in_container test -s "/home/smoke/$log.log" || continue
    echo "--- the end of $log.log:" >&2
    # Without the app's Wayland protocol lines, as in smoke-linux.sh.
    { in_container grep -vE '^\[[ 0-9:]+\.[0-9]+\]' "/home/smoke/$log.log" || true; } | tail -n 20 >&2
  done
  exit 1
fi
