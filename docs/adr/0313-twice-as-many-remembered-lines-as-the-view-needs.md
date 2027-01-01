# ADR-0313: The highlighter remembers twice as many lines as the view needs

Status: accepted
Date: 2026-12-31
Issue: #700
Governs: crates/iced/src/highlight.rs

## Context

The highlighter remembers the lines that it coloured last, so that a key reads only the lines again that it
changes. It kept the last 256. After an edit, it goes through the lines on screen and up to 31 above them (ADR-0067),
in their order. In a window with more than 225 rows, each line was dropped right before its turn. With a long line
near the top and one near the bottom, that never ended: the app painted the window again and again, and used all
of one processor while nobody did anything.

Not taken:

- A larger fixed number. A larger screen or smaller letters would reach that one too.
- A limit in bytes. If it was too small for the view, the same would happen, and if not, it would need the number
  of rows as well.

## Decision

The highlighter remembers twice as many lines as the view has, with the 32 that can lie above it. The second half
is for the lines as they were before the last keys.

There is no list of spans that all lines share. Each remembered line has its own, in the size that it needs. This
takes the place of ADR-0174.

## Consequences

- A window with 47 rows keeps 158 lines for each tab. For ordinary code that is less than 1 MB, and for lines of 4 KB
  of JSON about 12 MB. The most it can be is about 80 MB, with 158 different lines of 16 KB of JSON (ADR-0304).
  Only the texts that #728 is about need more.
- If the window gets lower, the lines that are too many go with the next line that is coloured.
