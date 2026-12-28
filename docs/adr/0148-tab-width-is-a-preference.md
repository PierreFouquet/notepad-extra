# ADR-0148: The tab width for converting is a preference

Status: accepted
Date: 2026-12-25
Issue: #54, #300
Governs: crates/core/src/textops.rs, crates/iced/src/main.rs, crates/iced/src/toolbar.rs

## Context

Turning tabs into spaces, or spaces into tabs, needs a width. The issue and the code do not agree on
where it comes from:

- #54 asks for a "configurable width".
- The code always uses four. The functions take the width as an argument, but the app has no control
  or preference for it. #54 is closed.

## Decision

The user can set the width, and the app remembers it, as #54 says. Whoever does not set one gets four.
Today it is always four (#300).

## Consequences

- People who use two or eight spaces can convert their files too.
- There is one more preference to show and to store.
- The functions already take the width as an argument, so they do not change.
