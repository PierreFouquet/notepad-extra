# ADR-0167: The theme button names the theme it switches to

Status: accepted
Date: 2026-07-07
Issue: #36
Governs: crates/iced/src/toolbar.rs

## Context

Other settings in the toolbar, such as wrapping, are switches that light up while they are on. A lit
"Dark" could be read as the name of the current theme or as something still to be switched on.

## Decision

The theme button is a plain button. In the light theme it says Dark, in the dark theme Light, as in
the first version of the app.

## Consequences

- The label says what a click does.
- The button does not follow the pattern of the switches next to it.
- Its moon and sun have to be characters that the bundled font has (ADR-0061). That font has no
  emoji.
