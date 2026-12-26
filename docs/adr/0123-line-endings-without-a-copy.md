# ADR-0123: Line endings are converted without copying the text

Status: accepted
Date: 2026-10-10
Issue: #126
Governs: crates/core/src/text.rs

## Context

Text is held with `\n` only (ADR-0021), so a load converts the line endings and a save puts them
back. Both steps used to make a copy of the whole text, even when there was nothing to convert. For
an ordinary file with `\n`, a load copied more than 10 MB only to get the same text again.

## Decision

A load takes over the text. If it holds no `\r\n`, the same memory is passed on. If it does, each
`\r\n` is shortened to `\n` in place. A save borrows the text when the ending is `\n`, and builds a
new one only for `\r\n`.

## Consequences

- An ordinary file is in memory once while it loads (ADR-0145). A file with `\r\n` needs one buffer
  and not two, and converting it is about a fifth faster at 10 MB.
- After the change in place the text is checked to be valid UTF-8 once more. That is the price of a
  core without `unsafe` code, and it costs far less than a second copy.
- Looking for `\r\n` and putting it back use the standard library. We also tried our own loops, and
  they were not faster. For finding `\r\n` in a text full of single `\r`, the library was four times
  as fast.
- For loading there is still a form that only borrows its input. It costs one copy.
- A save still copies the text once, because of how the core hands over its effects (ADR-0004,
  #147).
