# ADR-0023: Undo stores the changed span, not snapshots

Status: accepted
Date: 2026-07-04
Issue: #30
Governs: crates/core/src/history.rs

## Context

Undo has to bring back any earlier state of a text that may be many megabytes long. Keeping the
whole text for every step would multiply it by the number of steps.

## Decision

A step stores one place in the text, what was there before, and what is there now. The editor
reports its whole text after each change (ADR-0028), and the core compares it with the text it had
to find that one span. Undo puts the old piece back, and redo the new one.

## Consequences

- A step costs as much memory as the piece that changed. Pasting a million lines is one step that
  holds those lines once.
- Every change is one span, including one made in many places at once. Replace All therefore stores
  everything from the first changed character to the last.
- The history belongs to the core and not to the editor widget, so undo is tested without a window
  (ADR-0004).
- Comparing the two texts runs over the whole document on every keystroke. ADR-0125 says how that
  stays fast.
