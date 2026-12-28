#!/usr/bin/env bash
# Restart the jobs of a workflow run that GitHub found no machine for (#202, ADR-0111).
#
# GitHub cancels a job that gets no runner for about 15 minutes. A run in which any job
# failed, or was cancelled by a person or by a newer push, is left as it is, and so is
# one that a newer run has replaced.
#
# .github/workflows/restart-unstarted.yml calls it when a run has ended without
# passing. It stays until the run needs no further restart, because GitHub starts no
# workflow for most events that a workflow itself has caused, so the end of a
# restarted run may not call it again.
#
# Usage: scripts/restart-unstarted-jobs.sh <owner/repo> <run id>
#        scripts/restart-unstarted-jobs.sh --self-test   # offline
# Requires: gh with a token that may write actions and read checks; jq.
set -euo pipefail
shopt -s inherit_errexit

MAX_RESTARTS=20 # about five hours of waiting for a machine

# An answer of the API. This waits for hours, so a lookup that fails is made again, for
# ten minutes; then the script ends.
get() {
  local try answer
  for try in {1..10}; do
    ! answer="$(gh api "$1")" || { echo "$answer"; return; }
    [ "$try" = 10 ] || sleep 60
  done
  return 1
}

# What to do about the run, which has ended: "restart", or the reason not to.
verdict() {
  local jobs ids id reasons run runs
  jobs="$(get "repos/$REPO/actions/runs/$RUN/jobs?per_page=100")"
  ids="$(jq '.jobs[] | select(.conclusion == "cancelled") | .id' <<<"$jobs")"
  # A job that waits for one without a machine is reported as skipped. A cancelled one
  # must not have had a machine: a job that runs can write any message about itself.
  if [ -z "$ids" ] || ! jq -e '.total_count <= 100 and all(.jobs[];
      (.conclusion | IN("success", "skipped"))
      or (.conclusion == "cancelled" and (.runner_id // 0) == 0))' <<<"$jobs" >/dev/null; then
    echo "it ended for another reason than a missing machine"
    return
  fi
  # A cancellation by a person or by a newer push has another message. Some have none, as
  # has a job that was left out when a person restarted another one: no reason to restart.
  for id in $ids; do
    reasons="$(get "repos/$REPO/check-runs/$id/annotations")"
    if ! jq -e 'any(.[]; .message | contains("was not acquired by Runner"))' <<<"$reasons" >/dev/null; then
      echo "a job was cancelled for another reason"
      return
    fi
  done
  # Restarting an older run would take a machine from the newer one, or cancel it: the
  # runs of a pull request share a concurrency group. This is looked up last, because a
  # push between it and the restart goes unnoticed. A fork can have a branch of the same
  # name. The answer can lack this run, or be empty (#576).
  run="$(get "repos/$REPO/actions/runs/$RUN")"
  runs="$(get "repos/$REPO/actions/workflows/$(jq .workflow_id <<<"$run")/runs?$(
    jq -r '@uri "branch=\(.head_branch)&event=\(.event)&per_page=30"' <<<"$run"
  )")"
  if ! jq -e --argjson run "$run" 'all(.workflow_runs[];
      .head_repository.id != $run.head_repository.id or .id <= $run.id)' <<<"$runs" >/dev/null; then
    echo "a newer run has taken its place"
    return
  fi
  echo restart
}

restart_unstarted() {
  local restarts=0 status verdict
  while true; do
    status="$(get "repos/$REPO/actions/runs/$RUN" | jq -r .status)"
    [ "$status" = completed ] || { sleep 60; continue; }
    verdict="$(verdict)"
    [ "$verdict" = restart ] || { echo "run $RUN: left as it is: $verdict"; return; }
    [ "$restarts" -lt "$MAX_RESTARTS" ] || { echo "run $RUN: given up after $restarts restarts" >&2; return 1; }
    restarts=$((restarts + 1))
    echo "run $RUN: a job got no machine, restart $restarts"
    # Refused if somebody has restarted the run in the meantime, which is as good.
    gh api -X POST "repos/$REPO/actions/runs/$RUN/rerun-failed-jobs" >/dev/null || true
    sleep 60 # until the run no longer reads as completed
  done
}

# --- self-test: the decisions above on recorded answers, offline ------------------

self_test() {
  local failures=0 dir
  dir="$(mktemp -d)"
  REPO=owner/repo RUN=7

  # One job per word, as GitHub describes it: its conclusion, the id of its machine and
  # its messages. The words after a "/" describe the run after its first restart, and so
  # on; the last ones stay. A restarted run still reads as completed for a minute, and
  # ends a minute later.
  job() {
    local lack="The job was not acquired by Runner of type hosted even after multiple attempts"
    case "$1" in
      unstarted) echo "cancelled|0|$lack|Due to capacity constraints, jobs may experience longer queue times." ;;
      too-long) echo "cancelled|5|The job has exceeded the maximum execution time of 45m0s|The operation was canceled." ;;
      pretender) echo "cancelled|5|$lack|The run was canceled by @someone." ;;
      by-person) echo "cancelled|0|The run was canceled by @someone." ;;
      by-push) echo "cancelled|0|Canceling since a higher priority waiting request for packaging-1 exists" ;;
      silent) echo "cancelled|0" ;;
      queued) echo "|0" ;;
      *) echo "$1|5|Node.js 20 is deprecated" ;;
    esac
  }
  # A minute passes: one character less of each file that says how long something lasts.
  sleep() { [ "$1" != 60 ] || sed -i 's/.//' "$dir/busy" "$dir/broken"; }
  gh() {
    local attempt words status id
    if [ -s "$dir/broken" ] && [[ "$*" == *"$BROKEN_FOR" ]]; then
      echo '{"message": "Server Error"}'
      return 1
    fi
    attempt="$(cat "$dir/restarts")"
    IFS=/ read -ra words <<<"$RUNS"
    [ "$attempt" -lt "${#words[@]}" ] || attempt=$((${#words[@]} - 1))
    read -ra words <<<"${words[$attempt]}"
    case "$*" in
      *"-X POST repos/owner/repo/actions/runs/7/rerun-failed-jobs")
        echo $(($(cat "$dir/restarts") + 1)) >"$dir/restarts"
        printf xx >"$dir/busy"
        [ -z "$REFUSED" ] || return 1
        ;;
      *"/runs/7")
        status=completed
        [ "$(cat "$dir/busy")" != x ] || status=in_progress
        jq -n --arg status "$status" '{$status, id: 7, workflow_id: 3, head_branch: "fix/a&b", event: "pull_request", head_repository: {id: 1}}'
        ;;
      *"/workflows/3/runs?branch=fix%2Fa%26b&event=pull_request&per_page=30") echo "{\"workflow_runs\": [$NEWER $OWN
        {\"id\": 5, \"head_repository\": {\"id\": 1}}]}" ;;
      *"/runs/7/jobs?per_page=100")
        for i in "${!words[@]}"; do
          echo "$i|$(job "${words[$i]}")"
        done | jq -Rn --argjson busy "$([ -s "$dir/busy" ] && echo true || echo false)" '
          [inputs | split("|") | {id: (.[0] | tonumber), runner_id: (.[2] | tonumber),
            conclusion: (if $busy or .[1] == "" then null else .[1] end)}] | {total_count: length, jobs: .}'
        ;;
      *"/check-runs/"*"/annotations")
        id="${2#*/check-runs/}"
        jq -n --arg job "$(job "${words[${id%%/*}]}")" '$job | split("|")[2:] | map({message: .})'
        ;;
      *) echo "self-test: unexpected call: gh $*" >&2; return 1 ;;
    esac
  }
  # check <what> <restarts expected> <words of the last line expected>
  check() {
    local output status
    echo 0 >"$dir/restarts"
    printf '%s' "$BROKEN" >"$dir/broken"
    printf '' >"$dir/busy"
    # Not in a condition, where a failing command would not end the script.
    set +e
    output="$(set -e; restart_unstarted 2>&1)"
    status=$?
    set -e
    [ "$status" -eq 0 ] || output+=" (failed)"
    if [ "$(cat "$dir/restarts")" != "$2" ] || [[ "${output##*$'\n'}" != *"$3"* ]]; then
      echo "self-test: FAIL: $1: $(cat "$dir/restarts") restarts, expected $2: $output" >&2
      failures=$((failures + 1))
    fi
  }
  local OWN='{"id": 7, "head_repository": {"id": 1}},'
  local NEWER="" REFUSED="" BROKEN="" BROKEN_FOR="" RUNS
  local other="ended for another reason than a missing machine" reason="cancelled for another reason"
  RUNS="success unstarted skipped/success success success" check "a job without a machine" 1 "$other"
  RUNS="unstarted/unstarted/success" check "no machine twice" 2 "$other"
  RUNS="unstarted/failure" check "a failure once it has a machine" 1 "$other"
  RUNS="unstarted failure" check "a failure next to it" 0 "$other"
  RUNS="unstarted timed_out" check "a time-out next to it" 0 "$other"
  RUNS="unstarted too-long" check "a job over its time limit next to it" 0 "$other"
  RUNS="unstarted by-person" check "cancelled by a person" 0 "$reason"
  RUNS="unstarted by-push" check "cancelled by a newer push" 0 "$reason"
  RUNS="unstarted silent" check "cancelled without a reason" 0 "$reason"
  RUNS="unstarted pretender" check "a job that ran and says it did not" 0 "$other"
  RUNS="unstarted queued" check "restarted by a person a moment ago" 0 "$other"
  RUNS="success skipped" check "nothing cancelled" 0 "$other"
  RUNS="unstarted" check "never a machine" "$MAX_RESTARTS" "given up after $MAX_RESTARTS restarts (failed)"
  RUNS="unstarted$(printf ' success%.0s' {1..100})" check "more jobs than one answer lists" 0 "$other"
  REFUSED=1 RUNS="unstarted/success" check "restarted by somebody else" 1 "$other"
  BROKEN=xxxxxxxxx RUNS="unstarted/success" check "no answer for nine minutes" 1 "$other"
  BROKEN=xxxxxxxxxx RUNS="unstarted" check "no answer for ten minutes" 0 "(failed)"
  BROKEN=xxxxxxxxxx BROKEN_FOR=/annotations RUNS="unstarted" check "no answer about the reason" 0 "(failed)"
  NEWER='{"id": 9, "head_repository": {"id": 1}},' RUNS="unstarted" check "a newer run" 0 "a newer run"
  NEWER='{"id": 9, "head_repository": {"id": 2}},' RUNS="unstarted/success" \
    check "a newer run of a fork's branch" 1 "$other"
  OWN="" RUNS="unstarted/success" check "a list that lacks the run itself" 1 "$other"
  OWN="0," RUNS="unstarted" check "an answer that jq cannot read" 0 "a newer run"

  rm -r "$dir"
  # GitHub works out the condition of the job, so only its text can be held against what
  # it has to say (#446).
  diff - <(sed -n '/^    if:/,/^    runs-on:/p' \
    "$(dirname "${BASH_SOURCE[0]}")/../.github/workflows/restart-unstarted.yml") <<'EOF_IF' ||
    if: >-
      github.event.workflow_run.conclusion != 'success' &&
      github.event.workflow_run.triggering_actor.login != 'github-actions[bot]' &&
      (!github.event.workflow_run.pull_requests[0] ||
      github.event.workflow_run.pull_requests[0].head.sha == github.event.workflow_run.head_sha)
    runs-on: ubuntu-latest
EOF_IF
    { echo "self-test: FAIL: the condition of the job differs (<: expected)" >&2; failures=$((failures + 1)); }
  [ "$failures" -eq 0 ] || { echo "self-test: $failures failure(s)" >&2; exit 1; }
  echo "self-test: ok"
}

if [ "${1:-}" = --self-test ]; then
  self_test
else
  REPO="$1" RUN="$2"
  restart_unstarted
fi
