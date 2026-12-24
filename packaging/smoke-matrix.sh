#!/usr/bin/env bash
# The systems packaging.yml starts the packages on, as GitHub Actions matrices, from
# the supported releases in packaging/support-floors.toml (#190). A release that is
# added to or dropped from that file is added to or dropped from the tests with it.
#
# Usage: packaging/smoke-matrix.sh   # prints `systems=<json>`, `desktops=<json>`
#                                    # and `macos=<json>`, the form of $GITHUB_OUTPUT
# Requires: jq.
set -euo pipefail
shopt -s inherit_errexit

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
FLOORS="${OS_FLOORS_FILE:-$ROOT/packaging/support-floors.toml}"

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
  system opensuse/tumbleweed:latest "rpm appimage" x86_64 ubuntu-24.04
  system archlinux:latest appimage x86_64 ubuntu-24.04
  system gentoo/stage3:amd64-desktop-systemd appimage x86_64 ubuntu-24.04
  # LMDE 7 is Debian 13 with Mint's own packages, and is supported as long. The image is
  # the system without its desktop, which smoke-desktop.sh tests on Debian.
  [[ " $DEBIAN " != *" 13 "* ]] ||
    system linuxmintd/lmde7-amd64:latest "deb appimage" x86_64 ubuntu-24.04
  # The read-only Fedora systems, as complete desktop images: nothing is added. They
  # have too many layers for docker.
  v="${FEDORA##* }"
  system "quay.io/fedora-ostree-desktops/silverblue:$v" appimage x86_64 ubuntu-24.04 "sudo podman"
  system "quay.io/fedora-ostree-desktops/kinoite:$v" appimage x86_64 ubuntu-24.04 "sudo podman"
  system ghcr.io/ublue-os/bazzite:stable appimage x86_64 ubuntu-24.04 "sudo podman"
}

# --- a real desktop -------------------------------------------------------------

desktop() { jq -nc --arg image "$1" --arg desktop "$2" --arg display "$3" '$ARGS.named'; }
desktops() {
  local debian="debian:${DEBIAN##* }" fedora="fedora:${FEDORA##* }" name
  for name in cinnamon xfce mate lxqt kde; do desktop "$debian" "$name" x11; done
  # Debian 13 is the last one whose GNOME has an X11 session.
  [[ " $DEBIAN " != *" 13 "* ]] || desktop debian:13 gnome x11
  for name in cinnamon gnome kde sway; do desktop "$debian" "$name" wayland; done
  # The newest Fedora has the newest GNOME and Plasma, which are Wayland only.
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
