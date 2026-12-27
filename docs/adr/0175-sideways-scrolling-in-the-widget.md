# ADR-0175: The widget scrolls sideways itself, over text laid out at its full width

Status: accepted
Date: 2026-07-06
Issue: #34
Governs: crates/iced/src/text_editor.rs

## Context

Without word wrapping, long lines run past the right edge, so the editor has to scroll sideways.
cosmic-text can keep a sideways position, but iced's software renderer (ADR-0006) ignores it.

The widget can shift the text itself. But iced repaints only the area it believes the text covers,
and that is the width the editor was given. With the width of the window, the strip that a shift
brings into view was not repainted and stayed smeared.

## Decision

The widget keeps its own sideways position and shifts the text, the selection, the caret and the
pointer by it. Without wrapping, the editor is given the full width of its widest visible line and
not the width of the window. iced then repaints everything that a shift can bring into view.

## Consequences

- cosmic-text now believes that everything fits, and no longer moves sideways to follow the caret.
  The widget does that as well. It follows only when the caret itself has moved or a key acts at it
  (#284), so you can drag the scrollbar away from the caret and it stays there.
- The scrollbar shows how far the widest visible line reaches, not the widest line of the document.
- What the full width costs in a long document is dealt with in ADR-0071.
