# ADR-0168: Group headings in a dropdown are entries that do nothing

Status: accepted
Date: 2026-07-07
Issue: #32
Governs: crates/iced/src/main.rs

## Context

The language dropdown should be grouped, as it was in the old version. iced's dropdown is a flat
list and knows no groups.

## Decision

A heading is an ordinary entry with a marked label. Choosing it changes nothing. The dropdown of
text operations does the same.

## Consequences

- No dropdown of our own has to be built.
- A heading can be pointed at and clicked like an entry, and the list then closes without effect.
- Whoever handles a choice has to recognise headings first. One pair of functions writes and
  recognises them.
