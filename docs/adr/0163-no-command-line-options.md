# ADR-0163: The app has no command-line options and ignores what looks like one

Status: accepted
Date: 2026-07-12
Issue: #92
Governs: crates/iced/src/main.rs

## Context

Every command-line argument was opened as a file (ADR-0047). But some systems add arguments of their
own when they start a program. Finder on macOS passes `-psn_0_` and a number. The app took it for a
missing file, and the first thing a new user saw was "Failed to read file (os error 2)".

## Decision

The app has no command-line options. An argument that starts with `-`, and an empty one, is ignored
without a message.

## Consequences

- A normal start shows no error that the user did not cause.
- A file whose name starts with `-` can still be opened as `./-name`.
- A file that the user names and that does not exist is still reported.
- `--help` and `--version` just open the editor.
