# ADR-0057: Floating panels have no soft shadow

Status: accepted
Date: 2026-07-17
Issue: #70
Governs: crates/iced/src/theme.rs

## Context

The plan for the new look (#70) gave every panel a wide, blurred shadow. On the software renderer
(ADR-0006) such a shadow smears. The renderer repaints only what has changed. When the pointer moves
over a button in a panel, the button is repainted, but the blurred shadow that overlaps it is not
put together again. Remains of old shadow stay behind, and they grow with every movement.

Repainting the whole window, as after every update (ADR-0072), does not help here, because pointing
at a button does not cause an update.

## Decision

Cards, menus and dropdown menus have no soft shadow. A border of one pixel sets them apart from what
is behind them.

## Consequences

- Panels look flatter than planned, but nothing smears, because crisp edges repaint cleanly.
- The dropdown menus had kept their shadow at first and showed exactly this fault. A test now fails
  if a card or a dropdown menu gets a blurred shadow again.
- A renderer that repaints everything under a shadow would remove the reason for this.
