# ADR-0018: A document owns its text; only its methods change it

Status: accepted
Date: 2026-10-10
Issue: #126
Governs: crates/core/src/document.rs

## Context

Several values depend on a document's text: the counts in the status bar, the position of every
line, and whether the text is unsaved. Until #126 the text was a public field, and all of these were
worked out again each time the interface was built. Keeping them ready instead (ADR-0122) is only
safe if no code can change the text and forget them.

## Decision

The text of a `Document` is private. Everyone reads it through `content()`. It changes only through
the document's own methods for loading, editing, undo and redo, and each of them updates everything
that depends on the text. The undo history is private for the same reason: taking a step from it
without applying the step would leave the two out of step.

## Consequences

- The counts, the line positions and the unsaved mark cannot drift from the text, because there is
  no way to change one without the others.
- A new way to change text becomes a method of `Document`, even if a public field would be more
  convenient.
- A test compares the kept values with a fresh count after every kind of change.
