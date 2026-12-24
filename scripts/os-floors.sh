#!/usr/bin/env bash
# Supported-OS floor check (#177).
#
# packaging/support-floors.toml records, per platform, the floor release, the
# date its vendor drops it (`*_support_ends`) and the date to re-check it
# (`*_next_review`). Nothing flagged those dates when they came: #174 found the
# Windows and Fedora reviews weeks overdue, with the .msi still installing on an
# out-of-support Windows. This script is that flag. It runs weekly from
# .github/workflows/os-floors.yml, which opens or updates an issue on findings
# and closes it on the first run that finds nothing with every lookup answered.
# Everything it checks comes from the floors file and the database, so raising
# a floor clears its findings with no change here.
#
#   offline  every `*_next_review` and `*_support_ends` date, and
#            `linux_glibc_next_review`, against today (UTC). A review date or
#            an end that has arrived or is less than two weeks away is a
#            finding: the run is weekly, so the first warning comes 7 to 13
#            days before the date, whatever day of the week it falls on. An
#            end that has passed is a finding too. A floor's end, once it is
#            that close, is reported in place of its review date. A YYYY-MM
#            date is due from the first day of its month and passed after its
#            last.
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
#            catches those. The `*_releases` lists, which packaging.yml starts
#            the packages on (#190), are held against the same answer: a listed
#            release that is end-of-life is a finding, and so is a supported one
#            that is out, is not older than the floor and is not listed. (There
#            is no such list for Windows, whose test machines come in no choice
#            of release. LMDE has a list but no dates: Mint announces none.) A
#            release the database does not list, or an answer without a list of
#            releases or without a true or false end-of-life flag, means the
#            check is broken.
#            A lookup with no usable answer (no connection, an HTTP error, a body
#            that is not JSON) is reported apart: it says nothing about a floor.
#
# Usage:
#   scripts/os-floors.sh                     # offline check
#   OS_FLOORS_ONLINE=1 scripts/os-floors.sh  # offline and online, as CI runs it
#   scripts/os-floors.sh --self-test         # pin the checks on fixtures (offline)
#
# The findings go to stdout as a Markdown list, what stopped the check after
# them. The exit status is the sum of:
#   1  findings;
#   2  the check is broken: an unreadable or malformed floors file, a release
#      in it that endoflife.date does not list, an answer without a list of
#      releases or without a true or false end-of-life flag, or a command in
#      this script failing;
#   4  no usable answer from endoflife.date for a floor: most likely an outage,
#      which says nothing about the floors.
# 0 means nothing was found and nothing stood in the way. The workflow opens its
# issue on 1, and its run fails on anything but 0. OS_FLOORS_FILE and
# OS_FLOORS_TODAY (YYYY-MM-DD) override the floors file and today's date; the
# self-test sets both.
#
# Requires: bash 4.4+, date; curl and jq online; jq for the self-test, which
# runs the online check on recorded answers through a stand-in for curl.
set -Eeuo pipefail
# A command that fails unexpectedly means a broken check (exit status 2), never
# findings (1) or an outage (4); -E carries the trap into functions.
trap 'echo "error: line $LINENO: \`$BASH_COMMAND\` failed" >&2; exit 2' ERR

self="$(cd "$(dirname "$0")" && pwd)/$(basename "$0")"
cd "$(dirname "$0")/.."

# Dates compare as strings; a C locale compares them byte by byte.
export LC_ALL=C

floors_file="${OS_FLOORS_FILE:-packaging/support-floors.toml}"
today="" # set_today

platforms=(macos windows debian ubuntu fedora opensuse_leap)
declare -A name=(
  [macos]=macOS [windows]=Windows [debian]=Debian [ubuntu]=Ubuntu
  [fedora]=Fedora [opensuse_leap]="openSUSE Leap" [lmde]=LMDE
)
declare -A min_key=(
  [macos]=macos_min_version [windows]=windows_min_version [debian]=debian_min
  [ubuntu]=ubuntu_min [fedora]=fedora_min [opensuse_leap]=opensuse_leap_min
  [lmde]=lmde_min # taken from its list by load_floors
)

# The platforms with a `<platform>_releases` list: every supported release, oldest
# first, so the floor is its first entry.
listed=(macos debian ubuntu fedora opensuse_leap lmde)

declare -A floor=()
findings=()
errors=()     # the check is broken
unanswered=() # endoflife.date gave no usable answer

die() {
  echo "error: $*" >&2
  exit 2
}

# Whether $1 is a calendar date, YYYY-MM-DD or YYYY-MM. A month or day that does
# not exist would still sort and count, and move an alarm by weeks.
is_date() {
  [[ "$1" =~ ^([0-9]{4})-(0[1-9]|1[0-2])(-([0-3][0-9]))?$ ]] || return 1
  [ -n "${BASH_REMATCH[4]}" ] || return 0
  local y=$((10#${BASH_REMATCH[1]})) m=$((10#${BASH_REMATCH[2]})) d=$((10#${BASH_REMATCH[4]}))
  local days=(31 28 31 30 31 30 31 31 30 31 30 31)
  if ((y % 4 == 0 && y % 100 != 0 || y % 400 == 0)); then days[1]=29; fi
  ((d >= 1 && d <= days[m - 1]))
}

# Today's date (UTC), or OS_FLOORS_TODAY's.
set_today() {
  today="${OS_FLOORS_TODAY:-$(date -u +%F)}"
  [ ${#today} = 10 ] && is_date "$today" || die "OS_FLOORS_TODAY is not a YYYY-MM-DD date: $today"
}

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
  floor[lmde_min]="${floor[lmde_releases]-}"
  floor[lmde_min]="${floor[lmde_min]%% *}"
  local release list next
  for p in "${listed[@]}"; do
    key="${p}_releases"
    list="${floor[$key]-}"
    [[ "$list" =~ ^[0-9]+(\.[0-9]+)*(\ [0-9]+(\.[0-9]+)*)*$ ]] || die "$floors_file: \`$key\` is not a list of releases"
    read -r _ release _ <<<"$(eol_lookup "$p")"
    [ "${list%% *}" = "$release" ] ||
      die "$floors_file: \`$key\` starts with ${list%% *}, not with the floor, $release"
    # The tests take the last one for the newest.
    for next in ${list#"$release"}; do
      older "$release" "$next" ||
        die "$floors_file: \`$key\` is not sorted, oldest first: $next comes after $release"
      release="$next"
    done
  done
  for key in linux_min_glibc linux_min_glibc_from linux_glibc_next_review linux_glibc_source \
    lmde_source; do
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

# The days from 1970-01-01 to the date $1 (a YYYY-MM date counts from the first
# of its month), in shell arithmetic so no particular date(1) is needed: GNU and
# BSD date add days differently. The civil-to-days formula over 400-year eras.
day_number() {
  local y=$((10#${1:0:4})) m=$((10#${1:5:2})) d="${1:8:2}"
  d=$((10#${d:-01}))
  ((y -= m <= 2)) || true
  local era=$((y / 400))
  local yoe=$((y - era * 400))
  local doy=$(((153 * (m > 2 ? m - 3 : m + 9) + 2) / 5 + d - 1))
  echo $((era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468))
}
# Whether the date $1 is less than two weeks (13 days or fewer) after today.
# The run is weekly, so 13 days gives every date its first warning 7 to 13 days
# ahead. A week's window gave a date that falls on a Tuesday, as Windows' ends
# do, one day's notice from the Monday run.
due_soon() { (($(day_number "$1") - $(day_number "$today") <= 13)); }

label_of() { printf '%s %s' "${name[$1]}" "${floor[${min_key[$1]}]}"; }

# A finding for the review date in key $2 of the release labelled $1, whose
# source is $3, once it has arrived or is less than two weeks away.
check_review() {
  local label="$1" key="$2" source="$3" review="${floor[$2]}"
  if arrived "$review"; then
    findings+=("$label: its review date, $review (\`$key\`), has arrived. Re-check it on $source.")
  elif due_soon "$review"; then
    findings+=("$label: its review date, $review (\`$key\`), is less than two weeks away. Re-check it on $source.")
  fi
}

check_dates() {
  local p label ends
  for p in "${platforms[@]}"; do
    label="**$(label_of "$p")**"
    ends="${floor[${p}_support_ends]}"
    if passed "$ends"; then
      findings+=("$label: its recorded end, $ends (\`${p}_support_ends\`), has passed. Confirm on ${floor[${p}_source]}, then raise the floor or record the vendor's new date.")
    elif arrived "$ends"; then
      findings+=("$label: its recorded end, $ends (\`${p}_support_ends\`), has arrived. Confirm on ${floor[${p}_source]}, then raise the floor or record the vendor's new date.")
    elif due_soon "$ends"; then
      findings+=("$label: its recorded end, $ends (\`${p}_support_ends\`), is less than two weeks away. Confirm on ${floor[${p}_source]}, then raise the floor or record the vendor's new date.")
    else
      check_review "$label" "${p}_next_review" "${floor[${p}_source]}"
    fi
  done
  check_review "**glibc ${floor[linux_min_glibc]}** (${floor[linux_min_glibc_from]})" \
    linux_glibc_next_review "${floor[linux_glibc_source]}"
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
    lmde) echo "linuxmint $v eol" ;; # its releases are named lmde7 and so on there
  esac
}

# From endoflife.date's answer for a product on stdin, the lifecycle field $1 of
# every release that is out by today, as lines of "release flag date":
# `is<Field>` (true, false, or null when the answer lacks it) and `<field>From`
# (empty when the answer gives none).
read_answer() {
  jq -r --arg is "is${1^}" --arg from "${1}From" --arg today "$today" '.result.releases[]
    | select((.releaseDate // "") <= $today) | "\(.name) \(.[$is]) \(.[$from] // "")"'
}

# Whether release $1 is older than release $2, number by number ("9.4" < "10").
older() {
  local left right i
  IFS=. read -ra left <<<"$1"
  IFS=. read -ra right <<<"$2"
  for ((i = 0; i < ${#left[@]} || i < ${#right[@]}; i++)); do
    if ((10#${left[i]:-0} != 10#${right[i]:-0})); then
      ((10#${left[i]:-0} < 10#${right[i]:-0}))
      return
    fi
  done
  return 1
}

# Judge platform $1's floor from endoflife.date's answer: $2 whether it is
# end-of-life (true / false), $3 the date it ends (or empty), $4 where it came
# from.
judge_release() {
  local p="$1" is_eol="$2" from="$3" url="$4" label ends
  label="$(label_of "$p")"
  ends="${floor[${p}_support_ends]-}"
  case "$is_eol" in
    true)
      # The date goes into an issue body only when it is one.
      local since=""
      if is_date "$from"; then since=" since $from"; fi
      findings+=("**$label** is end-of-life$since by endoflife.date ($url). Confirm on ${floor[${p}_source]}, then raise the floor.")
      ;;
    false)
      # ISO dates compare as strings, and a day inside a YYYY-MM end sorts
      # after it, so only an end before the recorded month counts as earlier.
      if is_date "$from" && [[ "$from" < "$ends" ]]; then
        findings+=("**$label**: endoflife.date gives its end as $from ($url), earlier than the recorded $ends (\`${p}_support_ends\`). Confirm on ${floor[${p}_source]} and record the vendor's date.")
      fi
      ;;
    *) errors+=("**$label**: endoflife.date's answer has no true or false end-of-life flag ($url)") ;;
  esac
}

# Hold platform $1's list of tested releases against endoflife.date's answer: $2 its
# lines from read_answer, $3 where it came from. The floor itself is judge_release's.
check_list() {
  local p="$1" answer="$2" url="$3" key="${1}_releases" min release flag
  local source="${floor[${p}_source]}"
  read -r _ min _ <<<"$(eol_lookup "$p")"
  for release in ${floor[$key]}; do
    grep -q "^$release " <<<"$answer" ||
      errors+=("**${name[$p]} $release**: endoflife.date does not list it as released ($url). Check its name in \`$key\`.")
  done
  while read -r release flag _; do
    [[ "$release" =~ ^[0-9]+(\.[0-9]+)*$ ]] || continue # a name, not a number
    if older "$release" "$min" || [ "$release" = "$min" ]; then continue; fi
    case "$flag: ${floor[$key]} " in
      true:*" $release "*)
        findings+=("**${name[$p]} $release** is tested but no longer supported, by endoflife.date ($url). Confirm on $source, then take it out of \`$key\`.")
        ;;
      false:*" $release "*) ;;
      false:*)
        findings+=("**${name[$p]} $release** is supported but not tested, by endoflife.date ($url). Confirm on $source, then add it to \`$key\` once packaging.yml has a machine to test it on.")
        ;;
      null:*) errors+=("**${name[$p]} $release**: endoflife.date's answer has no true or false end-of-life flag ($url)") ;;
    esac
  done <<<"$answer"
}

check_online() {
  command -v curl >/dev/null || die "curl is required for the online check"
  command -v jq >/dev/null || die "jq is required for the online check"
  local p label product release field url out code answer line
  for p in "${platforms[@]}" lmde; do
    label="**$(label_of "$p")**"
    read -r product release field <<<"$(eol_lookup "$p")"
    url="https://endoflife.date/api/v1/products/$product"
    # The answer, then its HTTP status on a line of its own: 000 when no answer
    # came, and then curl fails too, which only the status needs to say. Without
    # -f, the page of a failed attempt stays in front of the answer to its retry.
    # A server that is overloaded can ask for any wait before a retry.
    out="$(curl -fsS --max-time 30 --retry 3 --retry-max-time 120 -w '\n%{http_code}' "$url")" || true
    code="${out##*$'\n'}"
    case "$code" in
      200) ;;
      3?? | 404 | 410)
        errors+=("$label: endoflife.date does not list \`$product\` at $url (HTTP status $code). Check the lookup in this script.")
        continue
        ;;
      *)
        unanswered+=("$label: no answer from $url (HTTP status ${code:-none})")
        continue
        ;;
    esac
    out="${out%$'\n'*}"
    if ! jq -e . <<<"$out" >/dev/null 2>&1; then
      unanswered+=("$label: unreadable answer from $url (not JSON)")
      continue
    fi
    if ! answer="$(read_answer "$field" <<<"$out" 2>/dev/null)"; then
      errors+=("$label: endoflife.date's answer has no list of releases ($url)")
      continue
    fi
    [ "$p" != lmde ] || answer="$(sed -n 's/^lmde//p' <<<"$answer")"
    if ! line="$(grep "^$release " <<<"$answer")"; then
      errors+=("$label: endoflife.date does not list release \`$release\` of \`$product\` ($url). Check the floor's name; the database can take a few days to add a new release.")
      continue
    fi
    line="${line#* }"
    judge_release "$p" "${line%% *}" "${line#* }" "$url"
    [ -z "${floor[${p}_releases]-}" ] || check_list "$p" "$answer" "$url"
  done
}

report() {
  local line
  if [ $((${#findings[@]} + ${#errors[@]} + ${#unanswered[@]})) -eq 0 ]; then
    echo "No findings: no review date or recorded end has arrived or is less than two weeks away${OS_FLOORS_ONLINE:+, endoflife.date lists no floor as end-of-life or ending earlier, and the tested releases are the supported ones}."
    return
  fi
  for line in "${findings[@]}"; do echo "- $line"; done
  if [ $((${#errors[@]} + ${#unanswered[@]})) -gt 0 ]; then
    [ ${#findings[@]} -eq 0 ] || echo
    echo "The check could not finish:"
    for line in "${errors[@]}" "${unanswered[@]}"; do echo "- $line"; done
  fi
}

# Runs the whole check, offline and online, on a fixture floors file at fixed
# dates, the online half on answers endoflife.date gave on 2026-12-15, served by
# a stand-in for curl; then the lookups and verdicts on their own. Fails on any
# mismatch.
self_test() {
  command -v jq >/dev/null || die "the self-test needs jq: it runs the online check on recorded answers"
  local failures=0
  # Global, not local: the trap runs after this function has returned.
  dir="$(mktemp -d)"
  trap 'rm -rf "$dir"' EXIT
  cat >"$dir/floors.toml" <<'EOF'
# Fixture: the shape of packaging/support-floors.toml, with fixed dates.
macos_min_version = "15.0"
macos_releases = "15"
macos_support_ends = "2027-09"
macos_next_review = "2027-09"
macos_source = "https://example.invalid/macos"
windows_min_version = "11 24H2"
windows_support_ends = "2027-10-12"
windows_next_review = "2027-10-13"
windows_source = "https://example.invalid/windows"
debian_min = "13"
debian_releases = "13"
debian_support_ends = "2028-08"
debian_next_review = "2028-07"
debian_source = "https://example.invalid/debian"
ubuntu_min = "22.04"
ubuntu_releases = "22.04"
ubuntu_support_ends = "2027-05-31"
ubuntu_next_review = "2027-04-17"
ubuntu_source = "https://example.invalid/ubuntu"
fedora_min = "44"
fedora_releases = "44"
fedora_support_ends = "2027-05-19"
fedora_next_review = "2027-05-19"
fedora_source = "https://example.invalid/fedora"
opensuse_leap_min = "16.0"
opensuse_leap_releases = "16.0"
opensuse_leap_support_ends = "2027-10-31"
opensuse_leap_next_review = "2027-10-31"
opensuse_leap_source = "https://example.invalid/opensuse"
linux_min_glibc = "2.35"
linux_min_glibc_from = "Ubuntu 22.04"
linux_glibc_next_review = "2027-04-17"
linux_glibc_source = "https://example.invalid/glibc"
lmde_releases = "7"
lmde_source = "https://example.invalid/lmde"
EOF

  # A stand-in for curl: answers an endoflife.date product URL (its last
  # argument) from the releases in $OS_FLOORS_ANSWERS/<product>_<release>.json,
  # with a 404 page as the API does for a product it does not have, or, when a
  # <product>.down file is there, with nothing and curl's exit status for a host
  # it cannot reach, or, with a <product>.moved file, with the status in it, such
  # as a redirect, which -f lets pass and only -L would follow, or, for a
  # <product>.html file, with that content and status 200, as an error page in
  # front of the API might. For a <product>.retry file, the first attempt fails
  # with that page and status 503, and only --retry makes a second one, which
  # --retry-max-time has to limit. Like curl, it writes an error's page only
  # without -f, and the status after the answer only for `-w '\n%{http_code}'`.
  mkdir "$dir/bin"
  cat >"$dir/bin/curl" <<'EOF'
#!/usr/bin/env bash
url="${!#}"
base="$OS_FLOORS_ANSWERS/${url##*/products/}"
releases=("$base"_*.json)
code=200 status=0 error_pages=yes
[[ "$1" != -*f* ]] || error_pages=no
if [ -f "$base.retry" ] && [ "$error_pages" = yes ]; then cat "$base.retry"; fi
if [ -f "$base.retry" ] && [[ " $* " != *" --retry "*" --retry-max-time "* ]]; then
  code=503
  [ "$error_pages" = yes ] || status=22
elif [ -f "$base.html" ]; then
  cat "$base.html"
elif [ -f "$base.down" ]; then
  code=000 status=7
elif [ -f "$base.moved" ]; then
  code="$(cat "$base.moved")"
  [[ "$code" == 3* || "$error_pages" = yes ]] || status=22
elif [[ "$url" == https://endoflife.date/api/v1/products/* && -f "${releases[0]}" ]]; then
  jq -sc '{schema_version: .[0].schema_version, result: {releases: map(.result)}}' "${releases[@]}"
else
  code=404
  if [ "$error_pages" = yes ]; then
    printf '<!DOCTYPE html><html><head><title>Page not Found | endoflife.date</title></head></html>'
  else
    status=22
  fi
fi
for ((i = 1; i < $#; i++)); do
  j=$((i + 1))
  if [ "${!i}" = -w ] && [ "${!j}" = '\n%{http_code}' ]; then printf '\n%s' "$code"; fi
done
exit "$status"
EOF
  chmod +x "$dir/bin/curl"

  local a="$dir/answers"
  mkdir "$a"
  printf '%s\n' '{"schema_version":"1.2.1","result":{"name":"15","codename":"Sequoia","label":"macOS 15 (Sequoia)","releaseDate":"2024-09-16","isLts":false,"ltsFrom":null,"isEol":false,"eolFrom":null,"isMaintained":true,"latest":{"name":"15.8.3","date":"2026-11-09","link":"https://developer.apple.com/documentation/macos-release-notes/macos-15-release-notes"},"custom":null}}' >"$a/macos_15.json"
  printf '%s\n' '{"schema_version":"1.2.1","result":{"name":"11-24h2-e","codename":null,"label":"11 24H2 (E)","releaseDate":"2024-10-01","isLts":false,"ltsFrom":null,"isEoas":false,"eoasFrom":"2027-10-12","isEol":false,"eolFrom":"2027-10-12","isEoes":null,"eoesFrom":null,"isMaintained":true,"latest":{"name":"10.0.26100","date":null,"link":"https://learn.microsoft.com/windows/release-health/windows11-release-information"},"custom":null}}' >"$a/windows_11-24h2-e.json"
  printf '%s\n' '{"schema_version":"1.2.1","result":{"name":"11-23h2-e","codename":null,"label":"11 23H2 (E)","releaseDate":"2023-10-31","isLts":false,"ltsFrom":null,"isEoas":true,"eoasFrom":"2026-11-10","isEol":true,"eolFrom":"2026-11-10","isEoes":null,"eoesFrom":null,"isMaintained":false,"latest":{"name":"10.0.22631","date":null,"link":"https://learn.microsoft.com/windows/release-health/windows11-release-information"},"custom":null}}' >"$a/windows_11-23h2-e.json"
  printf '%s\n' '{"schema_version":"1.2.1","result":{"name":"13","codename":"Trixie","label":"13 (Trixie)","releaseDate":"2025-08-09","isLts":false,"ltsFrom":null,"isEoas":false,"eoasFrom":"2028-08-09","isEol":false,"eolFrom":"2030-06-30","isEoes":false,"eoesFrom":"2035-06-30","isMaintained":true,"latest":{"name":"13.8","date":"2026-11-21","link":"https://www.debian.org/News/2026/20261121"},"custom":null}}' >"$a/debian_13.json"
  printf '%s\n' '{"schema_version":"1.2.1","result":{"name":"22.04","codename":"Jammy Jellyfish","label":"22.04 '"'"'Jammy Jellyfish'"'"' (LTS)","releaseDate":"2022-04-21","isLts":true,"ltsFrom":null,"isEoas":true,"eoasFrom":"2024-09-30","isEol":false,"eolFrom":"2027-06-01","isEoes":false,"eoesFrom":"2032-04-21","isMaintained":true,"latest":{"name":"22.04.5","date":"2024-09-12","link":"https://wiki.ubuntu.com/JammyJellyfish/ReleaseNotes/"},"custom":null}}' >"$a/ubuntu_22.04.json"
  printf '%s\n' '{"schema_version":"1.2.1","result":{"name":"44","codename":null,"label":"44","releaseDate":"2026-04-28","isLts":false,"ltsFrom":null,"isEol":false,"eolFrom":"2027-06-02","isMaintained":true,"latest":null,"custom":null}}' >"$a/fedora_44.json"
  printf '%s\n' '{"schema_version":"1.2.1","result":{"name":"43","codename":null,"label":"43","releaseDate":"2025-10-28","isLts":false,"ltsFrom":null,"isEol":true,"eolFrom":"2026-12-02","isMaintained":false,"latest":null,"custom":null}}' >"$a/fedora_43.json"
  printf '%s\n' '{"schema_version":"1.2.1","result":{"name":"16.0","codename":null,"label":"Leap 16.0","releaseDate":"2025-10-01","isLts":false,"ltsFrom":null,"isEol":false,"eolFrom":"2027-10-31","isMaintained":true,"latest":null,"custom":null}}' >"$a/opensuse_16.0.json"

  printf '%s\n' '{"schema_version":"1.2.1","result":{"name":"lmde7","codename":"Gigi","label":"LMDE 7 '"'"'Gigi'"'"'","releaseDate":"2025-10-14","isLts":false,"ltsFrom":null,"isEol":false,"eolFrom":null,"isMaintained":true,"latest":null,"custom":null}}' >"$a/linuxmint_lmde7.json"
  # Linux Mint itself, in the same answer, is not LMDE.
  printf '%s\n' '{"schema_version":"1.2.1","result":{"name":"27","codename":"Adrien","label":"27 '"'"'Adrien'"'"'","releaseDate":"2026-12-18","isLts":true,"ltsFrom":null,"isEol":false,"eolFrom":"2031-04-30","isMaintained":true,"latest":null,"custom":null}}' >"$a/linuxmint_27.json"

  # Two made-up ones, neither of which belongs in a list: a release older than the
  # floor that is still supported, and one with a name for a number.
  printf '%s\n' '{"schema_version":"1.2.1","result":{"name":"15.6","codename":null,"label":"Leap 15.6","releaseDate":"2024-06-12","isLts":false,"ltsFrom":null,"isEol":false,"eolFrom":"2027-04-30","isMaintained":true,"latest":null,"custom":null}}' >"$a/opensuse_15.6.json"
  printf '%s\n' '{"schema_version":"1.2.1","result":{"name":"tumbleweed","codename":null,"label":"Tumbleweed","releaseDate":"2014-11-04","isLts":false,"ltsFrom":null,"isEol":false,"eolFrom":null,"isMaintained":true,"latest":null,"custom":null}}' >"$a/opensuse_tumbleweed.json"

  fail() {
    echo "self-test: FAIL: $*" >&2
    failures=$((failures + 1))
  }

  # The finding and error lines of the report $1, each as "<label>|<kind>".
  kinds() {
    local line section=finding re='^- \*\*([^*]+)\*\*(.*)$'
    while IFS= read -r line; do
      [ "$line" != "The check could not finish:" ] || section=error
      [[ "$line" =~ $re ]] || continue
      case "$section:${BASH_REMATCH[2]}" in
        error:*"does not list"*) echo "${BASH_REMATCH[1]}|unlisted" ;;
        error:*"no answer from"* | error:*"unreadable answer from"*) echo "${BASH_REMATCH[1]}|noanswer" ;;
        error:*) echo "${BASH_REMATCH[1]}|error" ;;
        *"is tested but no longer supported"*) echo "${BASH_REMATCH[1]}|dropped" ;;
        *"is supported but not tested"*) echo "${BASH_REMATCH[1]}|untested" ;;
        *"has passed."*) echo "${BASH_REMATCH[1]}|passed" ;;
        *"recorded end"*"has arrived."*) echo "${BASH_REMATCH[1]}|ends" ;;
        *"recorded end"*"is less than two weeks away."*) echo "${BASH_REMATCH[1]}|ending" ;;
        *"has arrived."*) echo "${BASH_REMATCH[1]}|arrived" ;;
        *"is less than two weeks away."*) echo "${BASH_REMATCH[1]}|soon" ;;
        *" is end-of-life "*) echo "${BASH_REMATCH[1]}|eol" ;;
        *"earlier than the recorded"*) echo "${BASH_REMATCH[1]}|earlier" ;;
        *) echo "${BASH_REMATCH[1]}|?" ;;
      esac
    done <<<"$1"
  }

  # Run the check on the floors file $1 at the date $2, online on the answers
  # in the directory $3 when it is not empty, and expect the exit status $4
  # and exactly the lines $5 ("<label>|<kind>", one per line, in order).
  expect() {
    local file="$1" day="$2" answers="$3" want_status="$4" want="$5" out status=0 got
    out="$(PATH="$dir/bin:$PATH" OS_FLOORS_FILE="$file" OS_FLOORS_TODAY="$day" \
      OS_FLOORS_ONLINE="${answers:+1}" OS_FLOORS_ANSWERS="$answers" \
      bash "$self" 2>/dev/null)" || status=$?
    last_out="$out"
    local run="$day${answers:+ online, ${answers##*/}}"
    [ "$status" = "$want_status" ] || fail "$run: exit $status, expected $want_status"
    got="$(kinds "$out")"
    [ "$got" = "$want" ] || fail "$run: lines
$got
expected
$want"
  }

  local f="$dir/floors.toml"
  # Fourteen days before the first review date: nothing is due.
  expect "$f" 2027-04-03 "" 0 ""
  [ "$last_out" = "No findings: no review date or recorded end has arrived or is less than two weeks away." ] ||
    fail "no finding, but the report reads: $last_out"
  # Thirteen days before a review date it is a finding, so the weekly run warns
  # 7 to 13 days ahead, and on the day itself.
  expect "$f" 2027-04-04 "" 1 "Ubuntu 22.04|soon
glibc 2.35|soon"
  [[ "$last_out" == *'- **Ubuntu 22.04**: its review date, 2027-04-17 (`ubuntu_next_review`), is less than two weeks away. Re-check it on https://example.invalid/ubuntu.'* ]] ||
    fail "the review finding does not name its date, key and source: $last_out"
  expect "$f" 2027-04-17 "" 1 "Ubuntu 22.04|arrived
glibc 2.35|arrived"
  # So is an end, in place of the review date: thirteen days before it, on the
  # day itself (the last day of support), and passed the day after.
  expect "$f" 2027-05-05 "" 1 "Ubuntu 22.04|arrived
glibc 2.35|arrived"
  expect "$f" 2027-05-06 "" 1 "Ubuntu 22.04|arrived
Fedora 44|ending
glibc 2.35|arrived"
  [[ "$last_out" == *"- **Fedora 44**: its recorded end, 2027-05-19 (\`fedora_support_ends\`), is less than two weeks away. Confirm on https://example.invalid/fedora, then raise the floor or record the vendor's new date."* ]] ||
    fail "the end finding does not name its date, key and source: $last_out"
  expect "$f" 2027-05-17 "" 1 "Ubuntu 22.04|arrived
Fedora 44|ending
glibc 2.35|arrived"
  expect "$f" 2027-05-18 "" 1 "Ubuntu 22.04|ending
Fedora 44|ending
glibc 2.35|arrived"
  expect "$f" 2027-05-19 "" 1 "Ubuntu 22.04|ending
Fedora 44|ends
glibc 2.35|arrived"
  [[ "$last_out" == *"- **Fedora 44**: its recorded end, 2027-05-19 (\`fedora_support_ends\`), has arrived. Confirm on https://example.invalid/fedora,"* ]] ||
    fail "the end finding does not name its date, key and source: $last_out"
  expect "$f" 2027-05-20 "" 1 "Ubuntu 22.04|ending
Fedora 44|passed
glibc 2.35|arrived"
  expect "$f" 2027-05-31 "" 1 "Ubuntu 22.04|ends
Fedora 44|passed
glibc 2.35|arrived"
  expect "$f" 2027-06-01 "" 1 "Ubuntu 22.04|passed
Fedora 44|passed
glibc 2.35|arrived"
  [[ "$last_out" == *"- **Ubuntu 22.04**: its recorded end, 2027-05-31 (\`ubuntu_support_ends\`), has passed. Confirm on https://example.invalid/ubuntu,"* ]] ||
    fail "the end finding does not name its date, key and source: $last_out"
  # A YYYY-MM end is less than two weeks away from thirteen days before its
  # month, due from its first day and passed after its last. Windows' end,
  # 2027-10-12, is less than two weeks away from 2027-09-29.
  expect "$f" 2027-08-18 "" 1 "Ubuntu 22.04|passed
Fedora 44|passed
glibc 2.35|arrived"
  expect "$f" 2027-08-19 "" 1 "macOS 15.0|ending
Ubuntu 22.04|passed
Fedora 44|passed
glibc 2.35|arrived"
  expect "$f" 2027-08-31 "" 1 "macOS 15.0|ending
Ubuntu 22.04|passed
Fedora 44|passed
glibc 2.35|arrived"
  expect "$f" 2027-09-01 "" 1 "macOS 15.0|ends
Ubuntu 22.04|passed
Fedora 44|passed
glibc 2.35|arrived"
  expect "$f" 2027-09-30 "" 1 "macOS 15.0|ends
Windows 11 24H2|ending
Ubuntu 22.04|passed
Fedora 44|passed
glibc 2.35|arrived"
  expect "$f" 2027-10-01 "" 1 "macOS 15.0|passed
Windows 11 24H2|ending
Ubuntu 22.04|passed
Fedora 44|passed
glibc 2.35|arrived"
  # Windows' end, 2027-10-12, comes the day before its review: the end warns
  # first, where the review date alone would warn a day later.
  expect "$f" 2027-09-28 "" 1 "macOS 15.0|ends
Ubuntu 22.04|passed
Fedora 44|passed
glibc 2.35|arrived"
  expect "$f" 2027-09-29 "" 1 "macOS 15.0|ends
Windows 11 24H2|ending
Ubuntu 22.04|passed
Fedora 44|passed
glibc 2.35|arrived"
  expect "$f" 2027-10-13 "" 1 "macOS 15.0|passed
Windows 11 24H2|passed
Ubuntu 22.04|passed
Fedora 44|passed
glibc 2.35|arrived"
  # A YYYY-MM review date before its floor's end, as Debian's is here: less
  # than two weeks away from thirteen days before its month and due from its
  # first day, until the end comes close enough to be reported in its place.
  debian_at() {
    expect "$f" "$1" "" 1 "macOS 15.0|passed
Windows 11 24H2|passed${2:+
Debian 13|$2}
Ubuntu 22.04|passed
Fedora 44|passed
openSUSE Leap 16.0|passed
glibc 2.35|arrived"
  }
  debian_at 2028-06-17 ""
  debian_at 2028-06-18 soon
  debian_at 2028-06-30 soon
  debian_at 2028-07-01 arrived
  debian_at 2028-07-18 arrived
  debian_at 2028-07-19 ending
  debian_at 2028-08-01 ends
  debian_at 2028-09-01 passed

  # A malformed file, a missing key or a non-ISO date stops the check.
  sed 's/^fedora_min = "44"$/fedora_min = 44/' "$f" >"$dir/unquoted.toml"
  expect "$dir/unquoted.toml" 2027-01-01 "" 2 ""
  grep -v '^opensuse_leap_source' "$f" >"$dir/missing.toml"
  expect "$dir/missing.toml" 2027-01-01 "" 2 ""
  sed 's/^debian_next_review = .*/debian_next_review = "August 2028"/' "$f" >"$dir/date.toml"
  expect "$dir/date.toml" 2027-01-01 "" 2 ""
  # So does a date the calendar does not have, which would otherwise sort past
  # its alarm: a thirteenth month, a 29 February outside a leap year. A real
  # leap day is a date. Today's date is checked the same way, and must name a
  # day.
  sed 's/^ubuntu_next_review = .*/ubuntu_next_review = "2027-13-01"/' "$f" >"$dir/month.toml"
  expect "$dir/month.toml" 2027-01-01 "" 2 ""
  sed 's/^ubuntu_next_review = .*/ubuntu_next_review = "2027-02-29"/' "$f" >"$dir/day.toml"
  expect "$dir/day.toml" 2027-01-01 "" 2 ""
  sed 's/^ubuntu_next_review = .*/ubuntu_next_review = "2028-02-29"/' "$f" >"$dir/leap.toml"
  expect "$dir/leap.toml" 2027-01-01 "" 0 ""
  expect "$f" 2027-04-31 "" 2 ""
  expect "$f" 2027-04 "" 2 ""

  # Online, on a day with no date due: every floor release in support.
  expect "$f" 2027-01-01 "$a" 0 ""
  [ "$last_out" = "No findings: no review date or recorded end has arrived or is less than two weeks away, endoflife.date lists no floor as end-of-life or ending earlier, and the tested releases are the supported ones." ] ||
    fail "no finding online, but the report reads: $last_out"
  # Floors the database lists as end-of-life: Windows 11 23H2 and Fedora 43,
  # as main's floors file stood when #174 raised them. The day and the answers
  # are the ones above: the floors file is all that differs, so raising the
  # floors is what clears the findings, with nothing in the check to change.
  sed -e 's/^windows_min_version = .*/windows_min_version = "11 23H2"/' \
    -e 's/^fedora_min = .*/fedora_min = "43"/' \
    -e 's/^fedora_releases = .*/fedora_releases = "43 44"/' "$f" >"$dir/eol.toml"
  expect "$dir/eol.toml" 2027-01-01 "$a" 1 "Windows 11 23H2|eol
Fedora 43|eol"
  [[ "$last_out" == *"**Fedora 43** is end-of-life since 2026-12-02 by"* ]] ||
    fail "the end-of-life finding lacks its date: $last_out"
  # Debian's end is its regular security support (`eoas`), not LTS (`eol`):
  # an earlier `eoasFrom` alone is a finding.
  cp -R "$a" "$dir/earlier"
  sed 's/"eoasFrom":"2028-08-09"/"eoasFrom":"2028-07-31"/' "$a/debian_13.json" >"$dir/earlier/debian_13.json"
  expect "$f" 2027-01-01 "$dir/earlier" 1 "Debian 13|earlier"
  # Nor does it make Debian's floor good for as long as LTS lasts.
  cp -R "$a" "$dir/lts"
  sed -i 's/"isEoas":false/"isEoas":true/' "$dir/lts/debian_13.json"
  expect "$f" 2027-01-01 "$dir/lts" 1 "Debian 13|eol"
  # A lookup with no usable answer, a host that cannot be reached or a page
  # that is not JSON, adds 4 to the exit status, once per floor, and the other
  # floors are still checked.
  cp -R "$a" "$dir/down"
  touch "$dir/down/macos.down"
  printf '<!DOCTYPE html><html><body>Service unavailable</body></html>\n' >"$dir/down/debian.html"
  expect "$f" 2027-01-01 "$dir/down" 4 "macOS 15.0|noanswer
Debian 13|noanswer"
  # An outage that ends before the last retry changes nothing.
  cp -R "$a" "$dir/retried"
  printf '<!DOCTYPE html><html><body>Service unavailable</body></html>\n' >"$dir/retried/macos.retry"
  expect "$f" 2027-01-01 "$dir/retried" 0 ""
  # A product or a release the database does not list, an answer in another shape,
  # or one without a true or false flag means the check is broken: 2.
  cp -R "$a" "$dir/gone"
  rm "$dir/gone"/ubuntu_*.json
  expect "$f" 2027-01-01 "$dir/gone" 2 "Ubuntu 22.04|unlisted"
  cp -R "$a" "$dir/moved"
  local code
  for code in 301 410; do
    echo "$code" >"$dir/moved/ubuntu.moved"
    expect "$f" 2027-01-01 "$dir/moved" 2 "Ubuntu 22.04|unlisted"
  done
  cp -R "$a" "$dir/reshaped"
  printf '{"schema_version":"2.0.0","result":{}}\n' >"$dir/reshaped/ubuntu.html"
  expect "$f" 2027-01-01 "$dir/reshaped" 2 "Ubuntu 22.04|error"
  cp -R "$a" "$dir/broken"
  rm "$dir/broken/opensuse_16.0.json"
  sed 's/"isEol":false,//' "$a/fedora_44.json" >"$dir/broken/fedora_44.json"
  expect "$f" 2027-01-01 "$dir/broken" 2 "Fedora 44|error
openSUSE Leap 16.0|unlisted"
  # The parts add up, so a broken check shows through a floor that is due, and
  # findings still open the issue whatever else went wrong.
  cp "$a/windows_11-23h2-e.json" "$a/fedora_43.json" "$dir/broken/"
  expect "$dir/eol.toml" 2027-01-01 "$dir/broken" 3 "Windows 11 23H2|eol
Fedora 43|eol
Fedora 44|error
openSUSE Leap 16.0|unlisted"
  cp "$a/windows_11-23h2-e.json" "$a/fedora_43.json" "$dir/down/"
  expect "$dir/eol.toml" 2027-01-01 "$dir/down" 5 "Windows 11 23H2|eol
Fedora 43|eol
macOS 15.0|noanswer
Debian 13|noanswer"
  cp "$dir/down/macos.down" "$dir/down/debian.html" "$dir/broken/"
  expect "$dir/eol.toml" 2027-01-01 "$dir/broken" 7 "Windows 11 23H2|eol
Fedora 43|eol
Fedora 44|error
openSUSE Leap 16.0|unlisted
macOS 15.0|noanswer
Debian 13|noanswer"

  # The tested releases against the supported ones (#190). Fedora 45 is out and
  # not in the list: a finding, but only from the day it ships.
  cp -R "$a" "$dir/newer"
  sed -e 's/"name":"44"/"name":"45"/' -e 's/"releaseDate":"2026-04-28"/"releaseDate":"2027-01-01"/' \
    -e 's/"eolFrom":"2027-06-02"/"eolFrom":"2027-12-08"/' "$a/fedora_44.json" >"$dir/newer/fedora_45.json"
  expect "$f" 2026-12-31 "$dir/newer" 0 ""
  expect "$f" 2027-01-01 "$dir/newer" 1 "Fedora 45|untested"
  [[ "$last_out" == *"- **Fedora 45** is supported but not tested, by endoflife.date (https://endoflife.date/api/v1/products/fedora). Confirm on https://example.invalid/fedora, then add it to \`fedora_releases\` once packaging.yml has a machine to test it on."* ]] ||
    fail "the untested release's finding does not name its source and list: $last_out"
  # Listed, it is fine, until it is end-of-life or its flag is missing. Listed
  # before it is out, it is a release the database does not list.
  sed 's/^fedora_releases = .*/fedora_releases = "44 45"/' "$f" >"$dir/newer.toml"
  expect "$dir/newer.toml" 2027-01-01 "$dir/newer" 0 ""
  expect "$dir/newer.toml" 2026-12-31 "$dir/newer" 2 "Fedora 45|unlisted"
  cp -R "$dir/newer" "$dir/dropped"
  sed -i 's/"isEol":false/"isEol":true/' "$dir/dropped/fedora_45.json"
  expect "$dir/newer.toml" 2027-01-01 "$dir/dropped" 1 "Fedora 45|dropped"
  [[ "$last_out" == *"- **Fedora 45** is tested but no longer supported, by endoflife.date (https://endoflife.date/api/v1/products/fedora). Confirm on https://example.invalid/fedora, then take it out of \`fedora_releases\`."* ]] ||
    fail "the dropped release's finding does not name its source and list: $last_out"
  expect "$f" 2027-01-01 "$dir/dropped" 0 ""
  sed -i 's/"isEol":true,//' "$dir/dropped/fedora_45.json"
  expect "$dir/newer.toml" 2027-01-01 "$dir/dropped" 2 "Fedora 45|error"
  # Every platform but Windows is held against its list, and has to have one.
  cp -R "$a" "$dir/all"
  local base platform
  for base in macos_15:16 debian_13:14 ubuntu_22.04:24.04 fedora_44:45 opensuse_16.0:16.1 \
    linuxmint_lmde7:lmde8; do
    sed "s/\"result\":{\"name\":\"[^\"]*\"/\"result\":{\"name\":\"${base#*:}\"/" "$a/${base%:*}.json" >"$dir/all/${base%_*}_${base#*:}.json"
  done
  expect "$f" 2027-01-01 "$dir/all" 1 "macOS 16|untested
Debian 14|untested
Ubuntu 24.04|untested
Fedora 45|untested
openSUSE Leap 16.1|untested
LMDE 8|untested"
  cp -R "$a" "$dir/lmde"
  sed -i 's/"isEol":false,"eolFrom":null/"isEol":true,"eolFrom":"2027-12-01"/' "$dir/lmde/linuxmint_lmde7.json"
  expect "$f" 2027-01-01 "$dir/lmde" 1 "LMDE 7|eol"
  for platform in macos debian ubuntu fedora opensuse_leap lmde; do
    grep -v "^${platform}_releases" "$f" >"$dir/list.toml"
    expect "$dir/list.toml" 2027-01-01 "" 2 ""
  done
  # A list holds nothing but releases, starts with the floor and is sorted.
  local list
  for list in '"44 45, 46"' '"44 ."' '"45 44"' '"44 46 45"' '"44 44"'; do
    { grep -v '^fedora_releases' "$f"; echo "fedora_releases = $list"; } >"$dir/list.toml"
    expect "$dir/list.toml" 2027-01-01 "" 2 ""
  done
  # Releases compare number by number.
  local pair
  for pair in 9.4:10 16.0:16.1 15.6:16.0 22.04:22.10 9:10; do
    older "${pair%:*}" "${pair#*:}" || fail "${pair%:*} is not older than ${pair#*:}"
    ! older "${pair#*:}" "${pair%:*}" || fail "${pair#*:} is older than ${pair%:*}"
  done
  ! older 15 15.0 || fail "15 is older than 15.0"

  # A command that fails unexpectedly (here date(1), for today's date, inside a
  # function) means a broken check, never findings.
  mkdir "$dir/failing"
  printf '#!/bin/sh\nexit 1\n' >"$dir/failing/date"
  chmod +x "$dir/failing/date"
  local status=0
  PATH="$dir/failing:$PATH" OS_FLOORS_FILE="$f" OS_FLOORS_TODAY="" \
    bash "$self" >/dev/null 2>&1 || status=$?
  [ "$status" = 2 ] || fail "a failing command: exit $status, expected 2"

  # Day numbers, across a leap day and a year end.
  for pair in 1970-01-01=0 2000-02-29=11016 2000-03-01=11017 2026-12-31=20818 \
    2027-01-01=20819 2028-02-29=21243 2028-03-01=21244 2028-03=21244; do
    [ "$(day_number "${pair%=*}")" = "${pair#*=}" ] ||
      fail "day number of ${pair%=*}: $(day_number "${pair%=*}"), expected ${pair#*=}"
  done

  # The lookups name the release and the policy's field on each platform.
  floors_file="$f"
  load_floors
  local p want
  declare -A lookup=(
    [macos]="macos 15 eol" [windows]="windows 11-24h2-e eol" [debian]="debian 13 eoas"
    [ubuntu]="ubuntu 22.04 eol" [fedora]="fedora 44 eol" [opensuse_leap]="opensuse 16.0 eol"
    [lmde]="linuxmint 7 eol"
  )
  for p in "${platforms[@]}" lmde; do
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
  verdict debian false 2028-08-01 0/0
  verdict debian false 2028-07-31 1/0
  verdict ubuntu false 2027-06-01 0/0
  verdict ubuntu null "" 0/1
  # An end-of-life date that is not a date stays out of the finding.
  verdict fedora true "@someone" 1/0
  [[ "${findings[0]}" != *"@someone"* ]] || fail "a non-date end reached the finding: ${findings[0]}"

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

set_today
load_floors
check_dates
[ -z "${OS_FLOORS_ONLINE:-}" ] || check_online
report
status=0
[ ${#findings[@]} -eq 0 ] || status=$((status + 1))
[ ${#errors[@]} -eq 0 ] || status=$((status + 2))
[ ${#unanswered[@]} -eq 0 ] || status=$((status + 4))
exit "$status"
