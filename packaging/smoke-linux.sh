#!/usr/bin/env bash
# Install a built Linux package the way a user does and prove that the app opens
# its window on X11 and on Wayland (issues #44, #183).
#
# Usage: packaging/smoke-linux.sh deb|rpm <container image>
#        packaging/smoke-linux.sh appimage
#
# The .deb and .rpm go into a clean container that holds nothing but the package
# and the dependencies it declares. The display servers run on the host and only
# their sockets are shared: installed inside the container, Xvfb pulls in Mesa and
# its X libraries, which hid a missing dependency for two releases (#186).
#
# The AppImage is unpacked from its released archive and started as it comes out: the
# archive exists to keep it executable (#189). It bundles none of the libraries it
# opens at runtime, so it runs on the host, mounted through FUSE as on a desktop and
# also self-extracted, the documented fallback where FUSE is missing.
#
# Needs on the host: docker (deb, rpm), Xvfb, weston, xwininfo (x11-utils) and, for
# the AppImage, fusermount3 (fuse3) plus the runtime libraries.
set -euo pipefail

FORMAT="${1:-}"
IMAGE="${2:-}"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TITLE="Untitled — Notepad Extra"
X_DISPLAY=":99"
WAYLAND_SOCKET_NAME="wayland-smoke"
UP_SECONDS=8 # how long each launch has to stay up

WORK="$(mktemp -d)"
CONTAINER=""
PIDS=()
cleanup() {
  [ -z "$CONTAINER" ] || docker rm -f "$CONTAINER" >/dev/null 2>&1 || true
  [ "${#PIDS[@]}" -eq 0 ] || kill "${PIDS[@]}" 2>/dev/null || true
  rm -rf "$WORK"
}
trap cleanup EXIT

# fail <reason> [log file]: stop, and show the end of the log that explains it.
fail() {
  echo "FAILED: $1" >&2
  [ ! -s "${2:-}" ] || { echo "--- the end of $(basename "$2"):" >&2; tail -n 20 "$2" >&2; }
  exit 1
}

# wait_for_socket <socket> <server log>: wait up to 5 s for a display server.
wait_for_socket() {
  for _ in $(seq 25); do
    [ ! -S "$1" ] || return 0
    sleep 0.2
  done
  fail "no display server at $1" "$2"
}

start_display_servers() {
  # -ac: the app runs as another user, inside the container.
  Xvfb "$X_DISPLAY" -screen 0 1280x800x24 -ac >"$WORK/xvfb.log" 2>&1 &
  PIDS+=($!)
  wait_for_socket "/tmp/.X11-unix/X${X_DISPLAY#:}" "$WORK/xvfb.log"
  # The backend's file name: the short form is newer than Ubuntu 22.04's weston 9.
  XDG_RUNTIME_DIR="$WORK" weston --backend=headless-backend.so --socket="$WAYLAND_SOCKET_NAME" \
    --no-config >"$WORK/weston.log" 2>&1 &
  PIDS+=($!)
  wait_for_socket "$WORK/$WAYLAND_SOCKET_NAME" "$WORK/weston.log"
  chmod 755 "$WORK" && chmod 777 "$WORK/$WAYLAND_SOCKET_NAME"
}

# launch <label> <x11|wayland> <command...>: run the command, which must stop after
# UP_SECONDS on its own with `timeout`'s exit code 124, and check that its window
# appeared meanwhile. Staying alive is not enough: an app that waits in an error
# dialog (#187) is alive too.
launch() {
  local label="$1" backend="$2" seen=no code=0
  shift 2
  : >"$WORK/app.log"
  "$@" >"$WORK/app.log" 2>&1 &
  local app=$!
  while kill -0 "$app" 2>/dev/null; do
    case "$backend" in
      x11)
        # A mapped window with the editor's title.
        LC_ALL=C.UTF-8 xwininfo -display "$X_DISPLAY" -name "$TITLE" 2>/dev/null |
          grep -q "Map State: IsViewable" && seen=yes
        ;;
      wayland)
        # The client's own protocol log: the title, then a frame handed over.
        grep -q "set_title(\"$TITLE\")" "$WORK/app.log" &&
          grep -qE 'wl_surface[@#][0-9]+\.attach\(wl_buffer' "$WORK/app.log" && seen=yes
        ;;
    esac
    sleep 0.3
  done
  wait "$app" || code=$?
  [ "$code" = 124 ] || fail "$label on $backend exited early (code $code)" "$WORK/app.log"
  [ "$seen" = yes ] || fail "$label on $backend stayed up but showed no window" "$WORK/app.log"
  echo "ok: $label opened its window on $backend"
}

smoke_container() {
  local package="$1" install="$2"
  [ -n "$IMAGE" ] || { echo "usage: $0 $FORMAT <container image>" >&2; exit 2; }
  CONTAINER="$(docker run -d --rm -v "$package:/pkg/$(basename "$package"):ro" \
    -v /tmp/.X11-unix:/tmp/.X11-unix -v "$WORK:/run/smoke" "$IMAGE" sleep 900)"
  docker exec "$CONTAINER" sh -c "$install" >"$WORK/install.log" 2>&1 ||
    fail "$FORMAT did not install in $IMAGE" "$WORK/install.log"
  launch "$FORMAT in $IMAGE" x11 \
    docker exec -e DISPLAY="$X_DISPLAY" "$CONTAINER" timeout "$UP_SECONDS" notepad-extra
  launch "$FORMAT in $IMAGE" wayland \
    docker exec -e XDG_RUNTIME_DIR=/run/smoke -e WAYLAND_DISPLAY="$WAYLAND_SOCKET_NAME" \
    -e WAYLAND_DEBUG=1 "$CONTAINER" timeout "$UP_SECONDS" notepad-extra
}

smoke_appimage() {
  local appimage extract
  mkdir "$WORK/unpacked"
  tar -xzf "$1" -C "$WORK/unpacked"
  appimage="$(built "$WORK"/unpacked/*)"
  # No chmod: a user double-clicks what the archive holds.
  [ -x "$appimage" ] || fail "the unpacked $(basename "$appimage") is not executable"
  for extract in "" 1; do
    local label="AppImage (${extract:+self-extracted}${extract:-mounted with FUSE})"
    label="${label/extracted1/extracted}"
    launch "$label" x11 env -u WAYLAND_DISPLAY DISPLAY="$X_DISPLAY" \
      APPIMAGE_EXTRACT_AND_RUN="$extract" timeout "$UP_SECONDS" "$appimage"
    launch "$label" wayland env -u DISPLAY XDG_RUNTIME_DIR="$WORK" \
      WAYLAND_DISPLAY="$WAYLAND_SOCKET_NAME" WAYLAND_DEBUG=1 \
      APPIMAGE_EXTRACT_AND_RUN="$extract" timeout "$UP_SECONDS" "$appimage"
  done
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

case "$FORMAT" in
  deb)
    PACKAGE="$(built "$ROOT"/target/debian/*.deb)"
    start_display_servers
    smoke_container "$PACKAGE" \
      'apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends /pkg/*.deb'
    ;;
  rpm)
    PACKAGE="$(built "$ROOT"/target/generate-rpm/*.rpm)"
    start_display_servers
    # --nogpgcheck: the package is unsigned. Its Requires still come from the
    # distribution's repositories, and nothing weaker than a Requires is installed.
    smoke_container "$PACKAGE" \
      'dnf install -y --nogpgcheck --setopt=install_weak_deps=False /pkg/*.rpm'
    ;;
  appimage)
    PACKAGE="$(built "$ROOT"/target/appimage/*.AppImage.tar.gz)"
    start_display_servers
    smoke_appimage "$PACKAGE"
    ;;
  *)
    echo "usage: $0 deb|rpm <container image> | appimage" >&2
    exit 2
    ;;
esac
