#!/usr/bin/env bash
# Supported-OS floor check (#177).
#
# packaging/support-floors.toml records, per platform, the floor release, the
# date its vendor drops it (`*_support_ends`) and the date to re-check it
# (`*_next_review`). Nothing flagged those dates when they came: #174 found the
# Windows and Fedora reviews weeks overdue, with the .msi still installing on an
# out-of-support Windows. This script is that flag. It runs weekly from
# .github/workflows/os-floors.yml, which opens or updates an issue on findings.
#
#   offline  every `*_next_review` and `*_support_ends` date, and
#            `linux_glibc_next_review`, against today (UTC). A review date that
#            has arrived, or an end that has passed, is a finding. A YYYY-MM date
#            is due from the first day of its month and passed after its last.
#   online   (OS_FLOORS_ONLINE=1) each floor release against the endoflife.date
#            API, the one source that covers every platform here. It is an
#            alarm, not the authority: a finding says to confirm on the vendor
#            page the floors file cites. It reads the field that matches the
#            policy (vendor standard support only): Debian's `eoas`, regular
#            security support (its `eol` is Debian LTS); Windows' Enterprise /
#            Education edition (any edition keeps a version supported, and those
#            outlast Home / Pro); `eol` elsewhere. A floor listed as end-of-life,
#            or with an end earlier than the file records, is a finding. A later
#            end is not: projections slip (Fedora's do), and the review date
#            catches those.
#
# Usage:
#   scripts/os-floors.sh                     # offline check
#   OS_FLOORS_ONLINE=1 scripts/os-floors.sh  # offline and online, as CI runs it
#   scripts/os-floors.sh --self-test         # pin the checks on a fixture (offline)
#
# The findings go to stdout as a Markdown list. Exit status: 0 no finding,
# 1 findings, 2 the check could not finish (an unreadable or malformed floors
# file, a lookup that failed). OS_FLOORS_FILE and OS_FLOORS_TODAY (YYYY-MM-DD)
# override the floors file and today's date; the self-test sets both.
#
# Requires: bash 4.4+, date (+ curl and jq online).
set -euo pipefail

self="$(cd "$(dirname "$0")" && pwd)/$(basename "$0")"
cd "$(dirname "$0")/.."

# Dates compare as strings; a C locale compares them byte by byte.
export LC_ALL=C

floors_file="${OS_FLOORS_FILE:-packaging/support-floors.toml}"
today="${OS_FLOORS_TODAY:-$(date -u +%F)}"

platforms=(macos windows debian ubuntu fedora opensuse_leap)
declare -A name=(
  [macos]=macOS [windows]=Windows [debian]=Debian [ubuntu]=Ubuntu
  [fedora]=Fedora [opensuse_leap]="openSUSE Leap"
)
declare -A min_key=(
  [macos]=macos_min_version [windows]=windows_min_version [debian]=debian_min
  [ubuntu]=ubuntu_min [fedora]=fedora_min [opensuse_leap]=opensuse_leap_min
)

declare -A floor=()
findings=()
errors=()

die() {
  echo "error: $*" >&2
  exit 2
}

is_date() { [[ "$1" =~ ^[0-9]{4}-[0-9]{2}(-[0-9]{2})?$ ]]; }

# Read the flat floors file (only `key = "value"` lines and comments, the format
# its header fixes) into `floor`, and check that every key this script reads is
# there and every date is ISO.
load_floors() {
  local line n=0 key
  local re='^([a-z0-9_]+)[[:space:]]*=[[:space:]]*"([^"]*)"[[:space:]]*$'
  [ -r "$floors_file" ] || die "cannot read $floors_file"
  while IFS= read -r line || [ -n "$line" ]; do
    n=$((n + 1))
    line="${line#"${line%%[![:space:]]*}"}"
    [[ -z "$line" || "$line" == \#* ]] && continue
    [[ "$line" =~ $re ]] || die "$floors_file:$n is not a \`key = \"value\"\` line"
    floor[${BASH_REMATCH[1]}]="${BASH_REMATCH[2]}"
  done <"$floors_file"

  local p
  for p in "${platforms[@]}"; do
    for key in "${min_key[$p]}" "${p}_support_ends" "${p}_next_review" "${p}_source"; do
      [ -n "${floor[$key]-}" ] || die "$floors_file lacks \`$key\`"
    done
    for key in "${p}_support_ends" "${p}_next_review"; do
      is_date "${floor[$key]}" || die "$floors_file: \`$key\` is not an ISO date"
    done
  done
  for key in linux_min_glibc linux_min_glibc_from linux_glibc_next_review linux_glibc_source; do
    [ -n "${floor[$key]-}" ] || die "$floors_file lacks \`$key\`"
  done
  is_date "${floor[linux_glibc_next_review]}" ||
    die "$floors_file: \`linux_glibc_next_review\` is not an ISO date"
}

# Today cut to the precision of the date $1, so a YYYY-MM date compares by month.
today_at() { printf '%s' "${today:0:${#1}}"; }
# Whether the date $1 has arrived (today is on or after it).
arrived() { ! [[ "$(today_at "$1")" < "$1" ]]; }
# Whether the date $1 has passed (today is after it).
passed() { [[ "$(today_at "$1")" > "$1" ]]; }

label_of() { printf '%s %s' "${name[$1]}" "${floor[${min_key[$1]}]}"; }

check_dates() {
  local p label ends review
  for p in "${platforms[@]}"; do
    label="$(label_of "$p")"
    ends="${floor[${p}_support_ends]}"
    review="${floor[${p}_next_review]}"
    if passed "$ends"; then
      findings+=("**$label**: its recorded end, $ends (\`${p}_support_ends\`), has passed. Confirm on ${floor[${p}_source]}, then raise the floor or record the vendor's new date.")
    elif arrived "$review"; then
      findings+=("**$label**: its review date, $review (\`${p}_next_review\`), has arrived. Re-check it on ${floor[${p}_source]}.")
    fi
  done
  review="${floor[linux_glibc_next_review]}"
  if arrived "$review"; then
    findings+=("**glibc ${floor[linux_min_glibc]}** (${floor[linux_min_glibc_from]}): its review date, $review (\`linux_glibc_next_review\`), has arrived. Re-check it on ${floor[linux_glibc_source]}.")
  fi
}

# The endoflife.date product, release and lifecycle field that match the floor
# policy for platform $1, as "product release field". The field names the pair
# `is<Field>` / `<field>From` in the API's answer.
eol_lookup() {
  local v="${floor[${min_key[$1]}]}"
  case "$1" in
    macos) echo "macos ${v%%.*} eol" ;; # "15.0" -> release "15"
    windows)
      v="${v,,}"
      echo "windows ${v// /-}-e eol" # "11 24H2" -> "11-24h2-e", Enterprise/Education
      ;;
    debian) echo "debian $v eoas" ;; # regular security support; `eol` is Debian LTS
    ubuntu) echo "ubuntu $v eol" ;;  # standard support; ESM is `eoes`
    fedora) echo "fedora $v eol" ;;
    opensuse_leap) echo "opensuse $v eol" ;;
  esac
}

# Judge platform $1's floor from endoflife.date's answer: $2 whether it is
# end-of-life (true / false), $3 the date it ends (or null), $4 where it came from.
judge_release() {
  local p="$1" is_eol="$2" from="$3" url="$4" label ends
  label="$(label_of "$p")"
  ends="${floor[${p}_support_ends]}"
  case "$is_eol" in
    true)
      findings+=("**$label** is end-of-life${from:+ since $from} by endoflife.date ($url). Confirm on ${floor[${p}_source]}, then raise the floor.")
      ;;
    false)
      if is_date "$from" && [[ "${from:0:${#ends}}" < "$ends" ]]; then
        findings+=("**$label**: endoflife.date gives its end as $from ($url), earlier than the recorded $ends (\`${p}_support_ends\`). Confirm on ${floor[${p}_source]} and record the vendor's date.")
      fi
      ;;
    *) errors+=("**$label**: endoflife.date answered \`$is_eol\` for its end-of-life flag ($url)") ;;
  esac
}

check_online() {
  command -v curl >/dev/null || die "curl is required for the online check"
  command -v jq >/dev/null || die "jq is required for the online check"
  local p product release field url json is_eol from
  for p in "${platforms[@]}"; do
    read -r product release field <<<"$(eol_lookup "$p")"
    url="https://endoflife.date/api/v1/products/$product/releases/$release"
    if ! json="$(curl -fsS --max-time 30 --retry 3 "$url")"; then
      errors+=("**$(label_of "$p")**: no answer from $url")
      continue
    fi
    if ! read -r is_eol from < <(jq -r --arg is "is${field^}" --arg from "${field}From" \
      '.result | "\(.[$is]) \(.[$from] // "")"' <<<"$json"); then
      errors+=("**$(label_of "$p")**: unreadable answer from $url")
      continue
    fi
    judge_release "$p" "$is_eol" "$from" "$url"
  done
}

report() {
  local line
  if [ ${#findings[@]} -eq 0 ] && [ ${#errors[@]} -eq 0 ]; then
    echo "No findings: every floor is before its review date and its recorded end${OS_FLOORS_ONLINE:+, and none is end-of-life by endoflife.date}."
    return
  fi
  for line in "${findings[@]}"; do echo "- $line"; done
  if [ ${#errors[@]} -gt 0 ]; then
    [ ${#findings[@]} -eq 0 ] || echo
    echo "The check could not finish:"
    for line in "${errors[@]}"; do echo "- $line"; done
  fi
}

# Runs the offline check on a fixture floors file at fixed dates, and the
# online verdicts on fixed endoflife.date answers, and fails on any mismatch.
self_test() {
  local dir failures=0
  dir="$(mktemp -d)"
  # Expanded now: the trap runs after this function's locals are gone.
  # shellcheck disable=SC2064
  trap "rm -rf '$dir'" EXIT
  cat >"$dir/floors.toml" <<'EOF'
# Fixture: the shape of packaging/support-floors.toml, with fixed dates.
macos_min_version = "15.0"
macos_support_ends = "2027-09"
macos_next_review = "2027-09"
macos_source = "https://example.invalid/macos"
windows_min_version = "11 24H2"
windows_support_ends = "2027-10-12"
windows_next_review = "2027-10-13"
windows_source = "https://example.invalid/windows"
debian_min = "13"
debian_support_ends = "2028-08"
debian_next_review = "2028-08"
debian_source = "https://example.invalid/debian"
ubuntu_min = "22.04"
ubuntu_support_ends = "2027-05-31"
ubuntu_next_review = "2027-04-17"
ubuntu_source = "https://example.invalid/ubuntu"
fedora_min = "44"
fedora_support_ends = "2027-05-19"
fedora_next_review = "2027-05-19"
fedora_source = "https://example.invalid/fedora"
opensuse_leap_min = "16.0"
opensuse_leap_support_ends = "2027-10-31"
opensuse_leap_next_review = "2027-10-31"
opensuse_leap_source = "https://example.invalid/opensuse"
linux_min_glibc = "2.35"
linux_min_glibc_from = "Ubuntu 22.04"
linux_glibc_next_review = "2027-04-17"
linux_glibc_source = "https://example.invalid/glibc"
EOF

  fail() {
    echo "self-test: FAIL: $*" >&2
    failures=$((failures + 1))
  }

  # Run the offline check on floors file $1 at date $2 and expect exit status
  # $3, exactly the finding lines $4 (one "<label>|<state>" per line, state
  # "arrived" or "passed"), in that order.
  expect() {
    local file="$1" day="$2" want_status="$3" want="$4" out status=0 got
    out="$(OS_FLOORS_FILE="$file" OS_FLOORS_TODAY="$day" OS_FLOORS_ONLINE='' \
      bash "$self" 2>/dev/null)" || status=$?
    [ "$status" = "$want_status" ] || fail "$day: exit $status, expected $want_status"
    got="$(sed -n 's/^- \*\*\([^*]*\)\*\*.* has \(arrived\|passed\)\..*/\1|\2/p' <<<"$out")"
    [ "$got" = "$want" ] || fail "$day: findings
$got
expected
$want"
  }

  local f="$dir/floors.toml"
  # The day before the first review: nothing is due.
  expect "$f" 2027-04-16 0 ""
  # A review date is due on the day itself.
  expect "$f" 2027-04-17 1 "Ubuntu 22.04|arrived
glibc 2.35|arrived"
  # An end is passed the day after it; the last day of support is not a finding.
  expect "$f" 2027-05-31 1 "Ubuntu 22.04|arrived
Fedora 44|passed
glibc 2.35|arrived"
  expect "$f" 2027-06-01 1 "Ubuntu 22.04|passed
Fedora 44|passed
glibc 2.35|arrived"
  # A YYYY-MM review is due from the first of its month, a YYYY-MM end passed
  # after the last day of its month.
  expect "$f" 2027-08-31 1 "Ubuntu 22.04|passed
Fedora 44|passed
glibc 2.35|arrived"
  expect "$f" 2027-09-30 1 "macOS 15.0|arrived
Ubuntu 22.04|passed
Fedora 44|passed
glibc 2.35|arrived"
  expect "$f" 2027-10-01 1 "macOS 15.0|passed
Ubuntu 22.04|passed
Fedora 44|passed
glibc 2.35|arrived"

  # A malformed file, a missing key or a non-ISO date stops the check.
  sed 's/^fedora_min = "44"$/fedora_min = 44/' "$f" >"$dir/unquoted.toml"
  expect "$dir/unquoted.toml" 2027-01-01 2 ""
  grep -v '^opensuse_leap_source' "$f" >"$dir/missing.toml"
  expect "$dir/missing.toml" 2027-01-01 2 ""
  sed 's/^debian_next_review = .*/debian_next_review = "August 2028"/' "$f" >"$dir/date.toml"
  expect "$dir/date.toml" 2027-01-01 2 ""

  # The lookups name the release and the policy's field on each platform.
  floors_file="$f"
  load_floors
  local p want
  declare -A lookup=(
    [macos]="macos 15 eol" [windows]="windows 11-24h2-e eol" [debian]="debian 13 eoas"
    [ubuntu]="ubuntu 22.04 eol" [fedora]="fedora 44 eol" [opensuse_leap]="opensuse 16.0 eol"
  )
  for p in "${platforms[@]}"; do
    want="${lookup[$p]}"
    [ "$(eol_lookup "$p")" = "$want" ] || fail "lookup for $p: $(eol_lookup "$p"), expected $want"
  done

  # endoflife.date's verdicts: EOL is a finding; an end earlier than the file's
  # is one, compared at the file's precision; a later or equal end, or none, is
  # not; an unexpected flag is an error.
  verdict() {
    findings=()
    errors=()
    judge_release "$1" "$2" "$3" "https://example.invalid/api"
    local got="${#findings[@]}/${#errors[@]}"
    [ "$got" = "$4" ] || fail "verdict $1 $2 $3: $got findings/errors, expected $4"
  }
  verdict fedora true 2026-12-02 1/0
  verdict fedora false 2027-06-02 0/0
  verdict fedora false 2027-05-19 0/0
  verdict fedora false 2027-05-18 1/0
  verdict macos false "" 0/0
  verdict debian false 2028-08-09 0/0
  verdict debian false 2028-07-31 1/0
  verdict ubuntu false 2027-06-01 0/0
  verdict ubuntu null "" 0/1

  if [ "$failures" -gt 0 ]; then
    echo "self-test: $failures failure(s)" >&2
    exit 1
  fi
  echo "self-test: ok"
}

case "${1:-}" in
  --self-test)
    self_test
    exit 0
    ;;
  "") ;;
  *) die "unknown argument: $1 (see the header of $0)" ;;
esac

[[ "$today" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}$ ]] || die "OS_FLOORS_TODAY is not YYYY-MM-DD: $today"
load_floors
check_dates
[ -z "${OS_FLOORS_ONLINE:-}" ] || check_online
report
if [ ${#findings[@]} -gt 0 ]; then
  exit 1
elif [ ${#errors[@]} -gt 0 ]; then
  exit 2
fi
