# ADR-0024: A run of typing is one undo step, and a new line ends it

Status: accepted
Date: 2026-07-04
Issue: #30
Governs: crates/core/src/history.rs

## Context

The editor reports each typed letter as a separate change. If each were an undo step, undoing a word
would take one press per letter.

## Decision

Text typed directly behind the previous typing joins that step. A new line, a deletion, an undo, a
redo or a save ends the run, and so does typing in another place. What comes next starts a new step.

## Consequences

- One undo takes back a run of typing within a line, however long it is. Pauses and word ends do not
  split it.
- Text without a line break that is pasted right behind typing joins the run too, because it looks
  the same to the core.
- A replacement and a text operation are not typing, even if all they do is add text right behind it.
  Each is a step of its own, and what is typed behind it starts a new one (#289).
- Typing after a save never joins the step that was saved. Undo therefore stops exactly at the saved
  text, and the tab shows as saved again there.
