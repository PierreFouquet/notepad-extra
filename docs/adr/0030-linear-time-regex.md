# ADR-0030: Search uses the linear-time regex crate

Status: accepted
Date: 2026-07-05
Issue: #33
Governs: crates/core/src/find.rs

## Context

Search runs on whatever the user types, on files of any size. With an engine that backtracks, some
patterns take practically forever, and the window would freeze. The two candidates in pure Rust were
`regex`, which never backtracks, and `fancy-regex`, which does and in return offers backreferences and
lookaround. The third way was a backtracking engine that is stopped after a time limit.

## Decision

Find and replace use the `regex` crate for every search.

## Consequences

- No pattern can hang the app, by construction. There is no time limit to choose or to test.
- Backreferences and lookaround do not work. ADR-0031 says how they may come back.
