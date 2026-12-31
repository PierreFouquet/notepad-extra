# ADR-0071: Without wrapping, the layout width only grows

Status: accepted
Date: 2026-10-10
Issue: #126
Governs: crates/iced/src/text_editor.rs

## Context

Without word wrapping, the editor is laid out as wide as its widest visible line (ADR-0175). The
widget used to give it the width of the window first and that of the text right after, every time.
Whenever the size changes, cosmic-text lays out all lines of the document again, so each layout did
that twice. With 20,000 lines of 300 characters it took about one second in a debug build.

## Decision

Without wrapping, a layout starts from the width the editor already has, and only ever makes it
larger.

There is one exception. While right-to-left text is on screen, the width goes back to what is
visible. cosmic-text puts such text at the right edge of the width it is given. In a width left over
from a longer line, a Hebrew or Arabic line would lie out of sight, with no scrollbar to reach it.

## Consequences

- A layout that changes nothing costs nothing. Only a line wider than all before it costs one full
  layout when it first comes into view, and right-to-left text does when the width has to go back.
- Too much width does no harm to left-to-right text. Without wrapping, cosmic-text does not use the
  width to lay it out, and drawing, repainting and the scrollbar only use what is visible.
- Switching wrapping on gives the editor the real width again.
- Changing the size of the window lays out only the lines on screen (ADR-0296).
