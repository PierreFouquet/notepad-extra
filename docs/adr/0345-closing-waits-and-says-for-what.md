# ADR-0345: Closing waits for saves and settings without a time limit, and says for what

Status: accepted
Date: 2027-01-01
Issue: #603
Governs: crates/core/src/app/closing.rs, crates/iced/src/prefs_file.rs, crates/iced/src/waiting.rs

## Context

The app waits for every save before it closes (ADR-0249), but not for the write of the settings, so
the newest ones can be lost on a slow drive (#603). Nothing says that it waits (#452). A time limit
after which the app gives up by itself was the other way.

## Decision

Closing waits for the saves and for the newest settings, with no time limit. A card says what the
app waits for. After 10 seconds it has a button `Quit anyway`, so only the user gives up. A write
of the settings that fails does not hold the app open, and is not shown (ADR-0051).

## Consequences

- Nothing is lost without the user choosing it.
- A drive that never answers keeps the window open until the user presses `Quit anyway`.
