# ADR-0301: What the editor knows of a text belongs to its tab

Status: accepted
Date: 2026-12-31
Issue: #144, #290
Governs: crates/iced/src/buffers.rs, crates/iced/src/text_editor.rs, crates/iced/src/highlight.rs

## Context

One editor widget shows all tabs, and each tab brings its own buffer (ADR-0041). But the state of the
colours, and how far the text is scrolled sideways, were in the widget. So an open comment in one tab
coloured the code of another, and scrolling one tab sideways scrolled them all.

The widget could notice a change of tab and start again. Then what was known about the first tab would be
lost with each change. Or each tab could have a widget of its own. iced forgets the state of a widget
that is not shown, so the same would be lost, and the keyboard focus with it.

## Decision

The highlighter of a tab is kept beside its buffer (`Buffers`), and the widget borrows it. The sideways
position, and what is needed to follow the caret, are kept in the buffer itself (`Content`).

The widget keeps only what belongs to the window: the focus, the pointer, and a word that is being typed
with an input method.

## Consequences

- Changing the tab changes neither its colours nor its place.
- When a tab closes or its text is loaded again, its highlighter goes with the buffer. Nothing has to be
  reset.
- An edit in a tab that is not on screen reaches the highlighter of that tab when it is shown again.
- Each tab needs memory for its own checkpoints (ADR-0067).
- A widget that is not given a highlighter still makes its own, as in iced. The app does not use that, but
  taking it out would change more of iced's file.
