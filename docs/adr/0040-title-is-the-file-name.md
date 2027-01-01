# ADR-0040: A tab and the window show the file name, not its path

Status: superseded by ADR-0339
Date: 2026-07-11
Issue: #97
Governs: crates/core/src/document.rs

## Context

The first version of the app showed the full path in the title of the window. A long path pushes the
name of the app, and often the name of the file, out of a title bar. The comparison of the two
versions in #97 asked for one of them to be chosen.

## Decision

The title is the file name without its folder, in the tab and in the window. A document without a
file is called Untitled. The shell adds the mark for unsaved changes and the name of the app.

## Consequences

- The file name and the app name are readable, however deep the file lies.
- Two files with the same name in different folders look the same.
- `/` and `\` both count as separators on every system, so a Windows path shows its file name on
  Linux too.
