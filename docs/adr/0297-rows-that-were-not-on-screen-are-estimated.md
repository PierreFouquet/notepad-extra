# ADR-0297: The rows of lines that were not on screen are estimated

Status: accepted
Date: 2026-12-31
Issue: #162, #461
Governs: vendor/cosmic-text, crates/iced/src/text_editor.rs

## Context

With wrapping on, the scrollbar has to know how many rows all lines take, and only a line that is laid out
tells. The others counted as one row. After a change to many lines, the text then seemed several times
shorter than it was (#461). Now that only the lines on screen are laid out (ADR-0296), that would be so
in every file from the start. Laying out all lines would be exact, but takes seconds in a large file.

## Decision

A line that is not laid out counts with an estimate: its length in bytes, times how wide the text that was
on screen last is for each byte, divided by the width of the view, and at least one row. The scrollbar, the
way to the caret, and a long scroll all use the same function for it, `Buffer::rows_of` in our copy of
cosmic-text.

## Consequences

- In 2,000 English paragraphs the estimate was 12,003 rows, and the truth 12,201. Counting one row each
  gave 2,047.
- If one half of a text is English and the other Japanese, it can be a third too high until you are there.
- The handle moves a little while lines come on screen for the first time, and after the width has changed.
- With wrapping on, the pass over all lines of ADR-0176 takes about 2 ms at 200,000 lines instead of 0.78 ms.
- The function is ours, and cosmic-text 0.19 has nothing like it. So it stays in the copy, as an exception to
  ADR-0263 like the tab width (ADR-0266).
