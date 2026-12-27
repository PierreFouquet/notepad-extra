#!/usr/bin/env bash
# Our copy of iced's `text_editor` must say where it differs from iced's (#266): ADR-0068.
#
# Compares crates/iced/src/text_editor.rs with the file of the iced_widget release that
# Cargo.lock names, after formatting that one as ours is formatted. Every block of lines
# that differs needs a `// NOTEPAD-EXTRA(#NN)` line in it. A marker beside the block, with
# a line in between that is the same in both files, does not count. Where lines of iced's
# are left out, the marker goes where they were.
#
# Usage:
#   scripts/editor-marks.sh [check]
#   scripts/editor-marks.sh --self-test
#
# The comparison is git's own, so that it is the same on every system: another diff program
# can cut the blocks elsewhere. Needs every crate of Cargo.lock in cargo's registry: run
# `cargo fetch --locked` once. Requires: cargo, jq (check), rustfmt, git.
set -euo pipefail

cd "$(dirname "$0")/.."
export LC_ALL=C

OURS=crates/iced/src/text_editor.rs

upstream() { # the path of iced's own text_editor.rs
  local manifest
  manifest=$(cargo metadata --locked --offline --format-version 1 |
    jq -r '.packages[] | select(.name == "iced_widget") | .manifest_path' |
    tr -d '\r') || { # jq for Windows ends its lines with CR and LF
    echo "error: cargo cannot find iced's source; run \`cargo fetch --locked\` first" >&2
    return 1
  }
  if [ "$(printf '%s\n' "$manifest" | grep -c .)" -ne 1 ]; then
    echo "error: expected one iced_widget in Cargo.lock, found: ${manifest:-none}" >&2
    return 1
  fi
  echo "${manifest%Cargo.toml}src/text_editor.rs"
}

git_diff() ( # git_diff DIR: compares DIR/theirs with DIR/ours, whatever git is set up to do
  # Without this, a setting of the user or the repository could move or hide the blocks.
  unset "${!GIT_@}"
  export HOME=$1 XDG_CONFIG_HOME=$1 GIT_CONFIG_NOSYSTEM=1 GIT_ATTR_NOSYSTEM=1
  export GIT_CEILING_DIRECTORIES=${1%/*}
  cd "$1" &&
    git diff --no-index --no-color --no-ext-diff --no-textconv \
      --diff-algorithm=histogram --indent-heuristic -U0 theirs ours
)

compare() { # compare THEIRS OURS: fails and lists the blocks without a marker
  local theirs=$1 ours=$2 tmp marks hunks line from kind first last found mark
  local status=0 blocks=0 rc=0
  [ -f "$theirs" ] || { echo "error: iced's file is not there: $theirs" >&2; return 1; }
  [ -f "$ours" ] || { echo "error: our file is not there: $ours" >&2; return 1; }
  tmp=$(mktemp -d)
  if ! rustfmt --edition 2024 --emit stdout --quiet <"$theirs" >"$tmp/theirs" ||
    [ ! -s "$tmp/theirs" ]; then
    echo "error: rustfmt cannot format $theirs" >&2
    rm -rf "$tmp"
    return 1
  fi
  cp "$ours" "$tmp/ours"
  # git exits with 1 if the files differ, and with more if it could not compare them.
  hunks=$(git_diff "$tmp") || status=$?
  rm -rf "$tmp"
  if [ $status -gt 1 ]; then
    echo "error: git cannot compare $theirs with $ours" >&2
    return 1
  fi
  marks=$(grep -nE '^[[:space:]]*// NOTEPAD-EXTRA\(#[0-9]+\)$' "$ours" | cut -d: -f1) || true
  # Of git's output, only the lines such as `@@ -12,3 +14 @@` are needed: where the block is
  # in iced's file and in ours, each with its first line and how many there are (1 if left out).
  while IFS= read -r line; do
    [[ $line =~ ^@@\ -([0-9]+)(,([0-9]+))?\ \+([0-9]+)(,([0-9]+))?\ @@ ]] || continue
    blocks=$((blocks + 1))
    from=${BASH_REMATCH[1]}
    [ "${BASH_REMATCH[3]:-1}" -le 1 ] || from=$from-$((from + BASH_REMATCH[3] - 1))
    first=${BASH_REMATCH[4]}
    if [ "${BASH_REMATCH[6]:-1}" -eq 0 ]; then
      echo "$ours:$first: lines of iced's are left out after this line, without a marker (iced's lines $from, formatted)" >&2
      rc=1
      continue
    fi
    last=$((first + ${BASH_REMATCH[6]:-1} - 1))
    found=0
    for mark in $marks; do
      if [ "$mark" -ge "$first" ] && [ "$mark" -le "$last" ]; then
        found=1
        break
      fi
    done
    if [ $found -eq 0 ]; then
      to=""
      [ "$last" -eq "$first" ] || to=" to $last"
      echo "$ours:$first: differs from iced's file without a marker (line $first$to)" >&2
      rc=1
    fi
  done <<<"$hunks"
  if [ $status -eq 1 ] && [ $blocks -eq 0 ]; then
    echo "error: $ours differs from iced's file, but git names no block" >&2
    return 1
  fi
  if [ $rc -ne 0 ]; then
    echo "Put \`// NOTEPAD-EXTRA(#NN)\` into each of these blocks, with the issue's number, and see crates/iced/VENDORED.md." >&2
  fi
  return $rc
}

self_test() {
  local tmp failed=0
  tmp=$(mktemp -d)
  printf '%s\n' 'fn a() {' '    one();' '    two();' '    three();' '}' >"$tmp/theirs.rs"

  expect() { # expect NAME STATUS TEXT LINE...: compares our file made of LINEs
    local name=$1 want=$2 text=$3 got=0 out
    shift 3
    printf '%s\n' "$@" >"$tmp/ours.rs"
    out=$(compare "${THEIRS:-$tmp/theirs.rs}" "$tmp/ours.rs" 2>&1) || got=$?
    if [ "$got" -ne "$want" ] || [[ $out != *"$text"* ]]; then
      echo "self-test failed: $name: status $got, output: $out" >&2
      failed=1
    fi
  }
  local mark='    // NOTEPAD-EXTRA(#1)'

  expect "the same file" 0 "" 'fn a() {' '    one();' '    two();' '    three();' '}'
  expect "an unmarked change" 1 "ours.rs:3: differs" \
    'fn a() {' '    one();' '    other();' '    three();' '}'
  expect "a marked change" 0 "" \
    'fn a() {' '    one();' "$mark" '    other();' '    three();' '}'
  expect "a marker with text after it" 1 "ours.rs:3: differs" \
    'fn a() {' '    one();' "$mark: why" '    other();' '    three();' '}'
  expect "a marker one line too far" 1 "ours.rs:4: differs" \
    'fn a() {' "$mark" '    one();' '    other();' '    three();' '}'
  expect "a line left out" 1 "ours.rs:2: lines of iced's are left out" \
    'fn a() {' '    one();' '    three();' '}'
  expect "a line left out, marked" 0 "" \
    'fn a() {' '    one();' "$mark" '    three();' '}'
  # One line, which rustfmt spreads over five.
  echo 'fn a() { one(); two(); three(); }' >"$tmp/dense.rs"
  THEIRS=$tmp/dense.rs expect "only the format differs" 0 "" \
    'fn a() {' '    one();' '    two();' '    three();' '}'
  THEIRS=$tmp/none.rs expect "iced's file is missing" 1 "iced's file is not there" 'fn a() {}'
  expect "a marker after the block" 1 "ours.rs:3: differs" \
    'fn a() {' '    one();' '    other();' '    three();' "$mark" '}'
  expect "a marker further down in the block" 0 "" \
    'fn a() {' '    one();' '    // why' "$mark" '    other();' '    three();' '}'
  echo 'fn a( {' >"$tmp/broken.rs"
  THEIRS=$tmp/broken.rs expect "iced's file cannot be formatted" 1 "rustfmt cannot format" \
    "$mark" 'fn a() {}'
  rustfmt() { :; }
  expect "the formatted file is empty" 1 "rustfmt cannot format" "$mark" 'fn a() {}'
  unset -f rustfmt
  local real
  real=$(declare -f git_diff)
  git_diff() { echo "1c1" && return 1; }
  expect "no block is recognised" 1 "git names no block" 'fn a() {}'
  eval "$real"
  # With three lines of context, the marker after the block would be in it.
  printf '[diff]\n\tcontext = 3\n\tinterHunkContext = 9\n' >"$tmp/.gitconfig"
  # rustup looks for its toolchains below HOME.
  RUSTUP_HOME=${RUSTUP_HOME:-$HOME/.rustup} HOME=$tmp GIT_CONFIG_GLOBAL=$tmp/.gitconfig \
    GIT_DIFF_OPTS=--unified=3 GIT_EXTERNAL_DIFF=true expect "git's settings change nothing" 1 "ours.rs:3: differs" \
    'fn a() {' '    one();' '    other();' '    three();' "$mark" '}'

  rm -rf "$tmp"
  [ $failed -eq 0 ] && echo "editor-marks self-test: ok"
  return $failed
}

case "${1:-check}" in
  check)
    theirs=$(upstream)
    compare "$theirs" "$OURS"
    echo "$OURS: every difference from iced's file has its marker"
    ;;
  --self-test) self_test ;;
  *) echo "usage: $0 [check | --self-test]" >&2; exit 2 ;;
esac
