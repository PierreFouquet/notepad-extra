# Vendored crate: `vendor/syntect`

This is **syntect 5.3.0**, which works out the colours of a text. `[patch.crates-io]` in the root `Cargo.toml`
makes the workspace use it instead of the release on crates.io. It is a dependency and not a member of the
workspace (`exclude = ["vendor"]`), so our formatting, clippy, and tests do not run on it. Why we have a copy:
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
  The limit does not help if two contexts `include` each other, because then syntect never gets as far as a step. None
  of the app's languages has such a circle. Their main branch has a fix for it, which came from [change
  709](https://github.com/trishume/syntect/pull/709) and went in with 705.
- **A corrected line that stops a warning (#716).** `Parser` is now `Parser<'_>` in one line, as in commit
  `6b6f2a6e` on the main branch of syntect's authors. It changes nothing in the app. Without it, every build shows a
  warning, because cargo hides those only for crates from crates.io.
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
takes five to seven minutes:

```sh
PROPTEST_CASES=12000 cargo test --release -p notepad-syntax --test every_line_ends
```

There may be another 5.x before that, with newer dependencies ([their issue
737](https://github.com/trishume/syntect/issues/737)). If it comes without the limit, the copy moves to it, because we
stay on the newest release (ADR-0214). We have offered them the limit for 5.x in [pull request
739](https://github.com/trishume/syntect/pull/739), which goes into their branch for 5.x if they take it (#729).

To take the copy out:

1. Delete `vendor/syntect`, and its line under `[patch.crates-io]` in the root `Cargo.toml`.
2. Ask for the new version in `crates/syntax/Cargo.toml` and `crates/iced/Cargo.toml`. From 6.0.0 on, `parse_line`
   returns a struct instead of a list, and that can also correct lines that were read before (`replayed`). So
   `crates/iced/src/highlight.rs` and the tests that call `parse_line` have to be changed for it. They also plan that
   6.0.0 reads only lines that end in `\n` ([their issue 394](https://github.com/trishume/syntect/issues/394)), and we
   give it lines without one. Then `crates/syntax/build.rs` has to change too, and the colours of a line also cover its
   `\n`. Their open [change 736](https://github.com/trishume/syntect/pull/736) does this, and has a `MIGRATION.md` with
   the rest.
3. Search the repository for `vendor/syntect`, `ADR-0319`, and "syntect (MIT)", and correct what still names the copy,
   such as `THIRD-PARTY.md`, the licence part of `README.md`, and three places in `AGENTS.md`.
4. Do what §6 of `AGENTS.md` says under "Dependencies", which makes the lockfiles and the lists in `packaging/` again.

## Checking and changing the copy

`bash scripts/vendored-crates.sh check` downloads the release, checks its sha256, applies
`notepad-extra.patch`, and compares the result with this directory, file by file. CI runs it in the `core` job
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
