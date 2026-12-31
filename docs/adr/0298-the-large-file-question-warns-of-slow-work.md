# ADR-0298: Very large files still ask, and the question warns that working in them may be slow

Status: proposed
Date: 2026-12-31
Issue: #162, #102, #126, #148
Governs: crates/iced/src/large_file.rs, crates/iced/src/opening.rs, crates/iced/src/questions.rs

## Context

The app asks before it opens a file of 50,000 lines or more, of 8 MiB or more, or with a line of 500 KB or
more, and says what opening will cost: a while, and up to several GB of memory (ADR-0048). Once only the
lines on screen are laid out (ADR-0296), a file with many lines opens in a fraction of a second and needs
little memory, so that sentence would be wrong.

Some work in such a file still takes time. If a regular expression can match across lines, an open find bar
searches the whole text again after every key, and a line of 500 KB is laid out as a whole after each change
to it.

The limits could go up, or go away for many short lines. Nobody has measured yet where they should be then.

## Decision

The app asks at the limits it has today. The question says which of them it was, and then
`Working in it may be slow.`

Everything else that ADR-0048 decided stays: files wait in a row, each answer counts for its own file, a yes
reads the file again, and only a normal file is read then.

This takes the place of ADR-0048.

## Consequences

- The question is still true, but for a file with many short lines there is less reason to ask. Whether the
  limits can go up gets its own issue, with measurements.
- The limit for one very long line stays useful, because such a line is still slow.
