# ADR-0007: Questions are asked in the window, not in native dialogs

Status: accepted
Date: 2026-07-05
Issue: #31, #69
Governs: crates/iced/src/main.rs, crates/iced/src/questions.rs, crates/iced/src/about.rs

## Context

The app has to ask before it closes an unsaved tab, quits, opens a very large file or overwrites a
file that changed on disk. The other way was a native message dialog. But the portal that shows the
file pickers on Linux (ADR-0008) has no message dialog. rfd starts the separate program zenity for
one, and where that is missing it answers "Cancel" without showing anything.

## Decision

Every question is a card in the window, under the tabs, with a button for each answer. The About
panel is drawn in the window too.

## Consequences

- Questions look and work the same on every system and need no other program.
- A test answers a question by sending the same message as the button, without a window.
- The rest of the window stays usable while a question is open, so things can change under it. An
  answer therefore names the document or file it is for, not the active tab, and leaves a question
  about another one open.
- If a file changed on disk and the user also tries to save it, only the question about overwriting
  is shown. It can be about another tab than the active one (#218).
- When the app fails to start or crashes there is no window to ask in. ADR-0075 covers that.
