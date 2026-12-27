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
# Needs the crate in cargo's registry, where any build of the app puts it, or
# `cargo fetch --locked`. Requires: cargo, jq (check), rustfmt, diff.
set -euo pipefail

cd "$(dirname "$0")/.."
export LC_ALL=C

OURS=crates/iced/src/text_editor.rs

upstream() { # the path of iced's own text_editor.rs
  local manifest
  manifest=$(cargo metadata --locked --offline --format-version 1 |
    jq -r '.packages[] | select(.name == "iced_widget") | .manifest_path') || {
    echo "error: cargo cannot find iced's source; run \`cargo fetch --locked\` first" >&2
    return 1
  }
  if [ "$(printf '%s\n' "$manifest" | grep -c .)" -ne 1 ]; then
    echo "error: expected one iced_widget in Cargo.lock, found: ${manifest:-none}" >&2
    return 1
  fi
  echo "${manifest%Cargo.toml}src/text_editor.rs"
}

compare() { # compare THEIRS OURS: fails and lists the blocks without a marker
  local theirs=$1 ours=$2 tmp marks hunks line from to kind first last found mark rc=0
  [ -f "$theirs" ] || { echo "error: iced's file is not there: $theirs" >&2; return 1; }
  [ -f "$ours" ] || { echo "error: our file is not there: $ours" >&2; return 1; }
  tmp=$(mktemp)
  if ! rustfmt --edition 2024 --emit stdout --quiet <"$theirs" >"$tmp"; then
    echo "error: rustfmt cannot format $theirs" >&2
    rm -f "$tmp"
    return 1
  fi
  # diff exits with 1 if the files differ, and with 2 if it could not compare them.
  hunks=$(diff "$tmp" "$ours") || [ $? -eq 1 ] || { rm -f "$tmp"; return 1; }
  rm -f "$tmp"
  marks=$(grep -nE '^[[:space:]]*// NOTEPAD-EXTRA\(#[0-9]+\)$' "$ours" | cut -d: -f1) || true
  # Of diff's output, only the lines such as `12,14c15` or `7d6` are needed.
  while IFS= read -r line; do
    [[ $line =~ ^([0-9,]+)([acd])([0-9]+)(,([0-9]+))?$ ]] || continue
    from=${BASH_REMATCH[1]} kind=${BASH_REMATCH[2]}
    first=${BASH_REMATCH[3]} last=${BASH_REMATCH[5]:-${BASH_REMATCH[3]}}
    if [ "$kind" = d ]; then
      echo "$ours:$first: lines of iced's are left out after this line, without a marker (iced's lines $from, formatted)" >&2
      rc=1
      continue
    fi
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
