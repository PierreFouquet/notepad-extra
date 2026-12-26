# ADR-0044: A changed file is recognised by time and size, then by a hash

Status: accepted
Date: 2026-07-19
Issue: #51
Governs: crates/core/src/app.rs, crates/iced/src/watch.rs, crates/iced/src/main.rs

## Context

The system reports that something happened to a file, not whether its content is different. The
app's own saves are reported too, and some programs only set a new time. Reading every reported file
in full would be exact, but slow for large ones.

## Decision

Each load and save remembers the file's time, its size and a hash of its bytes. When a change is
reported, time and size are compared first. If both are the same, nothing happened. If one differs,
the file is read and hashed, and only a different content is announced.

## Consequences

- The app's own saves and files that were only touched raise no question. A touched file's new time
  is remembered, so it is not read again.
- The hash costs no extra read on load and save, because the bytes are already there.
- A program that writes different content of the same size and restores the old time is not noticed.
- While the app says that a file was changed or is gone, something has happened to it. So the file is then
  read even if its time and size are the old ones, and the app stops saying so only if the content is
  the old one too (#232).
- The hash is the one in Rust's standard library. It is not meant for security. Two contents with
  the same hash would at worst hide a change; they could not damage a file.
- Where the system gives no time for a file, only the size is compared first. A change that keeps
  the size is then not noticed.
