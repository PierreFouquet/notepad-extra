# ADR-0180: Debug builds optimise only the highlighter's crates

Status: accepted
Date: 2026-07-07
Issue: #32
Governs: Cargo.toml

## Context

Highlighting runs on syntect with the fancy-regex engine (ADR-0062). Compiled without optimisation,
that engine is about ten times slower. That made opening a large file in a debug build slow.
Optimising everything would slow down every rebuild and make debugging harder.

## Decision

In debug builds, `syntect`, `fancy-regex` and `regex-automata` are compiled with `opt-level = 3`. So are
`regex-syntax`, `aho-corasick` and `memchr`, the matchers under them, which the tests that go through all
languages use (#730). Everything else, our own crates above all, keeps the default.

## Consequences

- Highlighting in a debug build is about as fast as in a release. Other timings from a debug build
  still say little about a release.
- In a debug build, the slowest of the tests that go through all languages takes about half the time, and
  another one about a fifth to two fifths less (#730). A release build does not change.
- The three crates take longer to compile, but only the first time.
- Release builds are not affected (ADR-0094).
