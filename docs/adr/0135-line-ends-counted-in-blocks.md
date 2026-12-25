# ADR-0135: Line ends are counted in blocks, without the memchr crate

Status: accepted
Date: 2026-10-10
Issue: #126
Governs: crates/core/src/find.rs

## Context

Counting the lines of a large text and finding the start of line N both mean looking at every byte
for `\n`. The obvious loop is slow, because the compiler does not turn it into instructions that
handle many bytes at once. The `memchr` crate would do it, but the core would then depend on it
directly.

## Decision

Our own loop counts `\n` in blocks of 128 bytes, with a counter of one byte. The compiler turns that
into fast code. Finding line N skips whole blocks with the same count and goes byte by byte only in
the block that holds the line.

## Consequences

- On 10 MB, counting is about 11 times as fast as the obvious loop, whether line ends are dense,
  normal or missing. Finding a line is 15 to 20 times as fast.
- Searching for one `\n` after another was the other option. It is slower when lines are very short.
- A block must not be longer than 255 bytes, or the counter overflows.
- Editing no longer runs this at all, because the document keeps its own line index (ADR-0018). It
  serves loading a file, the tests and the fuzz targets.
