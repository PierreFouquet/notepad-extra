# How we test

Tests are written before the feature, and every change gets the kinds of tests below that fit it
(ADR-0103). What the tests guarantee is in [`specs/tests.md`](specs/tests.md). This page says how to
write and run them.

`notepad-core` and `notepad-syntax` do no I/O and open no window (ADR-0004), so their tests need no
display and no graphics card. Most tests are there.

## The kinds of tests

| Kind | Where | Run it |
| --- | --- | --- |
| Unit tests | `mod tests` in each file of `crates/core/src` | `cargo test -p notepad-core` |
| Property tests (`proptest`) | the same `mod tests`, those in `crates/syntax/src/lib.rs` and in some files of `crates/iced/src`, and `crates/syntax/tests/every_line_ends.rs` | `cargo test -p notepad-core -p notepad-syntax -p notepad-iced` |
| Stress tests | `crates/core/tests/stress.rs` | `cargo test -p notepad-core --test stress` |
| Fuzzing (`cargo-fuzz`) | `crates/core/fuzz/` | see below, needs nightly Rust |
| The shell, without a window | `mod tests` and `mod ui_tests` in the files of `crates/iced/src` | `cargo test -p notepad-iced` |
| The look of the window | `crates/iced/src/look.rs` | `cargo test -p notepad-iced look::`, see below |
| The real window | `packaging/smoke-linux.sh` | on Linux, with the tools named in `AGENTS.md` §6: `cargo build -p notepad-iced`, then `packaging/smoke-linux.sh binary target/debug/notepad-extra` |
| What goes into the packages | `crates/iced/src/packaging.rs` | `cargo test -p notepad-iced` |
| The packages | `packaging/smoke-*` (#44, #190) | see `AGENTS.md` §6 |
| Coverage | `scripts/coverage.sh` | `scripts/coverage.sh` |

[`native-ci.yml`](../.github/workflows/native-ci.yml) runs all of these on every PR except the
packages, which [`packaging.yml`](../.github/workflows/packaging.yml) installs and opens.

Two checks run every week. Each has a workflow for that which does not run on PRs (ADR-0109):

- [`audit.yml`](../.github/workflows/audit.yml) looks for known problems in our dependencies with
  `cargo audit`, on every PR (#129, ADR-0196).
  [`audit-weekly.yml`](../.github/workflows/audit-weekly.yml) does the same every week.
- [`os-floors.yml`](../.github/workflows/os-floors.yml) checks which systems are still supported, every
  week and never on a PR (#177, ADR-0083). If you change the floors file, the script or the workflow, run
  the script's two commands from `AGENTS.md` §6 yourself. Its `--self-test` works offline, with made-up
  dates and recorded answers from endoflife.date.

## The look of the window

`crates/iced/src/look.rs` measures the window (#673, ADR-0292):

- The text sizes, gaps and paddings in the code are the ones in [`design/app.md`](design/app.md).
- No label is cut off, and rows and edges line up. This is checked in many states of the window, such as
  an open menu or a question, in four widths, and with a short and a very long file name.

What these tests find today is listed in them with its issue. When you fix it, the test fails and says
what to change in it.

If you add a state, such as another question, add it to `states()` there. If that shows something that was
wrong before your change, open an issue and add the label to `CUT_OFF`. A text that may take several rows
has to end in `.` or `?`, or have `a long name` in it.

They do not notice everything:

- Dropdowns are not measured, and neither is the space between two parts. In a window of 800 px the status
  bar is too narrow, so `1 lines` touches the pill behind it and `Reopen as…` is cut off (#244). No test
  says so.
- The test sees which values a file uses, and not where. So it does not notice a padding that is missing,
  or a gap that is on the list but is the wrong one there.
- Where a menu floats in the window is not measured.
- The very long file name has spaces in it. One without spaces is cut off in many places today (#690), and no
  test says so.

A test cannot say whether something looks good. For that, this writes a picture of each state, in both
themes and the four widths, into a folder. It takes one to two minutes on a computer with 16 threads, and
longer with fewer:

```sh
WRITE_PICTURES=/tmp/pictures cargo test -p notepad-iced look::a_picture
```

Give the full path of an empty folder. A picture that is there already is not overwritten, and the test
fails if the new one would look different. A path that does not begin with `/` would start in `crates/iced`.

## Property tests

`proptest` makes up random input and checks that something holds for all of it. For example:

- No series of messages can leave the app without a tab, or make a tab active that does not exist.
- A text with one kind of line ending, LF or CRLF, that is loaded and saved again has the same bytes as
  before.
- The number of characters, words and lines that a `Document` keeps, its line index and whether it has
  unsaved changes are the same as when they are worked out anew (#126). This is checked after every way
  a text can change, and with characters that are easy to get wrong: line breaks, apostrophes, Chinese,
  emoji, flags, accents that are a character by themselves.
- An offset becomes the same line and column through the index as through the slow helpers in `find`,
  even if it is past the end or inside a character.

## Stress tests

They open hundreds of files, paste a million lines, and open and close tabs quickly. The core must not
panic, and its state must still be right.

One of them searches with a pattern that would hang many regex engines
(`catastrophic_regex_pattern_stays_linear`, ADR-0030). Others make sure that something fast stays fast.
For example, `status()` is called a hundred thousand times on a text of 200,000 lines. Counting the words each
time would take far longer than the test allows (#126, ADR-0158).

## Fuzzing

The fuzz targets need nightly Rust and `cargo-fuzz`:

```sh
rustup toolchain install nightly
cargo install cargo-fuzz
for target in $(cargo fuzz list --fuzz-dir crates/core/fuzz); do   # the same targets as in CI (#98)
  cargo +nightly fuzz run --fuzz-dir crates/core/fuzz "$target" -- -max_total_time=15
done
```

| Target | What it tries |
| --- | --- |
| `update_sequence` | Any series of messages. The core never panics, and there is always an active tab |
| `text_helpers` | Line endings, file names and language detection, with any text |
| `edit_diff` | The difference between any two texts can be applied and undone, and never cuts a character in half (#30, #126) |
| `find_search` | Any search, options, text and replacement (#33) |
| `prefs_parse` | Any bytes as a preferences file (#38) |
| `brackets_match` | Any text and position. A pair that is found is a real pair (#41), and a bracket has no partner exactly when it is on the list of those without one (#658) |
| `encoding_decode` | Any bytes, in any encoding (#50, #59, #103) |

The fuzz targets are a workspace of their own (ADR-0106), so `cargo test` never builds them, and they
have their own `Cargo.lock`. If you change the dependencies of `notepad-core` or `notepad-syntax`, that
lockfile is out of date and CI fails (ADR-0197) until you make it again:

```sh
cargo generate-lockfile --manifest-path crates/core/fuzz/Cargo.toml
```

## Coverage

```sh
scripts/coverage.sh              # fails below 99 %
COVERAGE_GATE=100 scripts/coverage.sh --html   # also writes an HTML report
```

This needs `cargo install cargo-llvm-cov`. The limit holds for the core and the languages together, and
for each of their files (ADR-0104).

It must also hold when every property test gets only one random case (ADR-0105). Otherwise a line could
be covered on one day and not on the next. CI runs this too, always with the same random numbers
(`PROPTEST_RNG_SEED=1`). Without that variable you get different ones each time.

```sh
PROPTEST_CASES=1 scripts/coverage.sh
```

If this fails, or a file is close to its limit, find the lines that only random input reaches. Run no
random cases at all and look for the lines that were run 0 times:

```sh
PROPTEST_CASES=0 scripts/coverage.sh --text --output-path target/cov.txt
```

This run may fail, because some helpers in `mod tests` are only called by property tests. What to do
about a line with 0 depends on where it is:

- **In the code of the app:** write a unit test that sends a message and checks the state and the
  effects.
- **In a test helper**, such as the slow version that a fast one is compared with: call it from an
  ordinary `#[test]` as well.
- **In a proptest strategy:** the line runs only when that kind of input is drawn. Draw from the
  strategy with `TestRunner::deterministic()` and check that every kind comes up, as
  `the_random_message_stream_reaches_every_kind_of_message` does in `app.rs`.

The script first deletes what earlier runs have left (ADR-0199), so you never see lines that only an
earlier run has reached.

## The shell

The shell draws the state and carries out the effects (ADR-0004). Its tests open no window:

- **`mod tests`** sends messages to `Shell::update` and checks the state and the text in the editor. For
  example, typing marks the file as changed, and a file that cannot be read gives an error and leaves
  the tabs alone. What `update` returns is a task that nobody runs in a test. Where it matters, send the
  message with `update_and_finish`. It runs the task as iced would, so the test can look at the file
  that was written, or see that the window closes (#267). Three random tests there save real files in
  a temporary folder while another program changes them: `no_content_of_another_program_is_lost_in_any_order`
  with one open file, `every_question_gets_its_turn` with three, and
  `no_text_is_lost_with_new_tabs_and_late_file_pickers` with new tabs that are saved (#600). No test opens
  a file picker: in a test it picks nothing, and a test that plays one sends the message with its answer
  itself.
- **`mod ui_tests`** uses the `Simulator` of [`iced_test`] (#70, ADR-0108). It builds the real widgets,
  finds one by its visible text, clicks it or types into it, and passes the messages on to
  `Shell::update`. So a test fails if a button is missing or does the wrong thing. A click on **New**
  opens a second tab, a click on **About** opens the panel. These tests run on all systems (ADR-0110).

Both draw in the font that the app brings, because `Shell::new` loads it in a test and makes it iced's default
font. A test that needs only an editor makes one with `content_of`, which does the same. If it then puts the
editor into a `Simulator` and sets no font, the text is in Fira Sans, which `iced_test` brings. Letters that
these fonts do not have, such as Hebrew ones, still come from the computer. If it does not have them either,
they are boxes, and the tests pass all the same. So they also run in a bare container (#504). On Linux you can
try that with `bwrap`. Leave out the folders that you do not have:

```sh
bwrap --dev-bind / / --tmpfs /usr/share/fonts --tmpfs /usr/local/share/fonts \
  --tmpfs ~/.fonts --tmpfs ~/.local/share/fonts \
  cargo test --locked --package notepad-iced
```

Neither of them notices when the real window does not open. So CI also starts the built app on Linux and
waits for its window, on X11 and on Wayland, with `packaging/smoke-linux.sh` (ADR-0093). Then it
ends the Wayland display, and the app has to say so instead of vanishing (#187).

[`iced_test`]: https://docs.rs/iced_test
