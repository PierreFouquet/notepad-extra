# ADR-0153: Code is coloured with InspiredGitHub in light and Monokai Extended in dark

Status: superseded by ADR-0284
Date: 2026-07-07
Issue: #36
Governs: crates/syntax/src/lib.rs

## Context

The app has a light and a dark theme, and highlighted code needs colours that can be read on both.
`two-face` brings about 30 themes (ADR-0063). The first version of the app was light by default and
used Monokai in its dark theme.

## Decision

Each theme of the app has one fixed set of colours for code. Light uses InspiredGitHub. Dark uses
Monokai Extended, to match the first version.

## Consequences

- Switching the theme switches both together, and there is no separate choice of colours for code.
- Tests check that one is light and the other dark, and that text stands out from the background in
  both.
- Following the system's theme is a separate wish (#87).
