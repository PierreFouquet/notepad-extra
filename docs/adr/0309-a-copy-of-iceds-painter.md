# ADR-0309: We carry a copy of iced's painter with small fixes of our own

Status: accepted
Date: 2026-12-31
Issue: #354, #707, #708
Governs: vendor/iced_tiny_skia, Cargo.toml

## Context

`iced_tiny_skia` paints the window (ADR-0006). It compares each frame with an older one and paints only
what has changed. Two things make it slow, and the app cannot change either of them from outside:

- On a Mac it paints the whole window in every frame, even if only the caret blinks (#707). The crate
  `softbuffer`, which brings the picture to the screen, hands out empty memory for each frame there. So
  nothing is left of the last picture.
- It paints all letters of the rows on screen, also those far outside the part that has changed (#708).
  Without wrapping, a line of 500 KB has about 500,000 of them, and each blink of the caret waits for all.

A third thing is drawn wrongly, and the app cannot change it from outside either: an entry of a scrolled
dropdown list that is cut in half at the edge is drawn over the closed dropdown (#354). The painter leaves out
the cutting if the area that the text may be drawn in is inside the part it paints, and for the entries of a
list that area is the whole list.

A copy should carry a fix by the authors if there is one (ADR-0098). Here none fits:

- softbuffer keeps its memory on a Mac since March 2026 (`cadb780`), but only on its main branch. The change
  is long, has unsafe code, and builds on others that iced 0.14 cannot use.
- iced has replaced this painter on its main branch with a new one, `vello_cpu`. That one still paints all
  letters, and on a Mac it needs the new softbuffer.

Not taken:

- A copy of softbuffer. We would have to rewrite its change for 0.4.8, and it does nothing for #708.
- To give the painter a shortened copy of a long line. That is more code, and it does nothing for #707.
- A list and a dropdown of our own for #354. That is far more code than the fix in the painter.

## Decision

`vendor/iced_tiny_skia` is 0.14.1 with small fixes of our own:

- On a Mac the painter keeps the last picture. It paints what has changed into that one, and then copies it
  into the empty memory.
- On every system it leaves out the letters that are not in or near the part it paints.
- It also cuts off a text whose own row reaches past the area that it may be drawn in.

The copy is kept and checked like the one of cosmic-text (ADR-0098). Like there, a fix has to be small and
has to cure a bug that hits this app. Nothing else goes in.

This is an exception to ADR-0263, which allows fixes of our own only for cosmic-text.

## Consequences

- On a Mac, too, a blink of the caret paints only the caret. The frame after a key or any other message still
  paints the whole window, on every system (ADR-0072). The copy does not change that.
- On a Mac the app needs memory for one more picture, about 20 MB for a window of 2880 × 1800 pixels, and
  copies it once for each frame. The other systems do neither.
- A letter can reach past its place, as accents and emoji do. So the painter also paints the letters around
  the part, up to twice the size of the text away. If one reaches even further, a piece of it can be missing
  until the next message.
- The painter forgets how a letter looks if it has not painted it for 300 frames. If only the caret blinks
  for a few minutes, the next key takes a little longer.
- iced's authors now work on `vello_cpu`. But the release we copied came out in September 2026 only to fix this
  painter, so our fixes can still be offered to them. That has not been done yet.
- If another 0.14 of this painter comes out, the copy is raised to it.
- The copy goes when we take an iced release without this painter. Both issues have to be looked at again
  then, and #354 too, because the new painter may need the same.
