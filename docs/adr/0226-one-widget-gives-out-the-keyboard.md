# ADR-0226: One widget around the window gives out the keyboard

Status: proposed
Date: 2026-12-25
Issue: #221
Governs: crates/iced/src/main.rs

## Context

In iced, a text field or the editor has the keyboard only after a click into it or after the app asks
for it. It loses it with every click beside it and with Escape. So the text was without the keyboard
most of the time, and what people typed was lost.

The app could ask for it after each message that should give it to the text. That is a dozen places,
the next button is easily forgotten, and a click on an empty spot sends no message at all. Or the
shell could note what has the keyboard and tell the widgets. But iced's text field does not say when
it is clicked, so the note would sometimes be wrong.

## Decision

A widget around the whole window looks at each event. If nothing has the keyboard, it gives it to
the text. After a click on a button of the find bar, it gives it back to the field that had it. While
the About panel, a menu or the list of a dropdown is open, nothing has it.

The shell tells the widget when something covers the text. It also asks for the keyboard when
another document comes to the front, because then the text gets it even from a field of the find bar.

Everything that comes and goes, such as a question or the find bar, has a fixed place in the tree of
widgets, also while it is not shown. iced finds the state of a widget by its place. If the place
moved, the text or a search field would forget that it has the keyboard.

## Consequences

- A new button, question or shortcut needs nothing for this. A new menu over the text has to be named
  in `Shell::view`.
- What has the keyboard is known in one place, before any other widget sees the key.
- Each event goes through the widgets on screen up to three times more. The text itself is not looked
  at.
