# ADR-0025: Undo puts the caret at the change

Status: accepted
Date: 2026-07-11
Issue: #94
Governs: crates/core/src/app.rs

## Context

After an undo or a redo the caret jumped to the top of the document, and the view with it. In a long
file the user then had to look for what had just changed. The issue named two ways out. The shell
could remember the caret and put it back, or the core could say where the change was, since it knows
that place exactly.

## Decision

Undo and redo end by moving the caret to the end of the text they changed, and scroll there if it is
not visible. They use the same effect that shows a search result.

## Consequences

- The user always sees what an undo or redo did, also when it happened far from where they were
  working.
- The caret does not stay where it was before the undo.
- The place comes from the core, so it is tested without a window.
