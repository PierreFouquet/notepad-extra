# ADR-0162: Drawing only reads values that were worked out beforehand

Status: accepted
Date: 2026-10-10
Issue: #126
Governs: crates/iced/src/main.rs, crates/iced/src/tab_bar.rs, crates/iced/src/toolbar.rs, crates/iced/src/status_bar.rs, crates/iced/src/outside_changes.rs, crates/iced/src/buffers.rs, crates/iced/src/theme.rs

## Context

iced asks the shell for the whole interface again after every message: each key press, each scroll
step, and each movement of the pointer over the editor. The shell used to work out the status bar
and the matching bracket each time. For an opening bracket without a partner that means reading the
rest of the document, so just moving the mouse read a large file over and over.

Another way to save work is iced's `lazy` widget, which skips parts that have not changed. It would
save little here and makes dropdown menus harder.

## Decision

What the interface shows is worked out when it changes, and `view` only reads it. The status bar and
the brackets are worked out once after each message that can move the caret or change a document.
The messages that can do neither (pointer movement, resizing, scrolling) leave them alone.

The same goes for smaller things. Each of the two themes is built once. The list of watched files is
built again only when a tab's file changes. The names of the tabs and which of them fit are worked
out once for each `view`, not once for each part that needs them.

## Consequences

- Moving the mouse and scrolling no longer read the document for these values. One step of the mouse
  wheel alone is up to five messages.
- The stored values can become stale if something changes the caret or a document outside `update`.
  A new path like that has to refresh them. Tests check both that they follow each kind of change
  and that the excluded messages leave them alone.
- Until ADR-0289, an opening bracket without a partner still cost one pass over the rest of the document
  for each message, 11 ms for 12 MB. Now the document knows these brackets, and nothing is searched.
