# ADR-0148: A tab is four spaces when converting

Status: proposed
Date: 2026-07-19
Issue: #54
Governs: crates/core/src/textops.rs, crates/iced/src/main.rs

## Context

Turning tabs into spaces, or spaces into tabs, needs a width. The issue and the code do not agree on
where it comes from:

- #54 asks for a "configurable width".
- The code always uses four. The functions take the width as an argument, but the app has no control
  or preference for it. #54 is closed.

## Decision

Not decided yet. Today it is always four. The other choice is a preference, as #54 says.

## Consequences

- People who use two or eight spaces cannot convert correctly.
- A preference can be added without changing the functions.
