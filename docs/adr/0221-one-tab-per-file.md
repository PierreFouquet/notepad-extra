# ADR-0221: Opening a file that is already open goes to its tab

Status: accepted
Date: 2026-12-26
Issue: #209, #422, #517
Governs: crates/core/src/app.rs, crates/core/src/app/saving.rs, crates/core/src/app/opening.rs, crates/iced/src/main.rs, crates/iced/src/opening.rs

## Context

Opening a file twice gave two tabs that knew nothing of each other. Only the first was told when the
file changed on the disk. Saving the second one wrote its older text over what the first one had just
saved, without a question.

## Decision

Opening a file that is already open goes to its tab, as Notepad++ does. `Save As` onto a file that
another tab has is refused for the same reason: nothing is written, and the app goes to that tab and
says why. A tab that is being saved has the file that it is saved to. If two tabs still end up with one file, both are told about changes.

## Consequences

- This holds for the file picker, for files dropped on the window and for files named together on the
  command line. A second start opens a second window, which knows nothing of the first.
- Going to the tab changes nothing in it (ADR-0043). Its text, unsaved edits and undo steps stay. The
  watch does not see every change, so the app looks at the file again at that moment. If it has
  changed on the disk, the announcement in the tab says so.
- The decision does not say what "a file that is already open" means for a file with several paths. We
  read it as the file itself and not its name. So the file is also found by another path: through a
  link to it or to its folder, with `..`, or with other capital letters on Windows and macOS. The tab
  keeps the path and the name it has. Opening `CLAUDE.md`, a link to `AGENTS.md`, goes to the tab
  `AGENTS.md` (as an example).
- For this the app reads the file first and then asks the system for the real paths, but only of tabs
  whose file has the same time and size, or is known to have changed. For a changed file the app does
  not keep up with the time and size, because it can be a log that grows all the time (#309). So opening
  many files stays fast. Two different files never count as one, not even a file and its copy.
- The window waits while the app asks for the real paths. That can take long if the file is on a
  network drive that no longer answers (#424).
- A yes to the file picker's question about replacing the file is not enough to replace a file that is
  open. Whoever wants that closes the other tab first.
- Two tabs can still have one file: if the file has hard links, if it is opened by another path after
  another program has changed it, or after a `Save As` that failed.
- What one of two such tabs saves is a change from outside for the other. `Save` there asks before it
  overwrites the file (ADR-0271). If the two have different paths, the app does not know that they are one
  file. The watch or the look before the save notices the change all the same, but not if both tabs save at
  the same moment (#465).
