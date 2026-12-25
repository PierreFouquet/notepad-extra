# ADR-0022: Words are counted by Unicode rules, not by spaces

Status: accepted
Date: 2026-07-19
Issue: #55
Governs: crates/core/src/document.rs, crates/core/src/status.rs

## Context

The simplest way to count words is to split the text at spaces. That is wrong for writing without
spaces: `你好` would be one word. It is also wrong for punctuation: `a,b,c` would be one word, and
three dots between two spaces would be one too.

## Decision

Words are counted by the word rules of the Unicode standard (UAX #29), through the
`unicode-segmentation` crate. `don't` is one word, `你好` is two, `a,b,c` is three, and punctuation
alone is none.

## Consequences

- The count is right for scripts without spaces, where each Chinese character is a word.
- It can differ from the count of a program that splits at spaces.
- It is slow: 40.8 ms for a 12.4 MB text of 200,000 lines. It can therefore not be repeated on every
  redraw or keystroke (ADR-0122).
- The crate was already in the build through iced, so the count added no new one.
