# ADR-0062: Highlighting is syntect with fancy-regex, not iced's own

Status: accepted
Date: 2026-07-07
Issue: #25, #32
Governs: crates/iced/src/highlight.rs, crates/syntax/Cargo.toml, crates/iced/Cargo.toml

## Context

syntect knows the languages the old version had, and many more, and needs no network. It can match
its patterns with one of two regex engines: oniguruma, a C library, or `fancy-regex`, which is pure
Rust. iced has a highlighter of its own, `iced_highlighter`, and the choice of iced had counted on
it. But it builds syntect with oniguruma, and the app has no C dependencies (ADR-0002).

## Decision

The app has its own highlighter on top of syntect with `fancy-regex`, and plugs it into the editor.
iced's highlighter is not used, and its feature stays off.

## Consequences

- No C library comes into the build.
- Highlighting and language detection use the same set of languages, so they cannot disagree
  (ADR-0063).
- The highlighter has to be maintained here, with its memory of earlier lines (ADR-0067).
- "Plain Text" is a language like the others, so there is no second way of drawing without
  highlighting.
