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
- A heading is a kind of entry of its own, beside the entries that hold a value (#257). So nothing
  has to recognise it by its text, and one function writes it.
