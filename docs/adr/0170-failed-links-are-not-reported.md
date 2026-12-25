# ADR-0170: A link that cannot be opened is not reported

Status: accepted
Date: 2026-07-05
Issue: #40
Governs: crates/iced/src/main.rs

## Context

The links in the About panel are handed to the system, which opens the user's browser (ADR-0009).
That can fail, for example when no browser is set up.

## Decision

The result is ignored. A failure does not interrupt the user, as with preferences that cannot be
saved (ADR-0051).

## Consequences

- Nothing gets in the way of editing because of a link.
- If it fails, the click seems to do nothing, and the app does not say why.
