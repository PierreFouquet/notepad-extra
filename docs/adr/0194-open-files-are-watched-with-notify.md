# ADR-0194: Open files are watched with the notify crate

Status: accepted
Date: 2026-07-19
Issue: #51
Governs: crates/iced/Cargo.toml, crates/iced/src/watch.rs

## Context

The app has to learn when another program changes, deletes or renames a file that is open in a tab
(ADR-0043). Each system has its own way to report that: inotify on Linux, FSEvents on macOS and
ReadDirectoryChangesW on Windows. New dependencies are the exception (ADR-0096), so this one needed
a reason.

## Decision

The shell uses `notify`, the usual crate for this, which covers all three systems. The core does not
know it. It only receives a message that says what happened to a file (ADR-0004).

## Consequences

- It is pure Rust with a permissive licence (CC0-1.0). It listens to the local file system and opens
  no network connection, so ADR-0001 and ADR-0002 hold.
- It also brings a watcher that looks at the files every few seconds, for the cases in which the
  system's own one does not work (ADR-0046).
- A new major version of `notify` can change its limits. Version 9 did so on macOS (#171).
