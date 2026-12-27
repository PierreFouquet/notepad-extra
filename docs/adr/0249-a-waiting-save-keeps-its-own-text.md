# ADR-0249: A waiting save writes the text as it was when the user saved, and no save is cut off

Status: accepted
Date: 2026-12-26
Issue: #353
Governs: crates/core/src/app.rs

## Context

Only one save of a file runs at a time (#353), so a save can have to wait for the one before it. Its
turn may come seconds later, and until then the user can type, undo, load the file again, or send the
tab to another file. The accepted row of #353 says that "only the newest text is written". That can mean
two things: the text that the tab had when the user pressed `Save`, or the one it has when the turn
comes. The settings take the newest state (ADR-0052), because nobody presses `Save` for them.

The user can also close the tab or the app while a save is running or waiting. The app can then close at
once, as it did before, or wait until the save is done.

## Decision

A waiting save writes the text, the line ending and the encoding that the tab had when the user saved.
It keeps its own copy of the text until its turn. A newer save of the same tab to the same file takes its
place.

The app closes only when every save has ended, those that wait too. It never cuts one off, not after
`Discard all` either.

If a save does not work, or is held back because another program has changed the file (ADR-0271), its text
can be in no tab any more: the tab was closed with `Don’t Save`, or its file was loaded again, while the
save was running. Then the text comes back as a new unsaved tab without a file.

## Consequences

- The file gets what the user saved, and nothing that was typed afterwards and never saved.
- Nothing has to be asked or worked out when the turn comes. The save goes on even if the tab has been
  closed, loaded again or saved under another name. Only a change by another program stops it (ADR-0271).
- The other way, the text at the time of the turn, would need no copy. But a half-typed sentence could
  get into the file, and after `Reload`, `Save As` or `Don’t Save` the text to be saved would be gone.
  We built it that way first. Every such case needed a rule of its own, and one of them closed the app
  and lost a text.
- The tab that comes back is `Untitled`, with the encoding and the line ending of the save. If it had the old
  file, the app would have to remember for it what the user knows of that file. Without one, `Save` shows the
  system's dialog, and that asks before it replaces what another program has written there.
- It is put behind the other tabs and is not selected, so that nothing is typed into it by accident. The app
  does not quit then, and asks about the tab like about any other that is unsaved.
- A newer save of the same tab to the same file still takes the place of an older one. Only the newer text
  comes back. If the app cannot even start a save, for want of a thread, the text of that save is gone.
- As a rule a tab has at most one waiting save for each file, and so one more copy of the text. While a
  file of 12 MB is being written and another save of it waits, there are up to five copies, about 60 MB:
  the tab's, the one saved before, two for the running save, and the waiting one.
- No save leaves a file empty or cut off because the app was closed. When the app still closed at once
  after `Discard all`, that could happen.
- The price: if a drive never answers during a save, the app can no longer be closed from inside, not
  even with `Discard all`. It has to be ended from outside. #452 is about saying what the app waits for,
  and offering a way out. Leaving without the save would need a new decision.
