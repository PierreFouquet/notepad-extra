# ADR-0169: The preferences folder is found without a crate

Status: accepted
Date: 2026-07-05
Issue: #38
Governs: crates/iced/src/prefs_file.rs

## Context

Each system has its own place for a user's settings. The crate `directories` knows them and was
suggested in #25. The path can also be read from a few environment variables, which adds nothing to
the dependencies.

## Decision

The shell builds the path itself: from `%APPDATA%` on Windows, `$HOME/Library/Application Support`
on macOS, and `$XDG_CONFIG_HOME` or else `$HOME/.config` on Linux.

## Consequences

- It needs no extra dependency (ADR-0096).
- The rules have to be right here. On Linux, for example, a relative `$XDG_CONFIG_HOME` has to be
  ignored.
- If the variables are missing, there is no folder. The app then starts with the defaults and saves
  no preferences.
