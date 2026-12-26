#!/usr/bin/env bash
# Run a command that needs a server outside. The server can fail for a moment, so there
# are up to three tries (#200, #361, ADR-0240). What the command says is shown only when it
# fails, the last 20 lines of it.
#
# Usage: packaging/try-again.sh <seconds> <command...>   # the first pause; the second is 4 times as long
#        packaging/try-again.sh --self-test              # offline
set -euo pipefail

try_again() {
  local pause="$1" try said
  shift
  for try in 1 2 3; do
    ! said="$("$@" 2>&1)" || return 0
    echo "Try $try of 3 failed:" >&2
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
  # check <the try that works>: compare the log with the one on standard input.
  check() {
    local works="$1"
    diff - <(try_again 15 server "two words" 2>&1 || echo "status $?") ||
      { echo "self-test: FAIL: the log differs (<: expected) if try $works works" >&2; exit 1; }
  }
  check 1 </dev/null
  local two_failures="Try 1 of 3 failed:
<two words>: 502 Bad Gateway
Trying again in 15 s
sleep 15
Try 2 of 3 failed:
<two words>: 502 Bad Gateway
Trying again in 60 s
sleep 60"
  check 3 <<<"$two_failures"
  check 4 <<<"$two_failures
Try 3 of 3 failed:
<two words>: 502 Bad Gateway
status 1"

  # The script itself, as the checks call it: it hands the words of the command on as they
  # are, and of what a failed try said it shows the last 20 lines.
  diff <(echo "Try 1 of 3 failed:"; seq 2 20; echo "<two words>") \
    <(bash packaging/try-again.sh 0 bash -c 'seq 20; echo "<$1>"; exit 1' _ "two words" 2>&1 |
      head -n 21) ||
    { echo "self-test: FAIL: the script does not pass on the command (<: expected)" >&2; exit 1; }
  ! bash packaging/try-again.sh 0 false 2>/dev/null ||
    { echo "self-test: FAIL: the script ends with 0 although all tries failed" >&2; exit 1; }

  # The image and the install of both package checks go through this script. Without it a
  # check still works, but with a single try: `docker run` downloads the image itself.
  local steps
  steps="$(grep -hoE 'bash packaging/smoke-(linux|desktop)|try-again\.sh"? [0-9]+ .*(pull|sh -c)' \
    .github/workflows/packaging.yml packaging/smoke-linux.sh packaging/smoke-desktop.sh)"
  diff - <(echo "$steps") <<'EOF' ||
try-again.sh 15 ${CONTAINER_ENGINE:-docker} pull
bash packaging/smoke-linux
try-again.sh 15 docker pull
bash packaging/smoke-desktop
try-again.sh" 60 "${ENGINE[@]}" exec "$CONTAINER" sh -c
try-again.sh" 60 docker exec "$CONTAINER" sh -c
EOF
    { echo "self-test: FAIL: an image or an install is not tried again (<: expected)" >&2; exit 1; }
  echo "self-test: ok"
}

if [ "${1:-}" = --self-test ]; then self_test; else try_again "$@"; fi
