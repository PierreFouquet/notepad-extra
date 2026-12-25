# ADR-0226: One widget around the window gives out the keyboard

Status: proposed
Date: 2026-12-25
Issue: #221
Governs: crates/iced/src/keyboard.rs, crates/iced/src/main.rs

## Context

In iced, the editor or a text field has the keyboard only after a click into it, or after the app has
asked for it. It loses it with every click beside it and with Escape. So what people typed was lost at
the start, after every click on a button, and after closing a panel.

The app could ask for the keyboard in each message that should give it to the text. That is a dozen
places, and the next one is easily forgotten. It is not enough either: a click on an empty spot sends
no message, and after a click on a button of the find bar nobody knows any more which field had the
keyboard.

## Decision

A widget around the whole window gives out the keyboard. Only a click or Escape can take it away. If
nothing has it after one of these, the text gets it. After a click on a button of the find bar, the
field that had it gets it back.

`Shell::view` tells this widget which document is shown, whether the find bar is open, and whether
something covers the text. When one of these changes, the widget looks again. Another document always
gets the keyboard, even from a field of the find bar. While the About panel covers the text, nothing
has it.

Everything that comes and goes, such as a question, the find bar, a menu or a panel, has a fixed place
in the tree of widgets, even while it is not shown. iced finds the state of a widget by its place. If
the place moves, the editor forgets that it has the keyboard, how far the text is scrolled sideways,
and what the highlighter has worked out.

## Consequences

- A new button, shortcut or question needs nothing for this. A new panel that covers the text has to be
  named in `Shell::view`.
- What has the keyboard is known in one place, before any other widget sees a key.
- A click, Escape, and a change of what is shown each cost up to three walks through the widgets on
  screen. An ordinary key costs none.
