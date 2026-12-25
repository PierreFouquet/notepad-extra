# ADR-0150: Title case finds words by the Unicode rules

Status: accepted
Date: 2026-07-19
Issue: #54
Governs: crates/core/src/textops.rs, crates/core/Cargo.toml

## Context

Title case needs to know where a word starts. A simple rule, such as "after anything that is not a
letter", turns `don't` into `Don'T`.

## Decision

Words are found by the word rules of Unicode (UAX #29), with the crate `unicode-segmentation`. The
word count uses the same rules (ADR-0022).

## Consequences

- `don't` becomes `Don't`, and `well-known` becomes `Well-Known`.
- It works for every script the rules cover, not only for English.
- Every word gets a capital, also small ones such as "of" and "the".
- The crate was in the build already, because iced and the editor use it, so it added nothing to
  package (ADR-0096).
