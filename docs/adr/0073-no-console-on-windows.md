# ADR-0073: A Windows release opens no console

Status: accepted
Date: 2026-12-24
Issue: #185
Governs: crates/iced/src/main.rs

## Context

A Windows program is built either as a console program or as a window program. The app was a console
program, which is the default. Windows then opened a terminal next to the editor, and closing that
terminal ended the app without the question about unsaved changes.

## Decision

A release build is a window program. Debug builds and tests stay console programs, because
developers read messages and test results there.

## Consequences

- No terminal opens with the released app.
- A release has no place where an error message would be seen. A failed start or a crash is shown in
  a dialog instead (ADR-0075).
