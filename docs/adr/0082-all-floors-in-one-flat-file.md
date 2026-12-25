# ADR-0082: All floors live in one flat file

Status: accepted
Date: 2026-10-10
Issue: #135, #190
Governs: packaging/support-floors.toml, packaging/smoke-matrix.sh, scripts/os-floors.sh

## Context

A floor is needed in many places: the macOS bundle, the condition in the Windows installer, the
machine that builds the Linux packages, the README and the text under each release. The version
number had shown what happens when such copies are kept by hand: some were forgotten (#99).

A test in the app's crate, two shell scripts and people read the floors. The test would have needed
a TOML library to read a full TOML file, and new dependencies are the exception (ADR-0096).

## Decision

Every floor, with its date, its review date and its source, is in `packaging/support-floors.toml`.
The file is flat: only lines of the form `key = "text"`, and comments. The explanations are in
`docs/supported-systems.md`.

## Consequences

- A few lines of code read the file, in Rust and in bash. They refuse a table, a number or a comment
  behind a value, so the file stays flat.
- `declared_os_floors_match_the_support_floors_file` fails when a copy differs from the file.
- The lists of releases to test on are in the same file (ADR-0183).
- The weekly check (ADR-0083) reads everything from the file, so raising a floor clears its warning.
