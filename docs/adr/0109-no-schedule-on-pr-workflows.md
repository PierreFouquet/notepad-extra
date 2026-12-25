# ADR-0109: A workflow that gates PRs has no schedule

Status: accepted
Date: 2026-12-25
Issue: #133, #301
Governs: .github/workflows/native-ci.yml, .github/workflows/packaging.yml, .github/workflows/audit.yml, .github/workflows/os-floors.yml

## Context

GitHub switches a workflow with a `schedule` off after 60 days without activity in the repository.
It switches off the whole workflow, PR runs included. The weekly advisory scan was a job in
`native-ci.yml`. When a PR was opened after two quiet months, formatting, clippy, the tests,
coverage, fuzzing and the licence check did not run on it. Nothing on the PR said so, and the
workflow had to be switched on again by hand.

## Decision

A workflow that runs on PRs has no `schedule`, and there is no exception. Work that runs by the
calendar has separate workflow files.

`audit.yml` does not follow this yet. It runs on every PR and also every Monday. Its weekly run moves
to a file of its own (#301).

## Consequences

- Two quiet months can switch off the weekly runs, but not the checks on a PR.
- Until #301 is done, two quiet months also stop the audit on PRs, until the workflow is switched on
  again by hand.
- The audit will be started from two files. They should share its steps, not copy them.
- GitHub sends an e-mail before it switches a workflow off.
