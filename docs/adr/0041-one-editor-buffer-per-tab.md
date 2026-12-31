# ADR-0041: Each tab keeps its own editor buffer

Status: accepted
Date: 2026-07-11
Issue: #94, #143, #258
Governs: crates/iced/src/main.rs, crates/iced/src/buffers.rs

## Context

The shell had one editor buffer and filled it with the active tab's text at every switch. Caret and
view then started at the top again, in every tab, every time. One way out was to remember the caret
for each tab and set it again after filling the buffer. But the scroll position lives inside the
buffer, so only keeping the buffer brings that back.

## Decision

The shell keeps one buffer per open tab, under the tab's id, and shows the active one.

## Consequences

- Switching tabs changes no buffer. Caret, selection and view are as the user left them, even when
  closing a tab brings another one forward.
- The buffers have to match the open tabs. After each message that reaches the core the shell
  removes those of closed tabs and creates missing ones. When nothing was opened or closed it finds
  that out by comparing the ids, and does no more.
- A buffer is filled again only when the core replaced that tab's text. The core says so with an
  effect that names the tab, because a reload can finish after the user has moved to another one
  (#143, #258). The shell could instead compare the number that a document keeps of its last load.
  The effect was taken because a change that the core makes to a text already reaches the shell as
  one (`ApplyEdit`, ADR-0004), and the buffers stay stored under the tab's id alone.
- What was on screen in a tab last stays laid out in memory, about 24 KB per line. How much that can be: ADR-0314.
