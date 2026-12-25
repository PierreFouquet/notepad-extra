# ADR-0202: The floor check keeps one issue open while something is due

Status: accepted
Date: 2026-12-15
Issue: #177
Governs: .github/workflows/os-floors.yml

## Context

A date that only a file knows about goes unnoticed, as #174 showed. A finding has to reach the
people who follow the repository, but the same finding every Monday must not reach them again every
Monday.

## Decision

The weekly check opens one issue that lists everything it found, and keeps it up to date. The same
findings again change only the link to the run. Other findings also add a comment, which notifies
whoever follows the issue. The first run that finds nothing, with every lookup answered, closes it.

Only runs on `main` touch the issue.

## Consequences

- Nobody has to close the issue by hand. A run that never got to the check, or had no answer from
  the database, leaves it open.
- A check that is broken and finds nothing opens no issue. Only the failed run shows it.
- Raising a floor is a separate issue of its own.
