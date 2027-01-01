# Vendored crate: `vendor/syntect`

This is **syntect 5.3.0**, which works out the colours of a text. `[patch.crates-io]` in the root `Cargo.toml`
makes the workspace use it instead of the release on crates.io. It is a dependency and not a member of the
workspace (`exclude = ["vendor"]`), so our formatting, clippy and tests do not run on it. Why we have a copy:
ADR-0319.

## What differs from the release

The exact difference is in [`notepad-extra.patch`](notepad-extra.patch). Each change is marked
`// NOTEPAD-EXTRA(#716)`. The limit is in `src/parsing/parser.rs`, and the corrected line in
`src/parsing/yaml_load.rs`.

- **A limit for rules that get no further (#716).** The rules of a language can `push` or `set` a context without
  reading a letter. Some do that in a circle, and then `parse_line` never came back. Now it counts such steps at each
  place. After 33 of them it leaves the rest of the line alone, and the next line goes on from the context that was
  reached. A `pop` does not count, because each one takes a level away, so they end by themselves. At the first letter
  of a file, one of the 33 is syntect's own step into the language.
  This is the limit of syntect's authors: commit `019797f3` in their
  [change 705](https://github.com/trishume/syntect/pull/705), which went into their main branch with `debf8875`. Theirs
  also counts `branch` and `fail`, and since [change 725](https://github.com/trishume/syntect/pull/725) it stops at a
  `pop` that takes nothing away. 5.3.0 has none of these. It turns an `embed` into a `push`, so that one counts here
  too.
- **A corrected line that stops a warning (#716).** `Parser` is now `Parser<'_>` in one line, as on the main branch of
  syntect's authors. It changes nothing in the app. Without it, every build shows a warning, because cargo hides those
  only for crates from crates.io.
- **Not copied** are `assets`, `benches`, `examples`, `tests`, and the files that only its authors need, such as
  the changelog. `assets` holds syntect's own languages and themes. Without it, the features `default-fancy`,
  `default-onig`, `default-syntaxes`, and `default-themes` do not compile, so our crates name the features that
  they need one by one.
- **Ours** are this file, `notepad-extra.patch`, and `upstream.toml`, which holds the name, version, and
  crates.io sha256 of the release.

## When it can go

With a release of syntect that has this limit, which should be 6.0.0. `two-face` has to be ready for that release too,
because the app takes most of its languages from there. The tests in `crates/syntax/tests/every_line_ends.rs` stay, and
have to pass with it. Run them once with many random texts as well, because the usual 256 seldom find such a place. That
takes about ten minutes:

```sh
PROPTEST_CASES=12000 cargo test --release -p notepad-syntax --test every_line_ends
```

There may be another 5.x before that, with newer dependencies ([their issue
737](https://github.com/trishume/syntect/issues/737)). If it comes without the limit, the copy moves to it, because we
stay on the newest release (ADR-0214). We have not offered them the limit for 5.x.

To take the copy out:

1. Delete `vendor/syntect`, and its line under `[patch.crates-io]` in the root `Cargo.toml`.
2. Ask for the new version in `crates/syntax/Cargo.toml` and `crates/iced/Cargo.toml`.
3. Search the repository for `vendor/syntect`, `ADR-0319`, and "syntect (MIT)", and correct what still names the copy,
   such as `THIRD-PARTY.md`, the licence part of `README.md`, and three places in `AGENTS.md`.
4. Do what §6 of `AGENTS.md` says under "Dependencies", which makes the lockfiles and the lists in `packaging/` again.

## Checking and changing the copy

`bash scripts/vendored-crates.sh check` downloads the release, checks its sha256, applies
`notepad-extra.patch` and compares the result with this directory, file by file. CI runs it in the `core` job
of `native-ci.yml`.

To change the copy, edit the files. Then make the patch again with `git diff --no-index --no-prefix a b`. `a`
holds the files of the release that we copied, and `b` this directory without our three files.

## Licence

MIT, like the original. The text is in [`LICENSE.txt`](LICENSE.txt).

## What it means for packages and checks

It is the same as for our copy of cosmic-text: `Cargo.lock` has no `source` and no `checksum` for it, it is not
in Gentoo's list of downloads, and `scripts/vendored-crates.sh audit` looks for known problems in the release.
[`vendor/cosmic-text/VENDORED.md`](../cosmic-text/VENDORED.md#what-it-means-for-packages-and-checks) has the
details. A distribution that builds with its own packages of the crates, such as Debian (#7), has to apply
`notepad-extra.patch` to its `syntect`.

The fuzz targets in `crates/core/fuzz` are a workspace of their own and use the release. They colour nothing.
