# ADR-0029: Text operations act on the selection, or on everything without one

Status: accepted
Date: 2026-07-19
Issue: #54
Governs: crates/core/src/textops.rs

## Context

Sorting, changing case, trimming and the other text operations need to know which part of the text
they are for, even when nothing is selected. And a selection rarely starts and ends exactly at the
edges of lines, but half a line cannot be sorted.

## Decision

- An operation works on the selection if there is one, and on the whole document if there is none.
- An operation on lines (sort, reverse, remove duplicate or blank lines, trim) widens the selection
  to every line it touches. An operation on characters (case, tabs and spaces) changes exactly what
  is selected.
- Each use is one undo step.

## Consequences

- With nothing selected, one click can change the whole file. One undo takes it back.
- An empty selection counts as none, so the position of the caret never matters.
- A line operation can change text next to the selection, on the same lines.
- A line is touched only if something on it is selected, be it just its line ending. With whole lines
  selected, the selection ends at the start of the line after them, so that line stays as it is.
- The core decides which part is meant. The shell only reports the selection.
