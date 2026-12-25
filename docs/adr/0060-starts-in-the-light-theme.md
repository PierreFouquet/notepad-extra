# ADR-0060: The app starts in the light theme

Status: accepted
Date: 2026-07-07
Issue: #36
Governs: crates/core/src/prefs.rs, crates/syntax/src/lib.rs

## Context

The app has a light and a dark theme, and the choice is remembered. Before the first choice, and for
preferences written before the themes existed, it needs one to start with. The first version of the
app started light.

## Decision

The app starts in the light theme until the user switches.

## Consequences

- Someone whose system is set to dark still gets a light window the first time.
- Following the system's setting is a separate piece of work, because it needs another dependency
  and different code on every system. #87 tracks it, and the light theme stays what it falls back
  to.
