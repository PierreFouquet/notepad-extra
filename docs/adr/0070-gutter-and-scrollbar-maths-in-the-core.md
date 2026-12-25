# ADR-0070: Gutter and scrollbar maths live in the core

Status: accepted
Date: 2026-07-07
Issue: #79
Governs: crates/core/src/geometry.rs, crates/iced/src/text_editor.rs

## Context

The width of the line numbers and the size and place of the scrollbar thumb are easy to get slightly
wrong. They were worked out inside the editor widget, and the rule for test coverage (ADR-0104) does
not reach that. #79 asked for them to move to where the rule applies.

## Decision

The parts of this maths that need no drawing are plain functions in `crates/core/src/geometry.rs`.
They take and return numbers and know nothing of iced. The widget turns their results into
rectangles.

## Consequences

- The maths has exact tests and tests with random sizes, and counts for coverage.
- Everything in the widget that needs the width of the line numbers calls the same function. If two
  places differed, a click would land in the wrong column.
- The core holds a little knowledge about how the editor looks, such as the padding beside the
  numbers and the smallest thumb.
- The functions give the same results as the code in the widget did before.
