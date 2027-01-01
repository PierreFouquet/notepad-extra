# Other people's work in this repository

Notepad Extra is licensed under `GPL-3.0-or-later` (see [LICENSE](LICENSE)). It contains a little code,
a few language files and one font family by other people, copied into this repository. This file says what
that is, where it comes from and which licence it has. It is written for the people who check licences for
the distributions (#7, #8, #17, #47).

The other crates we use are not copied here. Cargo gets them when it builds the app, and
[packaging/CRATE-LICENSES.md](packaging/CRATE-LICENSES.md) lists the ones in the Linux build with their
licences. Crates that only Windows or macOS needs are not on it (ADR-0265).
[`scripts/license-audit.sh`](scripts/license-audit.sh) makes that list, and checks the licences of all
crates, those for Windows and macOS too.

The packages carry the licence texts of everything that is built into the app, in
[packaging/THIRD-PARTY-LICENSES.txt](packaging/THIRD-PARTY-LICENSES.txt). The same script makes it, and
takes the notice of iced from the end of this file.

## Code

### `crates/iced/src/text_editor.rs`: the `text_editor` widget of iced

- **From:** the crate `iced_widget` of [iced](https://github.com/iced-rs/iced) 0.14. It was first copied
  from 0.14.0, and the workspace now uses 0.14.2.
- **Licence:** MIT, Copyright 2019 Héctor Ramón, Iced contributors. The notice is at the top of the file,
  as the licence asks, and the text is below.
- **Our changes:** scrollbars (#34), line numbers, the band on the current line and matching brackets (#41),
  a selection that stays visible without focus (#33), and more. All of them are listed in
  [crates/iced/VENDORED.md](crates/iced/VENDORED.md), with how to move to a newer iced. In the file they are
  marked `// NOTEPAD-EXTRA(#NN)`.
- **With the GPL:** MIT code may be part of a GPL program. The parts by iced keep the MIT notice.

### `vendor/cosmic-text/`: cosmic-text 0.15.0 with some fixes

- **From:** [cosmic-text](https://github.com/pop-os/cosmic-text) **0.15.0** as published on crates.io
  (`c82ee1c` in its repository). `[patch.crates-io]` in the root `Cargo.toml` makes the workspace use this
  copy.
- **Licence:** MIT OR Apache-2.0. Both texts, `LICENSE-MIT` and `LICENSE-APACHE`, are in the folder.
- **Our changes:** some commits by its own authors that are not in 0.15, and small changes of our own.
  [vendor/cosmic-text/VENDORED.md](vendor/cosmic-text/VENDORED.md) explains each of them, and says when the copy
  can go. Tests, benches, fonts and screenshots are left out.
  `vendor/cosmic-text/notepad-extra.patch` has the exact difference, and CI compares the copy with the
  release plus that patch.
- **With the GPL:** both licences allow the code to be part of a GPL-3 program.

### `vendor/iced_tiny_skia/`: the painter of iced

- **From:** the crate `iced_tiny_skia` of [iced](https://github.com/iced-rs/iced), **0.14.1** as published on
  crates.io (`df71aa93` in its repository). `[patch.crates-io]` in the root `Cargo.toml` makes the workspace use
  this copy.
- **Licence:** MIT, Copyright 2019 Héctor Ramón, Iced contributors. The package has no licence file, so
  the text is in our `VENDORED.md` in the folder, and below.
- **Our changes:** two fixes that make it faster, and one to what it draws. It leaves out the letters that are
  not near the part it paints (#708), on a Mac it keeps the last picture (#707), and it cuts off an entry of a
  scrolled list that reaches past the list (#354). They are marked `// NOTEPAD-EXTRA(#NN)`, and
  `vendor/iced_tiny_skia/notepad-extra.patch` has the exact difference. CI compares the copy with the release plus that patch.
  [vendor/iced_tiny_skia/VENDORED.md](vendor/iced_tiny_skia/VENDORED.md) says more, and when the copy can go.
- **With the GPL:** MIT code may be part of a GPL program.

### `vendor/syntect/`: the library that works out the colours

- **From:** [syntect](https://github.com/trishume/syntect) **5.3.0** as published on crates.io (`e4670846` in its
  repository). `[patch.crates-io]` in the root `Cargo.toml` makes the workspace use this copy.
- **Licence:** MIT, Copyright (c) 2017 Tristan Hume, Keith Hall, Google Inc and other contributors. The text,
  `LICENSE.txt`, is in the folder.
- **Our changes:** one limit from its authors' main branch, so that it comes to an end in every line, and one
  corrected line that stops a warning (#716). Both are marked `// NOTEPAD-EXTRA(#716)`. Its languages, themes,
  tests, benches, and examples are left out.
  `vendor/syntect/notepad-extra.patch` has the exact difference of the rest, and CI compares the copy with the
  release plus that patch. [vendor/syntect/VENDORED.md](vendor/syntect/VENDORED.md) says more, and when the copy
  can go.
- **With the GPL:** MIT code may be part of a GPL program.

### `crates/syntax/syntaxes/racket/`: the language Racket

- **From:** [sublime-racket](https://github.com/17451k/sublime-racket), the file
  `resources/Racket.sublime-syntax` at
  [`1abb984`](https://github.com/17451k/sublime-racket/commit/1abb984c981d5accbfd99a65ff3b46b04329816b).
- **Licence:** MIT, Copyright (c) 2026 Ilya Shchepetkov. The text is in the folder.
- **Our changes:** none. [README.md](crates/syntax/syntaxes/racket/README.md) in the folder says how to
  take a newer version.
- **With the GPL:** MIT code may be part of a GPL program.

### `crates/syntax/syntaxes/ssh/`: the languages of the SSH files

- **From:** [sublimetext-sshconfig](https://github.com/robballou/sublimetext-sshconfig), the folder
  `syntax` at
  [`0632943`](https://github.com/robballou/sublimetext-sshconfig/commit/06329437990c475a896b9867ebeec86d6fef827a).
- **Licence:** GPL-3.0, Copyright (C) 2014 Rob Ballou, (C) 2018 Michael Lyons. The text is in the folder.
- **Our changes:** a script, `convert.py`, has written them so that syntect can read them.
  [README.md](crates/syntax/syntaxes/ssh/README.md) in the folder lists what it changes.
- **With the GPL:** it is the same licence, but the project says nothing about later versions. So the app
  as a whole could only move to a later GPL without these files, or if their authors agree (ADR-0286).

## Font

### `crates/iced/fonts/dejavu-sans-mono/`: DejaVu Sans Mono

- **From:** the [DejaVu fonts](https://dejavu-fonts.github.io/), through Debian's `fonts-dejavu-core`. The
  files are unchanged.
- **Licence:** the DejaVu Fonts Licence, which is based on Bitstream Vera's. It is permissive and fits the
  GPL.
- **More:** [crates/iced/fonts/ATTRIBUTION.md](crates/iced/fonts/ATTRIBUTION.md) says why it is this font,
  which styles there are, and how a distribution can use its own copy.

## MIT License (iced)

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
