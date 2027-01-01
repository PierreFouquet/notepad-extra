# Vendored crate: `vendor/iced_tiny_skia`

This is **iced_tiny_skia 0.14.1**, the part of iced that paints the window. `[patch.crates-io]` in the root
`Cargo.toml` makes the workspace use it instead of the release on crates.io. It is a dependency and not a
member of the workspace (`exclude = ["vendor"]`), so our formatting, clippy and tests do not run on it. Why
we have a copy: ADR-0309.

## What differs from the release

The exact difference is in [`notepad-extra.patch`](notepad-extra.patch). Each change is marked
`// NOTEPAD-EXTRA(#NN)`.

- **Letters outside the painted part (#708).** `draw` in `src/text.rs` handed every letter of the rows on
  screen to the drawing library, wherever it was. Now it gets the rectangle to be painted (`clip_bounds`) and
  leaves out each letter whose place is further away from it than its own width and twice the size of the text.
  Without that margin, pieces would be missing of letters that reach past their place, such as accents, emoji,
  and tall scripts. Each letter is looked at by itself, because those of a line in both directions are not in
  order. Whole rows are not left out, because accents on top of each other can reach into the row above.
  `trim` forgets a letter that was not painted for 300 frames. It runs once for each frame, after all parts
  are painted, so a frame never loses a letter that it still needs.
  The other changes of #708, in `src/engine.rs` too, only pass the rectangle on.
- **An entry of a list that is cut in half (#354).** `draw_text` in `src/engine.rs` left out the cutting of a
  `Text::Cached` if the area it may be drawn in (`clip_bounds` of the text) was inside the part being painted.
  For an entry of a dropdown list that area is the whole list, so an entry that was cut in half at an edge was
  drawn over the closed dropdown. Now it also looks at the row of the text itself, as high as one line. The
  test is in `crates/iced/src/chrome.rs`.
- **Only what has changed, on a Mac too (#707).** `present` in `src/window/compositor.rs` asks softbuffer how
  many frames old the picture in the window's memory is, and paints everything if there is none. On a Mac
  softbuffer 0.4.8 hands out empty memory for each frame. So the painter keeps the last picture there, paints
  into that one, and copies it into the memory. It does so even if nothing has changed, or the window would turn
  black. The other systems keep no picture, because there softbuffer reuses its memory.
  What is kept between frames has moved from `Surface` into `Canvas`, and the painting from `present` into
  `paint`, which also returns the parts it has painted. Neither needs a window, so the tests can run on every
  system.
- **Not copied** are `Cargo.lock`, `Cargo.toml.orig` and `.cargo_vcs_info.json` from the package. Nothing
  that builds the app reads them.
- **Ours** are this file, `notepad-extra.patch` and `upstream.toml`, which holds the name, version and
  crates.io sha256 of the release.

## Checking and changing the copy

`bash scripts/vendored-crates.sh check` downloads the release, checks its sha256, applies
`notepad-extra.patch` and compares the result with this directory, file by file. CI runs it in the `core` job
of `native-ci.yml`.

To change the copy, edit the files. Then make the patch again with `git diff --no-index --no-prefix a b`. `a`
holds the files of the release that we copied, and `b` this directory without our three files.

## Licence

MIT, like the original. `Cargo.toml` names the licence and the author as published. The package comes without a
licence file, so the text is here, as in the `LICENSE` of the crate `iced` 0.14.0. The packages of the app carry it
in `THIRD-PARTY-LICENSES.txt`. `THIRD-PARTY.md` in the root lists this copy, for people who check the licences of a
package.

```plaintext
Copyright 2019 Héctor Ramón, Iced contributors

Permission is hereby granted, free of charge, to any person obtaining a copy of
this software and associated documentation files (the "Software"), to deal in
the Software without restriction, including without limitation the rights to
use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of
the Software, and to permit persons to whom the Software is furnished to do so,
subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS
FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER
IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN
CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
```

## What it means for packages and checks

It is the same as for our copy of cosmic-text: `Cargo.lock` has no `source` and no `checksum` for it, it is not
in Gentoo's list of downloads, and `scripts/vendored-crates.sh audit` looks for known problems in the release.
[`vendor/cosmic-text/VENDORED.md`](../cosmic-text/VENDORED.md#what-it-means-for-packages-and-checks) has the
details. A distribution that builds with its own packages of the crates, such as Debian (#7), has to apply
`notepad-extra.patch` to its `iced_tiny_skia`.

## When to drop it

iced has replaced this painter on its main branch with a new one, `vello_cpu` (seen on 2026-12-31). So the copy
goes when we take an iced release without `iced_tiny_skia`:

- Delete the folder, its line under `[patch.crates-io]`, and `iced_tiny_skia` and `tiny-skia` under
  `[dev-dependencies]` in `crates/iced/Cargo.toml`.
- Regenerate `Cargo.lock`. Run `scripts/packaging-deps.sh` and `scripts/license-audit.sh --write`.
- Take the copy out of `THIRD-PARTY.md`, `README.md`, and `AGENTS.md`.

If another 0.14 of `iced_tiny_skia` comes out before that, raise the copy to it and make our changes there again.
0.14.1 was made in September 2026 only to fix this painter. Our fixes have not been offered to iced yet.
#712 collects what could go to them.

The new painter may need the same fixes:

- #708: it still paints all letters of the rows on screen. The tests are in `crates/iced/src/text_editor.rs`,
  under "Painting a part of the window".
- #354: look whether a scrolled list still cuts its entries off.
- #707: it asks softbuffer in the same way. softbuffer reuses its memory on a Mac since its commit `cadb780`,
  which is in no release yet (2026-12-31). With a release that has it, our change can go. The tests are in the
  same file, in `with_empty_memory`.
