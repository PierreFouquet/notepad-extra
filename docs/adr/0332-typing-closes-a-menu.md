# ADR-0332: Typing closes the right-click menu and the list of tabs

Status: accepted
Date: 2027-01-01
Issue: #312
Governs: crates/iced/src/keyboard.rs, crates/iced/src/main.rs

## Context

ADR-0226 lets one widget around the window give out the keyboard. While a menu or a list is open, it
holds every key back from the text, so what is typed is lost without a sign. It did so until #312 was
decided. The other way to keep a letter from going astray is to leave the menu open and drop the letter,
as today.

## Decision

Everything in ADR-0226 holds, except for the right-click menu and the list of tabs. A key that is not
only Shift, Ctrl, Alt or Cmd, and is no shortcut and not Escape, closes them and then goes to whoever has
the keyboard. A word from an input method does the same. The list of a dropdown still holds the keys back.

## Consequences

- A letter typed with a menu open replaces the selected text, as it would without the menu. Undo brings
  the text back.
- A new menu of our own has to close in the same way.
- What ADR-0226 says for whoever changes the app still holds.
