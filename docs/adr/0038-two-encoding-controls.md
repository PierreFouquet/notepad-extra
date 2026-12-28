# ADR-0038: Changing the encoding and reopening are separate controls

Status: accepted
Date: 2026-07-13
Issue: #50, #103
Governs: crates/iced/src/main.rs, crates/iced/src/status_bar.rs, crates/core/src/app.rs, crates/core/src/app/language_and_encoding.rs, crates/core/src/app/opening.rs

## Context

A user who picks another encoding can mean two things. Either the file was read wrongly and should
be read again, or it is fine and should be written in another encoding from now on. The app needs
both, and they do opposite things to the text and the file.

## Decision

The status bar has two dropdowns. The first shows the encoding of the active tab. Choosing another
one there converts: the file is written in it at the next save, and is not read again. The second,
"Reopen as…", reads the file from disk again in the chosen encoding.

## Consequences

- Choosing an encoding never throws away the text, and reopening never changes the file. But
  reopening replaces unsaved changes, so it asks first.
- The first dropdown always shows a value, even for an encoding that was detected but is not in its
  list. The second is an action and never shows one.
- Each can refuse: a save that would lose characters (ADR-0036), and a reopening for which the bytes
  do not fit (ADR-0037).
- A tab without a file has nothing to read again, so "Reopen as…" does nothing there.
