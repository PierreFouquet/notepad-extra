# ADR-0195: A newer push to a PR stops its older package run

Status: superseded by ADR-0244
Date: 2026-12-24
Issue: #190
Governs: .github/workflows/packaging.yml

## Context

A run of `packaging.yml` has about fifty jobs, and GitHub gives us only a few macOS machines at a
time. After another push to a pull request, the new run has to wait until the old one has finished
with them, although the old result is no longer needed.

## Decision

A newer push to a pull request cancels the older run of `packaging.yml` for it. Every other run is
left alone, such as those on `main` and those started by hand.

## Consequences

- An older commit of a pull request may have no result. Only the newest one counts for merging.
- Every push to `main` gets a complete result.
- `native-ci.yml` does not do this.
