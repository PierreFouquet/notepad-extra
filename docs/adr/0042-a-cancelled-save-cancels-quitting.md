# ADR-0042: A cancelled save cancels quitting

Status: accepted
Date: 2026-07-11
Issue: #69
Governs: crates/core/src/app.rs, crates/core/src/app/closing.rs, crates/core/src/app/saving.rs, crates/core/src/app/opening.rs

## Context

When the user quits with unsaved work, they can choose to save everything first. That can be many
saves, and each can end without a file: a new document asks for a name and the user cancels, or the
disk is full. The app then has to either quit without that document or stay.

## Decision

The app quits only after every one of those saves has succeeded. If one is cancelled or fails, the
whole quit is called off and all tabs stay open. The same holds for closing a single tab: if its
save does not succeed, it stays open.

## Consequences

- A document whose save fails or is cancelled is never lost.
- Documents that were already written stay saved. Quitting again asks only about the rest.
- After a cancelled save, a later save that succeeds does not suddenly close the tab or the app.
- A tab that is closed in the meantime needs no saving any more, so it does not call quitting off (#313).
- Opening a file does call it off, so that the app stays open with that file (#516).
