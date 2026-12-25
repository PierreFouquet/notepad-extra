# ADR-0004: All behaviour lives in a pure update core; the shell only renders

Status: accepted
Date: 2026-07-03
Issue: #25, #28
Governs: crates/core/src/lib.rs, crates/core/src/app.rs, crates/iced/src/main.rs

## Context

The rewrite in Rust asked for hard tests: opening a hundred files in a row, pasting a million lines,
closing at the worst moment. Behaviour that lives inside a window can only be tested by driving that
window. The toolkit was also still being chosen when this was decided.

## Decision

All behaviour is one function, `update(&mut State, Message) -> Vec<Effect>`, in `crates/core`. It
changes the state and returns descriptions of what has to happen outside, such as reading a file,
opening a dialog or closing the window. It never does any of that itself. The shell turns input into
messages, carries out the effects, reports the results as new messages, and draws the state.

## Consequences

- A hard case is a list of messages and a check of the state. No test of behaviour needs a window or
  a graphics card.
- iced works in the same way (ADR-0005), so the shell maps straight onto the core. Another toolkit,
  or a new version of this one, changes the shell and not the behaviour.
- Decisions about safety are made where they can be tested: which link may open (ADR-0009), whether
  unsaved work is lost, what happens when a file changes on disk (ADR-0043).
- Effects own their data, because the core cannot lend the shell its text. A save therefore copies
  the text once, about 1 ms at 12 MB (#147).
- `crates/core/src/io.rs` holds the functions that read and write files. The shell calls them,
  `update` never does.
