# ADR-0049: Preferences are read and written by the core's pure code

Status: accepted
Date: 2026-07-05
Issue: #38
Governs: crates/core/src/prefs.rs

## Context

Preferences have to survive every kind of file: a missing one, half a one, one from an older
version, one edited by hand. #38 asks for tests of all of these, with random and fuzzed input. Code
in the shell can only be reached by such tests with much more effort.

## Decision

The core turns preferences into text and text into preferences. The shell decides where the file is,
and reads and writes it.

## Consequences

- Every kind of damaged file is tested as a plain string, without a window or a disk.
- What a preference means, and what it falls back to, is known in one place next to the state it
  belongs to.
