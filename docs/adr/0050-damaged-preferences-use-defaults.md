# ADR-0050: Damaged or older preferences load with defaults

Status: accepted
Date: 2026-07-05
Issue: #38
Governs: crates/core/src/prefs.rs

## Context

The preferences file can be cut off, edited by hand, or written by an older or newer version of the
app. None of that may stop the app from starting.

## Decision

A preference that is missing gets its default, and the rest of the file is used. A file that cannot
be read as preferences at all gives all defaults. Entries the app does not know are ignored. Nothing
is reported as an error.

The number of the format in the file rises only when an existing preference changes its meaning. The
code then converts the old meaning. A new preference needs no new number, because an older file
simply gets its default.

## Consequences

- The app always starts, and a file from an older or a newer version can be used.
- Every preference must have a default for this. Without one, a file that lacks it would lose all
  the others too.
- One value of the wrong kind, such as a word where a number belongs, makes the whole file
  unreadable, so all preferences return to their defaults.
- A readable value that makes no sense is corrected: a font size outside the range of ADR-0058 moves
  to the nearest allowed one, and an empty font name becomes the default font.
