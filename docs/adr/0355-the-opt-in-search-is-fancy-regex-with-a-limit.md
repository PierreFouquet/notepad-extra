# ADR-0355: The opt-in search uses fancy-regex 0.20 with a limit on its work

Status: proposed
Date: 2027-01-01
Issue: #64
Governs: crates/core/src/find.rs

## Context

ADR-0031 allows backreferences and looking around as an option. `fancy-regex` 0.16 is already in the
app for highlighting, but it cannot treat `\r` as the end of a line, as ADR-0223 asks. 0.20 can. An
engine that backtracks also needs a limit, and its limit counts for one match at a time, not for a
whole search.

## Decision

The core uses `fancy-regex` 0.20 for this option only. Each look for a match may take 1,000,000
steps plus one for each byte of the text, because moving on to the next place can count as a step.
A search of all matches, such as the count or `All`, also stops after 2 seconds, checked between two
matches. A search that reaches either limit is an error: nothing is shown as found or replaced.

## Consequences

- The app holds two versions of `fancy-regex` until highlighting moves to the newer one.
- One step can read far, as `(?=.*x)` does in a very long line. So one look for a match can still
  take longer than 2 seconds. Ending that needs a search on another thread.
- The same text and search can end in the error on a slow computer and not on a fast one.
