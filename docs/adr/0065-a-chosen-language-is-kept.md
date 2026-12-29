# ADR-0065: A language chosen by hand survives loading and saving

Status: accepted
Date: 2026-07-07
Issue: #32
Governs: crates/core/src/document.rs, crates/core/src/app.rs, crates/core/src/app/saving.rs, crates/core/src/app/opening.rs, crates/core/src/app/language_and_encoding.rs

## Context

The language of a tab is told from its file name (ADR-0064), and for some settings of SSH from the folder
too (ADR-0288). The user can choose another one. Saving under a new name looks at the file name again. Reloading a file, or reopening it in another
encoding, puts a new text in the tab. None of these should undo the choice.

## Decision

The recognised language and the chosen one are kept apart, and the chosen one wins. A save updates
only the recognised one. Reloading and reopening change neither. The choice belongs to the tab and
lasts as long as the tab.

## Consequences

- Saving a file as `notes.md` does not switch a tab that was set to Python.
- Choosing automatic detection again shows the language of the current file name, because it was
  kept up to date.
- The choice is not stored. The next time the file is opened, its language is recognised from its
  name again.
- A file that opens in an untouched Untitled tab is the exception: a language chosen there is dropped
  (ADR-0132).
