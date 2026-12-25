# ADR-0171: Quitting asks once about all unsaved files

Status: accepted
Date: 2026-07-11
Issue: #69
Governs: crates/iced/src/main.rs, crates/core/src/app.rs

## Context

Closing a tab with unsaved changes asks about that one file. Closing the window can concern many.
#69 named two ways: one question about all of them, or one question after the other.

## Decision

There is one question. It says how many files have unsaved changes and offers to save all, discard
all or cancel. If nothing is unsaved, the app quits without asking.

## Consequences

- Quitting takes one answer, also with dozens of tabs open.
- Someone who wants to keep some changes and drop others has to cancel and close those tabs one by
  one.
- Save all can still ask for a file name for each Untitled tab. Cancelling one of them cancels
  quitting (ADR-0042).
