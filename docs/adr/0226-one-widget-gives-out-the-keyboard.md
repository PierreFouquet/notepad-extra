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
no message, and after a click on a button nobody knows any more which field of the find bar had the
keyboard.

## Decision

A widget around the whole window gives out the keyboard. Only a click or Escape can take it away. If
nothing has it after one of these, whoever had it before gets it back. So a click on a button, on the
scrollbar or on an empty spot leaves the keyboard where it was, and only a click into the text or a
field moves it. Giving it to the text after every click would be simpler to explain. But while you
search, the match is selected, and the next letter would replace it.

`Shell::view` tells this widget which document is shown and whether the find bar is open. When one of
these changes, the widget looks again. Another document always gets the keyboard, even from a field of
the find bar. When the bar is closed, the text gets it.

It also tells the widget whether a menu or the About panel is open. The widget sees for itself when the
list of a dropdown is open. Nobody loses the keyboard then, but what is typed is held back:

- While a menu or a list is open, it does not reach the text. Otherwise a letter meant for the list
  could replace the selected text. A field of the find bar still gets it, so that typing works right
  after Ctrl+F.
- While the About panel is open, it reaches nothing.

Everything that comes and goes, such as a question, the find bar, a menu or a panel, has a fixed place
in the tree of widgets, even while it is not shown. iced finds the state of a widget by its place. If
the place moves, the editor forgets that it has the keyboard, how far the text is scrolled sideways,
and what the highlighter has worked out.

## Consequences

- A new button, shortcut, question or dropdown needs nothing for this. A new menu goes into `menus` in
  `Shell::view`. A new panel that covers the text has to be named in `keyboard::Screen`.
- A new text field needs an id. Without one the widget thinks that nothing has the keyboard, and the
  text takes it away right after the click into the field.
- What has the keyboard is known in one place, before any other widget sees a key.
- The caret stays where it is and blinks while a menu is open. So you see where `Paste` will put the
  text, but also a caret that takes no letters.
- A click or Escape costs up to three walks through the widgets on screen, a change of what is shown up
  to two, and a key while a menu or a list is open one. Any other key costs none.
