# ADR-0176: With wrapping on, the scrollbar counts the rows again each time

Status: accepted
Date: 2026-10-10
Issue: #126
Governs: crates/iced/src/text_editor.rs

## Context

The vertical scrollbar needs the height of the whole text and the height of what lies above the
window. With word wrapping, a line takes one row or several, and cosmic-text keeps no total. The
widget used to go through all lines twice, on every frame and every event. While the app is idle,
the blinking caret alone causes two frames a second.

## Decision

Without wrapping, every line is one row, so both heights follow from the number of lines and nothing
is counted. With wrapping, one pass over all lines gives both, each time they are needed. The total
is not kept for the next time.

## Consequences

- With wrapping on, each frame costs time in proportion to the number of lines: 0.78 ms at 200,000
  lines, and about 2 ms since the rows are estimated (ADR-0297).
- A kept total could be wrong without anybody noticing. Edits change the rows inside cosmic-text,
  and nothing tells the widget about it.
- If cosmic-text ever keeps a total itself, or reports such changes, the pass can go.
