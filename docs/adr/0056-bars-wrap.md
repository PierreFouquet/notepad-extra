# ADR-0056: Bars wrap onto more rows in a narrow window

Status: accepted
Date: 2026-07-19
Issue: #54, #169
Governs: crates/iced/src/main.rs, crates/iced/src/status_bar.rs, crates/iced/src/toolbar.rs, crates/iced/src/controls_bar.rs

## Context

When the toolbar got its dropdown of text operations, the bars no longer fitted into every window.
What did not fit was cut off at the right edge.

There are two ways to decide where a row ends: from an estimated width for each control, or from the
width iced measures while it lays the row out.

## Decision

Toolbar, controls bar and status bar continue on another row when the window is too narrow. The
controls bar uses the measured widths. The toolbar and the status bar use estimates.

## Consequences

- Every control stays reachable in a small window, and the editor gets less height there.
- The toolbar and the status bar push their second group to the right edge while everything fits on
  one row. Whether it fits has to be known before the layout, so they need the estimates.
- An estimate that is too small lets a control be squeezed. That happened on the controls bar: the
  language dropdown with its label was taken for 240 px wide and is 406, so it was cut off even at
  the default window width (#169). No fixed number can be right there, because the dropdown is as wide as its
  longest language name and the font is the user's choice.
- The remaining estimates are generous, so a row can wrap a little before it has to.
