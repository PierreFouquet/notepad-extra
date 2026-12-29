# ADR-0043: A change made outside the app is announced, never just loaded

Status: accepted
Date: 2026-07-19
Issue: #51
Governs: crates/core/src/app.rs, crates/core/src/app/outside_changes.rs, crates/iced/src/main.rs, crates/iced/src/outside_changes.rs

## Context

A file that is open here can be changed, deleted or renamed by another program. Without a check, the
next save overwrites the other program's work. Loading the new version without asking would throw
away what the user has typed.

## Decision

A change outside is only noted. The text on screen is never touched. A bar in that tab tells the
user, who then chooses: load the new version, or keep their own. If the file is gone, the text stays
open and can be saved elsewhere.

## Consequences

- No event on the disk can change or remove what the user typed. A test sends random streams of such
  events and checks that the text stays the same.
- A document without unsaved changes also waits for an answer, although loading it would lose
  nothing. #51 leaves room for a preference that loads such files without asking.
- A user who keeps their own version of a changed file is not told about it again until they save it or
  load the file (ADR-0250). If the file is gone, the answer holds until it is there again (#278).
- The decision is made in the core (ADR-0004), so every case is tested without touching a file.
- ADR-0044 says how a change is recognised, and ADR-0271 what a save does. ADR-0133 says that a
  document whose file is gone counts as unsaved.
