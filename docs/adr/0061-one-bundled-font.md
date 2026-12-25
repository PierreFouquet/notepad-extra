# ADR-0061: One font is bundled; the others come from the system

Status: accepted
Date: 2026-07-07
Issue: #61
Governs: crates/iced/src/fonts.rs, crates/iced/fonts

## Context

The app has to show text on a computer that has no fonts installed, and it can never download one
(ADR-0001). Before #61 it drew with whatever font the system offered. Two shapes were open: one font
for the editor and another for the interface, or one family for both.

## Decision

One family is built into the program: DejaVu Sans Mono, in its four styles. It is the default for
the editor and for the interface. Every other font in the two pickers is one that the user's
computer has installed.

It is this family for three reasons:

- All its letters have the same width, and the editor is where that matters most.
- Its licence is permissive, fits the GPL and reserves no font name. Fonts under the Open Font
  License can reserve theirs, which makes bundling several of them awkward for packagers.
- Debian and Fedora both ship it, so their packages can use the system's copy instead of ours.

## Consequences

- The app can always show text, and the program carries only four font files.
- The other fonts are a bonus and not a promise. The app does not distribute them, so they bring no
  licence duties.
- The font files stay exactly as published. `crates/iced/fonts/ATTRIBUTION.md` has their source and
  licence.
