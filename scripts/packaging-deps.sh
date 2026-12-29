#!/usr/bin/env bash
# Lists of our dependencies for the distributions that build from source (#17).
#
# Each of them wants the list in a format of its own. Two of these lists follow from
# `Cargo.lock` alone, so they are generated here offline and committed (ADR-0205):
#
#   gentoo   -> packaging/deps/gentoo-crates.txt      (cargo.eclass CRATES= list)
#   rpm      -> packaging/deps/rpm-bundled-provides.txt (Fedora/openSUSE
#               `Provides: bundled(crate(name)) = version`)
#
# Two more need the network, for the sources of the crates or for Debian's archive. A
# packager runs them when needed:
#
#   vendor      -> a `cargo vendor` tree + the `.cargo/config.toml` snippet the
#                  SRPM/ebuild builds against (Fedora/openSUSE/Gentoo).
#   debian-gap  -> for #7: which crates Debian already has as `rust-*` source
#                  packages, and which the Debian Rust team must still package
#                  (vendoring is discouraged on Debian).
#
# Licences are not covered here: scripts/license-audit.sh does that for the crates, and
# THIRD-PARTY.md for the code, the languages and the font we have copied into this
# repository (#77).
#
# Usage:
#   scripts/packaging-deps.sh [all]        # (re)generate both offline lists
#   scripts/packaging-deps.sh gentoo|rpm   # just one
#   scripts/packaging-deps.sh --check      # for CI: fail if either is out of date
#   scripts/packaging-deps.sh vendor [DIR] # NETWORK: build the vendor tree
#   scripts/packaging-deps.sh debian-gap   # NETWORK: Debian availability report
#   scripts/packaging-deps.sh --self-test  # the script's own test, offline
#
# Which crates (ADR-0265):
#
#   gentoo      every crate from crates.io in Cargo.lock, whatever system it is for,
#               because cargo does not build the app if one is missing
#   rpm         what the release build uses: the normal and build dependencies
#   debian-gap  every crate that building and testing the app uses
#
# The last two are for Linux on x86_64, whatever machine this runs on, or for the target
# in TARGET=, which matters for the RPM list on some processors, such as ppc64le, s390x and
# loong64: there the program has `errno` too. A packager who vendors *all* platforms, as
# plain `cargo vendor` does, should regenerate the RPM list from the vendor tree; see
# `vendor` below.
#
# cargo works offline here. With PACKAGING_DEPS_ONLINE=1, as in CI, it may first fetch the
# registry index and the crates that it lacks. Building the app is not enough to have them
# all, because it also reads about the ones that only the tests use.
#
# Requires: cargo, jq (+ curl for debian-gap).
set -euo pipefail

cd "$(dirname "$0")/.."

# Sort in the same way on every machine, or `--check` in CI would reject a list that was
# generated elsewhere. In most locales glibc ignores punctuation when it sorts. In the C
# locale it compares byte by byte.
export LC_ALL=C

TARGET="${TARGET:-x86_64-unknown-linux-gnu}"
DEPS_DIR="packaging/deps"
GENTOO_OUT="$DEPS_DIR/gentoo-crates.txt"
RPM_OUT="$DEPS_DIR/rpm-bundled-provides.txt"

command -v jq >/dev/null || { echo "error: jq is required" >&2; exit 2; }

# For after a failed cargo, whose own advice for an outdated Cargo.lock is about --locked.
lock_hint() { echo 'If Cargo.lock is out of date, run `cargo check` first.' >&2; }

# External packages of the target, offline, as sorted "name<TAB>version<TAB>patched".
# "patched" is 1 for a copy under vendor/ (#149) and 0 for a crate from crates.io.
crate_rows() {
  [ -n "${PACKAGING_DEPS_ONLINE:-}" ] || local -x CARGO_NET_OFFLINE=true
  # jq for Windows ends its lines with CR and LF.
  # --locked: an outdated Cargo.lock would be listed with other versions than it names.
  cargo metadata --locked --format-version 1 --filter-platform "$TARGET" \
    | jq -r '
        (.workspace_members) as $ws
        | .packages[]
        | select(.id as $id | ($ws | index($id)) | not)
        | select(.source == null or (.source | test("registry.*crates.io")))
        | "\(.name)\t\(.version)\t\(if .source == null then 1 else 0 end)"' \
    | tr -d '\r' | sort -u || { local status=$?; lock_hint; return "$status"; }
}

# The rows of $rows that are part of the program or help to build it: without the crates
# that only the tests use. A copy under vendor/ is part of it.
bundled_rows() {
  [ -n "${PACKAGING_DEPS_ONLINE:-}" ] || local -x CARGO_NET_OFFLINE=true
  local built
  built="$(cargo tree --package notepad-iced --edges normal,build --target "$TARGET" \
    --prefix none --format '{p}')" || return
  # cargo writes "name v1.0.0", and more behind it for some.
  awk 'NR == FNR { built[$1 "\t" substr($2, 2)]; next } ($1 "\t" $2) in built' \
    <(echo "$built") <(echo "$rows")
}

# Every crate from crates.io in Cargo.lock, as sorted "name<TAB>version". A copy under
# vendor/ has no source there: it comes with our own, so there is nothing to download.
locked_rows() {
  awk -F'"' '/^name = / { name = $2 } /^version = / { version = $2 }
    /^source = "registry.*crates\.io/ { printf "%s\t%s\n", name, version }' Cargo.lock | sort -u
}

gen_header() {  # $1 = human description, $2 = which crates
  printf '# GENERATED by scripts/packaging-deps.sh. Do not edit by hand.\n'
  printf '# %s\n' "$1"
  printf '# %s. Make this file again after every change of Cargo.lock.\n' "$2"
}

render_gentoo() {
  gen_header "Gentoo cargo.eclass CRATES list (#13). Paste into CRATES=\" ... \"." \
    "Every crate from crates.io in Cargo.lock"
  awk -F'\t' '{printf "%s@%s\n", $1, $2}' <<<"$locked"
}

render_rpm() {
  gen_header "Provides lines for the crates built into the Fedora and openSUSE packages (#8, #12), to go next to %files in the .spec." \
    "What the release build for target $TARGET uses"
  awk -F'\t' '{printf "Provides: bundled(crate(%s)) = %s\n", $1, $2}' <<<"$bundled"
}

do_vendor() {
  local dir="${1:-$DEPS_DIR/vendor}"
  echo "Copying the source of every crate into $dir (uses the network) …" >&2
  cargo vendor --locked "$dir" > "$DEPS_DIR/cargo-config-vendor.toml" || { lock_hint; exit 1; }
  echo >&2
  echo "Done. $dir holds the source of every crate. To build from it, as an SRPM or an ebuild" >&2
  echo "does, add $DEPS_DIR/cargo-config-vendor.toml to .cargo/config.toml." >&2
  echo "That folder is for the build and is not committed (git ignores $DEPS_DIR/vendor)." >&2
  echo "For the licences of these crates, run scripts/license-audit.sh." >&2
}

# Prints whether Debian has the source package $1: "present" or "missing". Fails if Debian
# does not say. It answers 200 for a package it lacks too, so the status is no help.
in_debian() {
  case "$(curl -sS "https://sources.debian.org/api/src/$1/" | jq -r '.type // .error' 2>/dev/null | tr -d '\r')" in
    package) echo present ;;
    404) echo missing ;;
    *) echo "error: sources.debian.org does not say whether Debian has $1, so this report is not complete." \
         "Check the network, or try again later." >&2
       return 1 ;;
  esac
}

do_debian_gap() {
  command -v curl >/dev/null || { echo "error: curl is required for debian-gap" >&2; exit 2; }
  echo "Asking sources.debian.org whether Debian has each crate (uses the network) …" >&2
  echo "# Which crates Debian has and which it lacks (#7), looked up $(date -u +%Y-%m-%dT%H:%MZ)"
  echo "# Debian packages a crate as the source package 'rust-<crate>' (binary package"
  echo "# 'librust-<crate>-dev'). It does not want copies of crates inside a package, so every"
  echo "# MISSING crate below must be packaged with debcargo, through the Debian Rust team,"
  echo "# before #7 can be done."
  echo "# PATCHED crates are built from our copy in vendor/, which has fixes that the release"
  echo "# lacks (#149). Debian's package needs the same vendor/<crate>/notepad-extra.patch"
  echo "# before the build can use it instead of our copy, whether or not the package exists."
  local present=0 missing=0 patched=0
  while IFS=$'\t' read -r name version vendored; do
    # Debian source names lowercase the crate and map '_' -> '-'.
    local deb state
    deb="rust-$(printf '%s' "$name" | tr 'A-Z_' 'a-z-')"
    state="$(in_debian "$deb")" || exit 1
    if [ "$vendored" = 1 ]; then
      printf 'PATCHED  %s %s (%s %s; needs vendor/%s/notepad-extra.patch)\n' \
        "$name" "$version" "$deb" "$state" "$name"
      patched=$((patched+1))
    elif [ "$state" = present ]; then
      printf 'PRESENT  %s %s (%s)\n' "$name" "$version" "$deb"; present=$((present+1))
    else
      printf 'MISSING  %s %s (%s)\n' "$name" "$version" "$deb"; missing=$((missing+1))
    fi
  done <<<"$rows"
  echo "# Summary: $present present, $missing to package, $patched patched." >&2
}

check_one() {  # $1 = file, $2 = renderer fn
  if ! diff -u "$1" <("$2"); then
    echo "error: $1 is out of date. Run scripts/packaging-deps.sh" >&2
    return 1
  fi
}

self_test() {
  local dir failures=0
  dir="$(mktemp -d)"
  # A Mac, on which cargo knows four crates: one with the name of the target that cargo is
  # asked for, one that the release build uses, one that only the tests use, and a copy
  # under vendor/. For one target it fails.
  cat >"$dir/rustc" <<'EOF'
#!/usr/bin/env bash
echo 'host: aarch64-apple-darwin'
EOF
  cat >"$dir/cargo" <<'EOF'
#!/usr/bin/env bash
[ "${!#}" != no-such-target ] || exit 101
# With an outdated Cargo.lock, cargo only fails when it is told --locked.
[[ -z ${OUTDATED:-} || $* != *--locked* ]] || exit 101
# For this one only `tree` fails.
[ "$1" != tree ] || [[ "$*" != *no-tree-target* ]] || exit 101
if [ "$1" = tree ]; then
  printf 'notepad-iced v0.1.0 (/app/crates/iced)\nbuilt v1.0.0\ncopy v2.0.0 (/app/vendor/copy)\n'
  # Asked for more than the release build of the app, it names the crate of the tests too.
  [[ "$*" == "tree --package notepad-iced --edges normal,build --target "* ]] || echo 'tested v1.0.0'
  exit
fi
registry='"source": "registry+https://github.com/rust-lang/crates.io-index"'
printf '{"workspace_members": [], "packages": [{"id": "1", "name": "%s", "version": "1.0.0", %s},
  {"id": "2", "name": "copy", "version": "2.0.0", "source": null},
  {"id": "3", "name": "built", "version": "1.0.0", %s},
  {"id": "4", "name": "tested", "version": "1.0.0", %s}]}' "${!#}" "$registry" "$registry" "$registry"
EOF
  # Debian's answer, or no network if there is none.
  cat >"$dir/curl" <<'EOF'
#!/usr/bin/env bash
[ -n "$ANSWER" ] && echo "$ANSWER"
EOF
  # jq for Windows ends its lines with CR and LF.
  cat >"$dir/jq" <<EOF
#!/usr/bin/env bash
"$(command -v jq)" "\$@" | awk '{ printf "%s\r\n", \$0 }'
EOF
  chmod +x "$dir"/*
  # reports <Debian's answer> <exit status> <words of the report> [target] [command]
  reports() {
    local report status=0
    report="$(PATH="$dir:$PATH" ANSWER="$1" TARGET="${4:-}" bash scripts/packaging-deps.sh "${5:-debian-gap}" 2>&1)" || status=$?
    if [ "$status" != "$2" ] || [[ "$report" != *"$3"* ]]; then
      printf 'self-test: FAIL: %s, target "%s", answer "%s": expected exit status %s and "%s", got %s and:\n%s\n' \
        "${5:-debian-gap}" "${4:-}" "$1" "$2" "$3" "$status" "$report" >&2
      failures=$((failures + 1))
    fi
  }
  reports '{"type": "package"}' 0 'PRESENT  x86_64-unknown-linux-gnu 1.0.0'
  reports '{"type": "package"}' 0 'PRESENT  x86_64-pc-windows-msvc 1.0.0' x86_64-pc-windows-msvc
  reports '{"type": "package"}' 0 'PATCHED  copy 2.0.0 (rust-copy present'
  reports '{"error": 404}' 0 'MISSING  x86_64-unknown-linux-gnu 1.0.0'
  reports '{"error": 500}' 1 'error: sources.debian.org does not say'
  reports '{"type": "package"}' 101 '' no-such-target
  reports '' 101 '' no-such-target --check
  reports '' 101 '' no-tree-target --check
  reports '' 2 'usage:' no-such-target --help
  reports '' 1 'error: sources.debian.org does not say'
  reports '{"type": "package"}' 0 'PRESENT  tested 1.0.0'

  # The two lists, made from a Cargo.lock that has a crate which only Windows uses.
  mkdir -p "$dir/repo/scripts"
  cp scripts/packaging-deps.sh "$dir/repo/scripts/"
  local name
  for name in built tested windows-only copy; do
    printf '[[package]]\nname = "%s"\nversion = "1.0.0"\n' "$name"
    [ "$name" = copy ] || echo 'source = "registry+https://github.com/rust-lang/crates.io-index"'
  done >"$dir/repo/Cargo.lock"
  # outdated [command]: with an outdated Cargo.lock it has to fail, and say what to do.
  outdated() {
    local report
    if report="$(PATH="$dir:$PATH" OUTDATED=1 TARGET='' bash "$dir/repo/scripts/packaging-deps.sh" "$@" 2>&1)"; then
      echo "self-test: FAIL: ${1:-the lists}: an outdated Cargo.lock was not noticed" >&2
      failures=$((failures + 1))
    elif [[ $report != *'run `cargo check` first'* ]]; then
      echo "self-test: FAIL: ${1:-the lists}: no word on what to do about an outdated Cargo.lock: $report" >&2
      failures=$((failures + 1))
    fi
  }
  outdated
  outdated vendor "$dir/vendor"
  PATH="$dir:$PATH" TARGET='' bash "$dir/repo/scripts/packaging-deps.sh" >/dev/null
  # lists <file> <lines behind the header>
  lists() {
    diff <(echo "$2") <(grep -v '^#' "$dir/repo/packaging/deps/$1") ||
      { echo "self-test: FAIL: $1 (<: expected)" >&2; failures=$((failures + 1)); }
  }
  lists gentoo-crates.txt 'built@1.0.0
tested@1.0.0
windows-only@1.0.0'
  lists rpm-bundled-provides.txt 'Provides: bundled(crate(built)) = 1.0.0
Provides: bundled(crate(copy)) = 2.0.0'
  rm -r "$dir"
  [ "$failures" -eq 0 ] || { echo "self-test: $failures failure(s)" >&2; exit 1; }
  echo "self-test: ok"
}

mkdir -p "$DEPS_DIR"
case "${1:-all}" in
  vendor)      do_vendor "${2:-}"; exit ;;
  --self-test) self_test; exit ;;
  all|gentoo|rpm|--check|debian-gap) ;;
  *) echo "usage: $0 [all|gentoo|rpm|--check|vendor [DIR]|debian-gap|--self-test]" >&2; exit 2 ;;
esac

# If cargo fails, this ends the script before a file is compared or changed.
rows="$(crate_rows)"
bundled="$(bundled_rows)"
locked="$(locked_rows)"
case "${1:-all}" in
  all)    render_gentoo > "$GENTOO_OUT"; render_rpm > "$RPM_OUT"
          echo "wrote $GENTOO_OUT and $RPM_OUT" ;;
  gentoo) render_gentoo > "$GENTOO_OUT"; echo "wrote $GENTOO_OUT" ;;
  rpm)    render_rpm > "$RPM_OUT";        echo "wrote $RPM_OUT" ;;
  --check)
          rc=0
          check_one "$GENTOO_OUT" render_gentoo || rc=1
          check_one "$RPM_OUT"    render_rpm    || rc=1
          [ $rc -eq 0 ] && echo "packaging dependency lists are up to date"
          exit $rc ;;
  debian-gap) do_debian_gap ;;
esac
