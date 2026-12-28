# ADR-0058: Zoom runs from 6 to 96 pt

Status: accepted
Date: 2026-07-11
Issue: #35, #97
Governs: crates/core/src/app/settings.rs

## Context

The font size needs a lower limit, so that text can still be selected and the layout does not
collapse, and an upper one, so that zooming in many times cannot break the layout. The first version
of the app allowed 8 to 40 px. The rewrite allowed 6 to 96 pt, and the comparison in #97 asked
whether that was meant.

## Decision

The wider range stays: 6 to 96 pt, in steps of 1, with 14 as the default.

## Consequences

- The limits apply wherever the size comes from, even from a preferences file edited by hand.
- The build fails if one of the two limits is changed. Going back to 40 would otherwise pass every
  other check, because it is a sensible range too.
