#!/usr/bin/env bash
# Check the planning and decision docs (#157). docs/README.md says what each folder is for,
# docs/specs/planning-docs.md what is checked.
#
# Usage: scripts/planning-docs.sh [--check]     # lists every problem; exit 1 if there is one
#        scripts/planning-docs.sh --write       # regenerate the indexes of docs/adr and docs/specs
#        scripts/planning-docs.sh --self-test   # the check's own tests, offline
# Requires: bash 4.4+, git, awk; for --self-test also GNU sed.
set -euo pipefail
shopt -s inherit_errexit nullglob
export LC_ALL=C

US=$'\x1f' # between fields: a tab would swallow an empty one
MARK='<!-- Everything below is written by scripts/planning-docs.sh --write -->'
PLAN=docs/specs/planning-docs.md
DESIGN=docs/design/app.md
THEME=crates/iced/src/theme.rs

# Every file of the repository, also one that is not committed yet.
files() {
  local f
  git ls-files -coz --exclude-standard | while IFS= read -r -d '' f; do
    [ ! -f "$f" ] || printf '%s\n' "$f"
  done
}

# `docs/adr` or `docs/specs` without its index and its template.
entries() {
  local f
  for f in "$1"/*.md; do
    case "${f##*/}" in README.md | TEMPLATE.md) ;; *) printf '%s\n' "$f" ;; esac
  done
}

# FILE...: path, title, status, date, issue, governs and the headings of each file. What is
# inside a code block is an example.
headers() {
  [ $# -gt 0 ] || return 0
  awk -v OFS="$US" '
    function flush() { if (path != "") print path, title, status, date, issue, governs, parts }
    FNR == 1 { flush(); path = FILENAME; title = status = date = issue = governs = ""; parts = ";"; code = 0 }
    /^ *```/ { code = !code; next }
    code { next }
    title == "" && /^# / { title = substr($0, 3) }
    parts != ";" { if (/^## /) parts = parts substr($0, 4) ";"; next }
    /^## / { parts = parts substr($0, 4) ";" }
    /^Status: / { status = substr($0, 9) }
    /^Date: / { date = substr($0, 7) }
    /^Issue: / { issue = substr($0, 8) }
    /^Governs: / { governs = substr($0, 10) }
    END { flush() }' "$@"
}

# FILE HEADER COLUMN...: those columns of the table that starts with the line HEADER, one cell
# per line.
cells() {
  local file=$1 header=$2
  shift 2
  awk -F' *[|] *' -v header="$header" -v cols="$*" '
    $0 == header { on = 1; n = split(cols, col, " "); next }
    !/^\|/ { on = 0 }
    on && !/^\| *-/ { for (i = 1; i <= n; i++) print $(col[i] + 1) }' "$file"
}

# The names in backticks on standard input, one per line.
ticked() {
  grep -oE '`[^`]+`' | tr -d '`' || true
}

slug() {
  tr 'A-Z ' 'a-z-'
}

check_adrs() {
  local list path title status date issue governs parts file number seen=" " g
  mapfile -t list < <(entries docs/adr)
  while IFS="$US" read -r path title status date issue governs parts; do
    file=${path##*/}
    number=${file%%-*}
    [[ $number =~ ^[0-9]{4}$ ]] || { echo "$path: the name does not start with a four-digit number"; continue; }
    [[ $seen != *" $number "* ]] || echo "$path: the number $number is already taken"
    seen+="$number "
    [[ $title == "ADR-$number: "?* ]] || echo "$path: the heading is not \"# ADR-$number: Title\""
    [[ $status =~ ^(proposed|accepted|rejected|superseded\ by\ ADR-[0-9]{4})$ ]] ||
      echo "$path: \"$status\" is not a status of an ADR"
    [[ $date =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}$ ]] || echo "$path: no Date: YYYY-MM-DD"
    [[ $issue =~ ^(none|#[0-9]+(, #[0-9]+)*)$ ]] || echo "$path: no Issue: #N, or none"
    [[ $parts == ";Context;Decision;Consequences;" ]] ||
      echo "$path: the parts are not Context, Decision and Consequences"
    [ -n "$governs" ] || echo "$path: no Governs: line; write none if it governs no file"
    [ "$governs" != none ] || continue
    while IFS= read -r g; do
      [ -z "$g" ] || [ -e "$g" ] || echo "$path: governs $g, which does not exist"
    done < <(tr ',' '\n' <<<"$governs" | sed 's/^ *//; s/ *$//')
  done < <(headers "${list[@]}")
}

# Every ADR-NNNN and every link to a file in docs/adr, wherever it is. The tests in this script
# name decisions that do not exist.
check_pointers() {
  local all adrs path title status rest hit where number numbers links
  declare -A state=()
  mapfile -t adrs < <(entries docs/adr)
  while IFS="$US" read -r path title status rest; do
    number=${path##*/}
    state[${number%%-*}]=$status
  done < <(headers "${adrs[@]}")
  mapfile -t all < <(files | grep -vx scripts/planning-docs.sh)
  # 1 means that nothing was found. Anything above is an error, and must not pass for "all is well".
  numbers=$(grep -InoE -- 'ADR-[0-9]+' /dev/null "${all[@]}") || [ $? = 1 ] || echo "the search for ADR numbers failed"
  links=$(grep -InoE -- 'adr/[0-9]{4}-[a-z0-9-]+\.md' /dev/null "${all[@]}") || [ $? = 1 ] || echo "the search for links failed"
  while IFS= read -r hit; do
    [ -n "$hit" ] || continue
    number=${hit##*ADR-}
    where=${hit%:*}
    if [ -z "${state[$number]+x}" ]; then
      echo "$where: ADR-$number does not exist"
    elif [[ $where != docs/* && ${state[$number]} =~ ^(rejected|superseded) ]]; then
      echo "$where: ADR-$number is ${state[$number]}"
    fi
  done <<<"$numbers"
  while IFS= read -r hit; do
    [ -z "$hit" ] || [ -f "docs/adr/${hit##*adr/}" ] || echo "${hit%:*}: docs/adr/${hit##*adr/} does not exist"
  done <<<"$links"
}

check_specs() {
  local list path title status date issue governs parts row name
  declare -A known=()
  mapfile -t list < <(entries docs/specs)
  # A test is the function after a #[test], with nothing but attributes and comments between. It is
  # known by its name and by its path. The path is the one that cargo test prints, with the name of
  # the file in front for a test in tests/. rustfmt gives the } of a module the indentation of its
  # first line.
  while IFS= read -r name; do known[$name]=1; done < <(files | grep '\.rs$' | grep -v '^vendor/' | tr '\n' '\0' | xargs -0r awk '
    FNR == 1 {
      path = "/" FILENAME; sub(/^(\/crates\/[^\/]+)?(\/(src|tests))?\//, "/", path)
      sub(/(\/(main|lib|mod))?\.rs$/, "", path); gsub("/", "::", path); depth = 0
    }
    /^ *(pub(\([^)]*\))? )?mod [a-z0-9_]+ \{$/ {
      match($0, /^ */); last[++depth] = substr($0, 1, RLENGTH) "}"
      outer[depth] = path; path = path "::" $(NF - 1)
    }
    depth && $0 == last[depth] { path = outer[depth--] }
    /^ *#\[test\]/ { test = 1; next }
    test && match($0, /fn +[a-z0-9_]+/) { split(substr($0, RSTART, RLENGTH), w, / +/); print w[2]; print substr(path "::" w[2], 3); test = 0; next }
    !/^ *(#\[|\/\/|$)/ { test = 0 }')
  while IFS="$US" read -r path title status date issue governs parts; do
    [ -n "$title" ] || echo "$path: no title"
    [[ $status =~ ^(proposed|accepted)$ ]] || echo "$path: \"$status\" is not a status of a spec"
    [[ $issue =~ ^(none|#[0-9]+(, #[0-9]+)*)$ ]] || echo "$path: no Issue: #N, or none"
    for name in Contract "Out of scope" Acceptance Changes; do
      [[ $parts == *";$name;"* ]] || echo "$path: no part \"$name\""
    done
    while IFS= read -r row; do
      [[ $row =~ ^(proposed|accepted|rejected)$ ]] || echo "$path: \"$row\" is not a status of a change"
    done < <(cells "$path" '| Issue | Change | Status |' 3)
    # A name with an underscore or a :: is a test. One with a slash is a file, perhaps with
    # arguments after it.
    while IFS= read -r name; do
      name=${name%% *}
      if [[ $name == */* ]]; then
        [ -e "$name" ] || echo "$path: Acceptance names $name, which does not exist"
      elif [[ $name =~ ^[a-z0-9_:]+$ && $name == *[_:]* ]]; then
        [ -n "${known[$name]+x}" ] || echo "$path: Acceptance names the test $name, which does not exist"
      fi
    done < <(awk '/^## /{ on = ($0 == "## Acceptance"); next } on' "$path" | ticked)
  done < <(headers "${list[@]}")
}

check_personas() {
  local tables reviewing have
  tables=$({ cells "$PLAN" '| Specialist | Asks |' 1; cells "$PLAN" '| User | Who they are |' 1; } | slug | sort)
  reviewing=$(cells "$PLAN" '| Change | Specialists | Users |' 2 3 |
    awk '{ n = split($0, p, /, */); for (i = 1; i <= n; i++) if (p[i] != "none") print p[i] }' | slug | sort -u)
  have=$(entries docs/reviewers | sed 's|.*/||; s|\.md$||' | sort)
  comm -23 <(echo "$tables") <(echo "$have") | sed '/^$/d; s|.*|docs/reviewers/&.md: the persona has no file|'
  comm -13 <(echo "$tables") <(echo "$have") | sed '/^$/d; s|.*|docs/reviewers/&.md: the persona is in no table of '"$PLAN"'|'
  comm -23 <(echo "$tables") <(echo "$reviewing") | sed '/^$/d; s|.*|'"$PLAN"': & reviews no kind of change|'
  comm -13 <(echo "$tables") <(echo "$reviewing") | sed '/^$/d; s|.*|'"$PLAN"': & reviews changes but is no persona|'
}

# What theme.rs has, and what the table of the design list has.
same_names() {
  comm -23 <(sort -u <<<"$1") <(sort -u <<<"$2") | sed '/^$/d; s|.*|'"$DESIGN"': & from '"$THEME"' is not on the list|'
  comm -13 <(sort -u <<<"$1") <(sort -u <<<"$2") | sed '/^$/d; s|.*|'"$DESIGN"': & does not exist in '"$THEME"'|'
}

# Colours and styles separately, because `accent` and `danger` are both.
check_design() {
  same_names "$(awk '
    /^pub struct Tokens / { on = 1 }
    /^}/ { on = 0 }
    on && /^ +pub [a-z_]+: Color,/ { sub(/:/, "", $2); print $2 }' "$THEME")" \
    "$(cells "$DESIGN" '| Name | Used for |' 1 | ticked)"
  same_names "$(awk '/^pub fn / { sub(/[(<].*/, "", $3); print $3 }' "$THEME")" \
    "$(cells "$DESIGN" '| Element | Code | Use it for |' 2 | ticked)"
}

# docs/adr or docs/specs: its index as it should be.
index() {
  local list path title status rest issue
  awk -v mark="$MARK" '{ print } $0 == mark { exit }' "$1/README.md"
  echo
  mapfile -t list < <(entries "$1")
  if [ "$1" = docs/adr ]; then
    printf '| ADR | Decision | Status |\n| --- | --- | --- |\n'
    while IFS="$US" read -r path title status rest; do
      path=${path##*/}
      printf '| [%s](%s) | %s | %s |\n' "${path%%-*}" "$path" "${title#ADR-*: }" "$status"
    done < <(headers "${list[@]}")
  else
    printf '| Spec | Status | Issue |\n| --- | --- | --- |\n'
    while IFS="$US" read -r path title status _ issue rest; do
      printf '| [%s](%s) | %s | %s |\n' "$title" "${path##*/}" "$status" "$issue"
    done < <(headers "${list[@]}")
  fi
}

check_indexes() {
  local dir
  for dir in docs/adr docs/specs; do
    if ! grep -qxF -- "$MARK" "$dir/README.md"; then
      echo "$dir/README.md: the line \"$MARK\" is missing"
    elif [ "$(index "$dir")" != "$(cat "$dir/README.md")" ]; then
      echo "$dir/README.md: out of date; run scripts/planning-docs.sh --write"
    fi
  done
}

problems() {
  find docs/adr docs/specs docs/reviewers -name '*.md' -empty | sed 's/$/: the file is empty/'
  check_adrs
  check_pointers
  check_specs
  check_personas
  check_design
  check_indexes
}

write() {
  local dir new
  for dir in docs/adr docs/specs; do
    new=$(index "$dir")
    printf '%s\n' "$new" >"$dir/README.md"
  done
}

# ---- the check's own tests -------------------------------------------------

# A small repository in which everything is right.
fixture() {
  git init -q .
  mkdir -p docs/adr docs/specs docs/reviewers docs/design crates/iced/src src
  printf '# ADRs\n\n%s\n' "$MARK" >docs/adr/README.md
  printf '# Specs\n\n%s\n' "$MARK" >docs/specs/README.md
  local n
  for n in 0001 0002; do
    printf '# ADR-%s: Number %s\n\nStatus: accepted\nDate: 2026-01-01\nIssue: #1, #2\nGoverns: src/a.rs, src\n\n## Context\n\n## Decision\n\n## Consequences\n' \
      "$n" "$n" >"docs/adr/$n-number.md"
  done
  cat >src/a.rs <<'E'
// Why: ADR-0001.
mod tests {
    #[test]
    // Why not.
    fn a_test_of_it() {}
    fn no_test() {
    }
    pub(in crate::a) mod inner {
        #[test]
        fn an_inner_one() {}
    }
    #[test]
    fn one_after_it() {}
}

mod more {
    #[test]
    fn one_more() {}
}
E
  mkdir -p src/b tests
  for n in src/b/mod crates/iced/src/lib crates/iced/src/main tests/stress; do
    printf 'mod tests {\n    #[test]\n    fn one_of_%s() {}\n}\n' "${n##*/}" >"$n.rs"
  done
  cat >"$PLAN" <<'E'
# Plan

Status: accepted
Issue: #1

## Contract

```text
Status: an example, not a status
## An example
```

| Specialist | Asks |
| --- | --- |
| Data guardian | What? |

| User | Who they are |
| --- | --- |
| Beginner | New. |

| Change | Specialists | Users |
| --- | --- | --- |
| Every change | Data guardian | none |
| Interface | none | Beginner |

## Out of scope

## Acceptance

- `a::tests::a_test_of_it`, `a::more::one_more`, `a::tests::inner::an_inner_one`, `a::tests::one_after_it`, `one_more`, `tests::one_of_main`, `tests::one_of_lib`, `b::tests::one_of_mod`, `stress::tests::one_of_stress` and `src/a.rs --all` and `plain`

## Changes

| Issue | Change | Status |
| --- | --- | --- |
| #1 | It | accepted |
E
  echo '# x' | tee docs/reviewers/data-guardian.md docs/reviewers/beginner.md docs/reviewers/README.md >/dev/null
  printf 'pub struct Tokens {\n    pub accent: Color,\n}\npub fn btn(t: Tokens) {}\npub fn accent(t: Tokens) {}\n' >"$THEME"
  printf '| Name | Used for |\n| --- | --- |\n| `accent` | x |\n\n| Element | Code | Use it for |\n| --- | --- | --- |\n| Button | `btn` | x |\n| Main | `accent` | x |\n' >"$DESIGN"
  write
}

# WANT COMMAND...: after COMMAND, the check must report exactly one problem, and it holds WANT.
expect() {
  local want=$1 dir got
  shift
  dir=$(mktemp -d "$TMP/case.XXXXXX")
  got=$(cd "$dir" && fixture && "$@" >/dev/null && problems)
  if [[ $got != *"$want"* || $got == *$'\n'* ]]; then
    printf 'self-test: %s\n  wanted: %s\n  got:    %s\n' "$*" "$want" "${got:-nothing}" >&2
    FAILED=1
  fi
}

self_test() {
  local got
  TMP=$(mktemp -d)
  trap 'rm -rf "$TMP"' EXIT
  FAILED=0
  mkdir "$TMP/good"
  got=$(cd "$TMP/good" && fixture && problems)
  [ -z "$got" ] || { printf 'self-test: the good repository has problems:\n%s\n' "$got" >&2; FAILED=1; }

  put() { printf '%s\n' "$2" >>"$1"; }
  swap() { sed -i "s~$2~$3~" "$1"; }
  both() { "$1" "$2" "$3" "$4" && write; }
  copy_adr() { sed 's/number/other/' docs/adr/0002-number.md >docs/adr/0002-other.md && write; }
  dashed() { : >./-x.rs && put src/a.rs '// ADR-0009'; }
  unnumbered() { sed 's/ADR-0002/Two/' docs/adr/0002-number.md >docs/adr/two.md && write; }
  retire() { swap docs/adr/0001-number.md 'accepted' "$1" && write; }

  expect 'src/a.rs:20: ADR-0009 does not exist' put src/a.rs '// ADR-0009'
  expect 'docs/adr/0009-gone.md does not exist' put docs/design/app.md '[x](../adr/0009-gone.md)'
  expect 'ADR-0001 is superseded by ADR-0002' retire 'superseded by ADR-0002'
  expect 'ADR-0001 is rejected' retire rejected
  expect 'the number 0002 is already taken' copy_adr
  expect 'the heading is not "# ADR-0002: Title"' both swap docs/adr/0002-number.md '^# ADR-0002' '# ADR-0001'
  expect '"done" is not a status of an ADR' both swap docs/adr/0002-number.md accepted 'done'
  expect 'no Date' swap docs/adr/0002-number.md '2026-01-01' 'today'
  expect 'no Issue' swap docs/adr/0002-number.md '#1, #2' '1'
  expect 'the parts are not' swap docs/adr/0002-number.md '## Context' '## Why'
  expect 'governs src/b.rs, which does not exist' swap docs/adr/0002-number.md 'src/a.rs' 'src/b.rs'
  expect '"done" is not a status of a spec' both swap "$PLAN" '^Status: accepted' 'Status: done'
  expect '"done" is not a status of a change' swap "$PLAN" 'It | accepted' 'It | done'
  expect 'no part "Out of scope"' swap "$PLAN" '## Out of scope' '## Scope'
  expect 'the test a::tests::gone_test, which' swap "$PLAN" 'a_test_of_it' 'gone_test'
  expect 'the test a::tests::no_test, which' swap "$PLAN" 'a_test_of_it' 'no_test'
  expect 'the test b::tests::a_test_of_it, which' swap "$PLAN" 'a::tests' 'b::tests'
  expect 'the test a::tests::one_more, which' swap "$PLAN" 'a::more' 'a::tests'
  expect 'the test tests::a_test_of_it, which' swap "$PLAN" 'a::tests::a_test' 'tests::a_test'
  expect 'names src/b.rs, which' swap "$PLAN" 'src/a.rs --all' 'src/b.rs --all'
  expect 'beginner.md: the persona has no file' rm docs/reviewers/beginner.md
  expect 'nobody.md: the persona is in no table' put docs/reviewers/nobody.md '# x'
  expect 'beginner reviews no kind of change' swap "$PLAN" 'none | Beginner' 'none | none'
  expect 'nobody reviews changes but is no persona' swap "$PLAN" 'none | Beginner' 'Nobody | Beginner'
  expect 'btn2 from crates/iced/src/theme.rs is not on the list' put "$THEME" 'pub fn btn2(t: Tokens) {}'
  expect 'danger does not exist in' swap "$DESIGN" '`btn`' '`btn`, `danger`'
  expect 'warn from crates/iced/src/theme.rs is not on the list' swap "$THEME" 'pub accent: Color,' 'pub accent: Color,\n    pub warn: Color,'
  expect 'accent from crates/iced/src/theme.rs is not on the list' swap "$DESIGN" '^| `accent`.*' ''
  expect 'accent from crates/iced/src/theme.rs is not on the list' swap "$DESIGN" '^| Main.*' ''
  expect 'src/ö.rs:1: ADR-0009 does not exist' put src/ö.rs '// ADR-0009'
  expect '"q".rs:1: ADR-0009 does not exist' put '"q".rs' '// ADR-0009'
  expect 'src/a.rs:20: ADR-0009 does not exist' dashed
  expect 'the name does not start with' unnumbered
  expect 'docs/adr/0003-x.md: the file is empty' touch docs/adr/0003-x.md
  expect 'no Governs: line' swap docs/adr/0002-number.md '^Governs.*' ''
  expect 'no title' both swap "$PLAN" '^# Plan' 'Plan'
  expect 'no Issue' both swap "$PLAN" '^Issue: #1' 'Issue: 1'
  expect 'docs/adr/README.md: out of date' swap docs/adr/0002-number.md 'Number 0002' 'Another title'
  expect 'docs/specs/README.md: out of date' put docs/specs/README.md 'by hand'
  expect 'is missing' swap docs/adr/README.md '^<!--.*' ''
  [ "$FAILED" = 0 ] || return 1
  echo "self-test: passed"
}

case "${1:---check}" in
  --self-test) self_test ;;
  --write) cd "$(dirname "$0")/.." && write ;;
  --check)
    cd "$(dirname "$0")/.."
    found=$(problems)
    if [ -n "$found" ]; then
      printf '%s\n' "$found" >&2
      exit 1
    fi
    echo "planning docs: $(entries docs/adr | wc -l) ADRs and $(entries docs/specs | wc -l) specs are in order"
    ;;
  *)
    sed -n '/^# Usage/,/^# Requires/{ s/^# \{0,1\}//; p; }' "$0" >&2
    exit 2
    ;;
esac
