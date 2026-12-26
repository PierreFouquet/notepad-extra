# ADR-0221: Opening a file that is already open goes to its tab

Status: accepted
Date: 2026-12-26
Issue: #209
Governs: crates/core/src/app.rs, crates/iced/src/main.rs

## Context

Opening a file twice gave two tabs that knew nothing of each other. Only the first was told when the
file changed on the disk. Saving the second one wrote its older text over what the first one had just
saved, without a question.

## Decision

Opening a file that is already open goes to its tab, as Notepad++ does. If two tabs still end up with
one file, both are told about changes.

## Consequences

- This holds for the file picker, for files dropped on the window and for the command line.
- Going to the tab changes nothing in it (ADR-0043). Its text, unsaved edits and undo steps stay, and
  the file is not read again. If the file has changed on the disk, the announcement in the tab says so.
- A file is recognised by its full path, so two different files never count as one. A file that is
  opened again by another path gets a second tab: through a link, through a folder written as `..`,
  or with other capital letters on Windows and macOS.
- Two tabs also have one file after `Save As` onto a file that is open in another tab.
- What one of two such tabs saves is a change from outside for the other. `Save` there asks before it
  overwrites the file (ADR-0130).
