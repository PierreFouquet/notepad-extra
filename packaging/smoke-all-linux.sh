#!/usr/bin/env bash
# Every package test on Linux for one chip, three at a time on one machine (#688, ADR-0294).
# A test that fails or hangs does not stop the others. At the end there is a table with the
# result of each, also on the page of the run on GitHub, and the script ends with 1 if one of
# them failed.
#
# Usage: packaging/smoke-all-linux.sh x86_64|aarch64   # the tests that smoke-matrix.sh lists
#        packaging/smoke-all-linux.sh --self-test      # offline
# To run a single test, use smoke-linux.sh or smoke-desktop.sh.
#
# Needs bash 5.1, what those two need, and podman with sudo for Silverblue, Kinoite and Bazzite.
# The tests run in the background, where sudo cannot ask for a password: run `sudo -v` first.
# If a download of theirs takes longer than sudo remembers it, often 5 or 15 minutes, those three fail.
set -euo pipefail
shopt -s inherit_errexit

AT_ONCE=3
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

# one_test <line of smoke-matrix.sh's list, as words>: download the image and test in it.
one_test() {
  local kind="$1" engine="$2" image="$3" format failed=0
  shift 3
  # At the time limit, end only after the script that runs now has removed its container.
  trap 'exit 143' TERM
  case "$kind" in
    system)
      [ "$engine" = docker ] || engine="sudo -n $engine"
      # shellcheck disable=SC2086 # several words
      bash "$HERE/try-again.sh" 15 1200 $engine pull --quiet "$image" || return 1
      # Every format is tried, so one run tells which of them work here.
      for format; do
        CONTAINER_ENGINE="$engine" bash "$HERE/smoke-linux.sh" "$format" "$image" || failed=1
      done
      ;;
    desktop)
      bash "$HERE/try-again.sh" 15 300 docker pull --quiet "$image" || return 1
      bash "$HERE/smoke-desktop.sh" "$image" "$@" || failed=1
      ;;
    *) return 1 ;; # `name` says why
  esac
  return "$failed"
}

WORK=""
TESTS=()                # a line of the list each
declare -A RUNNING=()   # process id -> index in TESTS
declare -A STARTED=()   # index -> when, in seconds
declare -A RESULT=()    # index -> a row of the table

# Runs when the script ends, also if it is stopped before all tests are done.
report() {
  # A second signal must not end this too: GitHub sends INT and then TERM when a run is cancelled.
  trap '' TERM INT
  local pid index failed=0 table
  # `timeout` hands the signal on to the test, which then removes its container.
  [ "${#RUNNING[@]}" -eq 0 ] || kill "${!RUNNING[@]}" 2>/dev/null || true
  wait
  for pid in "${!RUNNING[@]}"; do finish "${RUNNING[$pid]}" stopped; done
  rm -rf "${WORK:?}"
  # In the order of the list.
  table="| Test | Result | Minutes |
| --- | --- | --- |"
  for index in "${!TESTS[@]}"; do
    table+=$'\n'"${RESULT[$index]:-| $(name "$index") | **did not run** | |}"
    [[ "${RESULT[$index]:-}" == *"| ok |"* ]] || failed=$((failed + 1))
  done
  echo "$table" | tee -a "${GITHUB_STEP_SUMMARY:-/dev/null}"
  echo "$failed of ${#TESTS[@]} tests failed"
  [ "$failed" -eq 0 ] || exit 1
}

# How a test is called in the log and in the table.
name() {
  local kind image rest
  read -r kind _ image rest <<<"${TESTS[$1]}"
  case "$kind" in
    system) echo "$image: ${rest// /, }" ;;
    desktop) echo "$image: ${rest/ / on }" ;;
    *) echo "unknown kind of test: ${TESTS[$1]}" ;;
  esac
}

# Minutes that a test may take, with the tries for its image and its installs (ADR-0281).
limit() {
  case "$1" in
    system*) echo 75 ;;
    desktop*) echo 30 ;;
  esac
}

start() {
  local minutes test
  minutes="$(limit "${TESTS[$1]}")"
  read -ra test <<<"${TESTS[$1]}"
  echo "started: $(name "$1")"
  STARTED[$1]=$SECONDS
  # TERM first, so that the test can remove its container.
  timeout -k 60 "${minutes}m" bash "${BASH_SOURCE[0]}" --one "${test[@]}" >"$WORK/$1.log" 2>&1 &
  RUNNING[$!]=$1
}

# finish <index> <exit status>: keep the result and show the log, folded if the test passed.
finish() {
  local name took result=ok
  name="$(name "$1")"
  took=$((SECONDS - STARTED[$1]))
  took="$((took / 60)):$(printf %02d $((took % 60)))"
  case "$2" in
    0) ;;
    # Any other signal is a failure: only some versions of Bash still know which one it was.
    124) result="**stopped at its limit of $(limit "${TESTS[$1]}") minutes**" ;;
    stopped) result="**stopped with the whole run**" ;;
    *) result="**failed**" ;;
  esac
  RESULT[$1]="| $name | $result | $took |"
  if [ "$2" = 0 ]; then
    echo "::group::ok: $name ($took)"
    cat "$WORK/$1.log"
    echo "::endgroup::"
  else
    echo "::error::$name: ${result//\*/}"
    cat "$WORK/$1.log"
    echo "--- the end of the log of $name; the machine:$(uptime)"
  fi
}

# Delete the image of a test unless a waiting or running one needs it too: all of them
# together do not fit on GitHub's machine. On your own, images stay where they are.
drop_image() {
  local engine image index
  [ -n "${GITHUB_ACTIONS:-}" ] || return 0
  read -r _ engine image _ <<<"${TESTS[$1]}"
  for index in "${!TESTS[@]}"; do
    [ -n "${RESULT[$index]:-}" ] || [[ "${TESTS[$index]}" != *" $image "* ]] || return 0
  done
  [ "$engine" = docker ] || engine="sudo -n $engine"
  $engine rmi "$image" >/dev/null || echo "the image $image was not deleted"
}

# Whether a test has the image of a whole desktop system. No two of these run at once.
large() { [[ "${TESTS[$1]}" == "system podman "* ]]; }

# start_what_fits: fill the free places with the next tests, in the order of the list.
start_what_fits() {
  local index running large_runs=no
  for running in "${RUNNING[@]}"; do ! large "$running" || large_runs=yes; done
  for index in "${!TESTS[@]}"; do
    [ "${#RUNNING[@]}" -lt "$AT_ONCE" ] || return 0
    [ -z "${STARTED[$index]:-}" ] || continue
    if large "$index"; then
      [ "$large_runs" = no ] || continue
      large_runs=yes
    fi
    start "$index"
  done
}

all_tests() {
  local list pid status index
  list="$(bash "$HERE/smoke-matrix.sh" linux "$1")"
  mapfile -t TESTS <<<"$list"
  WORK="$(mktemp -d)"
  trap report EXIT
  trap 'exit 143' TERM INT
  start_what_fits
  while [ "${#RUNNING[@]}" -gt 0 ]; do
    status=0
    wait -n -p pid "${!RUNNING[@]}" 2>/dev/null || status=$?
    # Before 5.3, Bash forgets a process that a signal ended while this script was busy, such as
    # the KILL after a time limit. Once only such processes are left, `wait` names none.
    [ -n "${pid:-}" ] || read -r pid _ <<<"${!RUNNING[*]}"
    index="${RUNNING[$pid]}"
    unset "RUNNING[$pid]"
    finish "$index" "$status"
    drop_image "$index"
    start_what_fits
  done
}

# A copy of this script runs with others in place of the ones that it calls. They write down
# what happens, and the image's name says how its test ends.
self_test() {
  local work status
  work="$(mktemp -d)"
  # shellcheck disable=SC2064 # the folder of now
  trap "rm -rf '${work:?}'" EXIT
  mkdir "$work/bin"
  cp "${BASH_SOURCE[0]}" "$work/all.sh"
  fail() { echo "self-test: FAIL: $1" >&2; exit 1; }

  cat >"$work/smoke-matrix.sh" <<'EOF2'
[ "$*" = "linux x86_64" ] && cat "$(dirname "$0")/list"
EOF2
  cat >"$work/try-again.sh" <<'EOF2'
echo "$*" >>"$(dirname "$0")/pulls"
[[ "$*" != *unreachable* ]] || { echo "no answer"; exit 1; }
EOF2
  # The first tests of a long list wait until three have started, so all three run then. The
  # first large one runs until another test has taken a free place.
  cat >"$work/smoke-linux.sh" <<'EOF2'
cd "$(dirname "$0")"
echo "start ${CONTAINER_ENGINE:-docker}: ${0##*/} $*" >>events
ready() {
  case "$*" in
    *large/one*) grep -q "smoke-desktop\|large/two" events ;;
    *killed:1*) grep -q "^drop.*slow" events ;;
    *killed:2*) grep -q "^deleted" events ;;
    *) [ "$(grep -c ^start events)" -ge 3 ] || [ "$(wc -l <list)" -le 3 ] ;;
  esac
}
for _ in $(seq 300); do ! ready "$*" || break; sleep 0.1; done
sleep 0.2
echo "log of $*" >&2
if [[ "$*" == *hangs* || "$*" == *waits* ]]; then
  trap 'sleep 0.5; echo "removed the container of $*" >>events' EXIT
  echo "waiting: $*" >>events
  # Stop the whole run, once all three are in their `sleep 60`, with a second signal while they
  # remove their containers. The first one reaches this process too.
  if [[ "$*" == *waits:3* ]]; then
    { trap '' TERM
      until [ "$(grep -c ^waiting events)" = 3 ]; do sleep 0.1; done
      sleep 1; pkill -TERM -f "$PWD/all.sh x86_64"
      sleep 0.2; pkill -TERM -f "$PWD/all.sh x86_64"; } &
  fi
  sleep 60
fi
[[ "$*" != *killed* ]] || pkill -KILL -f "^$REAL_TIMEOUT .*$PWD/all.sh.* $2 "
echo "end ${CONTAINER_ENGINE:-docker}: ${0##*/} $*" >>events
[[ "$*" != *broken* ]]
EOF2
  cp "$work/smoke-linux.sh" "$work/smoke-desktop.sh"
  # The time limits are written down, and a test that hangs is stopped after two seconds.
  cat >"$work/bin/timeout" <<'EOF2'
#!/usr/bin/env bash
echo "$3 ${*:7}" >>"$(dirname "$0")/../limits"
exec "$REAL_TIMEOUT" -k 20 "$([[ "$*" == *hangs* ]] && echo 2 || echo 60)" "${@:4}"
EOF2
  cat >"$work/bin/docker" <<'EOF2'
#!/usr/bin/env bash
echo "drop ${0##*/} $*" >>"$(dirname "$0")/../events"
[[ "$*" != *slow* ]] || { sleep 1.5; echo deleted >>"$(dirname "$0")/../events"; }
EOF2
  cp "$work/bin/docker" "$work/bin/sudo"
  chmod +x "$work"/bin/*

  # run <variable=value...>: the copy, with the list on standard input.
  run() {
    cat >"$work/list"
    rm -f "${work:?}"/{events,limits,pulls,summary}
    status=0
    env -u GITHUB_ACTIONS -u CONTAINER_ENGINE REAL_TIMEOUT="$(command -v timeout)" PATH="$work/bin:$PATH" \
      GITHUB_STEP_SUMMARY="$work/summary" "$@" bash "$work/all.sh" x86_64 >"$work/log" 2>&1 || status=$?
  }
  # check_table: compare the table on the page of the run, without the times, with standard input.
  check_table() {
    diff - <(sed 's/[0-9]*:[0-9][0-9] |$/M |/' "$work/summary") || fail "the table differs (<: expected)"
  }

  run GITHUB_ACTIONS=true <<'EOF2'
system podman large/one appimage
system podman large/two:1 appimage
system docker good:1 deb appimage
system docker broken:1 deb appimage
system docker unreachable:1 rpm
desktop docker good:1 cinnamon x11
desktop docker hangs:1 kde wayland
desktop docker broken:1 sway wayland
EOF2
  [ "$status" = 1 ] || fail "the script ends with $status although tests failed"
  # Every test has its result, and none that failed kept another from running.
  check_table <<'EOF2'
| Test | Result | Minutes |
| --- | --- | --- |
| large/one: appimage | ok | M |
| large/two:1: appimage | ok | M |
| good:1: deb, appimage | ok | M |
| broken:1: deb, appimage | **failed** | M |
| unreachable:1: rpm | **failed** | M |
| good:1: cinnamon on x11 | ok | M |
| hangs:1: kde on wayland | **stopped at its limit of 30 minutes** | M |
| broken:1: sway on wayland | **failed** | M |
EOF2
  grep -q '^4 of 8 tests failed$' "$work/log" || fail "the log does not count the tests that failed"
  # What each test is given: both formats, also after the first failed, and the right engine.
  diff - <(sed -n 's/^start //p' "$work/events" | sort) <<'EOF2' || fail "other tests ran (<: expected)"
docker: smoke-desktop.sh broken:1 sway wayland
docker: smoke-desktop.sh good:1 cinnamon x11
docker: smoke-desktop.sh hangs:1 kde wayland
docker: smoke-linux.sh appimage broken:1
docker: smoke-linux.sh appimage good:1
docker: smoke-linux.sh deb broken:1
docker: smoke-linux.sh deb good:1
sudo -n podman: smoke-linux.sh appimage large/one
sudo -n podman: smoke-linux.sh appimage large/two:1
EOF2
  diff - <(sort -u "$work/pulls") <<'EOF2' || fail "the images are downloaded in another way (<: expected)"
15 1200 docker pull --quiet broken:1
15 1200 docker pull --quiet good:1
15 1200 docker pull --quiet unreachable:1
15 1200 sudo -n podman pull --quiet large/one
15 1200 sudo -n podman pull --quiet large/two:1
15 300 docker pull --quiet broken:1
15 300 docker pull --quiet good:1
15 300 docker pull --quiet hangs:1
EOF2
  diff - <(sed 's/^\([0-9]*m\) \([a-z]*\) .*/\1 \2/' "$work/limits" | sort | uniq -c | tr -s ' ') <<'EOF2' ||
 3 30m desktop
 5 75m system
EOF2
    fail "the time limits differ (<: expected)"
  # Three at once and never more, and only one large image. A test that is stopped has no end.
  awk '/^start/ { n++; if (n > most) most = n; if (/podman/ && ++large > 1) two = 1 }
    /^end/ { n--; if (/podman/) large-- }
    /^start.*hangs/ { n-- }
    END { exit !(most == 3 && !two) }' "$work/events" ||
    fail "not three tests at once, or two large ones: $(cat "$work/events")"
  # Each image goes once, after the last test with it and after the container of one that hangs.
  awk '/^removed.*hangs/ { removed = 1 }
    /^drop.*hangs/ && !removed { wrong = 1 }
    /^drop/ { if (gone[$NF]++) wrong = 1; drops++; next }
    { for (i = 1; i <= NF; i++) if ($i in gone) wrong = 1 }
    END { exit wrong || drops != 6 }' "$work/events" ||
    fail "an image was deleted too early, twice or not at all: $(cat "$work/events")"
  grep -q '^drop sudo -n podman rmi large/one$' "$work/events" || fail "podman keeps its images"
  # A test that failed says so outside of the folded logs, and its log is there.
  grep -q '^::error::broken:1: deb, appimage: failed$' "$work/log" || fail "a failed test is not reported"
  grep -q '^no answer$' "$work/log" || fail "the log of a failed test is missing"
  [[ "$(sed -n '/^::error::broken:1: deb/,/^--- the end/p' "$work/log")" == *"log of deb broken:1"* ]] ||
    fail "what a test says on stderr is not in its log"
  grep -q '^--- the end of the log of broken:1: sway on wayland; .*load average' "$work/log" ||
    fail "a failed test does not say how busy the machine is"

  # A signal ends the first `killed` while the script deletes an image, and the second one while
  # it waits.
  run GITHUB_ACTIONS=true <<'EOF2'
system docker slow:1 deb
system docker killed:1 deb
system docker good:1 deb
system docker killed:2 deb
EOF2
  [ "$status" = 1 ] || fail "the script ends with $status although a test was killed"
  check_table <<'EOF2'
| Test | Result | Minutes |
| --- | --- | --- |
| slow:1: deb | ok | M |
| killed:1: deb | **failed** | M |
| good:1: deb | ok | M |
| killed:2: deb | **failed** | M |
EOF2

  # The whole run is stopped while three tests run and one has not started.
  run <<'EOF2'
system docker good:1 deb
system docker waits:1 deb
system docker waits:2 deb
system docker waits:3 deb
system docker good:1 rpm
EOF2
  [ "$status" = 1 ] || fail "the script ends with $status although it was stopped"
  check_table <<'EOF2'
| Test | Result | Minutes |
| --- | --- | --- |
| good:1: deb | ok | M |
| waits:1: deb | **stopped with the whole run** | M |
| waits:2: deb | **stopped with the whole run** | M |
| waits:3: deb | **stopped with the whole run** | M |
| good:1: rpm | **did not run** | |
EOF2
  grep -q '^log of deb waits:2$' "$work/log" || fail "the log of a test that was stopped is missing"
  [ "$(grep -c '^removed' "$work/events")" = 3 ] ||
    fail "a test that was stopped left its container: $(cat "$work/events")"
  [ "$SECONDS" -lt 50 ] || fail "the tests ran on after the script was stopped"

  run <<<"system docker good:1 deb"
  [ "$status" = 0 ] || fail "the script ends with $status although every test passed"
  ! grep '^drop' "$work/events" || fail "an image was deleted on a developer's machine"
  run <<<"flatpak docker good:1 deb"
  [ "$status" = 1 ] || fail "the script ends with $status although it does not know the test"
  check_table <<'EOF2'
| Test | Result | Minutes |
| --- | --- | --- |
| unknown kind of test: flatpak docker good:1 deb | **failed** | M |
EOF2
  run </dev/null
  [ "$status" != 0 ] || fail "the script passes without a test"
  echo "self-test: ok"
}

case "${1:-}" in
  --one) one_test "${@:2}" ;;
  --self-test) self_test ;;
  x86_64 | aarch64) all_tests "$1" ;;
  *) echo "usage: $0 x86_64|aarch64" >&2; exit 2 ;;
esac
