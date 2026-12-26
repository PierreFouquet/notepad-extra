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
  local image="$1" attempt=1 engine answer
  read -ra engine <<<"${CONTAINER_ENGINE:-docker}"
  until answer="$("${engine[@]}" pull --quiet "$image" 2>&1)"; do
    echo "$answer" >&2
    # What docker and podman say if the registry has no such image. "not found" alone is not
    # enough: they also say it when a broken server lacks a part of an image.
    if grep -qE 'manifest unknown|repository does not exist|no matching manifest|failed to resolve reference .*: not found' \
      <<<"$answer"; then
      echo "FAILED: the registry has no $image for this machine" >&2
      return 1
    fi
    [ "$attempt" -lt 3 ] || { echo "FAILED: $image could not be downloaded" >&2; return 1; }
    echo "$image could not be downloaded, trying again in $((15 * attempt * attempt)) s" >&2
    sleep $((15 * attempt * attempt))
    attempt=$((attempt + 1))
  done
  echo "$answer"
}

# --- self-test, with a made-up registry -------------------------------------------

self_test() {
  local failures=0 calls answer steps
  calls="$(mktemp)"
  # The registry answers each try with the next line of ANSWERS, and "ok" is the image.
  docker() {
    local answer
    echo pull >>"$calls"
    answer="$(sed -n "$(grep -c pull "$calls")p" <<<"$ANSWERS")"
    echo "$answer"
    [ "$answer" = ok ]
  }
  podman() { docker "$@"; }
  sudo() { echo sudo >>"$calls"; "$@"; }
  sleep() { echo "$1" >>"$calls"; }
  # check <calls and pauses expected> <end of the output expected>
  check() {
    local output
    : >"$calls"
    output="$(pull_image debian:13 2>&1)" || output+=" (failed)"
    if [ "$(xargs <"$calls")" != "$1" ] || [[ "$output" != *"$2" ]]; then
      echo "self-test: FAIL: $(xargs <"$calls"), expected $1 and \"$2\": $output" >&2
      failures=$((failures + 1))
    fi
  }

  local ANSWERS=ok
  check "pull" ok
  CONTAINER_ENGINE="sudo podman" check "sudo pull" ok
  ANSWERS=$'502 Bad Gateway\nunexpected EOF\nok' check "pull 15 pull 60 pull" ok
  # Broken servers.
  while read -r answer; do
    ANSWERS="$answer"$'\n'"$answer"$'\n'"$answer"$'\nok' \
      check "pull 15 pull 60 pull" "debian:13 could not be downloaded (failed)"
  done <<'END'
Error response from daemon: received unexpected HTTP status: 502 Bad Gateway
Error response from daemon: failed to resolve reference "docker.io/library/debian:13": failed to do request: Head "https://registry-1.docker.io/v2/library/debian/manifests/13": dial tcp: connect: connection refused
Error response from daemon: failed to copy: httpReadSeeker: failed open: content at https://registry-1.docker.io/v2/library/debian/blobs/sha256:0 not found: not found
Error: copying system image from manifest list: writing blob: storing blob to file "/var/tmp/storage/256": happened during read: unexpected EOF
END
  # No such image: docker with its older and its newer store, podman, no such name, and not
  # for this kind of processor.
  while read -r answer; do
    ANSWERS="$answer"$'\nok' check "pull" "the registry has no debian:13 for this machine (failed)"
  done <<'END'
Error response from daemon: manifest for debian:13 not found: manifest unknown: manifest unknown
Error response from daemon: failed to resolve reference "docker.io/library/debian:13": docker.io/library/debian:13: not found
Error: initializing source docker://debian:13: reading manifest 13 in docker.io/library/debian: manifest unknown
Error response from daemon: pull access denied for debian, repository does not exist or may require 'docker login'
no matching manifest for linux/arm64/v8 in the manifest list entries
END
  rm "$calls"

  # A job that starts a container without this script still works, but with a single try:
  # `docker run` then downloads the image itself.
  steps="$(grep -oE '(pull-image|smoke-linux|smoke-desktop)\.sh "' "$ROOT/.github/workflows/packaging.yml" |
    cut -d. -f1 | xargs)"
  if [ "$steps" != "pull-image smoke-linux pull-image smoke-desktop" ]; then
    echo "self-test: FAIL: packaging.yml does not download each image first: $steps" >&2
    failures=$((failures + 1))
  fi

  [ "$failures" -eq 0 ] || { echo "self-test: $failures failure(s)" >&2; exit 1; }
  echo "self-test: ok"
}

if [ "${1:-}" = --self-test ]; then
  self_test
else
  pull_image "$1"
fi
