#!/usr/bin/env bash
# The downloads of the AppImage build, each checked against its sum. build-appimage.sh reads
# this file, with the names of packaging/tool-versions.env set.
#
# Usage: bash packaging/appimage/fetch.sh --self-test    # offline
set -euo pipefail

# fetch <file> <url> <sha256>: downloads the file, unless it is there already with that sum.
fetch() {
  echo "$3  $1" | sha256sum --check --status 2>/dev/null && return
  echo "==> fetching $2"
  curl -fsSL --retry 5 -o "$1" "$2" || return
  echo "$3  $1" | sha256sum --check --quiet
}

# fetch_sources <folder for downloads> <folder for the result>: the source that is published
# next to the AppImage (#572, ADR-0279). Nothing gets into the second folder unless all of it
# is right.
fetch_sources() {
  local runtime="source-of-appimage-runtime-$APPIMAGE_RUNTIME.tar.gz"
  local libfuse="source-of-appimage-libfuse-$LIBFUSE.tar.xz"
  local squashfuse="source-of-appimage-squashfuse-$SQUASHFUSE.tar.gz"
  fetch "$1/$runtime" "https://github.com/AppImage/type2-runtime/archive/refs/tags/$APPIMAGE_RUNTIME.tar.gz" "$APPIMAGE_RUNTIME_SOURCE_SHA256" || return
  fetch "$1/$libfuse" "https://github.com/libfuse/libfuse/releases/download/fuse-$LIBFUSE/fuse-$LIBFUSE.tar.xz" "$LIBFUSE_SHA256" || return
  fetch "$1/$squashfuse" "https://github.com/vasi/squashfuse/archive/$SQUASHFUSE.tar.gz" "$SQUASHFUSE_SHA256" || return
  # The runtime's own build script says what it is built with.
  local script built line
  script="type2-runtime-$APPIMAGE_RUNTIME/scripts/common/install-dependencies.sh"
  built="$(tar -xzOf "$1/$runtime" "$script")" || return
  for line in "$LIBFUSE_SHA256  fuse-$LIBFUSE.tar.xz" "$SQUASHFUSE_SHA256  $SQUASHFUSE.tar.gz"; do
    grep -qF "$line" <<<"$built" ||
      { echo "the runtime $APPIMAGE_RUNTIME is not built with '$line': see packaging/tool-versions.env" >&2; return 1; }
  done
  cp "$1/$runtime" "$1/$libfuse" "$1/$squashfuse" "$2/"
}

self_test() {
  T="$(mktemp -d)"
  trap 'rm -rf "${T:?}"' EXIT
  APPIMAGE_RUNTIME=1 LIBFUSE=2 SQUASHFUSE=3
  local script="type2-runtime-1/scripts/common/install-dependencies.sh" libfuse squashfuse
  mkdir -p "$T/server" "$T/src/${script%/*}"
  echo libfuse >"$T/server/fuse-2.tar.xz"
  echo squashfuse >"$T/server/3.tar.gz"
  libfuse="$(sha256sum <"$T/server/fuse-2.tar.xz" | cut -d' ' -f1)"
  squashfuse="$(sha256sum <"$T/server/3.tar.gz" | cut -d' ' -f1)"
  # In place of the real one: `-o <file> <url>` copies what the made-up server has.
  curl() { cp "$T/server/${6##*/}" "$5"; }
  # runtime <line>...: the runtime's source, with these lines in its build script.
  runtime() {
    printf '%s\n' "$@" >"$T/src/$script"
    tar -czf "$T/server/1.tar.gz" -C "$T/src" "$script"
    APPIMAGE_RUNTIME_SOURCE_SHA256="$(sha256sum <"$T/server/1.tar.gz" | cut -d' ' -f1)"
    LIBFUSE_SHA256="$libfuse" SQUASHFUSE_SHA256="$squashfuse"
  }
  # check <number of files that must come out> <what was tried>
  local fuse="$libfuse  fuse-2.tar.xz" squash="$squashfuse  3.tar.gz" case=0
  check() {
    local out status=0
    out="$T/$((++case))"
    mkdir -p "$out/tools" "$out/result"
    fetch_sources "$out/tools" "$out/result" >"$out/log" 2>&1 || status=1
    [ "$(find "$out/result" -type f | wc -l)" = "$1" ] && [ "$status" = "$(($1 == 0))" ] ||
      { echo "self-test: FAIL: $2" >&2; cat "$out/log" >&2; exit 1; }
  }
  runtime "$fuse" "$squash"
  check 3 "right sums give three files"
  # Another file under that name in the folder for downloads, such as half of one.
  local libfuse_file="source-of-appimage-libfuse-2.tar.xz"
  echo half >"$T/1/tools/$libfuse_file"
  case=0
  check 3 "a broken file from an earlier build does not stop the next one"
  cmp "$T/1/result/$libfuse_file" "$T/server/fuse-2.tar.xz" >&2 ||
    { echo "self-test: FAIL: a broken file from an earlier build is not fetched again" >&2; exit 1; }
  # The server has another file than the one that was pinned.
  local file pin
  runtime "$fuse" "$squash"
  pin="$APPIMAGE_RUNTIME_SOURCE_SHA256"
  runtime "$fuse" "$squash" "# changed"
  APPIMAGE_RUNTIME_SOURCE_SHA256="$pin"
  check 0 "a changed 1.tar.gz gives nothing"
  for file in fuse-2.tar.xz 3.tar.gz; do
    cp -r "$T/server" "$T/right"
    runtime "$fuse" "$squash"
    echo changed >>"$T/server/$file"
    check 0 "a changed $file gives nothing"
    rm -r "${T:?}/server"
    mv "$T/right" "$T/server"
  done
  runtime "$squash"
  check 0 "a runtime with another libfuse gives nothing"
  runtime "$fuse"
  check 0 "a runtime with another squashfuse gives nothing"
  echo "self-test: ok"
}

if [ "${BASH_SOURCE[0]}" = "$0" ]; then
  [ "${1:-}" = --self-test ] || { echo "usage: $0 --self-test" >&2; exit 2; }
  self_test
fi
