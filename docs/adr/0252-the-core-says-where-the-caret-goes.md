# ADR-0252: A change by the core is made in the editor's copy, and the core says where the caret goes

Status: accepted
Date: 2026-12-26
Issue: #137, #281, #331, #344
Governs: crates/iced/src/buffers.rs, crates/core/src/app.rs, crates/core/src/app/find_bar.rs, crates/core/src/app/text_operations.rs, crates/core/src/find.rs, crates/core/src/textops.rs

## Context

Undo, redo, replace and the text operations change the text in the core, while the editor widget
holds its own copy. To build a new copy from the whole text each time took about 11 seconds for one
Ctrl+Z at 200,000 lines, and the view jumped to the top. So the core tells the shell exactly what it
changed, and the shell makes that one change in the existing copy. Until now, the shell then put the
caret and the selection back where they were in the surrounding text (ADR-0026).

But that one change reaches from the first difference to the last. If something changes above and
below the caret, the caret is inside it, and nothing tells the shell where it belongs. After `All`,
everything between the first and the last match was selected (#281), or a selection made with a
double-click was lost (#331). After a text operation, the caret and the view went to the last
change (#344). Only the core knows the single matches and lines.

Not taken: after sorting, reversing or removing lines, the caret goes along with its text. A user
would see at once where their line is now. When only lines above it are removed, they could go on
at the same word. But after sorting a long file the view would jump to another place, and if the
line itself is removed, there is no text to go along with.

## Decision

The core tells the shell exactly what it changed, and the shell makes that one change in the
editor's existing copy. The copy is rebuilt only when the whole text is replaced: when a file is
loaded, reloaded or reopened.

After every change of its own, the core also says where the caret and the selection go:

- After undo and redo, the caret goes to the end of the change (ADR-0025).
- After `Replace`, the next match is selected, or the new text if there is none.
- After `All`, the caret and the selection are at the same text as before. If only a match, or a part
  of one, was selected, nothing is selected any more.
- After a text operation on a selection, the changed text is selected.
- After a text operation without a selection, the caret stays in the line with the same number, at
  the same place in that line. For sorting, reversing and removing lines, the maintainer said yes to
  the line number on 2026-12-26 (#344).

## Consequences

- Only the touched lines are shaped again. 200 undo and redo steps at 10,000 lines went from 218 to
  about 1.3 seconds in a debug build.
- If the caret is on screen, the view stays where it is, unless the command itself shows its result,
  as undo does.
- After an operation on the whole text, the core looks for the caret's line from the top. That takes up
  to 10 ms at 200,000 lines, or 30 ms if the lines end in `\r`.
- After sorting or reversing lines, the caret can be beside other text. When lines above it are
  removed, it is beside text that was further down.
- The place of the caret is tested without a window.
- A new command that changes the text has to say where the caret goes. Otherwise it stays at the end
  of the change. A property test asks for it.
- The two texts could drift apart if a change were described wrongly. A property test compares them
  after every step of random editing.
- After a double or triple click and `All`, the caret is at the end of what is selected, and no
  longer at the clicked point.
- Text holding a `\r` needs its positions from the editor's own lines (ADR-0027).
- If users look for their line after a sort, only the rule for the text operations has to change.
