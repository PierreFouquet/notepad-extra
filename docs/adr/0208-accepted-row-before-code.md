# ADR-0208: No code is written before the maintainer has accepted the change in a spec

Status: accepted
Date: 2026-12-25
Issue: #157
Governs: docs/specs, AGENTS.md

## Context

The maintainer's yes was needed for a pull request (ADR-0114), but not for the work before it. By
the time they saw what a change did, it was finished and its choices had been made. The Folio
project, whose docs #157 takes as a model, agrees on a plan before the work starts.

## Decision

Before any code, the change has a row in the `Changes` table of the spec it touches, and the
maintainer has accepted that row in their own words. This holds for every change: features, bug
fixes, CI, packaging, dependencies and docs.

Each feature or area has one spec, kept up to date for as long as the feature exists. A change does
not get a file of its own.

## Consequences

- An agent writes the row, and any new ADR or design element, as `proposed`, pushes it and stops.
- A small bug fix waits for a yes as well.
- A correction that a review asks for within an accepted change needs no row.
- The spec, and not the issue, says what the app must do (ADR-0113).
