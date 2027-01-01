# ADR-0326: The app measures the width of a text and does not guess it

Status: accepted
Date: 2027-01-01
Issue: #254
Governs: crates/iced/src/measure.rs, crates/iced/src/toolbar.rs, crates/iced/src/tab_bar.rs, crates/iced/src/text_editor.rs

## Context

The toolbar, the tabs and the line numbers have to know how wide a text is before they can place it.
Each guesses it from the number of letters, with its own numbers. The guess is wrong for wide
letters, such as Chinese ones, and for other interface fonts. ADR-0055 took for granted that no text
can be measured at that point. The other way is to move every such decision into a widget that gets
the sizes during layout, but the number on `▾ N more` and the menu need the split in `view` too.

## Decision

One function measures a text with the font and size that will draw it. Everything that needs a width
before layout calls it. Nothing counts letters and multiplies.

## Consequences

- The places agree with what is drawn, in every script and font.
- `view` measures the short texts it places, on every message. It never measures the document. If
  that shows up in measurements, the widths have to be kept.
- ADR-0055 stays: tabs that do not fit still go into the menu. Only the estimate goes.
