# ADR-0296: Only the lines on screen are laid out

Status: accepted
Date: 2026-12-31
Issue: #162, #139, #160, #102
Governs: vendor/cosmic-text, crates/iced/src/text_editor.rs

## Context

cosmic-text lays out the lines from the top of the view down to its height. But iced puts the text into
the editor before the editor has a height, and cosmic-text takes that for an endless one. So a file was
laid out completely, twice, when it was opened. At 200,000 lines that took 11 s and 7.5 GB (ADR-0048).
Every step of changing the size of the window laid out all lines once more, about half a second there.

cosmic-text 0.19 waits with all of this until a line is needed (their change #483). iced 0.14 cannot use
it, because the functions it calls have changed. Rounding the width up to steps of 256 px would only have
made the slow case rarer, and would not have helped with the height.

The widget could also make an empty editor, give it a size, and paste the text. That takes a font that is
not known there, two more copies of the text, and another way to split it into lines.

## Decision

In our copy of cosmic-text, a new buffer has the height 0 instead of none, and nothing in it is laid out before
it gets a size. A new size, or turning wrapping on or off, only forgets the layout of the lines, and those on
screen are laid out right after.

Change #483 is not taken over. Change #490, which starts at the view and not at the first line, is.

## Consequences

- Opening a file and changing the size of the window cost what is on screen. In a measurement with 200,000
  lines, opening took about 0.1 s and 65 MB.
- A line that was on screen stays laid out and needs about 24 KB. Nobody pages through enough lines for
  that to matter. If somebody does, cosmic-text can forget lines that are out of sight (`prune`).
- A line is always laid out as a whole, so one very long line is still slow. It opens faster than before, because
  it is no longer laid out for nothing before the text has a size.
- With wrapping on, nobody knows how high the whole text is (ADR-0297).
- The app still asks before it opens a very large file, but at higher limits and in other words (ADR-0298).
- Code that uses a cosmic-text buffer on its own has to give it a size, or it sees nothing. iced does not pass on
  a size of 0 by 0, so the widget asks for a width of at least 1 px.
- The change for a new size goes when iced uses cosmic-text 0.19 or newer, which does the same by itself. The one
  for opening a file does not: a new buffer of 0.19 still counts as endlessly high, and iced's main branch still
  puts the text in before the size (seen on 2026-12-31). It goes when one of the two has changed.
