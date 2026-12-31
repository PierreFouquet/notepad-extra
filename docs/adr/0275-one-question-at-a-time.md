# ADR-0275: The window asks one question at a time

Status: accepted
Date: 2026-12-27
Issue: #305
Governs: crates/iced/src/main.rs, crates/iced/src/questions.rs, crates/iced/src/opening.rs

## Context

The app asks before it closes a tab, quits, loads a file or overwrites one. Each of these had a place of its
own under the tabs, so several questions could be open above each other. Two of the same kind could not. A
tab that was edited while it was saved for closing asked again as soon as the file was written, and the
question about another tab went away without an answer. Nothing was lost, but that tab had to be closed again.

Two other ways were possible:

- A row for each kind of question. Then none goes away, but one that comes up by itself still appears above
  the one that the user is about to answer, and pushes it down.
- The core keeps the questions. But it does not know about large files that wait. Only the shell has measured
  them (ADR-0298).

## Decision

The window shows one question at a time, and the others wait.

- What the user has just asked for comes first. The question that was open comes back after it.
- A question that comes up by itself waits until the others are answered. That is every question that comes
  when a file has been written: the tab has unsaved changes again, `Save all` goes on with the next changed
  file, or quitting asks once more.
- A save can also find out right before it writes that the file has changed (ADR-0271). It then asks at once,
  as if that had been known when the user pressed `Save`.
- Several large files keep the order in which they were opened (#148).
- Each question is there once. One that comes up again by itself stays as it is and where it is, because the
  user may have read it. If the user has just asked for it once more, or a save finds out as above, it only
  moves to the front. `Overwrite` is still about the file as it was when the question first came up.
- A question that has no point any more goes away, also while it waits: its tab was closed or saved, or
  nothing is unsaved.

The message that the file of the active tab has changed is not one of them. It stays below the question, as
before (ADR-0007).

## Consequences

- No question goes away without an answer because another one comes up.
- Quitting and closing a tab only wait for unsaved tabs. A tab counts as one while the app asks about
  overwriting a file with its text, so they wait for that question too; see [unsaved
  changes](../specs/unsaved-changes.md#what-counts-as-unsaved).
- A tab or the app that waits for an answer waits until its question gets its turn.
- Each question has its half second when it gets its turn (ADR-0273).
- If a question about overwriting was open before `Save all`, cancelling it keeps the app open, because
  quitting would ask the same.
- Nothing says that a question waits, except for large files. That would be a new element (ADR-0118).
- `Overwrite` is about the file as it was when the question came up, and not when it got its turn. If the
  file has changed since then, the app asks again (ADR-0271).
- Files that wait to be opened do not hold up quitting. They did not before either.
