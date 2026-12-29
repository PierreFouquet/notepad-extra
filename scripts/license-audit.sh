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
# The code, the languages and the font that we have copied into this repository (iced's
# `text_editor`, Racket and the SSH files, DejaVu Sans Mono) are not dependencies. They are in
# THIRD-PARTY.md (#77).
#
# It also writes the licence texts of everything that is built into the app (#204), for
# Linux, Windows and macOS. Every package carries that file.
#
# Usage:
#   scripts/license-audit.sh --texts      # print those texts
#   scripts/license-audit.sh              # print the inventory + summary to stdout
#   scripts/license-audit.sh --write      # (re)generate both files
#   scripts/license-audit.sh --check      # for CI: fail if one of them is out of date
#   scripts/license-audit.sh --self-test  # the script's own test, offline
#
# Except with --texts and --self-test, the script also fails if a crate needs a person to look at its licence.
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
TEXTS="packaging/THIRD-PARTY-LICENSES.txt"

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
  diff <(grep . <<<"$review") - <<'EOF' || { echo "self-test: not the licences that a person has to check (>: expected)" >&2; exit 1; }
error: 11 crate(s) have a licence that a person has to check:
  crate 1.0.0: (MIT OR Apache-2.0) AND GPL-2.0-only
  crate 1.0.0: (MIT OR Zlib
  crate 1.0.0: GPL-2.0-only AND (MIT OR Apache-2.0)
  crate 1.0.0: GPL-2.0-only OR ((MIT OR Zlib) AND GPL-2.0-only)
  crate 1.0.0: MIT OR OR WITH Zlib
  crate 1.0.0: MIT OR Zlib WITH WITH
  crate 1.0.0: MIT OR Zlib)
  crate 1.0.0: MIT WITH LLVM-exception
  crate 1.0.0: MIT or Zlib
  crate 1.0.0: MIT/Apache-2.0 AND GPL-2.0-only
  crate 1.0.0: NONE
exit status 1
EOF
  [[ $lacking == *LICENSE_AUDIT_ONLINE=1*"exit status 1"*"exit status 1" &&
     $(grep -c LICENSE_AUDIT_ONLINE <<<"$lacking") == 1 ]] ||
    { echo "self-test: cargo lacked a crate, but the script did not fail twice, first with a hint: $lacking" >&2; exit 1; }
  echo "self-test: ok"
}
# Prints the licence texts of everything that is built into the app: each text once, with
# what it is for. For all three systems, without what only the tests or the build use.
render_texts() (
  tmp="$(mktemp -d)" || exit
  trap 'rm -rf "$tmp"' EXIT
  targets=()
  for target in {x86_64,aarch64}-{unknown-linux-gnu,pc-windows-msvc,apple-darwin}; do
    targets+=(--target "$target")
  done
  hint="If cargo lacks a crate, run this again with LICENSE_AUDIT_ONLINE=1 to download it."
  cargo tree --locked --package notepad-iced --edges normal,no-proc-macro "${targets[@]}" \
    --prefix none --format '{p} [{f}]' >"$tmp/tree" || { echo "$hint" >&2; exit 1; }
  awk '{ print $1, $2 }' "$tmp/tree" >"$tmp/built"
  # One line for each crate, with \037 between the fields, because some are empty.
  cargo metadata --locked --format-version 1 --all-features | jq -r '
      (.workspace_members) as $ws
      | .packages[]
      | select(.id as $id | ($ws | index($id)) | not)
      | [.name, .version, (.manifest_path | rtrimstr("Cargo.toml")), (.license // ""),
         (.repository // ""), (.authors // [] | join(", "))]
      | join("\u001f")' | tr -d '\r' | sort >"$tmp/crates" || { echo "$hint" >&2; exit 1; }

  # The notice of iced is in THIRD-PARTY.md, because its crates ship none.
  awk '/^## MIT License \(iced\)/ { found = 1 }
    found && /^```/ { if (inside) exit; inside = 1; next } inside' THIRD-PARTY.md >"$tmp/iced"
  [ -s "$tmp/iced" ] || { echo "error: THIRD-PARTY.md has no notice of iced" >&2; exit 1; }

  # The AppImage's runtime is not in Cargo.lock. Its texts are kept for one release.
  runtime="${APPIMAGE_RUNTIME:-$(sed -n 's/^APPIMAGE_RUNTIME=//p' packaging/tool-versions.env)}"
  runtime="packaging/licences/appimage-runtime-$runtime.txt"
  [ -f "$runtime" ] ||
    { echo "error: $runtime is missing: collect the texts of this release of the AppImage runtime" >&2; exit 1; }

  # "what<TAB>file with its text", first for what is not a crate of its own.
  {
    printf '%s\t%s\n' \
      "the text editor widget, a changed copy of the one in iced_widget" "$tmp/iced" \
      "the icon font in iced_graphics, made with fontello.com" "$tmp/iced" \
      "the fonts DejaVu Sans Mono" crates/iced/fonts/dejavu-sans-mono/LICENSE \
      "Rust's standard library, and the crates of others in it" packaging/licences/rust-std.txt \
      "the Unicode tables in Rust's standard library" packaging/licences/Unicode-3.0.txt \
      "code from the LLVM project in Rust's standard library" packaging/licences/Apache-2.0-LLVM.txt
    notices=0
    while IFS=$'\037' read -r name version dir license repository authors; do
      grep -qxF "$name v$version" "$tmp/built" || continue
      [ -d "$dir" ] || { echo "error: the folder of $name $version is not there: $dir" >&2; exit 1; }
      # A font is built into the app without a word in the licence files of its crate.
      while IFS= read -r file; do
        case "$name/$file" in
          iced_graphics/fonts/Iced-Icons.ttf) ;; # listed above
          iced_graphics/fonts/FiraSans-Regular.ttf)
            ! grep -qE '^iced_graphics .*fira-sans' "$tmp/tree" ||
              { echo "error: Fira Sans of iced_graphics is built in now: add its text" >&2; exit 1; }
            ;;
          sctk-adwaita/src/title/Cantarell-Regular.ttf)
            printf 'the font Cantarell in %s %s\tpackaging/licences/Cantarell.txt\n' "$name" "$version"
            ;;
          *)
            echo "error: $name $version holds a font that this script does not know: $file" >&2
            echo "If it is built into the app, put its notice in packaging/licences/ and name both in" \
              "scripts/license-audit.sh; if not, name the font there as not built in." >&2
            exit 1
            ;;
        esac
      done < <(cd "$dir" && find . \( -name tests -o -name benches -o -name examples -o -name target \) -prune \
        -o -type f \( -iname '*.ttf' -o -iname '*.otf' -o -iname '*.ttc' -o -iname '*.woff*' \) -print |
        sed 's,^\./,,' | sort)
      own=
      while IFS= read -r file; do
        printf '%s %s: %s\t%s\n' "$name" "$version" "$file" "$dir/$file"
        [[ $file == */* ]] || own=1
      done < <(cd "$dir" && find . \( -name tests -o -name benches -o -name examples -o -name target \) -prune \
        -o -type f \( -iname '*licen[cs]e*' -o -iname 'copying*' -o -iname 'copyright*' -o -iname 'notice*' \
        -o -iname 'unlicense*' -o -path '*/LICENSES/*' \) ! -name '*.rs' -print | sed 's,^\./,,' | sort)
      # The Wayland protocols name their authors and licence only inside their own files.
      while IFS= read -r file; do
        notices=$((notices + 1))
        awk '/<copyright>/ { inside = 1 }
          inside { line = $0; gsub(/<\/?copyright>|<!\[CDATA\[|\]\]>/, "", line); print line }
          /<\/copyright>/ { inside = 0 }' "$dir/$file" >"$tmp/$notices" || exit
        [ ! -s "$tmp/$notices" ] || printf '%s %s: %s\t%s\n' "$name" "$version" "$file" "$tmp/$notices"
      done < <(cd "$dir" && find . -name tests -prune -o -name '*.xml' -print | sed 's,^\./,,' | sort)
      [ -z "$own" ] || continue
      # These two projects have a notice of their own, which their crates leave out.
      if [ "$repository" = https://github.com/iced-rs/iced ]; then
        text="$tmp/iced"
      elif [ "$repository" = https://github.com/madsmtm/objc2 ]; then
        text=packaging/licences/objc2.txt
      elif [[ $license == *MIT* ]]; then
        text=packaging/licences/MIT.txt
      elif [[ $license == *BSL-1.0* ]]; then
        text=packaging/licences/BSL-1.0.txt
      else
        echo "error: $name $version ships no licence file, and there is no standard text for '$license'" >&2
        exit 1
      fi
      printf '%s %s (ships no licence file; %s; by %s)\t%s\n' \
        "$name" "$version" "$license" "${authors:-the authors of $repository}" "$text"
    done <"$tmp/crates"
  } >"$tmp/list" || exit

  cat <<'EOF'
Licences of what is built into Notepad Extra

Notepad Extra itself is GPL-3.0-or-later. It contains the work of others, listed here with
their notices and licence texts. Where one of them offers a choice of licences, Notepad
Extra takes a permissive one. The texts of the other choices are here too where a crate
ships them.

The languages of the SSH files are under version 3 of the GPL and no later one, so the app
as a whole is too. The text of the GPL is near the end of this file.

This file is for Linux, Windows and macOS, so parts of it are not in every build. It goes
by whole crates, and the app does not use every part of each, for example most of the
Wayland protocols.
EOF
  # Texts that differ only in spaces and line breaks are one.
  awk -F'\t' '{
      text = key = ""
      while ((status = (getline line < $2)) > 0) {
        sub(/\r$/, "", line)
        sub(/^\357\273\277/, "", line)
        text = text line "\n"
        key = key line " "
      }
      if (status < 0) { print "error: cannot read " $2 > "/dev/stderr"; failed = 1; exit 1 }
      close($2)
      gsub(/[ \t\f]+/, " ", key)
      gsub(/^ | $/, "", key)
      if (!(key in users)) { order[++count] = key; sub(/\n+$/, "\n", text); texts[key] = text }
      users[key] = users[key] "  " $1 "\n"
    }
    END {
      if (failed) exit 1
      for (i = 1; i <= count; i++) {
        printf "\n================================================================================\n"
        printf "For:\n%s\n%s", users[order[i]], texts[order[i]]
      }
    }' "$tmp/list" || exit
  printf '\n================================================================================\n'
  cat packaging/licences/syntaxes-and-themes.txt || exit
  printf '\n================================================================================\n'
  cat packaging/licences/syntaxes-and-themes-by-hand.txt || exit
  # The portable `.exe` carries no other copy of it, and the SSH languages have to come with one.
  printf '\n================================================================================\n'
  printf 'For:\n  Notepad Extra itself\n  crates/syntax/syntaxes/ssh\n\n'
  cat LICENSE || exit
  printf '\n================================================================================\n'
  cat "$runtime" || exit
)

texts_self_test() {
  local dir texts failed
  dir="$(mktemp -d)"
  mkdir -p "$dir"/{plain/LICENSES,wrapped,bare,unused,iced_graphics/fonts}
  : >"$dir/iced_graphics/fonts/FiraSans-Regular.ttf"
  printf 'The text in a folder of licences.\n' >"$dir/plain/LICENSES/Other.txt"
  printf '<p><copyright><![CDATA[\nCopyright of a protocol\n]]></copyright></p>\n' >"$dir/plain/protocol.xml"
  printf 'Do as you like.\nNo warranty.\n' >"$dir/plain/LICENSE"
  printf 'Do as you\r\nlike.   No warranty.\r\n\r\n' >"$dir/wrapped/LICENSE-MIT"
  printf 'Only for the tests.\n' >"$dir/unused/LICENSE"
  # cargo builds all of these crates into the app but unused.
  cat >"$dir/cargo" <<EOF
#!/usr/bin/env bash
[[ \${CARGO_NET_OFFLINE:-} == true ]] || exit 101
[[ \$1 != tree ]] || { printf '%s v1.0.0 []\n' plain wrapped bare
  printf 'iced_graphics v1.0.0 [%s]\n' "\$(cat "$dir/features" 2>/dev/null)"; exit; }
for name in plain wrapped bare iced_graphics unused; do
  printf '{"id": "%s", "name": "%s", "version": "1.0.0", "license": "%s", "authors": ["Ann", "Bo"], "manifest_path": "$dir/%s/Cargo.toml"}' \
    "\$name" "\$name" "\$(cat "$dir/licence")" "\$name"
done | jq -s '{workspace_members: [], packages: .}'
EOF
  chmod +x "$dir/cargo"
  echo 'MIT OR Apache-2.0' >"$dir/licence"
  run() { env -u CARGO_NET_OFFLINE -u LICENSE_AUDIT_ONLINE PATH="$dir:$PATH" "$@" bash scripts/license-audit.sh --texts; }
  # fails <what> <words of the message> [variable=value...]
  fails() {
    local what="$1" words="$2" output
    shift 2
    ! output="$(run "$@" 2>&1)" || { echo "self-test: $what passed" >&2; exit 1; }
    [[ $output == *"$words"* ]] || { echo "self-test: $what: not the right message: $output" >&2; exit 1; }
  }
  texts="$(run)"
  [[ $texts == *'The text in a folder of licences.'* ]] ||
    { echo "self-test: a folder of licences was not read" >&2; exit 1; }
  [[ $texts == *$'\nCopyright of a protocol\n'* && $texts != *CDATA* ]] ||
    { echo "self-test: not the notice in the protocol file, or with its wrapping" >&2; exit 1; }
  [[ $texts == *'two-face does not list'* ]] ||
    { echo "self-test: no texts of the themes and syntaxes kept by hand" >&2; exit 1; }
  [[ $texts == *'Only in the AppImage'* ]] ||
    { echo "self-test: no texts of the AppImage runtime" >&2; exit 1; }
  [[ $texts == *$'  plain 1.0.0: LICENSE\n  wrapped 1.0.0: LICENSE-MIT\n\nDo as you like.\nNo warranty.\n'* ]] ||
    { echo "self-test: two crates with the same text do not share it" >&2; exit 1; }
  [[ $texts == *'  bare 1.0.0 (ships no licence file; MIT OR Apache-2.0; by Ann, Bo)'* && $texts == *'MIT License'* ]] ||
    { echo "self-test: no standard text and authors for a crate without a licence file" >&2; exit 1; }
  [[ $texts != *'Only for the tests'* ]] ||
    { echo "self-test: a crate that is not built into the app is listed" >&2; exit 1; }
  fails "a release of the AppImage runtime without texts" "appimage-runtime-0.txt is missing" APPIMAGE_RUNTIME=0
  : >"$dir/bare/New.otf"
  fails "an unknown font" "holds a font that this script does not know: New.otf"
  rm "$dir/bare/New.otf"
  mv "$dir/bare" "$dir/gone"
  fails "a crate whose folder is not there" "the folder of bare 1.0.0 is not there"
  mv "$dir/gone" "$dir/bare"
  echo fira-sans >"$dir/features"
  fails "Fira Sans built into the app" "Fira Sans of iced_graphics is built in now"
  rm "$dir/features"
  # A cat that cannot read the notices of the syntaxes.
  printf '#!/usr/bin/env bash\n[[ $* != *syntaxes-and-themes.txt ]] || { echo no notices >&2; exit 1; }\nexec %s "$@"\n' \
    "$(command -v cat)" >"$dir/cat"
  chmod +x "$dir/cat"
  fails "notices of the syntaxes that cannot be read" "no notices"
  rm "$dir/cat"
  echo Zlib >"$dir/licence"
  fails "a crate without a licence file and without a standard text" "bare 1.0.0 ships no licence file"
  rm -r "$dir"
  echo "self-test of the licence texts: ok"
}

[ -n "${LICENSE_AUDIT_ONLINE:-}" ] || export CARGO_NET_OFFLINE=true

case "${1:-}" in
  --self-test)
    self_test
    texts_self_test
    exit
    ;;
  --texts)
    # As --write and --check make them, where bash does not stop by itself at an error.
    all_texts="$(render_texts)"
    printf '%s\n' "$all_texts"
    exit
    ;;
esac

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
<!-- GENERATED by scripts/license-audit.sh. Do not edit by hand. -->
# Licences of the crates

The licence of every **crate that Notepad Extra depends on**, for the Linux distribution
packages that are built from source (Debian #7, Fedora/RHEL #8, openSUSE #12,
Gentoo #13) and for the plan for dependencies (#17). Make this file again with
\`scripts/license-audit.sh --write\`.

- **Listed for:** \`$TARGET\`, which the Linux distributions build for. Crates that only
  Windows or macOS use are left out.
- **External crates:** $total. Our own three crates are not counted; they are GPL-3.0-or-later.
- **Copied code, languages and a font** (our copy of iced's \`text_editor\`, MIT; the language Racket,
  MIT; the languages of the SSH files, GPL-3.0; DejaVu Sans Mono) are not crates. See
  [THIRD-PARTY.md](../THIRD-PARTY.md) (#77).
- **The dependency lists for each distribution** (Gentoo \`CRATES=\`, RPM \`Provides:\` for
  built-in crates) are in [deps/](deps/). \`scripts/packaging-deps.sh\` makes them.

Every crate below has a permissive licence that can be combined with GPL-3.0-or-later and
that Debian (DFSG) and Fedora both accept. Where a crate offers a choice (\`… OR …\`), we
take a permissive one. One exception is inside a crate: KDE's blur protocol
in \`wayland-protocols-plasma\` is LGPL-2.1-or-later only (ADR-0278).

## Summary by licence

| SPDX expression | Crates |
| --- | ---: |
EOF
  awk -F'\t' '{c[$4]++} END{for(k in c) printf "| %s | %d |\n", k, c[k]}' <<<"$rows" \
    | sort -t'|' -k3 -rn
  cat <<EOF

## All crates

| Crate | Version | SPDX licence |
| --- | --- | --- |
EOF
  awk -F'\t' '{printf "| %s | %s | %s |\n", $2, $3, $4}' <<<"$rows"
}

case "${1:-}" in
  --write)
    render > "$OUT"
    echo "wrote $OUT ($total crates)"
    all_texts="$(render_texts)"
    printf '%s\n' "$all_texts" > "$TEXTS"
    echo "wrote $TEXTS"
    ;;
  --check)
    if ! diff -u "$OUT" <(render) ; then
      echo "error: $OUT is out of date. Run scripts/license-audit.sh --write" >&2
      exit 1
    fi
    echo "$OUT is up to date ($total crates)"
    all_texts="$(render_texts)"
    if ! diff -u "$TEXTS" - <<<"$all_texts"; then
      echo "error: $TEXTS is out of date. Run scripts/license-audit.sh --write" >&2
      exit 1
    fi
    echo "$TEXTS is up to date"
    ;;
  ""|--print)
    render
    ;;
  *)
    echo "usage: $0 [--print | --texts | --write | --check | --self-test]" >&2
    exit 2
    ;;
esac

# Fail if there is a crate whose licence a person has to look at.
if [ -n "$review" ]; then
  echo >&2
  echo "error: $(wc -l <<<"$review" | tr -d ' ') crate(s) have a licence that a person has to check:" >&2
  awk -F'\t' '{printf "  %s %s: %s\n", $2, $3, $4}' <<<"$review" >&2
  exit 1
fi
