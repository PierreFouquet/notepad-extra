# ADR-0101: The window icon is decoded by the png crate, not iced's image feature

Status: accepted
Date: 2026-07-05
Issue: #66
Governs: crates/iced/Cargo.toml, crates/iced/src/main.rs

## Context

The window needs the app's icon as raw pixels, and the icon is a PNG file. iced can read image
files, but only with its `image` feature, which our build leaves off.

## Decision

The app decodes `icons/icon.png` itself with the `png` crate and hands iced the pixels.

## Consequences

- `png` was already among our dependencies' dependencies and is pure Rust, so nothing new came in
  (ADR-0096).
- The icon is built into the program. A file that cannot be decoded gives a window without an icon
  and no crash.
- macOS ignores an icon set this way. It takes the one in the app bundle.
