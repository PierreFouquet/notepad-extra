# ADR-0273: A question can be answered half a second after it is on the screen

Status: proposed
Date: 2026-12-27
Issue: #305
Governs: crates/iced/src/pause.rs, crates/iced/src/main.rs

## Context

Questions and messages with buttons all appear under the tabs, and often one takes the place of
another. So the second click of a double click could answer a question that nobody had read: a double
click on `Overwrite` also overwrote the next file. The app now ignores an answer that comes within
about half a second after a question or message with buttons appears. This is about where that is done,
and from when the time counts.

A question is on the screen later than it is in the state, because the window has to be drawn first.
With a large file, that takes seconds. iced does not say when a click was made. A click from that time
comes in when the window is there, and looks like a new one.

Two other ways were possible:

- The shell writes down when it asks something, for each kind of question. But it does not know when
  the question is on the screen, nor how old a click is.
- The widget around the window (ADR-0226) sees every click. But it would have to find out which question
  is under it, and it cannot see that one question went away and another came between two frames.

## Decision

Every question and every message with buttons is put into one widget, `pause`. No click or tap answers it
until it has been on the screen for half a second. A click counts only if the button went down after that.

The time runs from the second frame, because only then is it sure that the first one was drawn. It ends
with the frame after the one in which the half second was up. If the app was busy, that frame comes late,
and the clicks from before it arrive right after it.

The pause begins again when

- the words change: the next file, another kind of question, or a number;
- it is about another file with the same name, or about as many unsaved documents, but not the same ones;
- its answers get another place, for example because the question above it has come or gone. A question goes
  away by itself when a save ends (#338), and then the next one moves up to where its answers were;
- it went away and is back, for example after `Overwrite`, because the file has changed again (ADR-0271);
- something was above it at the pointer: an open list, a menu or a panel. For the user it appears when that
  is gone;
- the window comes to the front, because another window can have been above the question until then. The click
  that brings it to the front would otherwise answer a question that nobody had seen.

It does not begin again when the user types, selects another tab or changes the theme and the words stay
the same. Nor does it if the file changes once more while the app already says that it changed.
Otherwise nobody could answer while a program writes to the file all the time.

During the pause the buttons look as they always do, and go down under a click. Another look would
be a new element (ADR-0118).

Two of these choices have been put to the maintainer, who has not answered yet: that the pause begins again
when a question only moves, and that a button that does not count yet looks like one that does.

The pause when the window comes to the front has been put to the maintainer as well, also without an answer
so far. The app learns only that its window has the focus, and not whether the question could be seen before.
It could remember that a question had been on the screen for half a second when the window lost the focus, and
let that one be answered at once. But then a question must know whether it appeared in front, and on X11 a
window can be told twice that it has no focus. After a mistake there, a click could throw a text away. Without
it, a mistake costs one more click.

## Consequences

- The core does not know about the pause and needs no clock.
- After the pause, a button works without moving the pointer.
- If the app gets busy before the half second is over, a click from that time is ignored, however long that
  takes. The user has to click once more. Later, a click counts even in a busy app.
- With two windows side by side, the first click on a button of a question does nothing if the other window
  had the focus. That is so even if the user has read the question before.
- That the window comes to the front was tried on X11 with one window manager (metacity): with another window
  above the question, with one beside it, with a question that had been seen before, and with a minimised
  window. Each time the focus came before the click. Wayland, Windows and macOS report the focus with the
  same event, but were not tried.
- A window that lies above the question without having the focus is not noticed.
- A tap comes without a movement before it, and an open list keeps it for itself. So `Keyboard` tells the
  widgets first that the pointer is there. Otherwise a question behind the list would not hear of it.
- The `×` of an error waits as well, because an error with other words can take its place.
- A new question or message with buttons has to be put into `pause` by hand. No test finds one that is
  not.
- No question can be answered with the keyboard today. When that comes (#82, #242), `pause` has to keep
  the keys back as well.
- A question makes the window draw three more frames than before, and then no more.
- An answer that was given in time can still meet a change that the app hears of at the same moment. So
  `Keep mine` and `Keep in editor` say what the message on the screen said. If that is no longer so, they
  do nothing.
