# ADR-0026: Core rewrites are spliced into the editor's existing buffer

Status: accepted
Date: 2026-10-10
Issue: #137
Governs: crates/iced/src/main.rs, crates/core/src/app.rs

## Context

Undo, redo, replace and the text operations change the text in the core, while the editor widget
holds its own copy. The shell used to build a new copy from the whole text each time. The widget
then shaped every line again, about 1.1 seconds for one Ctrl+Z at 20,000 lines and about 11 seconds
at 200,000, and the view jumped to the top.

## Decision

The core tells the shell exactly what it changed, and the shell makes that one change in the
editor's existing copy. Then it puts the caret and the selection back where they were in the
surrounding text. The copy is rebuilt only when the whole text is replaced: when a file is loaded,
reloaded or reopened.

## Consequences

- Only the touched lines are shaped again. 200 undo and redo steps at 10,000 lines went from 218 to
  about 1.3 seconds in a debug build.
- The view stays where it is, unless the command itself shows its result, as undo does (ADR-0025).
- The two texts could drift apart if a change were described wrongly. A property test compares them
  after every step of random editing.
- The one change reaches from the first difference to the last, so it does not tell where a caret
  inside it belongs. The core therefore says each time where the caret and the selection go, as after
  an undo (ADR-0025).
- After a text operation on the whole text, the caret keeps its line number, and not the text beside
  it. The maintainer decided that for sorting, reversing and removing lines (#344). The other
  operations keep all lines, so with them both are the same.
- A selection made by double or triple click is put back from its first to its last character. The
  caret is then at its end, and no longer at the clicked point.
- Text holding a `\r` needs its positions from the editor's own lines (ADR-0027).
