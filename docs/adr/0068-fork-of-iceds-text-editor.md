# ADR-0068: iced's text editor is forked into this repository

Status: accepted
Date: 2026-07-06
Issue: #34, #78, #266
Governs: crates/iced/src/text_editor.rs, crates/iced/VENDORED.md, crates/iced/Cargo.toml, scripts/editor-marks.sh

## Context

The text editor that comes with iced 0.14 draws no scrollbar and hides how far it is scrolled. Word
wrapping and long lines (#34) need both. Line numbers, the marked caret line and the marked brackets
(#41) have to be measured and drawn inside the widget. Nothing outside the widget can add any of
this.

A copy has a price. Without a record of what was changed, nobody could safely move it to a newer
iced (#78).

## Decision

The widget's source is copied to `crates/iced/src/text_editor.rs` and changed there. The copy stays
as close to iced's as possible. Changes are marked in the source with the number of their issue,
as in `// NOTEPAD-EXTRA(#34)`, and `crates/iced/VENDORED.md` says for each issue what was changed
and why. If iced can be made to offer something itself, that is better than carrying our own change,
and ours is then deleted.

## Consequences

- Moving to a newer iced means taking its new widget and making every marked change again.
- `scripts/editor-marks.sh` compares the copy with iced's file and fails if a difference has no
  marker. Tests fail if a marker is malformed, if an important one is missing, or if its issue has
  no row in `VENDORED.md`. Neither can tell whether the number or the row is right, or whether a
  change was forgotten in a move: that place is then as in iced's file.
- `iced_core` and `iced_graphics` are pinned to exactly the versions that iced itself uses, so that
  the copy and iced share their types.
- The file keeps iced's MIT licence and its copyright notice.
