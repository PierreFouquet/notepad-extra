# ADR-0146: For the line operations, a final line break ends the last line

Status: accepted
Date: 2026-07-19
Issue: #54
Governs: crates/core/src/textops.rs

## Context

Most text files end with a line break. Split at every line break, such a text has one more line at
the end, an empty one. Sorting would then move that empty line to the top.

## Decision

A single line break at the very end belongs to the last line. It is set aside before a line
operation and put back afterwards. The Unix command `sort` treats it the same way.

## Consequences

- Sorting `b`, `a` with a final line break gives `a`, `b` with a final line break.
- An operation never adds a final line break or removes one. A second empty line at the end does
  count as a line.
- Elsewhere a final line break does start a new, empty line, because the caret can go there: in the
  line count, the line numbers and Go to line.
