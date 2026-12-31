# One text or two: how an edit gets from the editor to the core

Date: 2026-12-31
Issue: #161
Decision: ADR-0299

This was written before #161 was done. "Today" and "as it is" mean the app before that.

The text of each tab exists twice: in the core's `Document`, which decides what is saved, and in the
buffer that the editor widget draws from. After each key the widget hands over its whole text, and the
core compares it with its own to find out what changed. This survey asks whether that should change.

## What it costs today

A key typed in the middle of a plain text, in a release build. The computer was busy (load 19 to 21 on
16 cores), so a quiet one is faster. In brackets is the fastest key, which comes closest to that.

| | 2,000 lines | 20,000 lines | 200,000 lines, 13 MB |
| --- | --- | --- | --- |
| Put the whole text together | 0.07 ms | 2.8 ms | 33 ms |
| Compare it with the old one | 0.01 ms | 0.6 ms | 7.7 ms |
| Update the counts, the line starts, and undo | 0.01 ms | 0.03 ms | 0.23 ms |
| Sum | 0.08 ms (0.06) | 3.7 ms (1.0) | 41 ms (24) |

Painting the window after a key takes 13 to 20 ms without a graphics card. So the hand-over does not
matter in ordinary files, and is the largest part of a key at 200,000 lines.

## Three ways

### Leave it as it is

It has one great advantage: a mistake repairs itself. If the two texts ever differ, the next key makes
the core hold what is on the screen.

`Content::text()` could at least walk the lines once instead of twice. That takes a quarter to a half off it,
but the cost still grows with the file.

### Hand over only what changed

There are two ways to know what changed.

- **From the action.** The widget says "Backspace at line 5, column 3", and the core works out what that
  removes. Then our code has to know every rule of cosmic-text: Backspace takes one code point and Delete
  a whole visible letter, a line ending can have two bytes, a double click selects whole words, and
  control characters are dropped. If one rule differs, or changes with a new cosmic-text, the wrong text
  is saved.
- **From the touched lines.** The widget reads the lines around the selection before and after the edit,
  with one more line on each side, and the core compares only these. It needs no rule about any key.
  Every edit goes the same way: typing over a selection, a word from an input method, a paste, Tab,
  Backspace, and Delete.

We tried the second one. 1,024,973 random edits all gave exactly the editor's text. Without the extra
line on each side, 5 % were wrong. A key in the middle takes 0.23 ms at 20,000 lines and 3.4 ms at
200,000, twelve to sixteen times less than today. What is left is moving the text behind the edit.

What has to be taken care of:

- **A mistake would stay.** The next key no longer repairs it, and a save would write a text that is not
  on the screen. So there have to be checks. Tests and debug builds compare both texts after every edit.
  The app compares the number of lines after every edit, which costs nothing, and the whole texts before
  every save. If they differ, the core takes the editor's text.
- **Text with a `\r`** has other lines in the editor than in the core (ADR-0027). So the place of the touched
  lines has to come from the editor's own list of them.
- **Undo steps** stay the same (ADR-0024), because the core still finds the change with the same
  comparison. Only where several places give the same text, such as a line pasted above an equal one, the
  place can be another one. It is then nearer to the caret.
- **The saved text** is copied once at the first key after a load or a save, as undo does today
  (ADR-0307). Today that key moves the old text instead.
- **Memory:** a Rust `String` that is full doubles its room when a letter is put in. For 13 MB that would
  be 13 MB for nothing, so the room has to be chosen by hand.

### One text for both

The core would own the text, for example in a rope, which is a tree of small pieces that is quick to
change anywhere. The editor would draw from it. There would be one idea of what a line is, and nothing
could drift apart.

- cosmic-text keeps a list of lines, and each line owns its text, its colours, and its layout. It cannot
  draw from somebody else's text. iced's editor owns that list and lends it only for reading. So we would
  have to write an editor of our own: moving the caret, selecting, wrapping, Hebrew and Arabic, input
  methods, and scrolling. Our copy of the widget has about 3,000 lines without its tests, and most of what
  it can do comes from the two libraries below it.
- The core gives its text to everyone as one piece, and more than 40 of its functions take a `&str`. The search needs
  that: `regex` cannot search a text in pieces. Either the search copies the whole text, or we need another
  library for it.
- No rope is in `Cargo.lock` today, so that would be a new crate (ADR-0096), or one more thing to write.
- The other way round, the core could read from the editor's list. Then the core could not be tested
  without the widget (ADR-0004), and the text would no longer belong to the `Document` (ADR-0018).

What it would save: 13 MB of memory at 200,000 lines. The editor needs about 63 MB for the same text even
if it lays out only the lines on screen, and 5.8 GB as it is today. It would also save the walks through
the lines in text with a `\r` (#153), which is rare.

#147, the copy made when saving, does not need it. If the `Document` holds its text in an `Arc`, a save
can share it. The first edit after the save copies it once, and that copy is the saved text that has to
be kept anyway.

## Side by side

| | As it is | Touched lines | One text |
| --- | --- | --- | --- |
| A key at 20,000 lines | 3.7 ms | 0.23 ms | not tried, under 0.1 ms expected |
| A key at 200,000 lines | 41 ms | 3.4 ms | not tried, under 0.1 ms expected |
| New code | none | about 100 lines and their tests (a guess) | an editor of our own, and a new way to search |
| The worst mistake | repaired by the next key | a wrong text is saved, so it needs the checks above | the same as in any new editor |
