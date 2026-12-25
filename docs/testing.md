# Testing the native rewrite

Test infrastructure for the native (iced) rewrite (#27). Features are built
test-first, with the kinds of tests below: ADR-0103. What the tests guarantee is in
[`specs/tests.md`](specs/tests.md); this file says how to write and run them.

The layers in the table target the pure, UI-free crates `notepad-core` and
`notepad-syntax`. Because `update(State, Message) -> Effect` does no I/O and touches no
window (ADR-0004), they run with **no GPU and no display**.

## Layers

| Layer | Where | Run it |
| --- | --- | --- |
| Unit tests | `#[cfg(test)]` in each `crates/core/src/*.rs` | `cargo test -p notepad-core` |
| Property tests (`proptest`) | per-module `mod tests` in `crates/core/src/*.rs` and `crates/syntax/src/lib.rs` | `cargo test -p notepad-core -p notepad-syntax` |
| Adversarial / stress | `crates/core/tests/stress.rs` | `cargo test -p notepad-core --test stress` |
| Fuzzing (`cargo-fuzz`) | `crates/core/fuzz/` | see below (nightly) |
| Coverage gate | `scripts/coverage.sh` | `scripts/coverage.sh` |

CI wires all of these together in [`.github/workflows/native-ci.yml`](../.github/workflows/native-ci.yml).
The RustSec advisory scan (`cargo audit`, #129) runs from its own
[`.github/workflows/audit.yml`](../.github/workflows/audit.yml) on every PR *and*
weekly (ADR-0196). The supported-OS floor check (`scripts/os-floors.sh`, #177) runs
from its own [`.github/workflows/os-floors.yml`](../.github/workflows/os-floors.yml),
weekly only (ADR-0083). Each has a workflow file of its own because of its `schedule`
(ADR-0109). A change to the floors, the script or the workflow runs the script's two
commands locally (AGENTS.md §6). Its `--self-test` runs the whole check offline: the
date checks on a fixture floors file at fixed dates, and the online half on recorded
endoflife.date answers (and a few made-up ones) served by a stand-in for curl.

## Property tests

`proptest` drives invariants that must hold for *every* input, e.g.:

- No message stream can empty the document list or push `active` out of bounds.
- Loading content then saving reproduces the original bytes exactly (either EOL).
- The `Document`'s cached character / word / line totals, line-start index and
  dirty flag (#126) equal a from-scratch recount after **every** message path
  that rewrites a buffer — edit, undo/redo, replace-next/all, text operations,
  load, reload, save, encoding change — over a "seam" alphabet (newlines,
  apostrophes, CJK, emoji, regional indicators, joiners, combining marks); and
  the indexed `(line, column)` conversions agree with the pure `find::*`
  helpers for any text and any (even out-of-range or mid-glyph) arguments
  (`document.rs` `mod tests`).

## Adversarial / stress

Hundreds of open operations, million-line pastes, and rapid tab churn — asserting
the core stays panic-free and structurally sound, including the catastrophic-regex
guard (`catastrophic_regex_pattern_stays_linear`: the search engine itself is the
guard, ADR-0030) and the #126 cost pins below.

It also pins the per-frame cost the status bar depends on (#126): ten thousand
`status()` + `dirty()` calls on a 200k-line document must finish inside a loose
wall-clock bound (ADR-0158), so a full recount cannot silently return to the redraw
path.

## Fuzzing

Fuzz targets live in `crates/core/fuzz/` and require the **nightly** toolchain
plus `cargo-fuzz`:

```sh
rustup toolchain install nightly
cargo install cargo-fuzz
for target in $(cargo fuzz list --fuzz-dir crates/core/fuzz); do   # the same loop CI runs (#98)
  cargo fuzz run --fuzz-dir crates/core/fuzz "$target" -- -max_total_time=15
done
```

- `update_sequence` — arbitrary `Message` streams through `update`; asserts the
  no-panic / in-bounds / non-empty invariants.
- `text_helpers` — EOL detection/join, `basename`, `extension_of`, language
  detection must never panic on any input.
- `edit_diff` — for any pair of strings, `diff` yields an edit that applies and
  inverts back, never splitting a UTF-8 char (#30; now the blockwise scans, #126).
- `find_search` — any pattern + options + text + replacement: compiling never
  panics, searching and replacing stay in bounds (#33).
- `prefs_parse` — `Preferences::from_json` on arbitrary bytes never panics (#38).
- `brackets_match` — `brackets::match_at` on any text + offset returns only valid,
  in-bounds pairs (#41).
- `encoding_decode` — `decode` and `decode_with` on arbitrary bytes never panic or
  error (#50, #59, #103).

The fuzz crate is a **detached** workspace (ADR-0106), so it is never pulled into
`cargo test`. It carries its **own committed `Cargo.lock`**, which the root one does not
cover. CI checks it with
`cargo metadata --locked --manifest-path crates/core/fuzz/Cargo.toml` ahead of the
build (ADR-0197). Because `notepad-core` and `notepad-syntax` are path dependencies
here, changing *their* dependencies makes this lockfile stale too, and CI will fail
until it is regenerated:

```sh
cargo generate-lockfile --manifest-path crates/core/fuzz/Cargo.toml
```

## Coverage gate

```sh
scripts/coverage.sh              # fails under the gate (default 99%)
COVERAGE_GATE=100 scripts/coverage.sh --html   # write an HTML report
```

Requires `cargo install cargo-llvm-cov`. The gate holds for the core and the syntax crate
together and for each of their files: ADR-0104.

The gate must also hold with a single proptest case (ADR-0105):

```sh
PROPTEST_CASES=1 scripts/coverage.sh   # must pass too: no line may rely on a lucky draw
```

CI runs this step too, with `PROPTEST_RNG_SEED=1`. Without that variable the seed is
random, so repeated local runs try other draws.

If that fails, or a file's margin shrinks, find the lines no deterministic test
reaches. Run with no proptest cases at all and read the report:

```sh
PROPTEST_CASES=0 scripts/coverage.sh --text --output-path target/cov.txt   # then look for 0 counts
```

The gate may fail at zero cases. That is expected while a `mod tests` still
holds helpers that only a proptest calls. Look at every line counted 0:

- **A production line**, above `mod tests`, needs a deterministic unit test:
  a synthetic `Message` asserted against `State` and the returned `Effect`s.
- **A test-module line that only a proptest reaches**, such as a "reference"
  oracle, needs one too: call it from a plain `#[test]`.
- **A strategy closure** is reached only when its branch is drawn. Sample the
  strategy with proptest's fixed-seed `TestRunner::deterministic()` and assert
  that every branch comes up, as `the_random_message_stream_reaches_every_kind_of_message`
  does for `app.rs`.

The script first removes what earlier runs left in the build folder (ADR-0199), so a
run never reports lines that only an earlier run reached.

## Render shell (`crates/iced`)

The thin iced shell (#28) does no application logic of its own — it renders the
core's `State` and executes the `Effect`s it returns. Its wiring to the core is
tested **headlessly** (no window, no GPU) in `crates/iced` `mod tests`: driving
`Shell::update` with synthetic messages and asserting the core state and editor
buffer, e.g. typing marks the document dirty, switching tabs swaps the buffer, a
failed read surfaces an error without touching the docs.

`view` is exercised too, and still headlessly: `mod ui_tests` (#70, ADR-0108) uses iced
0.14's [`iced_test`] `Simulator`, which builds the **real widget tree** with the
tiny-skia software renderer (no window, no GPU), finds widgets by their visible
text, synthesises clicks / keystrokes, and returns the `Message`s they emit —
which the tests feed back through `Shell::update`. Each is written to fail if its
widget is missing or mis-wired: clicking **New** opens a second tab, the in-tab
`×` closes a clean tab, **Find** reveals the find bar, **About** opens the modal,
and typing marks the document dirty. Selectors match on text, so these run
unchanged on all three CI OSes, on both chips of each (ADR-0110), with no fonts and no
GPU.

The CI `shell` job additionally starts the built binary on Linux (software
renderer) and waits for the editor's window, on X11 and on Wayland, with
`packaging/smoke-linux.sh binary` — the complementary "the real window actually
comes up" check (ADR-0093) that the headless Simulator does not make. It then ends
the Wayland compositor, which the app must report instead of vanishing (#187).

[`iced_test`]: https://docs.rs/iced_test

## Definition of Done — coverage map

| DoD requirement | Covered by |
| --- | --- |
| Unit tests on pure logic | per-module `mod tests` |
| Property-based tests (`proptest`) | per-module proptests across the core and syntax crates |
| Adversarial / stress | `tests/stress.rs` |
| Edge & error paths | `io.rs` (bad UTF-8, missing file), `text.rs` |
| Fuzz targets (`cargo-fuzz`) | `fuzz/fuzz_targets/*` |
| CI coverage gate (~100% logic) | `native-ci.yml` → `scripts/coverage.sh` |
| Render-shell wiring (headless) | `crates/iced` `mod tests` |
| Render-shell `view` interaction (headless) | `crates/iced` `mod ui_tests` (`iced_test` Simulator) |
| Windowed launch on X11 and Wayland | `native-ci.yml` → `shell` job smoke (`packaging/smoke-linux.sh binary`) |
| Packaged install and launch, on every supported system and in the popular desktops | `packaging.yml` → `packaging/smoke-*` (#44, #190) |
