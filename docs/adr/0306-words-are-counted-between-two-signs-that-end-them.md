# ADR-0306: Words are counted again only between two signs that end every word

Status: accepted
Date: 2026-12-31
Issue: #703
Governs: crates/core/src/document.rs

## Context

After an edit, the words of the whole touched line were counted again. In a single line of 12 MB that
took 72 ms for each key.

To count less, we need places that no word reaches over. A space is one, but minified code has hardly
any. The rules for words (UAX #29, ADR-0022) also let some signs join two parts, as in `don't` or `3.14`.

## Decision

The words are counted from the last sign before the edit that ends every word to the first one behind it.
These signs are the space, the control characters with tab and line break, and all signs of ASCII except
`'`, `"`, `.`, `_`, `:`, `,`, and `;`. A sign belongs to the part behind it, because an accent can attach to
it from there.

## Consequences

- The number stays exact. A random test cuts texts at each of these signs and compares.
- In ordinary text, a key counts the word it is in, however long the line is.
- A very long line without any of these signs is still counted as a whole, for example one with only
  digits and commas, or Chinese without a space. The app asks before it opens a file with a line of 500,000 bytes
  or more (ADR-0298), which limits this.
- If `unicode-segmentation` follows a new version of the rules, that test shows whether a sign has changed.
