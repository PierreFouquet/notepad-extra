# ADR-0047: Files on the command line load in order, before the window shows

Status: accepted
Date: 2026-07-11
Issue: #92
Governs: crates/iced/src/main.rs, crates/iced/src/opening.rs

## Context

The desktop entry and the man page promise that `notepad-extra a.txt b.txt` opens both files.
Everywhere else the app reads files in the background, except after a yes to the question about a
very large one (ADR-0048). At the start, one background read per file would put the tabs in the order
in which the reads happen to finish.

## Decision

The files are read one after the other, in the order given, before the window opens. Each goes the
same way as a file that is dropped on the window.

## Consequences

- The tabs are in the order of the arguments, and the last file is the active one.
- The window appears only when all files have been read.
- A file that cannot be read opens no tab, and the error is shown. The next file that can be read
  removes it again (#240). A very large one asks first (ADR-0048).
- Finder on macOS does not hand over files as arguments but as system events. The app does not
  handle those yet, so there it works only from a terminal, for example with `open --args`.
