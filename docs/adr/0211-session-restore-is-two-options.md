# ADR-0211: Session restore will be two separate options

Status: accepted
Date: 2026-07-06
Issue: #81
Governs: none

## Context

Notepad++ opens the tabs of the last session again, with text that was never saved. #81 asks for the
same, so that a crash or a careless click does not cost any work. These are two things: the first
remembers which files were open, the second keeps text that the user never saved.

## Decision

When it is built, the user gets two options: open the last tabs again, and keep unsaved work.

## Consequences

- Each option has to make sense without the other.
- Unsaved text is kept in a file on the user's own machine, never anywhere else (ADR-0001).
- Not built yet. #81 tracks it, with the open questions: files that have moved or gone, and files
  that were changed in the meantime.
