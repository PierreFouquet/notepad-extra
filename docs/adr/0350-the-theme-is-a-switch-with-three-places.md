# ADR-0350: The theme is a switch with three places

Status: proposed
Date: 2027-01-01
Issue: #472
Governs: crates/iced/src/toolbar.rs

## Context

ADR-0167 has one button that names the theme it changes to. With a third choice, one button cannot
show both what is on and what comes next. This replaces ADR-0167.

## Decision

The toolbar has one switch with the places light, system and dark, in that order. A filled knob marks
the place that is on, and a click on a place moves it there. The system's picture is a screen that the
app draws, because the built-in font has none.

## Consequences

- All three choices and the one that is on are visible at once.
- The switch is wider than the old button.
- The places are pictures, so each needs its name as hover text (#246).
