# ADR-0274: A saved text whose tab is gone comes back as an unsaved tab

Status: accepted
Date: 2026-12-27
Issue: #211
Governs: crates/core/src/app.rs, crates/core/src/app/saving.rs, crates/iced/src/main.rs, crates/iced/src/saving.rs

## Context

A save goes on after its tab was closed with `Don’t Save` (ADR-0249). If it did not work then, the text that the
user had saved was in no file and in no tab. The app said only that the save had failed. Any failed save could
do that, for example on a full disk. Since the app looks at the file first (ADR-0271), a change by another
program can do it too.

The app could also write the text over what the other program has written, ask about a file that has no tab,
or write the text to a file next to the old one. The first loses the other text. The others need something new
on the screen, or leave files in the user's folders that nobody has asked for.

## Decision

If a save does not work, and its tab was closed since, the text comes back as a new unsaved tab without a file.
The same goes for a tab whose file was loaded again since. Nothing comes back if the tab has meanwhile gone to
another file with this text or a newer one, or if a save of one is still on its way.

## Consequences

- The new tab is `Untitled`. If it had the old file, the app would have to remember for it what the user knows of
  that file. Without one, `Save` shows the system's dialog, and that asks before it replaces what is there.
- It has the encoding and the line ending of the save. It does not have the language: a `.rs` file comes back
  as Plain Text until it is saved under a name.
- It comes after the other tabs and is not selected, so that nothing is typed into it by accident. The app
  does not quit then. If it is just asking about that, the question counts the new tab too.
- An empty text does not come back.
- The app looks only at whether the tab is still open and was not loaded again. In an open tab, the user can
  have undone the saved text and typed something else. Then it does not come back.
- If the user has loaded the file again and saved after that, the later save counts as the newer text, although
  the older text is not in it. If the older save does not work then, its text is gone. If both go to the same file
  and another program has changed that, no message says so.
- The text can also come back although a file has it: if the tab had saved it, and only `Save As` to a new file did
  not work. One tab too many does less harm than one text too few.
- If two saves of a closed tab to different files both fail, the newer text comes back. The older one comes back
  too if its save ends last.
- If the thread that writes cannot be started or breaks off, the text is gone, because the app has no other copy.
