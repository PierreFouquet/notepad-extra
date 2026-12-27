#!/usr/bin/env bash
# Checks the licences of all our dependencies and lists the ones in the Linux build (#17).
#
# The list is for the people who package the app for the distributions that build from
# source (Debian #7, Fedora/RHEL #8, openSUSE #12, Gentoo #13). It is made from what
# `cargo metadata` says about the crates.
#
# Many crates offer a choice of licences. A crate passes if at least one choice is made up
# only of licences in the ALLOWED list below. One that comes *only* under a copyleft
# licence fails, until a person decides about it: ADR-0097.
#
# The code and the font that we have copied into this repository (iced's `text_editor`,
# DejaVu Sans Mono) are not dependencies. They are in THIRD-PARTY.md (#77).
#
# Usage:
#   scripts/license-audit.sh              # print the inventory + summary to stdout
#   scripts/license-audit.sh --write      # (re)generate packaging/CRATE-LICENSES.md
#   scripts/license-audit.sh --check      # for CI: fail if that file is out of date
#   scripts/license-audit.sh --self-test  # the script's own test, offline
#
# In every other mode the script also fails if a crate needs a person to look at its licence.
# That goes for every crate in Cargo.lock, whatever system it is for: ADR-0265.
#
# Platform: the list is for Linux on x86_64, whatever machine this runs on, or for the
# target in TARGET=<triple>. Crates that only Windows or macOS uses (windows-sys,
# core-foundation, …) are not on it.
#
# cargo works offline here. With LICENSE_AUDIT_ONLINE=1, as in CI, it may first fetch the
# registry index and the crates that it lacks. Building the app is not enough to have them
# all, because the ones that only the tests or another system use are checked too.
#
# Requires: cargo, jq.
set -euo pipefail

cd "$(dirname "$0")/.."

# Sort in the same way on every machine, or `--check` in CI would reject a list that was
# generated elsewhere. In most locales glibc ignores punctuation when it sorts (tiny-xlib
# after tinyvec_macros). In the C locale it compares byte by byte (tiny-xlib before
# tinystr).
export LC_ALL=C

TARGET="${TARGET:-x86_64-unknown-linux-gnu}"
OUT="packaging/CRATE-LICENSES.md"

# Licences that are compatible with GPL-3.0-or-later and accepted by Debian and Fedora.
# Add one only after checking all of that (ADR-0097). BSL-1.0: ADR-0204.
ALLOWED='{
  "MIT":1,"Apache-2.0":1,"Apache-2.0 WITH LLVM-exception":1,
  "BSD-2-Clause":1,"BSD-3-Clause":1,"ISC":1,
  "Zlib":1,"0BSD":1,"Unlicense":1,"Unicode-3.0":1,
  "CC0-1.0":1,"BSL-1.0":1
}'

command -v jq >/dev/null || { echo "error: jq is required" >&2; exit 2; }

self_test() {
  local dir list review lacking
  dir="$(mktemp -d)"
  # A Mac, on which cargo knows one crate. Its name is the target that cargo is asked for.
  cat >"$dir/rustc" <<'EOF'
#!/usr/bin/env bash
echo 'host: aarch64-apple-darwin'
EOF
  cat >"$dir/cargo" <<'EOF'
#!/usr/bin/env bash
printf '{"workspace_members": [], "packages": [{"id": "1", "name": "%s", "version": "1.0.0", "license": "MIT"}]}' "${!#}"
EOF
  # jq for Windows ends its lines with CR and LF.
  cat >"$dir/jq" <<EOF
#!/usr/bin/env bash
"$(command -v jq)" "\$@" | awk '{ printf "%s\r\n", \$0 }'
EOF
  chmod +x "$dir"/*
  list="$(PATH="$dir:$PATH" TARGET='' bash scripts/license-audit.sh
    PATH="$dir:$PATH" TARGET=x86_64-pc-windows-msvc bash scripts/license-audit.sh)"
  # Now cargo knows a crate for each of these lines, but only an optional feature uses them,
  # and not on Linux. The empty line is one without a licence.
  cat >"$dir/cargo" <<'EOF'
#!/usr/bin/env bash
[[ $* == *--all-features* && $* != *--filter-platform* ]] ||
  { echo '{"workspace_members": [], "packages": []}'; exit; }
jq -Rn '{workspace_members: [], packages: [inputs | {id: ., name: "crate", version: "1.0.0", license: (if . == "" then null else . end)}]}' <<'LICENCES'
MIT OR GPL-2.0-only
GPL-2.0-only/MIT
GPL-2.0-only / MIT
MIT OR Zlib AND GPL-2.0-only
GPL-2.0-only OR Apache-2.0 WITH LLVM-exception
(MIT OR GPL-2.0-only) AND Zlib
Zlib AND (GPL-2.0-only OR MIT)
GPL-2.0-only OR ((GPL-2.0-only OR MIT) AND Zlib)
(MIT OR Apache-2.0) AND GPL-2.0-only
GPL-2.0-only AND (MIT OR Apache-2.0)
GPL-2.0-only OR ((MIT OR Zlib) AND GPL-2.0-only)
MIT/Apache-2.0 AND GPL-2.0-only
MIT WITH LLVM-exception
(MIT OR Zlib
MIT OR Zlib)
MIT OR OR WITH Zlib
MIT OR Zlib WITH WITH
MIT or Zlib

LICENCES
EOF
  review="$(PATH="$dir:$PATH" bash scripts/license-audit.sh 2>&1 >/dev/null || echo "exit status $?")"
  # Now cargo lacks a crate, but none that Linux uses. The second run may use the network.
  cat >"$dir/cargo" <<'EOF'
#!/usr/bin/env bash
case "$*" in *--filter-platform*) echo '{"workspace_members": [], "packages": []}' ;; *) exit 101 ;; esac
EOF
  lacking="$(for online in '' 1; do
    PATH="$dir:$PATH" LICENSE_AUDIT_ONLINE=$online bash scripts/license-audit.sh 2>&1 >/dev/null || echo "exit status $?"
  done)"
  # Now Cargo.lock is out of date, which cargo only says with --locked.
  cat >"$dir/cargo" <<'EOF'
#!/usr/bin/env bash
[[ $* != *--locked* ]] || exit 101
echo '{"workspace_members": [], "packages": []}'
EOF
  if outdated="$(PATH="$dir:$PATH" bash scripts/license-audit.sh 2>&1)"; then
    echo "self-test: an outdated Cargo.lock was not noticed" >&2; exit 1
  fi
  [[ $outdated == *'run `cargo check` first'* ]] ||
    { echo "self-test: no word on what to do about an outdated Cargo.lock: $outdated" >&2; exit 1; }
  rm -r "$dir"
  diff <(grep ' 1\.0\.0 ' <<<"$list") - <<'EOF' || { echo "self-test: the lists differ (>: expected)" >&2; exit 1; }
| x86_64-unknown-linux-gnu | 1.0.0 | MIT |
| x86_64-pc-windows-msvc | 1.0.0 | MIT |
EOF
  diff <(grep . <<<"$review") - <<'EOF' || { echo "self-test: not the licences that need a review (>: expected)" >&2; exit 1; }
error: 11 crate(s) need a manual licence review:
  crate 1.0.0 — (MIT OR Apache-2.0) AND GPL-2.0-only
  crate 1.0.0 — (MIT OR Zlib
  crate 1.0.0 — GPL-2.0-only AND (MIT OR Apache-2.0)
  crate 1.0.0 — GPL-2.0-only OR ((MIT OR Zlib) AND GPL-2.0-only)
  crate 1.0.0 — MIT OR OR WITH Zlib
  crate 1.0.0 — MIT OR Zlib WITH WITH
  crate 1.0.0 — MIT OR Zlib)
  crate 1.0.0 — MIT WITH LLVM-exception
  crate 1.0.0 — MIT or Zlib
  crate 1.0.0 — MIT/Apache-2.0 AND GPL-2.0-only
  crate 1.0.0 — NONE
exit status 1
EOF
  [[ $lacking == *LICENSE_AUDIT_ONLINE=1*"exit status 1"*"exit status 1" &&
     $(grep -c LICENSE_AUDIT_ONLINE <<<"$lacking") == 1 ]] ||
    { echo "self-test: cargo lacked a crate, but the script did not fail twice, first with a hint: $lacking" >&2; exit 1; }
  echo "self-test: ok"
}
if [ "${1:-}" = --self-test ]; then
  self_test
  exit
fi

[ -n "${LICENSE_AUDIT_ONLINE:-}" ] || export CARGO_NET_OFFLINE=true

JQ='
  def allowed: '"$ALLOWED"';
  # Whether we may use a crate under this SPDX expression. Each licence becomes 1 if it is
  # allowed and 0 if not. Then the innermost brackets become one digit, again and again,
  # until only the answer is left. An expression that cannot be read never ends as 1.
  def digit(f): if f then "1" else "0" end;
  def work_out:
    # AND comes before OR, so a bracket is 1 if one of the parts between its ORs has no 0.
    sub("\\((?<e>[01]( (AND|OR) [01])*)\\)";
        .e | digit(any(splits(" OR "); contains("0") | not))) as $shorter
    | if $shorter == . then . else $shorter | work_out end;
  def passes:
    gsub("(?<l>[A-Za-z0-9.+-]+( WITH [A-Za-z0-9.+-]+)?)";
         .l | if IN(split(" ")[0, 2]; "AND", "OR", "WITH") then . else digit(allowed[.]) end)
    # The old way to write a choice, MIT/Zlib. Before AND, because that is stricter.
    | gsub("(?<c>[01]( ?/ ?[01])+)"; .c | digit(contains("1")))
    | "(\(.))" | work_out == "1";
  (.workspace_members) as $ws
  | .packages[]
  | select(.id as $id | ($ws | index($id)) | not)
  | (.license // "NONE") as $license
  | [($license | if passes then "OK" else "REVIEW" end), .name, .version, $license]
  | @tsv
'

# Prints one line for each crate that is not ours, sorted by name:
# status<TAB>name<TAB>version<TAB>license, where the status is OK or REVIEW.
# The options go to `cargo metadata` and choose the crates.
crates() {
  # jq for Windows ends its lines with CR and LF.
  # --locked: an outdated Cargo.lock would be checked with other versions than it names.
  cargo metadata --locked --format-version 1 "$@" | jq -r "$JQ" | tr -d '\r' | sort -t$'\t' -k2,2 || {
    echo 'If Cargo.lock is out of date, run `cargo check` first.' >&2
    [ -n "${LICENSE_AUDIT_ONLINE:-}" ] ||
      echo "If cargo lacks a crate, run this again with LICENSE_AUDIT_ONLINE=1 to download it." >&2
    return 1
  }
}

rows="$(crates --filter-platform "$TARGET")"
# Without --all-features, cargo leaves out the crates that only an optional feature uses.
review="$(crates --all-features | awk -F'\t' '$1=="REVIEW"')"
total="$(wc -l <<<"$rows" | tr -d ' ')"

# Build the Markdown report to stdout.
render() {
  cat <<EOF
<!-- GENERATED by scripts/license-audit.sh — do not edit by hand. -->
# Crate licence inventory

Canonical licence record of Notepad Extra's **crate dependencies**, for the
source-built distro packages (Debian #7, Fedora/RHEL #8, openSUSE #12,
Gentoo #13) and the umbrella dependency strategy (#17). Regenerate with
\`scripts/license-audit.sh --write\`.

- **Resolved for target:** \`$TARGET\` (the Linux source distros' build target;
  Windows/macOS-only crates are excluded).
- **External crates:** $total (the three workspace crates are ours, GPL-3.0-or-later).
- **Vendored code + font** (iced \`text_editor\` fork, DejaVu Sans Mono) are not
  crates — see [THIRD-PARTY.md](../THIRD-PARTY.md) (#77).
- **Per-distro dependency lists** (Gentoo \`CRATES=\`, RPM bundled \`Provides:\`)
  live in [deps/](deps/), generated by \`scripts/packaging-deps.sh\`.

Every crate below is licensed under a permissive, GPL-3.0-or-later-compatible
licence that Debian (DFSG) and Fedora both accept. Dual \`… OR …\` crates are
shipped under their permissive branch.

## Summary by licence

| SPDX expression | Crates |
| --- | ---: |
EOF
  awk -F'\t' '{c[$4]++} END{for(k in c) printf "| %s | %d |\n", k, c[k]}' <<<"$rows" \
    | sort -t'|' -k3 -rn
  cat <<EOF

## Inventory

| Crate | Version | SPDX licence |
| --- | --- | --- |
EOF
  awk -F'\t' '{printf "| %s | %s | %s |\n", $2, $3, $4}' <<<"$rows"
}

case "${1:-}" in
  --write)
    render > "$OUT"
    echo "wrote $OUT ($total crates)"
    ;;
  --check)
    if ! diff -u "$OUT" <(render) ; then
      echo "error: $OUT is stale — run scripts/license-audit.sh --write" >&2
      exit 1
    fi
    echo "$OUT is up to date ($total crates)"
    ;;
  ""|--print)
    render
    ;;
  *)
    echo "usage: $0 [--print | --write | --check | --self-test]" >&2
    exit 2
    ;;
esac

# Fail if there is a crate whose licence a person has to look at.
if [ -n "$review" ]; then
  echo >&2
  echo "error: $(wc -l <<<"$review" | tr -d ' ') crate(s) need a manual licence review:" >&2
  awk -F'\t' '{printf "  %s %s — %s\n", $2, $3, $4}' <<<"$review" >&2
  exit 1
fi
