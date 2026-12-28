# ADR-0237: The widget around the window carries out the shortcuts

Status: accepted
Date: 2026-12-26
Issue: #224
Governs: crates/iced/src/keyboard.rs, crates/iced/src/shortcuts.rs, crates/iced/src/main.rs

## Context

One listener for the whole window carries out every shortcut, whoever has the keyboard (ADR-0160). It
hears of the key presses in a report that iced sends to the app. The report does not say who has the
keyboard, so Ctrl+Z in the search field changed the document. It also comes later than what the widgets
send. A letter typed right after Ctrl+Z could overtake it when the app was busy, and the undo took back
the letter.

Two other ways were built and not taken. We tried each five times: paste 20,000 lines by mistake, press
Ctrl+Z and then another key, 0.2 seconds apart, without waiting for the app.

- On Ctrl+Z, the shell asks iced who has the keyboard. The answer comes later still. Ctrl+S overtook
  it every time and saved the file with the pasted lines.
- The widget sends only Undo and Redo in a field, and the report does the rest. Ctrl+S was never too
  early, but the letter was: every time it was taken back, and the pasted lines stayed. It is also more
  code, with two places for Undo.

With the decision below, neither happened.

## Decision

The widget around the whole window (ADR-0226) carries out all shortcuts. It gets each key press before
the widgets inside it, in the order in which the keys were pressed, and it can look who has the
keyboard. It asks the one table what the key means there and sends that message. The app takes no keys
from iced's report any more.

This replaces the first sentence of the decision in ADR-0160, which gives the shortcuts to a listener.
There is still one place for them and one table.

With the caret in a field of the find bar, Undo and Redo are for that field. Each field keeps its steps
in the same `History` as a document. So one step is what it is in the text (ADR-0024), and there are at
most 500 (ADR-0124). The shell keeps them and not the core, because the text of the line field is in the
shell too.

There is one exception: Ctrl+Z right after `Replace` or `All` takes the replacement back. How long that
lasts, and what Redo does then, is in the [spec](../specs/find-and-replace.md#replacing). The shell
remembers which undo steps of the document these replacements are. One common order for the steps of the
fields and the replacements would take more code, because each field undoes only its own steps, and
because a change in the text or another tab would have to be taken out of that order.

## Consequences

- The `Undo` and `Redo` buttons always change the document.
- Whatever changes a field while the bar is open has to go through its history. A step that does not
  fit the field must not end the app.
- A new text field that should have its own Undo has to be in `FindField`. Otherwise Ctrl+Z changes the
  document while the caret is in it.
- While the app is busy, iced hands over several events at once, and the widgets still show the window from
  before the first one. So a key after a shortcut, a click or the mouse wheel, and a click after any of them,
  wait in this widget until the window is made anew (#432). What comes after them waits too, so the order
  stays. Only a frame does not wait, or an input method would be switched off for a moment. Ctrl+C and Ctrl+X
  take what is selected at once and not with a message, so they wait for every message before them.
- The second click of a double-click does not wait for the first. It is for what the user saw, and not for
  what has come to that place. iced itself says what a double-click is, so the widgets see the same ones.
  After a choice in an open list or menu it does wait, and is for what was behind that.
- A click counts where the pointer was when it was made. iced only says where it is after all events, so this
  widget follows it.
- iced gives an open list or menu all events that have arrived before it gives the window the first one. So
  this widget keeps them back from it, and gives it each event itself when its turn comes. Otherwise a letter
  typed right before a click on `Select All` would take the place of the whole text.
- What the window itself reports comes through this widget too: a dropped file, a new size, the request to
  close. From a subscription it overtook the keys that waited, and the window closed without asking about
  them. Only the message that repaints the window after the mouse wheel still comes from there (ADR-0072).
- What is done in the background still does not keep to the order. It is ready whenever it is ready: a letter
  typed at the moment when a file has been read goes into its new tab.
  So this widget itself reads the clipboard for `Paste` in the right-click menu (#525).
- A key after a letter does not wait. Nor does one after zooming, `F3`, or Undo and Redo in the text: they
  leave the keyboard where it is, and while the key is held they come faster than a long text can be
  drawn. A new shortcut of that kind belongs on their list in `keyboard.rs`.
- iced's text field goes on with a drag when a key has changed its text. After a double-click it looks for
  the word where it was, and panics if that is behind the end now. So after a key that sends a message, also
  one such as `F3`, this widget lets the field see the button let go (#530). It drops what the other widgets
  make of that, so nothing is clicked. A key that only moves the caret or copies sends none, and the drag goes
  on. iced 0.14.2 is still like this. In iced's code after that, not released yet, the field keeps no such
  number.
- A field may change during a drag only through a key or a click. If a message from the background changed it,
  the app would panic again at the next move of the pointer, so such a message would have to end the drag too.
  Today none does. `Paste` in the right-click menu pastes only into the text.
- If an open list or menu of iced kept key presses for itself, no shortcut would work while it is open.
  None does today, and a test presses one with a list open.
- Each event costs one walk through the widgets on screen, to look for an open list. That takes about half a
  microsecond and hardly grows with the text. A key press with Ctrl, Cmd or Alt costs one more.
