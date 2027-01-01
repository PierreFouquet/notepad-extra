# ADR-0166: An error replaces the status row until it is dismissed or the user types

Status: superseded by ADR-0346
Date: 2026-07-11
Issue: #97
Governs: crates/iced/src/main.rs, crates/iced/src/status_bar.rs

## Context

An error from reading or saving is shown in place of the status row. It used to stay until some
later action succeeded, and hid the caret position and the counts all that time. #97 suggested a way
to dismiss it, or clearing it at the next edit.

## Decision

Both. The error has a `×`, and it goes away when the user types, deletes or pastes in the text. It
also goes away when another file is opened or saved without a problem, which can hide an error too
early (#240). Moving the caret does not clear it, and neither do Undo and the text operations.

## Consequences

- The status row comes back quickly, and an error is not lost by moving around.
- If you go on typing without looking down, you can miss the error.
