# ADR-0042: A cancelled save cancels quitting

Status: accepted
Date: 2026-07-11
Issue: #69
Governs: crates/core/src/app.rs

## Context

Someone who quits with unsaved work can choose to save everything first. That can be many saves, and
each can end without a file: a new document asks for a name and the user cancels, or the disk is
full. The app then has to either quit without that document or stay.

## Decision

The app quits only after every one of those saves has succeeded. If one is cancelled or fails, the
whole quit is called off and all tabs stay open. The same holds for closing a single tab: if its
save does not succeed, it stays open.

## Consequences

- Choosing to save everything never loses a document.
- Documents that were already written stay saved. Quitting again asks only about the rest.
- After a cancelled save, neither a tab nor the app closes by itself when some later save succeeds.
