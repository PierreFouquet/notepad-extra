# ADR-0069: Unused upstream code is switched off by private cfgs, not features

Status: accepted
Date: 2026-07-18
Issue: #25
Governs: crates/iced/Cargo.toml, crates/iced/src/text_editor.rs

## Context

Our copy of iced's text editor (ADR-0068) holds two methods of iced that we do not use: `highlight`,
which needs iced's own highlighter, and `class`, for a way of styling we do not use. iced puts both
behind Cargo features. We first did the same, with two features that were always off.

Cargo switches on every feature when somebody runs `cargo test --all-features`. The build then
failed, because `iced_highlighter` is not one of our dependencies (ADR-0062).

## Decision

The two methods are compiled only if a private cfg is set, `notepad_extra_upstream_highlighter` or
`notepad_extra_upstream_advanced`. Nothing ever sets them. `[lints.rust]` in the manifest names
both.

## Consequences

- `--all-features` builds and passes, because it can only switch on features.
- The methods stay in the file, so it stays close to iced's and is easier to update.
- Without the names in `check-cfg`, the compiler warns about unknown cfgs, and clippy in CI fails.
- Whoever takes over a newer iced has to put the private cfgs back in place of iced's features.
  `crates/iced/VENDORED.md` says so.
