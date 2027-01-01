# ADR-0360: `Save As` writes nothing into a file that another tab has

Status: accepted
Date: 2027-01-01
Issue: #422, #517
Governs: crates/core/src/app/saving.rs, crates/core/src/app/opening.rs, crates/iced/src/saving.rs, crates/iced/src/opening.rs

## Context

Opening a file that is already open goes to its tab (ADR-0221), but `Save As` could still give a second
tab the same file. Then both tabs saved into it, and each one wrote over the text of the other. The
question of the system's file picker, whether to replace the file, does not say that it is open in the app.

## Decision

If the file picked in `Save As` is open in another tab, or another tab is being saved to it, nothing is
written. The app goes to that tab and says why. A close or quit that waited for the save is called off.

A tab that is being saved has the file that it is saved to, also for opening a file. The file it is leaving
is not its file any more.

Not taken:

- Writing the file and closing the other tab. That would lose the text and the undo steps of that tab.
- Asking once more whether to replace it. Both tabs would have one file after a yes, which is the bug.

## Consequences

- Whoever wants to replace the file closes the other tab first.
- The app asks the system for the real path of the picked file, so a link to it is found too, as in
  ADR-0221. The window waits for the answer.
- Two tabs can still have one file: if the file has hard links, if it is opened by another path after
  another program has changed it, or if it was opened again while a `Save As` that then failed was taking
  its tab elsewhere.
