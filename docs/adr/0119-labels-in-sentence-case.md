# ADR-0119: Labels are in sentence case

Status: accepted
Date: 2026-12-25
Issue: #157
Governs: docs/design/app.md

## Context

Buttons and menu entries were written in two ways, some as `Save As` and some as `Remove duplicate
lines`. A new label could follow either.

## Decision

Only the first word has a capital, plus names: `Save as`, `Select all`, `Remove duplicate lines`.

## Consequences

- There is one rule for every new label.
- The four operations that change the case of letters are the exception, because their labels show
  what they do: `UPPERCASE`, `lowercase`, `Title Case`, `tOGGLE cASE`.
- The labels that are written the other way today are corrected under their own issue (ADR-0121).
