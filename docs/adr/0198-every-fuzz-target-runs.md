# ADR-0198: CI runs every fuzz target, from cargo's own list

Status: accepted
Date: 2026-07-11
Issue: #98
Governs: .github/workflows/native-ci.yml

## Context

The fuzz job built all six targets and then ran three that were named in the workflow. `edit_diff`,
`prefs_parse` and `brackets_match` were never run, so a fault in them would have passed CI. #98
named two ways to fix it: add the missing three to the workflow, or ask cargo-fuzz which targets
there are.

## Decision

The job goes through `cargo fuzz list` and runs each target for 15 seconds.

## Consequences

- A new target runs in CI without a change to the workflow.
- Each new target makes the job 15 seconds longer.
- 15 seconds show that a target still builds and runs. They are no thorough search.
