# ADR-0244: A newer push to a PR stops its older runs

Status: accepted
Date: 2026-12-26
Issue: #445, #190
Governs: .github/workflows/native-ci.yml, .github/workflows/packaging.yml, .github/workflows/audit.yml

## Context

Every push to a pull request starts all checks again. GitHub gives us only a certain number of
machines at a time, and very few with macOS. A run for an older commit takes some of them, although
nobody needs its result any more.

Until now a newer push cancelled only the older run of `packaging.yml` (ADR-0195), which has the most
jobs. On 2026-12-26 about 350 jobs were waiting, some for more than an hour. 39 of them were
`native-ci` and `audit` jobs for older commits.

## Decision

A newer push to a pull request cancels its older runs of all three workflows that run on pull
requests. Every other run is left alone: those on `main`, the weekly ones and those started by hand.

## Consequences

- An older commit of a pull request may have no result. Only the newest one counts for merging.
- If you push again before a run has ended, you do not learn what it would have found. The new run
  normally finds it too, unless the push has fixed it. Only the tests with random input can miss it.
- If somebody starts an older run of a pull request again, it cancels the newest one if that has not
  ended yet.
- Every push to `main` gets a complete result.
- A new workflow that runs on pull requests needs the same three lines. They can be copied as they are,
  because the name of the workflow is part of the group. Only a workflow that another one calls must not
  have them: GitHub gives it the name of its caller there, so it would cancel its caller.
