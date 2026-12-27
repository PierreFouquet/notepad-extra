# ADR-0226: One widget around the window gives out the keyboard

Status: accepted
Date: 2026-12-25
Issue: #221
Governs: crates/iced/src/keyboard.rs, crates/iced/src/main.rs

## Context

In iced, the editor or a text field has the keyboard only after a click into it, or after the app has
asked for it. It loses it with every click beside it and with Escape. So what people typed was lost at
the start, after every click on a button, and after closing a panel.

The app could ask for the keyboard in each message that should give it to the text. That is a dozen
places, the next one is easily forgotten, and a click on an empty spot sends no message at all.

## Decision

The text has the keyboard, from the start on, unless the user is in a field of the find bar. A field
gets it with a click into it or with a command such as Ctrl+F. It keeps it until the user clicks in the
text, closes the bar or goes to another document.

A click on anything else, such as a button or the scrollbar, leaves the keyboard where it was. Giving it
to the text after every click would be simpler. But while you search, the match is selected, and the
next letter would replace it.

While the right-click menu, the list of tabs or the list of a dropdown is open, the text gets no keys,
because a letter meant for the list could replace the selected text. A field of the find bar still gets
them, so typing works right after Ctrl+F. While the About panel is open, neither gets any.

One widget around the whole window sees to all this. `Shell::view` tells it what is on the screen. It
looks who has the keyboard after a click, after Escape, and when something else is on the screen.

Everything that comes and goes, such as a question, the find bar or a menu, has a fixed place in the
tree of widgets, even while it is not shown. iced finds the state of a widget by its place. If the place
moves, the editor forgets that it has the keyboard, how far the text is scrolled sideways, and what the
highlighter has worked out.

## Consequences

What a user can notice:

- What is typed while a menu or a list is open is lost without a sign. That goes for every key the text
  would take, also Ctrl+C, the arrow keys and Backspace. The shortcuts of the window, such as Ctrl+Z,
  still work. #312 asks whether typing should close the menu instead. If so, only this part of the
  decision changes.
- The caret goes on blinking while a menu is open. It shows where `Paste` will put the text, but it takes
  no letters. With an input method, an unfinished word appears there and is gone once it is finished.
- A right-click in the text does not take the keyboard from a field. After `Paste` in the menu, the next
  letter still goes into the field.
- A file that takes long to read takes the keyboard when it arrives, even in the middle of a word that
  is being typed into the find field.

For whoever changes the app:

- A new button, shortcut, question or dropdown needs nothing for this. A new menu goes into `menu` in
  `Shell::view` and is `lifted` above the window, or typing would reach the text. A new panel that
  covers the text has to be named in `keyboard::Screen`.
- A new text field needs an id. Without one the widget thinks that nothing has the keyboard, and right
  after the click into the field, whoever had it before gets it back.
- The text does not hear of touches (#351), so after a tap on a field both would have the keyboard. The
  widget takes it from the second one that it finds (#544). So a new field has to come before the text in the
  tree of widgets.
- A tooltip would count as an open list, because iced draws both in the same way. Nothing typed would
  reach the text while it is shown, so a tooltip needs a way around this.
- Any event costs one walk through the widgets on screen, to look for an open list (ADR-0237). A click,
  Escape or a request from the shell costs up to three more, a change of what is shown up to two, and a
  key one, if it is pressed with Ctrl or Alt or while a menu or a list is open.
