<!--
Thanks for contributing to Notepad Extra!

This one template covers both regular changes and plugin submissions.
👉 Fill in "All PRs" below, then:
     • Code / docs / packaging change  → delete the "Plugin submission" section
     • Submitting a plugin             → fill in "Plugin submission" as well
-->

# All PRs

## What & why

<!-- A clear description of the change and the problem it solves. -->

Closes #

Spec: <!-- docs/specs/<area>.md, with the accepted row this PR carries out -->

## Type of change

- [ ] Bug fix (non-breaking change that fixes an issue)
- [ ] New feature (non-breaking change that adds functionality)
- [ ] Breaking change (fix or feature that changes existing behaviour)
- [ ] Refactor / internal (no user-visible behaviour change)
- [ ] Docs / packaging / CI only
- [ ] Plugin submission (also fill the Plugin section below)

## Test-driven Definition of Done

Tests come before the code (ADR-0103), and what the app does is in the core, where a test needs no
window. Tick the kinds of tests that fit this change, and say why the others do not.

- [ ] **Unit tests** in the core.
- [ ] **Property-based tests** (`proptest`) where the input varies.
- [ ] **Stress tests** for extreme use: huge files, one endless line, thousands of tabs, hostile search patterns, binary files, the same action many times.
- [ ] **Edge and error tests**: cancelled dialogs, missing or forbidden files, input out of range.
- [ ] **Fuzz targets** (`cargo-fuzz`) for anything that parses or decodes bytes, or N/A.
- [ ] For a bug fix: a **regression test** that fails before this change and passes after it.

## Checks on your machine

`AGENTS.md` §6 has all commands. Run them with the newest stable Rust (`rustup update stable`).

- [ ] `cargo fmt --all -- --check` is clean, and so is `cargo fmt --manifest-path crates/core/fuzz/Cargo.toml -- --check`.
- [ ] `cargo clippy --locked --workspace --all-targets -- -D warnings` is clean.
- [ ] `cargo test --locked --workspace --all-targets` passes. For a small change the affected crates are enough, named here: …
- [ ] Coverage is at least 99 %, in total and in each file: `bash scripts/coverage.sh`, and with `PROPTEST_CASES=1` too.
- [ ] The fuzz targets still build: `cargo metadata --locked --manifest-path crates/core/fuzz/Cargo.toml` and `cargo check --locked --manifest-path crates/core/fuzz/Cargo.toml` pass. The lockfile there is made again if the core's dependencies changed.
- [ ] Dependencies touched: `LICENSE_AUDIT_ONLINE=1 bash scripts/license-audit.sh --check`, `PACKAGING_DEPS_ONLINE=1 bash scripts/packaging-deps.sh --check`, `bash scripts/no-c-code.sh` and `cargo audit` are clean, and so are `bash scripts/vendored-crates.sh check` and `audit` if `vendor/` changed. A library that the app loads while it runs is in the deb and rpm lists. Or N/A.
- [ ] Shell touched: the window opens, `bash packaging/smoke-linux.sh binary target/debug/notepad-extra`. Or N/A.
- [ ] Planning docs: `bash scripts/planning-docs.sh --check` passes.
- [ ] Packaging files touched: `appstreamcli validate --no-net …` and `desktop-file-validate …` pass. The `packaging.yml` jobs are green on the PR.

## Reviews

`AGENTS.md` §2 "Reviews": two full reviews, then one review per part of the change (up to four), fixing between rounds.

- [ ] Two full reviews ran, the second after the first one's fixes. Critiques: `docs/critiques/…`
- [ ] Chunked reviews ran, one per part. Critiques: `docs/critiques/…`
- [ ] The list of personas, with a reason for each, was made before the first round, and the critiques have it. A coding agent showed it to the person it works for and waited for the answer.
- [ ] Findings outside the change were fixed here under their issue, or filed as their own issue: …

## Design and decisions

- [ ] What the user sees follows `docs/design/app.md`. A new element was accepted with its spec, or N/A.
- [ ] The code follows `docs/design/code.md`.
- [ ] New and changed texts follow `docs/writing.md`.
- [ ] Every decision this PR makes has an ADR, and none is explained only in a comment, or N/A.

## Project constraints

- [ ] **Offline:** the app still never uses the network, not for fonts, statistics or updates, and it can still be built without one.
- [ ] **All systems:** it works on Windows and macOS as well as on Linux, on both kinds of processors.
- [ ] **Name and licence:** the app id `io.github.PierreFouquet.NotepadExtra`, `GPL-3.0-or-later` and the packaging files (`.desktop`, `metainfo.xml`, icons, man page) are unchanged, unless this PR is about them.
- [ ] **Other people's code:** each change to it is marked and listed in its `VENDORED.md`, and its licence and authors are still named.

## Screenshots / notes

<!-- For a change you can see: a picture from before and after. Anything reviewers should know. -->

---

<!-- ===================================================================== -->
<!-- DELETE EVERYTHING BELOW THIS LINE IF THIS IS NOT A PLUGIN SUBMISSION.  -->
<!-- ===================================================================== -->

# Plugin submission

<!--
Plugins are not built yet (#6). The plan is in ADR-0010, ADR-0011 and ADR-0012: official plugins
are Rust modules in this repository, all others are sandboxed Rhai scripts.
-->

## Plugin

- **Name:**
- **What it does (one line):**
- **Tier:**
  - [ ] **Official**: a Rust module, part of this repository and of the program
  - [ ] **Unofficial**: a [Rhai](https://rhai.rs) script that the app loads

## Capability manifest (`plugin.toml`)

- [ ] A `plugin.toml` names the plugin and **everything it needs to be allowed**.
- [ ] It asks for nothing that it does not use.

<!-- Paste the plugin.toml here: -->
```toml

```

## Security (required)

Other people will run this plugin, so all of these have to be true. Reviewers check each one, and a
plugin that fails one is not merged.

- [ ] **Offline.** It never uses the network: no HTTP, sockets, DNS, statistics or update checks.
- [ ] **No spying on input.** It records no keystrokes and sees only the events that the app gives it.
- [ ] **No secret copying of data.** It reads, keeps or passes on documents, the clipboard, environment variables, passwords or facts about the system only if its purpose needs that and `plugin.toml` says so.
- [ ] **Files only where allowed.** `plugin.toml` names every path it reads or writes, and it touches no other.
- [ ] **No way out of the sandbox.** A Rhai plugin starts no programs and loads no native code. A Rust plugin has no `unsafe` or FFI, unless it is explained below.
- [ ] **Readable.** Nothing in it is minified, encoded or packed, so a person can review it.
- [ ] **Keeps to the limits.** It does not raise or switch off the limit on operations (`set_max_operations`), and it never makes the app hang.

If it needs more than that, say why this is necessary and safe:

<!-- for example: "reads ~/.config/<plugin>, where it keeps its settings" -->

## Plugin testing & licensing

- [ ] It **loads, runs and unloads**, and leaves nothing behind.
- [ ] It was tried with a permission refused, with broken input and with an action cancelled.
- [ ] Its licence fits `GPL-3.0-or-later`, other people's work in it still has its licence and authors, and I am allowed to contribute it.

## How to try it

<!-- How a reviewer can load the plugin and try it, with an example file if that helps. -->
