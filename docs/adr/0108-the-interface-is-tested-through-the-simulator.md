# ADR-0108: The interface is tested through the Simulator, without pixel snapshots

Status: accepted
Date: 2026-07-13
Issue: #70
Governs: crates/iced/Cargo.toml, crates/iced/src/main.rs, crates/iced/src/test_support.rs

## Context

The redesign of the interface asked for tests like those that Playwright gives to web pages. iced
offers a Simulator in the crate `iced_test`. It builds the app's real widgets without a window or a
graphics card, finds them by their visible text and clicks them. It can also compare pictures of the
window. Those come out differently on each system, because each draws text in its own way. We would
need reference pictures for every one of them.

## Decision

The interface is tested with the Simulator: find a widget by its text, use it, and check what the
app does. No test compares pictures.

## Consequences

- The tests run on Linux, macOS and Windows in CI, and fail when a widget is missing or wired to the
  wrong thing.
- They do not notice a wrong colour. A person has to look at that. Cut-off labels, and
  the sizes of gaps in the code, are checked since ADR-0292.
- The Simulator takes the first widget that contains the text, so a test about one of several needs
  a more exact way to name it.
- `iced_test` is used for tests only and is not in the shipped program. It brings no GPU renderer
  with it.
