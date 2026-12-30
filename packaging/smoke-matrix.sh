#!/usr/bin/env bash
# The systems packaging.yml starts the packages on, from the supported releases in
# packaging/support-floors.toml (#190). A release that is added to or dropped from that
# file is added to or dropped from the tests with it (ADR-0183).
#
# Usage: packaging/smoke-matrix.sh linux x86_64|aarch64   # the tests for that chip, one per line:
#                       system <docker|podman> <image> <format...>
#                       desktop docker <image> <desktop> <x11|wayland>
#        packaging/smoke-matrix.sh macos                   # the jobs, as a GitHub Actions matrix
#        packaging/smoke-matrix.sh --self-test
# Requires: jq, but not for `linux`.
set -euo pipefail
shopt -s inherit_errexit

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
FLOORS="${OS_FLOORS_FILE:-$ROOT/packaging/support-floors.toml}"

# Some releases of each system and every test they have to lead to. A test that is lost
# leaves the workflow green, so nothing else would notice (#190).
self_test() {
  local floors
  floors="$(mktemp)"
  printf '%s_releases = "%s"\n' debian "13 14" ubuntu "24.04 26.04" fedora "44 45" \
    opensuse_leap "16.0 16.1" lmde "7 8" macos "15 26 27" >"$floors"
  # check <arguments>: compare what they give with the list on standard input.
  check() {
    diff - <(OS_FLOORS_FILE="$floors" bash "$0" "$@" 2>&1) ||
      { echo "self-test: FAIL: the tests of \`$*\` differ (<: expected)" >&2; exit 1; }
  }
  local both="system docker debian:13 deb appimage
system docker debian:14 deb appimage
system docker ubuntu:24.04 deb appimage
system docker ubuntu:26.04 deb appimage
system docker fedora:44 rpm appimage
system docker fedora:45 rpm appimage
system docker opensuse/leap:16.0 rpm appimage
system docker opensuse/leap:16.1 rpm appimage
system docker opensuse/tumbleweed:latest rpm appimage"
  check linux aarch64 <<<"$both"
  check linux x86_64 <<EOF
system podman quay.io/fedora-ostree-desktops/silverblue:45 appimage
system podman quay.io/fedora-ostree-desktops/kinoite:45 appimage
system podman ghcr.io/ublue-os/bazzite:stable appimage
$both
system docker archlinux:latest appimage
system docker gentoo/stage3:amd64-desktop-systemd appimage
system docker linuxmintd/lmde7-amd64:latest deb appimage
system docker linuxmintd/lmde8-amd64:latest deb appimage
desktop docker debian:14 cinnamon x11
desktop docker debian:14 xfce x11
desktop docker debian:14 mate x11
desktop docker debian:14 lxqt x11
desktop docker debian:14 kde x11
desktop docker debian:13 gnome x11
desktop docker debian:14 cinnamon wayland
desktop docker debian:14 gnome wayland
desktop docker debian:14 kde wayland
desktop docker debian:14 sway wayland
desktop docker fedora:45 gnome wayland
desktop docker fedora:45 kde wayland
EOF
  check macos < <(jq -nc '[
    {version: "15", arch: "arm64", runner: "macos-15"},
    {version: "15", arch: "x86_64", runner: "macos-15-intel"},
    {version: "26", arch: "arm64", runner: "macos-26"},
    {version: "26", arch: "x86_64", runner: "macos-26-intel"},
    {version: "27", arch: "arm64", runner: "xcode-27"}]')
  # Without a list of releases, or for a chip that we do not build for, there is no short
  # list of tests but an error.
  local wrong
  ! wrong="$(bash "$0" linux riscv64 2>/dev/null)" && [ -z "$wrong" ] ||
    { echo "self-test: FAIL: an unknown chip has tests" >&2; exit 1; }
  sed -i '/^lmde/d' "$floors"
  ! wrong="$(OS_FLOORS_FILE="$floors" bash "$0" linux x86_64 2>/dev/null)" && [ -z "$wrong" ] ||
    { echo "self-test: FAIL: a list of releases is missing and the tests go on" >&2; exit 1; }
  rm "$floors"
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

# On both chips, which are both released.
systems() {
  local v
  for v in $DEBIAN; do echo "system docker debian:$v deb appimage"; done
  for v in $UBUNTU; do echo "system docker ubuntu:$v deb appimage"; done
  for v in $FEDORA; do echo "system docker fedora:$v rpm appimage"; done
  for v in $LEAP; do echo "system docker opensuse/leap:$v rpm appimage"; done
  # Rolling distributions have no release to drop.
  echo "system docker opensuse/tumbleweed:latest rpm appimage"
}
# The read-only Fedora systems, as complete desktop images: nothing is added. They have
# too many layers for docker.
atomic_systems() {
  echo "system podman quay.io/fedora-ostree-desktops/silverblue:${FEDORA##* } appimage"
  echo "system podman quay.io/fedora-ostree-desktops/kinoite:${FEDORA##* } appimage"
  echo "system podman ghcr.io/ublue-os/bazzite:stable appimage"
}
# What exists only for x86_64.
x86_64_systems() {
  local v
  echo "system docker archlinux:latest appimage"
  echo "system docker gentoo/stage3:amd64-desktop-systemd appimage"
  # Debian with Linux Mint's own packages. The image has no desktop; Mint's, Cinnamon, is
  # tested on Debian below.
  for v in $LMDE; do echo "system docker linuxmintd/lmde$v-amd64:latest deb appimage"; done
}

# --- a real desktop, on x86_64 (ADR-0184) ----------------------------------------

desktops() {
  local debian="debian:${DEBIAN##* }" fedora="fedora:${FEDORA##* }" name
  for name in cinnamon xfce mate lxqt kde; do echo "desktop docker $debian $name x11"; done
  # Debian 13 is the last one whose GNOME has an X11 session.
  [[ " $DEBIAN " != *" 13 "* ]] || echo "desktop docker debian:13 gnome x11"
  for name in cinnamon gnome kde sway; do echo "desktop docker $debian $name wayland"; done
  # The newest Fedora has the newest GNOME and Plasma, whose sessions are for Wayland.
  for name in gnome kde; do echo "desktop docker $fedora $name wayland"; done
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

case "$*" in
  # The large ones first, because no two of them run at once (ADR-0294).
  "linux x86_64") atomic_systems; systems; x86_64_systems; desktops ;;
  "linux aarch64") systems ;;
  macos)
    jobs="$(macos)" # a failure ends the script here
    jq -sc . <<<"$jobs"
    ;;
  *) echo "usage: $0 linux x86_64|aarch64, or $0 macos" >&2; exit 2 ;;
esac
