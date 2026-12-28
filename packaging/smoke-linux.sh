#!/usr/bin/env bash
# Install a built Linux package the way a user does and prove that the app opens
# its window on X11 and on Wayland (issues #44, #183).
#
# Usage: packaging/smoke-linux.sh deb|rpm|appimage <container image>
#        packaging/smoke-linux.sh binary <path>   # a build, on this machine
#
# The package goes into a clean container and runs there as a normal user. A .deb or
# .rpm gets nothing but the dependencies it declares. The display servers run on the
# host and only their sockets are shared: installed inside the container, Xvfb pulls
# in Mesa and its X libraries, which hide a missing dependency (#186). Why it is tested
# this way: ADR-0093.
#
# The AppImage is unpacked from its released archive and started as it comes out: the
# archive exists to keep it executable (#189, ADR-0089). It bundles none of the libraries it
# opens at runtime and counts on the desktop for them, so a container image without a
# desktop gets those first; an image of a whole desktop system gets nothing. It is
# mounted through FUSE, as on a desktop, and also self-extracted, the documented
# fallback where FUSE is missing.
#
# Needs on the host: docker, Xvfb, weston, xwininfo (x11-utils) and xwd (x11-apps).
# CONTAINER_ENGINE replaces docker with another command that takes the same options: the
# images of the Fedora Atomic systems have more layers than docker can stack, and `sudo
# podman` runs them.
set -euo pipefail
umask 022 # the container's user reads some of the files made here

for tool in Xvfb weston xwininfo xwd; do
  command -v "$tool" >/dev/null || { echo "$tool is not installed" >&2; exit 1; }
done

FORMAT="${1:-}"
IMAGE="${2:-}"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
. "$ROOT/packaging/smoke-common.sh"
X_DISPLAY="" # chosen by Xvfb, so that several smokes can run at once
WAYLAND_SOCKET_NAME="wayland-smoke"
UP_SECONDS=8 # how long each launch has to stay up

read -ra ENGINE <<<"${CONTAINER_ENGINE:-docker}"

WORK="$(mktemp -d)"
CONTAINER=""
PIDS=()
WESTON=""
cleanup() {
  [ -z "$CONTAINER" ] || "${ENGINE[@]}" rm -f "$CONTAINER" >/dev/null 2>&1 || true
  [ "${#PIDS[@]}" -eq 0 ] || kill "${PIDS[@]}" 2>/dev/null || true
  rm -rf "$WORK"
}
trap cleanup EXIT

# fail <reason> [log file]: stop, and show the end of the log that explains it.
fail() {
  echo "FAILED: $1" >&2
  if [ -s "${2:-}" ]; then
    echo "--- the end of $(basename "$2"):" >&2
    end_of_log <"$2" >&2
  fi
  # To tell a late start from an app that hangs, and a busy machine from both. Before
  # version 1.26, libwayland writes the clock's microseconds modulo 2^32.
  echo "--- now it is $(date -u +%T), or $(($(date +%s%6N) % 4294967296 / 1000)) for an older" \
    "libwayland; load: $(cut -d ' ' -f 1-3 /proc/loadavg)" >&2
  exit 1
}

# wait_for <server log> <test expression...>: wait up to 30 s for a display server; the
# first start on a fresh machine can take more than 5.
wait_for() {
  local log="$1"
  shift
  for _ in $(seq 150); do
    ! test "$@" || return 0
    sleep 0.2
  done
  fail "a display server did not start" "$log"
}

start_display_servers() {
  # -ac: the app runs as another user, inside the container. -noreset: Xvfb would start
  # anew whenever its last client leaves, as xwininfo does all the time, and throw out an
  # app that is just connecting.
  Xvfb -noreset -displayfd 3 -screen 0 1280x800x24 -ac 3>"$WORK/display" >"$WORK/xvfb.log" 2>&1 &
  PIDS+=($!)
  wait_for "$WORK/xvfb.log" -s "$WORK/display"
  X_DISPLAY=":$(cat "$WORK/display")"
  # The backend's file name: the short form is newer than Ubuntu 22.04's weston 9.
  XDG_RUNTIME_DIR="$WORK" weston --backend=headless-backend.so --socket="$WAYLAND_SOCKET_NAME" \
    --no-config >"$WORK/weston.log" 2>&1 &
  WESTON=$!
  PIDS+=("$WESTON")
  wait_for "$WORK/weston.log" -S "$WORK/$WAYLAND_SOCKET_NAME"
  chmod 755 "$WORK" && chmod 777 "$WORK/$WAYLAND_SOCKET_NAME"
}

# Whether the editor's window is on the X11 screen and something is drawn in it: an empty
# one has a single colour.
x11_window_is_drawn() {
  local info id width height colours
  info="$(LC_ALL=C.UTF-8 xwininfo -display "$X_DISPLAY" -name "$TITLE" 2>/dev/null)" || return 1
  [[ "$info" == *"Map State: IsViewable"* ]] || return 1
  read -r id width height < <(awk '/Window id:/ { id = $4 } /^ *Width:/ { width = $2 }
    /^ *Height:/ { print id, width, $2 }' <<<"$info")
  # The end of the image is its pixels, of four bytes each. Half of them, because those
  # of a part outside the screen are missing.
  colours="$(xwd -silent -display "$X_DISPLAY" -id "$id" 2>/dev/null |
    tail -c $((width * height * 2)) | od -An -v -t x4 -w4 | sort -u | wc -l)"
  [ "$colours" -gt 1 ]
}

# launch <label> <x11|wayland> <command...>: run the command, which must stop after
# UP_SECONDS on its own with `timeout`'s exit code 124, and check that its window
# appeared meanwhile. Staying alive is not enough: an app that waits in an error
# dialog (#187) is alive too, and one that crashed later still has its window. Both
# say why on stderr.
launch() {
  local label="$1" backend="$2" seen=no code=0
  shift 2
  : >"$WORK/app.log"
  "$@" >"$WORK/app.log" 2>&1 &
  local app=$!
  while kill -0 "$app" 2>/dev/null; do
    case "$backend" in
      x11) x11_window_is_drawn && seen=yes ;;
      wayland) "$ROOT/packaging/wayland-window.sh" "$TITLE" "$WORK/app.log" && seen=yes ;;
    esac
    sleep 0.3
  done
  wait "$app" || code=$?
  [ "$code" = 124 ] || fail "$label on $backend exited early (code $code)" "$WORK/app.log"
  ! grep -qE "$CRASH" "$WORK/app.log" ||
    fail "$label on $backend ended in an error" "$WORK/app.log"
  [ "$seen" = yes ] || fail "$label on $backend stayed up but showed no window, or a blank one" "$WORK/app.log"
  echo "ok: $label opened its window on $backend"
}

# lose_wayland <binary>: end the compositor under the running app, which must say why it
# ends as well. winit returns an error then, which iced drops (#187). Nothing here can
# show a dialog, so that a developer's own desktop does not.
lose_wayland() {
  local code=0
  : >"$WORK/app.log" # the window of the start before is in it
  env XDG_RUNTIME_DIR="$WORK" WAYLAND_DISPLAY="$WAYLAND_SOCKET_NAME" WAYLAND_DEBUG=1 \
    DISPLAY= DBUS_SESSION_BUS_ADDRESS= timeout 30 "$1" >"$WORK/app.log" 2>&1 &
  local app=$!
  until "$ROOT/packaging/wayland-window.sh" "$TITLE" "$WORK/app.log"; do
    kill -0 "$app" 2>/dev/null || fail "$1 on wayland showed no window" "$WORK/app.log"
    sleep 0.3
  done
  kill -9 "$WESTON"
  wait "$WESTON" 2>/dev/null || true
  wait "$app" || code=$?
  if [ "$code" != 101 ] || ! grep -q "the connection to the display was lost" "$WORK/app.log"; then
    fail "$1 did not say that it lost its display (code $code)" "$WORK/app.log"
  fi
  echo "ok: $1 says so when it loses its display"
}

# The libraries an AppImage expects of a desktop, plus FUSE to mount it, from the
# package manager of the container. A Fedora Atomic system (Silverblue, Kinoite,
# Bazzite) has them all and could not install anything anyway.
DESKTOP_LIBRARIES='
if [ -e /ostree ]; then
  echo "a complete desktop system"
elif command -v apt-get; then
  dpkg --configure -a && apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
    libx11-6 libx11-xcb1 libxcb1 libxcursor1 libxi6 libxkbcommon0 libxkbcommon-x11-0 \
    libwayland-client0 libfontconfig1 fuse3
elif command -v zypper; then
  zypper --non-interactive refresh --force
  zypper --non-interactive install --no-recommends libX11-6 libX11-xcb1 libxcb1 libXcursor1 \
    libXi6 libxkbcommon0 libxkbcommon-x11-0 libwayland-client0 fontconfig fuse3
elif command -v pacman; then
  pacman -Syu --noconfirm libx11 libxcb libxcursor libxi libxkbcommon libxkbcommon-x11 \
    wayland fontconfig fuse3
elif command -v emerge; then
  emerge-webrsync --quiet && getuto && emerge --quiet --getbinpkg --noreplace x11-libs/libX11 \
    x11-libs/libxcb x11-libs/libXcursor x11-libs/libXi x11-libs/libxkbcommon dev-libs/wayland \
    media-libs/fontconfig sys-fs/fuse:3
else
  dnf install -y --refresh --setopt=install_weak_deps=False libX11 libX11-xcb libxcb \
    libXcursor libXi libxkbcommon libxkbcommon-x11 libwayland-client fontconfig fuse3
fi'

# start_container <what> <install command> [docker option...]
start_container() {
  local what="$1" install="$2"
  shift 2
  # label=disable: SELinux, where the host has it, would keep the mounts from the container.
  CONTAINER="$("${ENGINE[@]}" run -d --rm --security-opt label=disable "$@" \
    -v /tmp/.X11-unix:/tmp/.X11-unix -v "$WORK:/run/smoke" "$IMAGE" sleep 5400)" # longer than three tries of the install
  # A distribution's mirrors can be in the middle of an update (#200). Every try has to
  # fetch the index again, which zypper and dnf do only when told to.
  # The limit is inside the container, because stopping `exec` leaves its command running.
  "$ROOT/packaging/try-again.sh" 60 1260 "${ENGINE[@]}" exec "$CONTAINER" timeout -k 30 1200 sh -c "$install" ||
    fail "$what did not install in $IMAGE"
  # A normal user, written by hand because not every image has useradd.
  "${ENGINE[@]}" exec "$CONTAINER" sh -c 'echo "smoke:x:1234:1234::/tmp/smoke:/bin/sh" >>/etc/passwd
    echo "smoke:x:1234:" >>/etc/group; mkdir -m 755 /tmp/smoke && chown 1234:1234 /tmp/smoke'
}

# as_user <variable=value...> -- <command...>: run in the container as that user.
as_user() {
  local variables=()
  while [ "$1" != -- ]; do
    variables+=(-e "$1")
    shift
  done
  "${ENGINE[@]}" exec -u 1234:1234 -e HOME=/tmp/smoke "${variables[@]}" "$CONTAINER" \
    timeout "$UP_SECONDS" "${@:2}"
}

# has_licences <command...>: the command writes the file of the third-party licences
# as the package carries it, which must be the one in the repository (#204).
has_licences() {
  "$@" | cmp - "$ROOT/packaging/THIRD-PARTY-LICENSES.txt" ||
    fail "the package lacks the third-party licences, or has others"
}

# Start the command on both display servers, and on X11 with the name of a Wayland
# display that is gone, which must not keep the app from X11 (#192).
launch_everywhere() {
  local label="$1 in $IMAGE"
  shift
  launch "$label" x11 as_user "DISPLAY=$X_DISPLAY" "$@"
  launch "$label, with a leftover WAYLAND_DISPLAY," x11 \
    as_user "DISPLAY=$X_DISPLAY" XDG_RUNTIME_DIR=/run/smoke WAYLAND_DISPLAY=gone "$@"
  launch "$label" wayland as_user XDG_RUNTIME_DIR=/run/smoke \
    "WAYLAND_DISPLAY=$WAYLAND_SOCKET_NAME" WAYLAND_DEBUG=1 "$@"
}

smoke_appimage() {
  local appimage
  mkdir "$WORK/unpacked"
  tar -xzf "$1" -C "$WORK/unpacked"
  appimage="$(built "$WORK"/unpacked/*)"
  # No chmod: a user double-clicks what the archive holds.
  [ -x "$appimage" ] || fail "the unpacked $(basename "$appimage") is not executable"
  local licences=usr/share/licenses/notepad-extra/THIRD-PARTY-LICENSES.txt
  (cd "$WORK" && "$appimage" --appimage-extract "$licences" >/dev/null)
  has_licences cat "$WORK/squashfs-root/$licences"
  # FUSE needs the device, open to every user as udev leaves it on a desktop, and the
  # right to mount, which a container lacks.
  start_container "the libraries of a desktop" "$DESKTOP_LIBRARIES && chmod 666 /dev/fuse" \
    --device /dev/fuse --cap-add SYS_ADMIN --security-opt apparmor=unconfined
  appimage="/run/smoke/unpacked/$(basename "$appimage")"
  launch_everywhere "AppImage (mounted with FUSE)" -- "$appimage"
  launch_everywhere "AppImage (self-extracted)" APPIMAGE_EXTRACT_AND_RUN=1 -- "$appimage"
}

# The one package of a format, or a clear message when it was not built.
built() {
  local files=("$@")
  if [ "${#files[@]}" -ne 1 ] || [ ! -f "${files[0]}" ]; then
    echo "expected exactly one built package, found: $*" >&2
    exit 1
  fi
  echo "${files[0]}"
}

if [ -z "$IMAGE" ]; then
  echo "usage: $0 deb|rpm|appimage <container image>, or $0 binary <path>" >&2
  exit 2
fi
case "$FORMAT" in
  deb)
    PACKAGE="$(built "$ROOT"/target/debian/*.deb)"
    start_display_servers
    start_container "the .deb" \
      'dpkg --configure -a && apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends /pkg/*.deb' \
      -v "$(dirname "$PACKAGE"):/pkg:ro"
    # Read from the package: an image can leave out /usr/share/doc when it installs.
    has_licences "${ENGINE[@]}" exec "$CONTAINER" sh -c \
      'dpkg-deb --fsys-tarfile /pkg/*.deb | tar -xO --wildcards "*usr/share/doc/notepad-extra/THIRD-PARTY-LICENSES.txt"'
    launch_everywhere deb -- notepad-extra
    ;;
  rpm)
    PACKAGE="$(built "$ROOT"/target/generate-rpm/*.rpm)"
    start_display_servers
    # The package is unsigned. Its Requires still come from the distribution's
    # repositories, and nothing weaker than a Requires is installed.
    start_container "the .rpm" 'if command -v zypper
      then zypper --non-interactive refresh --force
        zypper --non-interactive install --no-recommends --allow-unsigned-rpm /pkg/*.rpm
      else dnf install -y --refresh --nogpgcheck --setopt=install_weak_deps=False /pkg/*.rpm; fi' \
      -v "$(dirname "$PACKAGE"):/pkg:ro"
    has_licences "${ENGINE[@]}" exec "$CONTAINER" cat /usr/share/licenses/notepad-extra/THIRD-PARTY-LICENSES.txt
    launch_everywhere rpm -- notepad-extra
    ;;
  appimage)
    PACKAGE="$(built "$ROOT"/target/appimage/*.AppImage.tar.gz)"
    start_display_servers
    smoke_appimage "$PACKAGE"
    ;;
  binary)
    [ -x "$IMAGE" ] || fail "$IMAGE is not an executable file"
    IMAGE="$(realpath "$IMAGE")" # a bare name would be looked up in PATH
    start_display_servers
    launch "$IMAGE" x11 env WAYLAND_DISPLAY= DISPLAY="$X_DISPLAY" timeout "$UP_SECONDS" "$IMAGE"
    launch "$IMAGE, with a leftover WAYLAND_DISPLAY," x11 env XDG_RUNTIME_DIR="$WORK" \
      WAYLAND_DISPLAY=gone DISPLAY="$X_DISPLAY" timeout "$UP_SECONDS" "$IMAGE"
    launch "$IMAGE" wayland env XDG_RUNTIME_DIR="$WORK" WAYLAND_DISPLAY="$WAYLAND_SOCKET_NAME" \
      WAYLAND_DEBUG=1 timeout "$UP_SECONDS" "$IMAGE"
    lose_wayland "$IMAGE"
    ;;
  *)
    echo "unknown format '$FORMAT' (want: deb|rpm|appimage|binary)" >&2
    exit 2
    ;;
esac
