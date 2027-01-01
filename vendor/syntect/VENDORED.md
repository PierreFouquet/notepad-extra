# Vendored crate: `vendor/syntect`

This is **syntect 5.3.0**, which works out the colours of a text. `[patch.crates-io]` in the root `Cargo.toml`
makes the workspace use it instead of the release on crates.io. It is a dependency and not a member of the
workspace (`exclude = ["vendor"]`), so our formatting, clippy and tests do not run on it. Why we have a copy:
ADR-0319.

## What differs from the release

- **Not copied** are `assets`, `benches`, `examples`, `tests`, and the files that only its authors need, such as
  the changelog. `assets` holds syntect's own languages and themes. Without it, the features `default-fancy`,
  `default-onig`, `default-syntaxes` and `default-themes` do not compile, so our crates name the features that
  they need one by one.
- **Ours** are this file, `notepad-extra.patch` and `upstream.toml`, which holds the name, version and
  crates.io sha256 of the release.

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
