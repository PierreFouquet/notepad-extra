#!/usr/bin/env bash
# The systems packaging.yml starts the packages on, as GitHub Actions matrices, from
# the supported releases in packaging/support-floors.toml (#190). A release that is
# added to or dropped from that file is added to or dropped from the tests with it
# (ADR-0183).
#
# Usage: packaging/smoke-matrix.sh   # prints `systems=<json>`, `desktops=<json>`
#                                    # and `macos=<json>`, the form of $GITHUB_OUTPUT
#        packaging/smoke-matrix.sh --self-test
# Requires: jq.
set -euo pipefail
shopt -s inherit_errexit

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
FLOORS="${OS_FLOORS_FILE:-$ROOT/packaging/support-floors.toml}"

# Some releases of each system and every job they have to lead to. A job that is lost
# leaves the workflow green, so nothing else would notice (#190).
self_test() {
  local floors jobs expected system
  floors="$(mktemp)"
  printf '%s_releases = "%s"\n' debian "13 14" ubuntu "24.04 26.04" fedora "44 45" \
    opensuse_leap "16.0 16.1" lmde "7 8" macos "15 26 27" >"$floors"
  jobs="$(OS_FLOORS_FILE="$floors" bash "$0" | sed 's/^[a-z]*=//' | jq -r '.[] | join(" ")')"
  rm "$floors"
  expected="$(
    for system in debian:13 debian:14 ubuntu:24.04 ubuntu:26.04; do
      echo "$system deb appimage x86_64 ubuntu-24.04 docker"
      echo "$system deb appimage aarch64 ubuntu-24.04-arm docker"
    done
    for system in fedora:44 fedora:45 opensuse/leap:16.0 opensuse/leap:16.1 opensuse/tumbleweed:latest; do
      echo "$system rpm appimage x86_64 ubuntu-24.04 docker"
      echo "$system rpm appimage aarch64 ubuntu-24.04-arm docker"
    done
    cat <<'EOF'
archlinux:latest appimage x86_64 ubuntu-24.04 docker
gentoo/stage3:amd64-desktop-systemd appimage x86_64 ubuntu-24.04 docker
linuxmintd/lmde7-amd64:latest deb appimage x86_64 ubuntu-24.04 docker
linuxmintd/lmde8-amd64:latest deb appimage x86_64 ubuntu-24.04 docker
quay.io/fedora-ostree-desktops/silverblue:45 appimage x86_64 ubuntu-24.04 sudo podman
quay.io/fedora-ostree-desktops/kinoite:45 appimage x86_64 ubuntu-24.04 sudo podman
ghcr.io/ublue-os/bazzite:stable appimage x86_64 ubuntu-24.04 sudo podman
debian:14 cinnamon x11
debian:14 xfce x11
debian:14 mate x11
debian:14 lxqt x11
debian:14 kde x11
debian:13 gnome x11
debian:14 cinnamon wayland
debian:14 gnome wayland
debian:14 kde wayland
debian:14 sway wayland
fedora:45 gnome wayland
fedora:45 kde wayland
15 arm64 macos-15
15 x86_64 macos-15-intel
26 arm64 macos-26
26 x86_64 macos-26-intel
27 arm64 xcode-27
EOF
  )"
  diff <(echo "$expected") <(echo "$jobs") || { echo "self-test: the jobs differ (<: expected)" >&2; exit 1; }
  echo "self-test: ok"
}
if [ "${1:-}" = --self-test ]; then
  self_test
  exit
fi

# releases <key>: the space-separated list in that key, oldest release first.
releases() {
  local list
  list="$(sed -n "s/^$1 = \"\(.*\)\"\$/\1/p" "$FLOORS")"
  [ -n "$list" ] || { echo "$FLOORS lacks \`$1\`" >&2; exit 2; }
  echo "$list"
}
DEBIAN="$(releases debian_releases)"
UBUNTU="$(releases ubuntu_releases)"
FEDORA="$(releases fedora_releases)"
LEAP="$(releases opensuse_leap_releases)"
LMDE="$(releases lmde_releases)"
MACOS="$(releases macos_releases)"

# --- a clean container of every supported Linux ---------------------------------

# system <image> <formats> <arch> <runner> [container engine]
system() {
  jq -nc --arg image "$1" --arg formats "$2" --arg arch "$3" --arg runner "$4" \
    --arg engine "${5:-docker}" '$ARGS.named'
}
# both <image> <formats>: on x86_64 and on aarch64, which are both released.
both() {
  system "$1" "$2" x86_64 ubuntu-24.04
  system "$1" "$2" aarch64 ubuntu-24.04-arm
}
systems() {
  local v
  for v in $DEBIAN; do both "debian:$v" "deb appimage"; done
  for v in $UBUNTU; do both "ubuntu:$v" "deb appimage"; done
  for v in $FEDORA; do both "fedora:$v" "rpm appimage"; done
  for v in $LEAP; do both "opensuse/leap:$v" "rpm appimage"; done
  # Rolling distributions have no release to drop.
  both opensuse/tumbleweed:latest "rpm appimage"
  system archlinux:latest appimage x86_64 ubuntu-24.04
  system gentoo/stage3:amd64-desktop-systemd appimage x86_64 ubuntu-24.04
  # Debian with Linux Mint's own packages, for x86_64 only. The image has no desktop;
  # Mint's, Cinnamon, is tested on Debian below.
  for v in $LMDE; do system "linuxmintd/lmde$v-amd64:latest" "deb appimage" x86_64 ubuntu-24.04; done
  # The read-only Fedora systems, as complete desktop images: nothing is added. They
  # have too many layers for docker.
  v="${FEDORA##* }"
  system "quay.io/fedora-ostree-desktops/silverblue:$v" appimage x86_64 ubuntu-24.04 "sudo podman"
  system "quay.io/fedora-ostree-desktops/kinoite:$v" appimage x86_64 ubuntu-24.04 "sudo podman"
  system ghcr.io/ublue-os/bazzite:stable appimage x86_64 ubuntu-24.04 "sudo podman"
}

# --- a real desktop (ADR-0184) ---------------------------------------------------

desktop() { jq -nc --arg image "$1" --arg desktop "$2" --arg display "$3" '$ARGS.named'; }
desktops() {
  local debian="debian:${DEBIAN##* }" fedora="fedora:${FEDORA##* }" name
  for name in cinnamon xfce mate lxqt kde; do desktop "$debian" "$name" x11; done
  # Debian 13 is the last one whose GNOME has an X11 session.
  [[ " $DEBIAN " != *" 13 "* ]] || desktop debian:13 gnome x11
  for name in cinnamon gnome kde sway; do desktop "$debian" "$name" wayland; done
  # The newest Fedora has the newest GNOME and Plasma, whose sessions are for Wayland.
  for name in gnome kde; do desktop "$fedora" "$name" wayland; done
}

# --- every macOS that has a runner ----------------------------------------------

mac() { jq -nc --arg version "$1" --arg arch "$2" --arg runner "$3" '$ARGS.named'; }
macos() {
  local v
  for v in $MACOS; do
    # From macOS 27 on, GitHub names the runner after Xcode, which has the same number.
    case "$v" in
      15 | 26) mac "$v" arm64 "macos-$v" ;;
      *) mac "$v" arm64 "xcode-$v" ;;
    esac
    # macOS 26 is the last one for Intel.
    [ "$v" -gt 26 ] || mac "$v" x86_64 "macos-$v-intel"
  done
}

# Into variables first, so that a failure ends the script before it prints a list.
systems="$(systems | jq -sc .)"
desktops="$(desktops | jq -sc .)"
macos="$(macos | jq -sc .)"
printf 'systems=%s\ndesktops=%s\nmacos=%s\n' "$systems" "$desktops" "$macos"
