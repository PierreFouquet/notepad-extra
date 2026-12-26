#!/usr/bin/env bash
# Download the image of a system that the packages are tested on. A registry can fail for
# a moment, so there are up to three tries (#361, ADR-0240).
#
# Usage: packaging/pull-image.sh <container image>
#        packaging/pull-image.sh --self-test   # offline
# Requires: docker, or what CONTAINER_ENGINE names instead, as in smoke-linux.sh.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

pull_image() {
  local engine attempt=1
  read -ra engine <<<"${CONTAINER_ENGINE:-docker}"
  until "${engine[@]}" pull --quiet "$1"; do
    [ "$attempt" -lt 3 ] || { echo "FAILED: $1 could not be downloaded" >&2; return 1; }
    echo "$1 could not be downloaded, trying again in $((15 * attempt * attempt)) s" >&2
    sleep $((15 * attempt * attempt))
    attempt=$((attempt + 1))
  done
}

self_test() {
  local steps CONTAINER_ENGINE=""
  # In place of the real ones. Like docker, the first gives its reason on stderr.
  docker() {
    tries=$((tries + 1))
    [ "$tries" -eq "$works" ] || { echo "docker $*: 502 Bad Gateway" >&2; return 1; }
    echo "docker $*"
  }
  sudo() { echo "sudo $*"; }
  sleep() { echo "sleep $*"; }
  # check <the try that works>: compare the log with the one on standard input.
  check() {
    local works="$1" tries=0
    diff - <(pull_image debian:13 2>&1 || echo "status $?") ||
      { echo "self-test: FAIL: the log differs (<: expected) if try $works works" >&2; exit 1; }
  }
  check 1 <<<"docker pull --quiet debian:13"
  CONTAINER_ENGINE="sudo podman" check 1 <<<"sudo podman pull --quiet debian:13"
  local two_failures="docker pull --quiet debian:13: 502 Bad Gateway
debian:13 could not be downloaded, trying again in 15 s
sleep 15
docker pull --quiet debian:13: 502 Bad Gateway
debian:13 could not be downloaded, trying again in 60 s
sleep 60"
  check 3 <<<"$two_failures
docker pull --quiet debian:13"
  check 4 <<<"$two_failures
docker pull --quiet debian:13: 502 Bad Gateway
FAILED: debian:13 could not be downloaded
status 1"

  # A job without this script still works, but with a single try: `docker run` then
  # downloads the image itself.
  steps="$(sed -nE 's/^ *(- )?(run: )?bash packaging\/(pull-image|smoke-linux|smoke-desktop)\.sh [^-].*/\3/p' \
    "$ROOT/.github/workflows/packaging.yml" | xargs)"
  [ "$steps" = "pull-image smoke-linux pull-image smoke-desktop" ] ||
    { echo "self-test: FAIL: packaging.yml does not download each image first: $steps" >&2; exit 1; }
  echo "self-test: ok"
}

if [ "${1:-}" = --self-test ]; then self_test; else pull_image "$1"; fi
