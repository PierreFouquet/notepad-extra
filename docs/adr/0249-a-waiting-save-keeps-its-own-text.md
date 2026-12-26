# ADR-0249: A waiting save writes the text of its own moment, and no save is cut off

Status: proposed
Date: 2026-12-26
Issue: #353
Governs: crates/core/src/app.rs

## Context

Only one save of a file runs at a time (#353), so a save can have to wait for the one before it. Its
turn may come seconds later, and until then the user can type, undo, load the file again, or send the
tab to another file. So it has to be clear which text the waiting save writes: the one the tab had when
the user pressed `Save`, or the one it has when the turn comes. The settings take the newest state
(ADR-0052).

The user can also close the tab or the app while a save is running or waiting.

## Decision

A waiting save writes the text, the line ending and the encoding that the tab had when the user saved.
It keeps its own copy of the text until its turn. A newer save of the same tab to the same file takes its
place.

The app closes only when every save has ended, those that wait too. It never cuts one off, not after
`Discard all` either.

## Consequences

- The file gets what the user saved, and nothing that was typed afterwards and never saved.
- Nothing has to be asked or worked out when the turn comes. The save goes on even if the tab has been
  closed, loaded again or saved under another name.
- With the newest text, no copy would be needed. But a half-typed sentence could get into the file, and
  after `Reload`, `Save As` or `Don’t Save` the text to be saved would be gone. We built it that way
  first. Every such case needed a rule of its own, and one of them closed the app and lost a text.
- Each tab and file has at most one waiting save, and so at most one more copy of the text. While a file
  of 12 MB is being written and another save of it waits, there are up to five copies, about 60 MB: the
  tab's, the one saved before, two for the running save, and the waiting one.
- Settings are different. Nobody presses `Save` for them, so only the newest state matters.
- If a drive never answers, the app does not close by itself. #452 is about saying so and offering a way
  out. If leaving without the save becomes possible there, it needs a new decision.
