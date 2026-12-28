# ADR-0168: Group headings in a dropdown are entries that do nothing

Status: accepted
Date: 2026-07-07
Issue: #32
Governs: crates/iced/src/chrome.rs, crates/iced/src/toolbar.rs, crates/iced/src/controls_bar.rs

## Context

The language dropdown should be grouped, as it was in the old version. iced's dropdown is a flat
list without groups.

## Decision

A heading is an ordinary entry with a marked label. Choosing it changes nothing. The dropdown of
text operations does the same.

## Consequences

- We do not have to build our own dropdown.
- A heading can be pointed at and clicked like an entry, and the list then closes without effect.
- Code that handles a choice has to check first whether it is a heading. One function writes the
  headings and another recognises them.
