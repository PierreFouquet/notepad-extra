# ADR-0063: Languages and themes come from two-face

Status: accepted
Date: 2026-07-07
Issue: #32, #36
Governs: crates/syntax

## Context

syntect, which does the highlighting (ADR-0062), brings its own languages and colour themes. Its
languages are a dated set that lacks TOML, TypeScript, Kotlin, Swift, Dockerfiles and more. Its
themes lack Monokai, which the dark theme uses (ADR-0284).

The crate `two-face` packs the much larger set that the program `bat` maintains: over 200 languages
and about 30 themes, in the form syntect reads.

## Decision

Languages and themes come from `two-face`. We use its files for the fancy-regex engine, and of those
the ones made for lines without a line end, because the editor hands over each line that way.

## Consequences

- Everything is built into the app, so nothing is fetched while it runs (ADR-0001), and no C library
  comes in (ADR-0002).
- Which languages exist is decided by `bat` and `two-face`, but for a few that the app leaves out or
  brings itself (ADR-0285). A new release of `two-face` can add or rename some. Tests check the names
  the app relies on.
- Some file extensions are still missing. A short list of our own fills those gaps (ADR-0151).
