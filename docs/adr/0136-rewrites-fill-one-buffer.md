# ADR-0136: Commands that rewrite text fill one buffer

Status: accepted
Date: 2026-10-10
Issue: #126
Governs: crates/core/src/find.rs, crates/core/src/textops.rs

## Context

Replace all, the case commands and the line operations produce a new text out of many small pieces.
The straightforward way builds a string for every match, word or character and joins them. In a
large file that is one memory allocation per piece, half a million for half a million matches.

## Decision

These commands write each piece straight into the finished text. Its memory is reserved up front, in
the right size where that is known.

## Consequences

- Swapping the case became 2.5 times as fast, title case 1.3 times, measured on 1 MB of prose.
- The code is a little longer than the straightforward form. ADR-0137 keeps the two equal.
- There is one exception: how a small Greek sigma is written depends on where it stands in the word.
  A word with letters beyond ASCII still goes through the standard library as a whole.
