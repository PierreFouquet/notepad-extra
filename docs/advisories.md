# Ignored advisories

CI checks every dependency against the [RustSec](https://rustsec.org) database of security
advisories. Each one listed in [`.cargo/audit.toml`](../.cargo/audit.toml) is ignored there on
purpose. This page says why, and when the entry goes. Why it works this way: ADR-0100.

## Adding one

1. Try to fix it first. If a newer version of a direct dependency lifts it, take that version. Only
   what we cannot fix from this repository is ignored.
2. Find out whether the app can be hit by it: which dependency brings the crate in, and what the app
   feeds it.
3. Add the number to `.cargo/audit.toml`, and a section here with the crate and its version, the way
   it gets into the app, the reason it is accepted, and the condition that ends it.

An entry that nobody can justify is removed, not renewed.

## Checking the list

Look at every entry whenever `Cargo.lock` is regenerated. A newer release may have made one
unnecessary, and an entry that has outlived its reason hides the next problem.

## The list today

All three say that a crate is no longer maintained. None describes a weakness that somebody could
use. None of the crates is a direct dependency, so we cannot replace them. The crates that use them
have to move first.

### RUSTSEC-2025-0141

- **Crate:** bincode 1.3.3, unmaintained.
- **Comes in through:** `syntect`, which uses it to load the grammars and themes that are built into
  the app.
- **Goes when:** syntect stops using it. Its main branch uses another crate, `serde-wincode`, but no
  release does yet.

### RUSTSEC-2026-0192

- **Crate:** ttf-parser 0.25.1, unmaintained.
- **Comes in through:** `fontdb`, used by cosmic-text, used by iced. It is part of what draws text.
- **Goes when:** cosmic-text moves to a font parser that is maintained.

### RUSTSEC-2024-0320

- **Crate:** yaml-rust 0.4.5, unmaintained.
- **Comes in through:** `syntect`, which reads grammars in the `.sublime-syntax` format with it. Only the build and the
  tests do that, so it is not in the app.
- **Goes when:** syntect stops using it. Its main branch uses another crate, `yaml-rust2`, but no release
  does yet.
