# ADR-0109: A workflow that gates PRs has no schedule

Status: proposed
Date: 2026-10-10
Issue: #133
Governs: .github/workflows/native-ci.yml, .github/workflows/packaging.yml, .github/workflows/audit.yml, .github/workflows/os-floors.yml

## Context

GitHub switches a workflow with a `schedule` off after 60 days without activity in the repository.
It switches off the whole workflow, PR runs included. The weekly advisory scan was a job in
`native-ci.yml`. After a quiet spell a PR opened, and formatting, clippy, the tests, coverage,
fuzzing and the licence check did not run on it. Nothing on the PR said so, and the workflow had to
be switched on again by hand.

## Decision

`native-ci.yml` and `packaging.yml` have no `schedule`. Work that runs by the calendar has a
workflow file of its own: `audit.yml` for the advisory scan and `os-floors.yml` for the supported
systems.

**Open question, which is why this is only proposed.** `audit.yml` has a `schedule` and also runs on
every PR. AGENTS.md §6 says never to add a `schedule` to a workflow that gates PRs, and §2 lets a PR
merge only when all of its runs are green, so the audit is such a gate. #133 asks for both: that no
workflow that gates PRs has a `schedule`, and that `audit.yml` runs on PRs and weekly. Either the
audit is a named exception, or its weekly run moves to a file of its own.

## Consequences

- A quiet spell can switch off the weekly runs, but not the tests on a PR.
- As `audit.yml` is today, a quiet spell also takes the audit away from PRs, until somebody switches
  the workflow on again.
- GitHub sends an e-mail before it switches a workflow off.
