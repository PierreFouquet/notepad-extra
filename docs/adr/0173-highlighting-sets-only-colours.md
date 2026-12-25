# ADR-0173: Highlighting changes colours only, not the font

Status: accepted
Date: 2026-07-07
Issue: #32
Governs: crates/iced/src/highlight.rs

## Context

For each piece of code, a highlighting theme can give a colour and also a style such as bold or
italic. iced accepts both, the style in the form of another font. The user picks the editor's font,
including its weight.

## Decision

Only the colour is taken from the theme. All text keeps the font the user has picked.

## Consequences

- The font and its weight look the same in every line, whatever the language.
- Bold and italic parts of a theme are not shown. They can still be added later. When this was
  decided they were put off, not ruled out.
