# ADR-0261: Without several lines selected, Shift+Tab works on the caret's line

Status: accepted
Date: 2026-12-26
Issue: #223
Governs: crates/core/src/textops.rs, crates/iced/src/main.rs

## Context

With several lines selected, Tab and Shift+Tab move these lines. With nothing selected, Tab types a
tab character. For Shift+Tab there is no character to type, and at first it did nothing. So whoever
had indented one line too far had to go to its start and press Backspace.

Shift+Tab runs as a text operation, and without a selection those change the whole document
(ADR-0029). For one key, pressed while typing, that would be far too much.

## Decision

If nothing is selected, or only something within one line, Shift+Tab takes one level of indentation
off the line with the caret. The caret and the selection stay beside the same text. The maintainer
said yes to this on 2026-12-26.

ADR-0029 still holds for the entries of `Text ops…`.

## Consequences

- It works wherever the caret is in the line, and never takes away anything but the spaces or the tab
  at the start of the line.
- Tab and Shift+Tab are not each other's opposite within one line. In the middle of a line, Tab types a
  tab there, and Shift+Tab still takes from the start.
