# ADR-0003: Windows and macOS are first-class, not ports

Status: accepted
Date: 2026-07-03
Issue: #25
Governs: .github/workflows/native-ci.yml, .github/workflows/release.yml

## Context

The rewrite was started to get into Linux distributions. The toolkit with the best ready-made editor
and the easiest Linux packaging was GTK 4 with GtkSourceView. On Windows and macOS it needs a larger
bundle, does not feel native and is hard to package.

## Decision

Windows (x64 and ARM64) and macOS (Intel and Apple silicon) count as much as Linux. A choice that
makes the app worse there is not taken, even if it would be the best one for Linux.

## Consequences

- GTK, and relm4 which is built on it, were turned down (ADR-0005).
- The tests run on all three systems, on both kinds of chip (ADR-0110), and every release has files
  for all of them.
- A feature that exists on only one system needs a reason.
- Shortcuts use Cmd on a Mac where the others use Ctrl.
