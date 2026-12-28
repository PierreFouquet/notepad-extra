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

# fetch_sources <folder for downloads> <folder for the result>: makes the archive of source
# that is published next to the AppImage (#572, ADR-0279). It holds the files that
# runtime-source-<release>/files.txt lists, and that folder's README.md and build.sh. The same
# files give the same bytes. Nothing gets into the second folder unless all of it is right.
fetch_sources() {
  local from="${RUNTIME_SOURCE:-packaging/appimage/runtime-source-$APPIMAGE_RUNTIME}"
  local name="source-of-appimage-runtime-$APPIMAGE_RUNTIME" sum file url
  rm -rf "${1:?}/$name"
  while read -r sum file url; do
    [[ "$sum" != "#"* ]] || continue
    mkdir -p "$(dirname "$1/files/$file")" "$(dirname "$1/$name/$file")" || return
    fetch "$1/files/$file" "$url" "$sum" || return
    cp "$1/files/$file" "$1/$name/$file" || return
  done <"$from/files.txt"
  # The runtime's own build script names what it downloads by its sum. All of it has to be
  # in the list.
  local script sums
  script="type2-runtime-$APPIMAGE_RUNTIME/scripts/common/install-dependencies.sh"
  sums="$(tar -xzOf "$1/$name/type2-runtime-$APPIMAGE_RUNTIME.tar.gz" "$script" |
    grep -oE '[0-9a-f]{64}')" || { echo "no sums found in $script" >&2; return 1; }
  for sum in $sums; do
    grep -q "^$sum  " "$from/files.txt" ||
      { echo "the runtime is built from a file that is not in $from/files.txt: $sum" >&2; return 1; }
  done
  cp "$from/README.md" "$from/build.sh" "$1/$name/" || return
  tar --format=gnu --sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner --mode=u=rwX,go=rX \
    -cf "$2/$name.tar" -C "$1" "$name"
}

self_test() {
  T="$(mktemp -d)"
  trap 'rm -rf "${T:?}"' EXIT
  APPIMAGE_RUNTIME=1
  local script="type2-runtime-1/scripts/common/install-dependencies.sh"
  local name=source-of-appimage-runtime-1
  mkdir -p "$T/server" "$T/src/${script%/*}" "$T/list"
  echo "# a comment" >"$T/list/files.txt"
  echo readme >"$T/list/README.md"
  echo build >"$T/list/build.sh"
  RUNTIME_SOURCE="$T/list"
  # In place of the real one: `-o <file> <url>` copies what the made-up server has.
  curl() { cp "$T/server/${6##*/}" "$5"; }
  # pin <file on the server> <name in the archive>
  pin() { echo "$(sha256sum <"$T/server/$1" | cut -d' ' -f1)  $2 https://example.invalid/$1" >>"$T/list/files.txt"; }
  # runtime <sum>...: the runtime's source, whose build script names these sums.
  runtime() {
    printf 'echo "%s  file" | sha256sum -c -\n' "$@" >"$T/src/$script"
    tar -czf "$T/server/1.tar.gz" -C "$T/src" "$script"
  }
  echo libfuse >"$T/server/fuse.tar.xz"
  echo change >"$T/server/a.patch"
  local fuse
  fuse="$(sha256sum <"$T/server/fuse.tar.xz" | cut -d' ' -f1)"
  runtime "$fuse"
  pin 1.tar.gz type2-runtime-1.tar.gz
  pin fuse.tar.xz fuse.tar.xz
  pin a.patch alpine/musl/a.patch
  cp "$T/list/files.txt" "$T/files.txt"

  local case=0 out
  fail() { echo "self-test: FAIL: $1" >&2; cat "$out/log" >&2; exit 1; }
  # try <number of files that must come out> <what was tried>: in the folders of $out.
  try() {
    local status=0
    mkdir -p "$out/tools" "$out/result"
    fetch_sources "$out/tools" "$out/result" >"$out/log" 2>&1 || status=1
    [ "$(find "$out/result" -type f | wc -l)" = "$1" ] && [ "$status" = "$((1 - $1))" ] || fail "$2"
  }
  check() {
    out="$T/$((++case))"
    try "$@"
  }

  check 1 "right files give one archive"
  local first="$out/result/$name.tar"
  diff <(tar -tf "$first") - <<END || fail "the archive does not hold what is listed, sorted by name"
$name/
$name/README.md
$name/alpine/
$name/alpine/musl/
$name/alpine/musl/a.patch
$name/build.sh
$name/fuse.tar.xz
$name/type2-runtime-1.tar.gz
END
  # A second later, and with other rights for new files.
  sleep 1
  out="$T/second"
  (umask 077 && try 1 "a second build gives an archive")
  cmp -s "$first" "$out/result/$name.tar" || fail "the same files do not give the same bytes"

  # What an earlier build can leave: a download that broke off, and a file that was in its list.
  out="$T/earlier"
  mkdir -p "$out/tools/files" "$out/tools/$name"
  echo half >"$out/tools/files/fuse.tar.xz"
  echo old >"$out/tools/$name/old.patch"
  try 1 "a folder that an earlier build has used"
  cmp -s "$out/result/$name.tar" "$first" || fail "something from an earlier build is in the archive"

  # The server has another file than the one that was pinned.
  local file
  for file in 1.tar.gz fuse.tar.xz a.patch; do
    cp "$T/server/$file" "$T/right"
    echo changed >"$T/server/$file"
    check 0 "a changed $file gives nothing"
    cp "$T/right" "$T/server/$file"
  done

  # A runtime that is built from a file that is not in the list, or that names none.
  runtime "$fuse" "$(printf '%064d' 0)"
  echo "# a comment" >"$T/list/files.txt"
  pin 1.tar.gz type2-runtime-1.tar.gz
  check 0 "a runtime with a file that is not in the list gives nothing"
  runtime nothing
  echo "# a comment" >"$T/list/files.txt"
  pin 1.tar.gz type2-runtime-1.tar.gz
  check 0 "a build script without sums gives nothing"

  # A new release of the runtime without its list.
  RUNTIME_SOURCE=
  APPIMAGE_RUNTIME=2
  check 0 "a runtime without a list of its source gives nothing"
  grep -qF "packaging/appimage/runtime-source-2/files.txt" "$out/log" || fail "the missing list is not named"
  echo "self-test: ok"
}

if [ "${BASH_SOURCE[0]}" = "$0" ]; then
  [ "${1:-}" = --self-test ] || { echo "usage: $0 --self-test" >&2; exit 2; }
  self_test
fi
