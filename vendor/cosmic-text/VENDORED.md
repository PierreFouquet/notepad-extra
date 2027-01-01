# Vendored crate: `vendor/cosmic-text`

This is **cosmic-text 0.15.0** with six changes by its own authors that are not in 0.15, twelve small ones of
our own (ADR-0263, ADR-0296, ADR-0308, ADR-0314, ADR-0318), an estimate for the scrollbar (ADR-0297), and tabs of four columns (ADR-0266).
`[patch.crates-io]` in the root `Cargo.toml` makes the workspace use it instead of the release on
crates.io. It is a dependency and not a member of the workspace (`exclude = ["vendor"]`), so our
formatting, clippy and tests do not run on it.

## Why

cosmic-text 0.15.0 panics on a line that holds text of both directions in separate paragraphs
(#149). cosmic-text breaks lines only at `\n`, `\r`, `\r\n` and `\n\r`. But for the Unicode rules on
direction, which the crate `unicode_bidi` applies, a new paragraph also starts after U+2029
PARAGRAPH SEPARATOR, U+0085 NEXT LINE and U+001C to U+001E. `ShapeLine::build` then ran
`assert_eq!(line_rtl, rtl)` for every paragraph, in release builds too. So the editor panicked when
a line like `"abc\u{2029}שלום"` was opened or pasted, and so did a tab with such a file name. The
panic also makes iced's shared font system unusable, so the app cannot go on after it.

The authors have fixed it in
[`1e0074c`](https://github.com/pop-os/cosmic-text/commit/1e0074c83926041c16f9ee76afafe91819927013)
("fix: don't panic on lines with mixed-direction paragraph separators"). As of 2026-10-10 no release
contains it: every one up to 0.19.0 still has the assert. A newer cosmic-text would not help anyway.
iced 0.14, the newest iced, requires `cosmic-text = "0.15"`, so we would have to change iced too.

cosmic-text also freezes on a long run of characters that no font has, such as the block of zero bytes
that a power cut can leave in a log (#294). It kept a list of the missing characters and looked each one up
in all of it, once for each font on the computer. Opening a line of 10,000 zeros took 0.4 s in a release
build, and twice the length four times as long. The authors keep a set now, in
[`2b4c6be`](https://github.com/pop-os/cosmic-text/commit/2b4c6bee34d7636ff9253d4465aef6f377b6ba38)
("fix: non-quadratic font fallback"), which is in no release yet (2026-12-26). With it, 10,000 zeros take
0.006 s and 200,000 take 0.13 s.

Those are times with Noto Sans, which has an empty glyph for the zero byte and is the first font to be tried
there. If no font has the character, all of them are tried. With 360 such faces, 10,000 zeros took 12.2 s
before and take 0.4 s now, 40,000 take 2.4 s and 200,000 take 12.6 s. If each of the characters is a word of
its own, all fonts were tried for each of them, and this fix did not help. Another one does (#486, below).

The picture stays the same, with one rare exception. It was so in 47,369 words of 220 languages. In 3 of
17,285 random texts, some letters are not drawn any more: the first font joins them into one glyph, a mark
on them is missing there, and the next font has the mark but does not join the letters. The smallest one is
Arabic lam and alef with a Tibetan mark. In one of the three, the old order of the glyphs made iced panic.

The third one is about the scroll position, which can be behind the last line right after lines were deleted
(#284). The next frame puts it right, but not in a text area without any height, where no text fits. There it
stayed, and iced looks for the lines on screen from that place on. So the app crashed when the text was
selected from its end to its start, the view stood further down, and Delete was pressed in such a low window.
The authors' cure is
[`83e8bd2`](https://github.com/pop-os/cosmic-text/commit/83e8bd237a415fe31a736e28e1e1931d7f9e64bc)
("fix: clamp scroll.line to a valid range"). It is in 0.19.0, which iced 0.14 cannot use.

The fourth one is about speed. Each layout went through all lines above the view, only to leave them out: up to
0.2 ms at the end of 200,000 lines. Since
[`5651c2d`](https://github.com/pop-os/cosmic-text/commit/5651c2d96727749f8b19df4fda332bd8a2e6d823)
("Optimize shape_until_scroll with large line count") it starts at the view (#162). It is in 0.19.0 too.

The fifth one is a newer harfrust, the library that shapes the text (#719). harfrust 0.3 counts the parts of a syllable
in one byte and panics if there are more than 256, which a made-up text in an Indic script can have. The cure is in
0.4.1, but cosmic-text 0.15 asks for 0.3. Its authors changed that in
[`eebdd01`](https://github.com/pop-os/cosmic-text/commit/eebdd01a8e0c4298d316c893e8ada683d396bec9) and
[`7051682`](https://github.com/pop-os/cosmic-text/commit/7051682e70defcab6b683d6e9db07124a6de0df7), which are in 0.16.0.
Only the numbers in `Cargo.toml` change. skrifa, which reads the fonts for both, goes from 0.37 to 0.39 with it.

The sixth one is the font for Chinese characters (#706). It is chosen by the language of the system, but cosmic-text
compared the whole tag with `ja` and `ko`. A system reports `ja-JP` and `ko-KR`, so Japanese and Korean ones got the
font for Simplified Chinese. The authors compare the parts of the tag since
[`8306435`](https://github.com/pop-os/cosmic-text/commit/83064353f0694def476c1236d07c981375eb5b51)
("fix(fallback): match Han unification locale by language subtag"). It cures only the file for Linux.

### Our own fixes

- **Many lines at once (#469).** `insert_at` put each pasted line into the list of lines by itself, and
  `delete_range` took each one out by itself. Every time, all lines behind it moved. Pasting 50,000 lines
  took 12.8 s in a release build, and now takes 0.08 s.
- **Words in a line of flags (#321).** The start of the word before the caret was looked for from the end
  of the line. In a row of flag emoji, `unicode-segmentation` then counts all the flags before each one
  again. Ctrl+Left in a line of 128 KB took 2.1 s. From the start of the line it is fast. cosmic-text looks
  for the word under a double-click in the same slow way, but the app does not use that, because it finds
  that word itself (#307).
- **A long way through the text (#284).** `Action::Scroll` laid out every line on the way. A new theme,
  language or font takes the layout from all lines that are not on screen. After that, bringing back the
  caret from the other end of 200,000 wrapped lines took 14 s in a release build, and now takes 2 to 6 ms.
  If the way is longer than the view is high, whole lines are skipped now. A line that is not laid out
  counts with an estimate (#461, below), so a long movement can end a little before or behind the place that
  was asked for. The scrollbar counts in the same way, so the view goes where its handle is. The way is added
  up in `f64`. With `f32`, 49,000 rows ended 20 rows too early.
- **Up and Down at the ends of a line (#499).** A caret at a wrap is behind the letter before it or in front
  of the next one, and cosmic-text keeps which of the two it is. `layout_cursor` looked only on that side.
  After Home and Ctrl+End it looks for a letter that starts at the end of the text. There is none, so it took
  the start of the line, and Down moved the caret there. In a line that wraps, Home and End went to the first
  row. Now the other side counts if there is nothing on the caret's own, and with no row above or below, Up
  and Down leave the caret alone.
  At two kinds of places no letter starts or ends at the caret at all: between two blanks at which a line
  wraps, and between two letters drawn as one, such as lam and alef. There the row goes on from the last letter
  that starts before the caret, which is also where the text area draws it.
  In a Hebrew or Arabic line, `layout_cursor` also took the place on the wrong side of the letter. So at most
  places Up and Down went one letter too far back or forth. Without a cure for that, the change above would
  have made it so at the start of a line too. The same goes for a word that runs against its line, such as a
  number in a Hebrew one. `Motion::LayoutCursor` finds the place in the text again, so it has to look at the
  direction too: in front of such a letter is its end.
  A letter can have several glyphs, such as one for each accent. They count as one letter, so that the caret
  is in front of all of them or behind all of them.
  Page Up and Page Down are a row of single steps, and each step looks for the caret from the start of its
  line. Now that the caret can stay where it is, they stop at the first step that does not move it. If not,
  Page Down in the last row of a line of 500 KB would take 0.1 s instead of 3 ms.
- **Words that no font has (#486).** For each word with a character that the first font lacks, all other
  fonts are tried until one has it. If none has, that is every font of the computer, again for each such word.
  With 678 fonts that takes 3 to 5 ms, so a line of 10,000 rare Chinese characters (U+31350), each a word of
  its own, took 27 to 31 s in a release build. It now takes 0.03 s.
  `FontSystem` remembers what no font has. That is kept by cluster, which is a character with the marks on it,
  because the marks have to be in the same font. The family, the style, the stretch and the weight of the text are
  kept with it, because the fonts to try are chosen by them. So are the direction and the script of the word. They
  decide whether a bracket is mirrored, and whether a letter is put together from its parts or taken apart: in a
  word that starts with a Korean letter, harfrust does not put a letter and its accent together. All of it is
  forgotten when a font is loaded. After 10,000 clusters, those of the same font, direction and script are.
  A cluster can also be missing because of its neighbours. In Devanagari, for example, a syllable is drawn as
  one, so if a font lacks one letter of it, the others are missing too. So a cluster counts only if each font
  lacks one of its characters. If not, `क्षि` turns into boxes after a syllable with a letter that no font has.
  A font also has a character if it has all its parts, because harfrust then draws it from them: U+212A, the sign
  for Kelvin, is a K. swash knows the parts, so without the feature `swash` this is not looked at.
  Joiners, variation selectors and all other characters that harfrust hides do not count as missing: nobody sees
  them, and many fonts do not list them. The list is the one of `is_default_ignorable` in harfrust.
  Three things about clusters are easy to get wrong. If a word begins with a mark, harfrust puts later marks into
  that first cluster. So a cluster with fewer glyphs than characters is left out. That also leaves out a letter
  that is drawn as one with its accent and has a second mark that no font has: it is looked for again in each
  new word. A cluster with more glyphs is not left out, because the Thai letter U+0E33 is drawn as two. And in some
  Tamil, Malayalam and Gurmukhi words the clusters are not in order, so that one ends before it starts.
  The first time takes about as long as before, and up to a fifth longer for a word of many characters that no
  font has. So 2,000 different ones still take 4 to 6 s, and one run of 200,000 zero bytes 7 s with 334 fonts that
  all lack them.
  The picture stays the same, except in very rare texts. With the font of the app and two others at a time, 30
  million random texts that mix scripts were the same. Without the font of the app, 2 of 110 million had one box
  more. [The second review](../../docs/critiques/2026-12-27-486-full-2.md) says which.

- **All lines when a text is opened (#162).** cosmic-text lays out the lines from the top of the view down to its
  height. `Buffer::new_empty` starts without a height, and that counts as endlessly high. iced puts the text in
  before it gives the buffer a size, so every line was laid out, and once more when the font came. Now a new
  buffer has the height 0 until it gets a size. All texts of iced but the one of the editor set a size first.
  Until then nothing is laid out, not even the first line. iced sets the font, the size of the letters, and the
  wrapping before the size of the view, so a very long line was laid out several times for nothing.
  Code that never sets a size sees nothing. It has to call `set_size` with `None`.
- **All lines when the size changes (#139).** `relayout` laid out each line that had a layout. All three functions
  that call it lay out the lines on screen right after, so it is enough to forget the old layout.
- **All lines that were on screen once (#162, #721).** They stayed laid out, and that needs many times the memory of
  the text. The `prune` of `shape_until_scroll` does not help: it keeps the memory of each line for its next layout. Now the buffer
  counts the bytes that it lays out. After 256 KB, `shape_until_scroll` lets all lines that are not on
  screen give their memory back (ADR-0314). Their colours go too, which are attribute spans, and all of such a line
  then has the default attributes (ADR-0318). So whoever sets spans has to look whether a line in view still
  has them, as our editor does. In a text that sets them only once, as with iced's `rich_text`, they would be
  gone after 256 KB. The app has no such text.
- **One row more than fits (#162).** `shape_until_scroll` adds up the heights of the rows until the view is full,
  but iced divides the height of the view by that of a row. Because of rounding, iced can count one row more, and
  then it panics, because that row is not laid out. With the rows of the app, this happened at every 91st height
  of the view. Behind a line of many thousand rows, it can be several rows, because the heights add up to a number
  so large that each row is rounded too. Now `shape_until_scroll` counts the rows as iced does, and goes on
  until there are as many as iced asks for.

- **Words that only a font far down the list has (#436).** If the font of the text lacks a letter, the others are tried one
  after the other until one has it, and that again for each word. In Japanese nearly each letter is a word of its
  own. cosmic-text has a memory for shaped words, the feature `shape-run-cache`, but it is switched off. The copy
  switches it on (ADR-0308) and cures four faults:
  - The direction of a word was not part of the key. A `<` from an English text would have looked the wrong way in
    a Hebrew one.
  - Nothing was ever forgotten unless somebody called `trim`, and iced does not. Now `insert` counts the bytes. If
    there is no room for a word in 64 MB, all others are forgotten first. A word that is too large even alone is not
    kept.
  - A font that was loaded later was not noticed. Now `FontSystem::db_mut` empties the memory.
  - Its table had no random seed. A text can be made of words that all have the same hash, and then each is compared
    with all others: a file of 430 KB took 47 s to open. Now it is the table of the standard library, with its seed.

  How wide a tab is, the order of the letters in a Hebrew line, and where each letter starts are all worked out
  after the memory, on a copy.

- **A row on the highest level of direction (#720).** Signs can open one part of a text inside another, up to a level of
  126. To put the words of a wrapped row in order, `reorder` looks for the lowest level in it that runs from right to
  left, and it panicked if there was none. If all of the row is on level 126, there is none, but then there is also
  nothing to turn around.

- **The column of Up and Down (#557).** `cursor_x_opt` holds the column in which Up and Down started, so that the
  caret comes back to it after a short line. Only the keys that move the caret changed it, so after a click or after
  typing, Down went back to an older column. Now `set_cursor` forgets it if it moves the caret, and `action` does
  after everything but a movement and a scroll. If `set_cursor` leaves the caret where it is, the column stays:
  that is what iced does when Down only ends a selection that was made with Shift and Down.

- **The same font on Windows and macOS (#706).** `windows.rs` and `macos.rs` compare the whole tag too. They now ask
  `han_region` in `font/fallback/mod.rs`, which reads the tag as `8306435` does. It is a function of its own, and
  public, so that our test can try it on every system. `unix.rs` stays as the authors wrote it.

Its authors have solved only one of these thirteen by themselves: since their change #483, which is in 0.19.0, a new
size lays out only the lines on screen (#139). iced 0.14 cannot use that, because the functions it calls have
changed (ADR-0296). The other twelve are neither in 0.19.0 nor on the main branch (`f9a7e68`, still the newest commit
on 2026-12-31). Two of them are known there, and both were open on that day:

- [#568](https://github.com/pop-os/cosmic-text/issues/568) reports the direction in the memory for words, the first of
  the four faults of #436.
- [#570](https://github.com/pop-os/cosmic-text/pull/570) stops Page Up and Page Down at the ends of the text, which is
  a part of #499.

None of our fixes has been offered to them yet. #713 collects what could go to them. They accept no
generated code or text, so each fix has to be written anew for them.

### The rows of lines that are not on screen

`Buffer::rows_of` is new (#461, ADR-0297). With wrapping on, only a line that is laid out tells how many rows it
takes. For any other, this estimates them from the length of the line and from how wide the text was that was on
screen last. `shape_until_scroll` keeps that width in the field `width_per_byte`. The scrollbar of the app and
`Action::Scroll` both ask here, so that they count in the same way. The app needs this for its scrollbar, so there
is nothing here to offer to the authors.

### Tabs of four columns

cosmic-text draws a tab eight columns wide, but the text operations of the app count four (#470,
ADR-0266). cosmic-text has `Buffer::set_tab_width` for that. The app cannot call it: iced does not pass a
width on, and `iced_graphics::text::Editor::buffer` lends the buffer only for reading. So the copy starts
with four. There is nothing here to offer to the authors.

## What differs from the release

The exact difference is in [`notepad-extra.patch`](notepad-extra.patch). In words:

- **`src/shape.rs`** has the commit `1e0074c`, unchanged. Only its line numbers differ.
  - The `assert_eq!(line_rtl, rtl)` in `ShapeLine::build` is gone.
  - All paragraphs are built with the direction of the first one (`rtl`) instead of their own. So
    the whole line is laid out in that direction, and each word in it still reads its own way.
  - The doc comments on `ShapeLine::new` and `ShapeLine::build` no longer have a `# Panics` section
    and describe this instead.
  - Our own addition is a comment, `// NOTEPAD-EXTRA(#149): …`, above the loop, so that
    `rg NOTEPAD-EXTRA vendor/` finds it.
- **`src/shape.rs`** also has the commit `2b4c6be`, unchanged except for the list of imports at the top
  and two comments with `NOTEPAD-EXTRA(#294)`. `shape_fallback` returns the missing characters as a set,
  and `shape_run` puts the glyphs of the next font in all at once and sorts them.
- **`src/shape.rs`**, **`src/font/system.rs`**, **`src/font/fallback/mod.rs`** and **`src/font/mod.rs`**: `shape_run`
  leaves out what is in `FontSystem::without_font` and adds to it (#486).
- **`src/shape.rs`**: `reorder` returns the row as it is if there is no level from right to left (#720).
- **`src/shape_run_cache.rs`**, **`src/shape.rs`** and **`src/font/system.rs`**: `ShapeRunKey` has the field `rtl`, and
  `ShapeRunCache` has a limit, a table with a random seed, and the function `clear` (#436).
- **`src/font/fallback/unix.rs`** has the commit `8306435`, unchanged, with a `NOTEPAD-EXTRA(#706)` comment.
- **`src/font/fallback/windows.rs`** and **`macos.rs`** choose by `han_region`, which is in
  **`src/font/fallback/mod.rs`**. That file and **`src/font/mod.rs`** also make `han_region`, `HanRegion` and
  `Script` public, for our test (#706).
- **`src/lib.rs`** has the type `HashSet`, from the commit `2b4c6be`.
- **`src/edit/editor.rs`**: `delete_range` takes the lines out with one `drain`, and `insert_at` puts
  them in with one `splice` (#469). `Action::Scroll` skips whole lines on a long way (#284). `set_cursor` and
  `action` forget `cursor_x_opt` (#557).
- **`src/buffer.rs`** has the commits `83e8bd2` and `5651c2d`, unchanged: `shape_until_scroll` starts by bringing
  the scroll position back to the last line (#284), and goes on from there (#162). Our own changes are that
  `Motion::PreviousWord` goes through the words forwards (#321), that `Buffer::new_empty` sets `tab_width` to 4
  instead of 8 (#470) and `height_opt` to 0 instead of `None` (#162), that `shape_until_scroll` does nothing before
  there is a size (#162), that `relayout` only forgets (#139), that lines out of sight are forgotten, with the field `laid_out` (#162), that as many rows are laid out as iced asks for (`rows_of_iced`, #162),
  the function `rows_of` with the field
  `width_per_byte` (#461), and `layout_cursor`, `Motion::LayoutCursor`, `Motion::Up`, `Motion::Down` and
  `Motion::Vertical` (#499).
- **`src/buffer_line.rs`** has the function `forget` (#162, #721).
- **`Cargo.toml`** is the published one without the sections `[[test]]`, `[[bench]]`,
  `[dev-dependencies.*]` and `[profile.test]`. They are only for building cosmic-text on its own, and
  name files that are not copied here. A `NOTEPAD-EXTRA(#149)` comment at the top says so. The feature
  `shape-run-cache` is one of the default ones (#436). It asks for harfrust 0.4.1 and skrifa 0.39 (#719).
- **Not copied** are the tests, benches, examples, fonts, screenshots and helper scripts of the
  package (5.6 MB). The rest of `src/`, both licence files, `README.md` and `CHANGELOG.md` are
  unchanged.
- **Ours** are this file, `notepad-extra.patch` and `upstream.toml`, which holds the name, version and
  crates.io sha256 of the release.

## Checking the copy

`bash scripts/vendored-crates.sh check` downloads cosmic-text 0.15.0 from crates.io and checks it
against the sha256 in `upstream.toml`, which is the checksum that `Cargo.lock` held before the patch.
Then it applies `notepad-extra.patch` and compares the result with this directory, file by file. CI
runs it in the `core` job of `native-ci.yml`. It fails if somebody edits a file here without changing
the patch, or if the patch no longer applies.

To change the copy, edit the files. Then make the patch again with
`git diff --no-index --no-prefix a b`. `a` holds the files of the release that we copied, and `b` this
directory without our three files.

## Licence

`MIT OR Apache-2.0`, like the original. `LICENSE-MIT` and `LICENSE-APACHE` are kept here unchanged.
The top-level `THIRD-PARTY.md` lists this copy, for people who check the licences of a package.

## What it means for packages and checks

- **`Cargo.lock`:** the entry for `cosmic-text` has no `source` and no `checksum`, because it stands
  for this directory. `scripts/vendored-crates.sh check` takes the place of the checksum.
- **`scripts/packaging-deps.sh`:**
  - Gentoo's `CRATES=` list names what is downloaded from crates.io, so cosmic-text is not on it. The
    copy comes with our source.
  - The `bundled(crate(…))` list for the RPM still names it, because it is part of the program.
  - The report for Debian marks it as PATCHED.
- **`scripts/license-audit.sh`:** nothing changes. It lists every package that is not ours, wherever
  it comes from, and the licence is the same.
- **`cargo audit`** compares only packages from crates.io, so on its own it skips this copy.
  `bash scripts/vendored-crates.sh audit` runs it with a copy of `Cargo.lock` in which cosmic-text
  comes from crates.io, so a known problem in 0.15.0 still fails CI. `audit.yml` does this on every
  PR, and `audit-weekly.yml` every week.
- **Debian (#7)** builds with its own packages of the crates, so it would have to apply
  `notepad-extra.patch` to its `rust-cosmic-text`.

## When to drop it

Delete `vendor/cosmic-text` and the `[patch.crates-io]` entry as soon as the iced we use depends on a
cosmic-text release with `1e0074c`, `2b4c6be`, `83e8bd2`, `5651c2d`, `7051682`, `8306435`, and #483, and with fixes for #469, #321,
#284, #499, #486, #436, #557, #706, and #720, gives a text its size before it lays it out and forgets lines out of sight (#162), lays out as many rows as iced asks for (#162), and lets the app choose how wide a tab
is. iced's main branch still lays out a new text without a size (2026-12-31). Something else then has to switch on
`shape-run-cache`, for example a line for cosmic-text in `crates/iced/Cargo.toml`. The estimate of `rows_of` has to
move into the app, and a long scroll has to count in the same way. Then regenerate `Cargo.lock` and run
`scripts/packaging-deps.sh`. The tests for #149, #294, #469, #321, #284, #499, #486, #470, #162, #139, #461, #436,
#719, #720, #557, and #706 in `crates/iced/src/text_editor.rs` must still pass.
