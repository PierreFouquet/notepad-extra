# ADR-0051: A preference that cannot be saved never interrupts editing

Status: accepted
Date: 2026-07-05
Issue: #38
Governs: crates/core/src/app.rs, crates/core/src/app/settings.rs, crates/iced/src/prefs_file.rs

## Context

Every change of a preference is saved at once. That can fail: the disk is full, the folder is
read-only, or the system names no folder for settings. The user was changing the zoom or the theme
at that moment, not saving a file.

## Decision

The change applies in the running app, whether or not it could be saved. A failure is not shown.

## Consequences

- Zooming or switching the theme never raises an error.
- When saving fails, the preference is back to its old value at the next start, and the app has not
  said why.
- This is for preferences only. A document that cannot be saved is always reported.
