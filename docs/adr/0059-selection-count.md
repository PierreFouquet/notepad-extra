# ADR-0059: The selection count shows only while something is selected

Status: accepted
Date: 2026-07-11
Issue: #97
Governs: crates/iced/src/status_bar.rs, crates/core/src/status.rs

## Context

The status bar of the old version always showed `Sel n`, the length of all selections together, even
when it was 0. iced's editor has a single selection.

## Decision

The status bar shows the length of the one selection, and shows it only when it is not 0.

## Consequences

- The status bar stays quiet while nothing is selected, which is most of the time.
- The readouts to its right move when a selection starts or ends.
- The core has to report exactly 0 for an empty selection, because that is what hides the count.
