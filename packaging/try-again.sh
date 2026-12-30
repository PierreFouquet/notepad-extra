#!/usr/bin/env bash
# Run a command that needs a server outside. The server can fail for a moment or not answer
# at all, so there are up to three tries, and each is stopped at a time limit (#200, #361,
# #559, ADR-0281). What the command says is shown only when it fails, the last 20 lines of it.
#
# The limit stops the command and what it started, but not what another program runs for it:
# give `docker exec` a `timeout` of its own inside the container.
#
# Usage: packaging/try-again.sh <pause> <limit> <command...>   # in seconds; the second pause is 4 times the first
#        packaging/try-again.sh --self-test                    # offline
set -euo pipefail

try_again() {
  local pause="$1" limit="$2" try said status
  shift 2
  for try in 1 2 3; do
    status=0
    # TERM first, so that a package manager can give up its locks; KILL if it goes on.
    said="$(timeout -k "${TRY_KILL_AFTER:-30}" "$limit" "$@" 2>&1)" || status=$?
    [ "$status" -ne 0 ] || return 0
    case "$status" in
      124) echo "Try $try of 3 was stopped at its time limit:" >&2 ;;
      # The KILL after the limit, or somebody else's, for example when memory runs out.
      137) echo "Try $try of 3 was stopped (status 137):" >&2 ;;
      *) echo "Try $try of 3 failed:" >&2 ;;
    esac
    tail -n 20 <<<"$said" >&2
    [ "$try" -lt 3 ] || return 1
    echo "Trying again in $((pause * try * try)) s" >&2
    sleep $((pause * try * try))
  done
}

self_test() {
  cd "$(dirname "${BASH_SOURCE[0]}")/.."
  # In place of the real ones. Like docker, the first gives its reason on stderr.
  server() { [ "$try" -eq "$works" ] || { echo "<$1>: 502 Bad Gateway" >&2; return 1; }; }
  sleep() { echo "sleep $*"; }
  timeout() { echo "$1 $2 $3"; shift 3; "$@"; } # it cannot start a function; the real one is below
  # check <the try that works>: compare the log with the one on standard input.
  check() {
    local works="$1"
    diff - <(try_again 15 60 server "two words" 2>&1 || echo "status $?") ||
      { echo "self-test: FAIL: the log differs (<: expected) if try $works works" >&2; exit 1; }
  }
  check 1 </dev/null
  local two_failures="Try 1 of 3 failed:
-k 30 60
<two words>: 502 Bad Gateway
Trying again in 15 s
sleep 15
Try 2 of 3 failed:
-k 30 60
<two words>: 502 Bad Gateway
Trying again in 60 s
sleep 60"
  check 3 <<<"$two_failures"
  check 4 <<<"$two_failures
Try 3 of 3 failed:
-k 30 60
<two words>: 502 Bad Gateway
status 1"
  diff <(echo "Try 1 of 3 was stopped (status 137):") \
    <(try_again 0 60 sh -c 'exit 137' 2>&1 | head -n 1) ||
    { echo "self-test: FAIL: status 137 is not told apart from the time limit (<: expected)" >&2; exit 1; }

  # The script itself, as the checks call it: it hands the words of the command on as they
  # are, and of what a failed try said it shows the last 20 lines.
  diff <(echo "Try 1 of 3 failed:"; seq 2 20; echo "<two words>") \
    <(bash packaging/try-again.sh 0 60 bash -c 'seq 20; echo "<$1>"; exit 1' _ "two words" 2>&1 |
      head -n 21) ||
    { echo "self-test: FAIL: the script does not pass on the command (<: expected)" >&2; exit 1; }
  ! bash packaging/try-again.sh 0 60 false 2>/dev/null ||
    { echo "self-test: FAIL: the script ends with 0 although all tries failed" >&2; exit 1; }

  # A command that hangs is stopped and tried again, also one that ignores TERM (#559).
  # The first try hangs, the second works. The few small files stay in the temporary folder.
  # After a KILL, the status and so the first line depend on the system's `timeout`.
  local work hang number=0
  work="$(mktemp -d)"
  # Without the limit, or without the KILL after it, the try goes on and says so.
  for hang in 'sleep 5; echo went on' 'trap "" TERM; sleep 5; echo went on'; do
    number=$((number + 1))
    diff <(printf 'Try 1 of 3 was stopped\nasked\nTrying again in 0 s\n') \
      <(TRY_KILL_AFTER=1 bash packaging/try-again.sh 0 1 bash -c \
        "[ ! -e \"\$1\" ] || exit 0; : >\"\$1\"; echo asked; $hang" _ "$work/tried-$number" 2>&1 |
        sed '1s/was stopped.*/was stopped/') ||
      { echo "self-test: FAIL: a try that hangs is not stopped and tried again (<: expected): $hang" >&2; exit 1; }
  done

  # What apt-install.sh asks of apt-get: only what needs no server runs without a limit.
  printf '#!/bin/sh\necho "$*" >>"%s/asked"\n' "$work" >"$work/apt-get"
  chmod +x "$work/apt-get"
  PATH="$work:$PATH" bash packaging/apt-install.sh one two
  diff - "$work/asked" <<'EOF' ||
update
install -y --no-install-recommends --download-only one two
install -y --no-install-recommends --no-download one two
EOF
    { echo "self-test: FAIL: apt-install.sh asks apt-get for something else (<: expected)" >&2; exit 1; }

  # No workflow asks a server with apt by itself: it would wait until the job's time limit.
  ! grep -rnE '(apt-get|apt) .*(update|install|upgrade)' .github ||
    { echo "self-test: FAIL: apt is not run through packaging/apt-install.sh" >&2; exit 1; }

  # A call without the limit fails only when it runs, which for release.yml is at a release.
  ! grep -rnE '(try-again\.sh|\$again)"? [0-9]+ ([^0-9]|$)' .github packaging ||
    { echo "self-test: FAIL: a call has no time limit" >&2; exit 1; }

  # Every image and every install goes through this script, with its limits. Without it a
  # check still works, but with a single try: `docker run` downloads the image itself. The
  # limits of the jobs and of the tests and the life of the container leave room for the
  # tries, and apt in a container first finishes what a stopped try left.
  local steps
  steps="$(grep -hoE 'timeout-minutes: .*ADR-.*|(system|desktop)\*\) echo [0-9]+|"\$IMAGE" sleep [0-9]+\)|^APT_READY=.*|\$APT_READY.* && apt-get install|bash "?(packaging|\$HERE)/(smoke-(all-linux|linux|desktop)|apt-install)|"\$again" [0-9]+ [0-9]+ .*|try-again\.sh"? [0-9]+ [0-9]+ .*(pull|sh -c)' \
    .github/workflows/native-ci.yml .github/workflows/packaging.yml packaging/apt-install.sh \
    packaging/smoke-all-linux.sh packaging/smoke-common.sh packaging/smoke-linux.sh packaging/smoke-desktop.sh)"
  diff - <(echo "$steps") <<'EOF' ||
timeout-minutes: ${{ startsWith(matrix.os, 'ubuntu') && 70 || 45 }} # apt's tries: ADR-0281
bash packaging/apt-install
bash packaging/smoke-linux
timeout-minutes: 70 # apt's tries: ADR-0281
bash packaging/apt-install
timeout-minutes: 180 # all tests of a distribution wait when its server is dead: ADR-0294
bash packaging/apt-install
bash packaging/smoke-all-linux
bash packaging/smoke-all-linux
bash packaging/apt-install
"$again" 15 1200 sh -c 'apt-get update && apt-get install -y --no-install-recommends --download-only "$@"' _ "$@"
try-again.sh" 15 1200 $engine pull
bash "$HERE/smoke-linux
try-again.sh" 15 300 docker pull
bash "$HERE/smoke-desktop
system*) echo 75
desktop*) echo 30
APT_READY='export DEBIAN_FRONTEND=noninteractive; dpkg --configure -a; apt-get update && apt-get install -y --no-install-recommends --fix-broken'
$APT_READY"' && apt-get install
"$IMAGE" sleep 5400)
try-again.sh" 60 1260 "${ENGINE[@]}" exec "$CONTAINER" timeout -k 30 1200 sh -c
$APT_READY && apt-get install
"$IMAGE" sleep 1800)
$APT_READY && apt-get install
try-again.sh" 60 360 docker exec "$CONTAINER" timeout -k 30 300 sh -c
EOF
    { echo "self-test: FAIL: an image or an install is not tried again (<: expected)" >&2; exit 1; }
  echo "self-test: ok"
}

if [ "${1:-}" = --self-test ]; then self_test; else try_again "$@"; fi
