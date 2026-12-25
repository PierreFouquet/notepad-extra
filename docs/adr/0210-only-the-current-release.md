# ADR-0210: Only the current release gets fixes

Status: accepted
Date: 2026-07-18
Issue: #99
Governs: README.md

## Context

The rewrite (ADR-0209) made 0.5.0 a different app from 0.4.0. Its checklist (#99) asked for a note
that versions older than the current release are no longer supported.

## Decision

Only the newest release is supported. Older ones get no more fixes.

## Consequences

- A fix goes into the next release. It is not added to older ones.
- The form for bug reports asks whether the reporter uses the latest release.
- If your system no longer runs the newest release (ADR-0078), you keep the last one that worked and
  get no more fixes.
