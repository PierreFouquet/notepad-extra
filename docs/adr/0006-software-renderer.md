# ADR-0006: Drawing uses the software renderer; no GPU is needed

Status: accepted
Date: 2026-07-04
Issue: #26
Governs: crates/iced/Cargo.toml

## Context

iced can draw in two ways. Its default renderer, wgpu, needs a graphics card with a working driver.
The other, tiny-skia, draws with the processor. A renderer that needs no graphics card was one of
the grounds for choosing iced (ADR-0005): the app should be light and run on small and minimal
systems.

## Decision

iced is built without its default features and with `tiny-skia` as the only renderer.

## Consequences

- The app runs without a graphics card or its driver, and wgpu is not in the crate tree.
- Interface tests draw the same way without a window (ADR-0108).
- The processor pays for every pixel, so redrawing costs more than it would on a graphics card.
- iced's software renderer has its own faults, which the app works around: stale parts of the window
  (ADR-0072) and smeared soft shadows (ADR-0057). docs/native-rendering.md describes the traps.
