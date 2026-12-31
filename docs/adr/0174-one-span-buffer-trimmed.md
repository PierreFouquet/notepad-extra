# ADR-0174: The highlighter reuses one list of spans and trims it after a huge line

Status: superseded by ADR-0313
Date: 2026-10-10
Issue: #126
Governs: crates/iced/src/highlight.rs

## Context

For each line, the highlighter hands iced a list of coloured spans. A new list for every line costs
memory work on every line. A list that is used again keeps the room of the longest line it has ever
held, at about 32 bytes per span. After one line of several megabytes, tens of megabytes stayed in
use for as long as the highlighter lived.

## Decision

One list serves all lines. When it has room for more than 4096 spans and the current line needs at
most 1024, it is cut back to 1024.

## Consequences

- Ordinary code never needs 4096 spans, about 128 KB, so in a normal file the list is never cut.
- It is cut to 1024 and not to what the current line needs. Otherwise the next lines would have to
  make it grow again, step by step.
- The distance between the two numbers keeps it from growing and shrinking in turn.
