# ADR-0311: An edited long line keeps its old colours until the new ones are there

Status: accepted
Date: 2026-12-31
Issue: #710
Governs: crates/iced/src/highlight.rs

## Context

While a thread works out the colours of a long line, the line was shown without any (ADR-0310). While
somebody typed in one, that happened with every key: a line of 3 KB of TypeScript turned black and coloured
again each time, and the lines after it could change their colours twice as well.

Not taken: to remember which line on screen had which colours. Every edit above would have to move that too,
and the highlighter already remembers the last lines with their colours (ADR-0313).

## Decision

A long line that waits for its colours takes those of the remembered line that is most like it, if at least
half of the line is the same. What is the same at the start and at the end keeps its colours. What is new
between the two gets the colour of the letter before it. The lines after it get theirs as they were after
the old line.

This narrows ADR-0310. A long line that is not like any other one is still shown without colours at first.

## Consequences

- Typing in a long line no longer makes it blink. If a key changes the meaning of what follows, such as `/*` or
  a quote, the old colours stay for up to about a second, and then the right ones come.
- A line that looks much like another long one, such as the next one in a log, can show the colours of that
  one for a moment. Most of them are right.
- After a new theme, long lines have no colours at first, because the old ones belong to the other theme.
- To find the most similar line, the line is compared with all remembered ones that are at least half as long. With
  256 similar ones that takes 0.1 ms for a line of 1.5 KB, and 1.6 ms for one of 16 KB. That is done for
  every picture and each line on screen that still waits: up to 7 ms with 47 of them, and up to 33 ms with 120.
