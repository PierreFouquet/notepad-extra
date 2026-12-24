#!/usr/bin/env bash
# Restart the jobs of a workflow run that GitHub found no machine for (#202).
#
# GitHub cancels a job that gets no runner for about 15 minutes. On 2026-12-24 that
# happened to every second job for an Apple-chip Mac. Nothing ran, so nothing failed, and
# starting the job again is all there is to do. This never retries a failure away
# (AGENTS.md §2 rule 6): a run in which any job failed, or was cancelled by a person
# or by a newer push, is left as it is.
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

# An answer of the API. This waits for hours, so a lookup that fails is made again; the
# third failure ends the script.
get() {
  local try answer
  for try in 1 2 3; do
    ! answer="$(gh api "$1")" || { echo "$answer"; return; }
    [ "$try" = 3 ] || sleep 60
  done
  return 1
}

# What to do about the run, which has ended: "restart", or the reason not to.
verdict() {
  local jobs ids id reasons run newest
  jobs="$(get "repos/$REPO/actions/runs/$RUN/jobs?per_page=100")"
  ids="$(jq '.jobs[] | select(.conclusion == "cancelled") | .id' <<<"$jobs")"
  # A job that waits for one without a machine is reported as skipped.
  if [ -z "$ids" ] || ! jq -e '.total_count <= 100
      and all(.jobs[]; .conclusion | IN("success", "skipped", "cancelled"))' <<<"$jobs" >/dev/null; then
    echo "it did not end for want of a machine alone"
    return
  fi
  # A cancellation by a person or by a newer push says so instead.
  for id in $ids; do
    reasons="$(get "repos/$REPO/check-runs/$id/annotations")"
    if ! jq -e 'any(.[]; .message | contains("was not acquired by Runner"))' <<<"$reasons" >/dev/null; then
      echo "a job was cancelled for another reason"
      return
    fi
  done
  # Restarting an older run would take a machine from the newer one, or cancel it: the
  # runs of a pull request share a concurrency group. A fork can have a branch of the
  # same name.
  run="$(get "repos/$REPO/actions/runs/$RUN")"
  newest="$(get "repos/$REPO/actions/workflows/$(jq .workflow_id <<<"$run")/runs?$(
    jq -r '@uri "branch=\(.head_branch)&event=\(.event)&per_page=30"' <<<"$run"
  )")"
  if ! jq -e --argjson run "$run" '
      [.workflow_runs[] | select(.head_repository.id == $run.head_repository.id) | .id]
      | max == $run.id' <<<"$newest" >/dev/null; then
    echo "a newer run has taken its place"
    return
  fi
  echo restart
}

restart_unstarted() {
  local restarts=0 verdict
  while true; do
    until [ "$(gh api "repos/$REPO/actions/runs/$RUN" --jq .status || true)" = completed ]; do sleep 60; done
    verdict="$(verdict)"
    [ "$verdict" = restart ] || { echo "run $RUN: left as it is: $verdict"; return; }
    [ "$restarts" -lt "$MAX_RESTARTS" ] || { echo "run $RUN: still no machine after $restarts restarts" >&2; return 1; }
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

  # One job per word: its conclusion, or why it was cancelled. The words after a "/"
  # describe the run after its first restart, and so on; the last ones stay.
  job() {
    case "$1" in
      unstarted) echo "cancelled|The job was not acquired by Runner of type hosted even after multiple attempts" ;;
      by-person) echo "cancelled|The run was canceled by @someone." ;;
      by-push) echo "cancelled|Canceling since a higher priority waiting request for packaging-1 exists" ;;
      *) echo "$1|Node.js 20 is deprecated" ;;
    esac
  }
  sleep() { :; }
  gh() {
    local attempt words
    attempt="$(cat "$dir/restarts")"
    IFS=/ read -ra words <<<"$RUNS"
    [ "$attempt" -lt "${#words[@]}" ] || attempt=$((${#words[@]} - 1))
    read -ra words <<<"${words[$attempt]}"
    case "$*" in
      *"-X POST repos/owner/repo/actions/runs/7/rerun-failed-jobs")
        echo $(($(cat "$dir/restarts") + 1)) >"$dir/restarts"
        [ -z "$REFUSED" ] || return 1
        ;;
      *"/runs/7 --jq .status") echo completed ;;
      *"/runs/7") echo '{"id": 7, "workflow_id": 3, "head_branch": "fix/a&b", "event": "pull_request", "head_repository": {"id": 1}}' ;;
      *"/workflows/3/runs?branch=fix%2Fa%26b&event=pull_request&per_page=30") echo "{\"workflow_runs\": [$NEWER
        {\"id\": 7, \"head_repository\": {\"id\": 1}}, {\"id\": 5, \"head_repository\": {\"id\": 1}}]}" ;;
      *"/runs/7/jobs?per_page=100")
        for i in "${!words[@]}"; do
          jq -n --argjson id "$i" --arg job "$(job "${words[$i]}")" '{$id, conclusion: ($job | split("|")[0])}'
        done | jq -s '{total_count: length, jobs: .}'
        ;;
      *"/check-runs/"*"/annotations")
        [ -z "$BROKEN" ] || { echo '{"message": "Server Error"}'; return 1; }
        id="${2#*/check-runs/}"
        jq -n --arg job "$(job "${words[${id%%/*}]}")" '[{message: ($job | split("|")[1])}]'
        ;;
      *) echo "self-test: unexpected call: gh $*" >&2; return 1 ;;
    esac
  }
  # check <what> <restarts expected> <words of the last line expected>
  check() {
    local output status
    echo 0 >"$dir/restarts"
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
  local NEWER="" REFUSED="" BROKEN="" RUNS
  local other="did not end for want of a machine alone" reason="cancelled for another reason"
  RUNS="success unstarted skipped/success success success" check "a job without a machine" 1 "$other"
  RUNS="unstarted/unstarted/success" check "no machine twice" 2 "$other"
  RUNS="unstarted/failure" check "a failure once it has a machine" 1 "$other"
  RUNS="unstarted failure" check "a failure next to it" 0 "$other"
  RUNS="unstarted timed_out" check "a time-out next to it" 0 "$other"
  RUNS="unstarted by-person" check "cancelled by a person" 0 "$reason"
  RUNS="unstarted by-push" check "cancelled by a newer push" 0 "$reason"
  RUNS="success skipped" check "nothing cancelled" 0 "$other"
  RUNS="unstarted" check "never a machine" "$MAX_RESTARTS" "still no machine after $MAX_RESTARTS restarts (failed)"
  RUNS="unstarted$(printf ' success%.0s' {1..100})" check "more jobs than one answer lists" 0 "$other"
  REFUSED=1 RUNS="unstarted/success" check "restarted by somebody else" 1 "$other"
  BROKEN=1 RUNS="unstarted" check "no answer to a lookup" 0 "(failed)"
  NEWER='{"id": 9, "head_repository": {"id": 1}},' RUNS="unstarted" check "a newer run" 0 "a newer run"
  NEWER='{"id": 9, "head_repository": {"id": 2}},' RUNS="unstarted/success" \
    check "a newer run of a fork's branch" 1 "$other"

  rm -r "$dir"
  [ "$failures" -eq 0 ] || { echo "self-test: $failures failure(s)" >&2; exit 1; }
  echo "self-test: ok"
}

if [ "${1:-}" = --self-test ]; then
  self_test
else
  REPO="$1" RUN="$2"
  restart_unstarted
fi
