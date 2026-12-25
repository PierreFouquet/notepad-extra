# Vendored widget: `src/text_editor.rs`

`src/text_editor.rs` is a **fork of iced's `text_editor` widget**, carried in-tree
because the app needs capabilities the upstream widget neither renders nor
exposes through its public API. This file records where it came from, why it
diverges, how each divergence is marked, and how to re-sync it with a newer iced.

## Upstream source

- **Widget:** `text_editor` from the `iced_widget` crate (re-exported as
  `iced::widget::text_editor`).
- **Vendored from:** iced **0.14** (`iced_widget` 0.14.x — the workspace currently
  resolves `iced_widget` 0.14.2; the fork was first taken from 0.14.0). The
  `iced_core` / `iced_graphics` crates it builds against are pinned to `=0.14.0`
  in `Cargo.toml`, so the vendored widget compiles against exactly the types iced
  itself uses.
- **Upstream licence:** MIT (the iced project). The fork keeps that licence;
  per-file attribution for packaging (#77): the MIT copyright + permission
  notice is preserved as `src/text_editor.rs`'s header comment, and the
  repo-level record for licensing review is the top-level `THIRD-PARTY.md`.

The widget lays text out through cosmic-text. That crate is itself a patched
copy while #149's fix is unreleased (ADR-0099); see
[`vendor/cosmic-text/VENDORED.md`](../../vendor/cosmic-text/VENDORED.md).

## Why it is vendored

iced 0.14's stock `text_editor` cannot do what the app needs, and nothing of it can
be layered on top from outside the widget. ADR-0068 has the decision and its price.
What is missing upstream:

1. **A scrollbar and a readable scroll offset (#34).**
2. **A line-number gutter, active-line highlight and bracket matching (#41).** They
   are measured and drawn inside the widget's `layout` and `draw`.
3. **A range selection that stays visible without focus (#33).**

Syntax highlighting (#32) needs no change to the widget: it plugs in through
upstream's `highlight_with`.

## Divergence catalogue

Local changes are marked in the source with a greppable comment that holds the issue
number and nothing else:

```rust
// NOTEPAD-EXTRA(#NN)
```

`rg 'NOTEPAD-EXTRA'` lists them. What was changed and why is in the table below, one
row per issue, and a choice between alternatives is in the ADR that the row names. A
normal comment under a marker only says what breaks if that line is changed. The
smaller parts of #34 and #41 inside `layout`, `update`, `draw` and
`mouse_interaction` carry the issue number in a normal comment instead of a marker;
the row names them all.

Tests in `text_editor.rs` fail if a marker has any other form, if a key divergence
or an issue loses its marker, or if a marker's issue has no row here.

| Area | Issue | What is changed, where and why |
| --- | --- | --- |
| Compiled-out upstream methods | #25 | The upstream methods `highlight()` and `class()` are gated on the private cfgs `notepad_extra_upstream_highlighter` and `notepad_extra_upstream_advanced`, which nothing ever sets, in place of upstream's Cargo features `highlighter` and `advanced`. Both names are declared in `Cargo.toml`'s `[lints.rust] check-cfg`. We highlight through our own `SyntectHighlighter` and style through the `style` closure, so neither method is needed, and `iced_highlighter` is not linked. Why private cfgs: ADR-0069. |
| Selection visible without focus | #33 | `draw`: the block that draws the selection paints a `Selection::Range` regardless of focus. Upstream draws the selection only inside `if let Some(focus)`, so every find match vanished as soon as the find field took the focus. The caret is still drawn only with focus, and only while its blink phase is visible. |
| Scrollbars, scroll offset, sideways scrolling | #34 | **Scroll offset:** `trait ScrollOffset` and its `impl` for `iced_graphics::text::Editor` read the cosmic-text buffer, because the generic `text::editor::Editor` trait hides the offset. The `Widget` impl and the `From` impl for `Element` therefore ask for `Renderer::Editor: ScrollOffset`. **Scrollbars:** `struct BarGeometry`, `fn horizontal_bar`, `fn vertical_bar` and `enum ThumbDrag`; both bars are drawn at the end of `draw`; `update` handles thumb dragging before the editor sees the event; `mouse_interaction` shows a grab hand over a thumb. Upstream draws no bars, so nothing showed that a long document scrolls. **Sideways scrolling** (ADR-0175): the `State` fields `horizontal_offset`, `thumb_drag` and `last_caret_x`; `layout` hands the editor its content width with wrapping off; `draw` and `Update::from_event` shift by the pan; the `RedrawRequested` arm of `update` follows the caret. |
| Line-number gutter, active line, bracket match | #41 | Upstream has none of the three. `struct BracketHighlight`; `fn inset_left`, `fn faint`; the fields `line_numbers`, `active_line` and `bracket`, which `highlight_with` passes on; the builder methods `line_numbers()`, `active_line()` and `bracket_match()`, and the private `gutter()`; `ScrollOffset::visible_line_tops` and `ScrollOffset::glyph_bounds`. `draw` paints the active line and the brackets behind the text, and the gutter last. The gutter takes its width from the text, so `input_method`, `layout`, `update`, `draw`, `mouse_interaction` and `Update::from_event` (a new `gutter` parameter) must all reserve the same strip, or a click lands on the wrong character. |
| Geometry in the core | #79 | `use notepad_core::geometry`: the gutter's width, the clamp in `fn inset_left`, and the thumb's size and place in `horizontal_bar` and `vertical_bar` (`geometry::scroll_thumb`) come from the core, where they are tested under the coverage gate. The widget keeps only the code that turns them into a `Rectangle`. Why: ADR-0070. |
| Large-document performance | #126 | **`Content::text()`** borrows the editor once, computes the exact size and allocates once. Upstream goes through `lines()` and `line()`, which must return an owned copy of each line because the `RefCell` borrow cannot leave the method: 200,000 lines cost 200,000 temporary `String`s and as many borrows, on every keystroke. **Scrollbar inputs:** `struct VerticalExtent` and `ScrollOffset::vertical_extent` give the content height and the scroll offset together, in O(1) with wrapping off and in one pass over the lines with wrapping on; `scroll_top()` and `content_height()` are conveniences over it (ADR-0176). `draw` calls it once per frame. `update` and `mouse_interaction` compute bar geometry only for pointer events that can touch a thumb; it used to be computed for every event, the caret blink included. **No-wrap width:** in `layout` the width only grows, so that a layout does not make cosmic-text lay out every line again; `ScrollOffset::visible_runs_include_rtl` finds the one case in which it is handed back (ADR-0071). |
| Caret-only `move_to` | #137 | `Content::move_to` with no selection first drops the selection the editor holds. Upstream moves only the caret then and keeps the old anchor. The shell's in-place change after an undo, redo or replace (ADR-0026), and the caret-only reveal of go-to-line, thus made a selection nobody asked for, and the next paste overwrote it. The editor has no call to drop a selection, so a collapsing `Action::Move(Motion::Left)` does it. |
| Offsets through the buffer's own lines | #153 | `Content::offset_of` and `Content::position_of` convert between byte offsets of `text()` and cursor positions by walking the buffer's lines. The shell uses them for text holding a `\r`: cosmic-text breaks lines there, and where depends on the edit history, so the core's `\n`-only line index cannot place a cursor (ADR-0027). The free `fn separator` holds upstream's rule for what follows a line. `text()` and both conversions share it, so that the offsets index the text the core holds. |

The remaining differences from a pristine upstream file come from its new place and
carry no marker: imports name `iced_core` in place of `crate::core`, the default
`Theme` and `Renderer` are `iced`'s, the helper `fn text_editor()` stands in for
`iced::widget::text_editor`, and upstream's inherent `State::is_focused()` is left
out (nothing here calls it; the one of the `Focusable` trait is there). The rest is
`rustfmt` and the ordinary 0.14.0 → 0.14.2 patch drift.

When re-vendoring, restore each method's body from upstream but keep the
`#[cfg(notepad_extra_upstream_*)]` gate in place of upstream's
`#[cfg(feature = "…")]` — the two are 1:1 (`highlighter` → `…_highlighter`,
`advanced` → `…_advanced`).

## Re-vendor / upgrade policy

To move the fork onto a newer iced:

1. Bump `iced`, `iced_core`, `iced_graphics` in `Cargo.toml` together (keep the
   `iced_core`/`iced_graphics` pins exact so the vendored widget sees iced's own
   types).
2. Fetch the new upstream `text_editor.rs` from the matching `iced_widget` release.
3. Re-apply each row of the table above on top of it, with its
   `// NOTEPAD-EXTRA(#NN)` markers. Leave out what upstream now does itself.
4. Update the "Vendored from" version above, run the widget's own tests
   (`cargo test -p notepad-iced text_editor`), and confirm the windowed smoke.

Prefer *upstreaming* a capability (e.g. an exposed scroll offset) over carrying a
divergence, and delete the corresponding `NOTEPAD-EXTRA` hunk if/when upstream
gains it (ADR-0068).
