# ADR-0104: Coverage is at least 99 %, in total and per file

Status: accepted
Date: 2026-07-10
Issue: #27, #80
Governs: scripts/coverage.sh

## Context

The core and the syntax crate are pure logic without a window. There is little excuse for a line in
them that no test runs, and the goal set in #25 is close to 100 %.

The limit was 98 % in total at first. At 99 % in total two files were still below it, `io.rs` at
98.06 % and `history.rs` at 98.85 %, because a high average hides a weak file.

## Decision

`scripts/coverage.sh` fails when fewer than 99 % of the lines of `notepad-core` and `notepad-syntax`
are covered, counted over both crates together, and also when any one file is below 99 %.

The shell, `notepad-iced`, has no limit. Most of it describes what is drawn. It is tested through
the Simulator (ADR-0108), and its window has to appear (ADR-0093).

## Consequences

- In a small file a single untested line fails the check, so new code there needs all of its lines
  tested.
- `cargo llvm-cov` leaves out a file of which nothing ran at all. The script therefore also fails
  when a file that contains a function is missing from the report.
- The number of regions differs between compiler versions, so a local result counts only on the
  compiler CI uses (ADR-0206).
- Coverage must not depend on luck: ADR-0105.
- The limit is meant to rise with the tests. It went from 98 % to 99 % that way, and the goal is
  still close to 100 %.
