# ADR-0132: A language chosen in an untouched Untitled tab is dropped when a file opens in it

Status: proposed
Date: 2026-07-07
Issue: #32
Governs: crates/core/src/app.rs

## Context

An untouched Untitled tab gives way to the first file that is opened (ADR-0039). The user may have
chosen a language in that tab before. #32 says that opening a file must not replace a language the
user set by hand on an existing tab.

The code drops it. It treats the opened file as a new document that only takes the empty tab's
place, so the file's own language applies. An encoding chosen in the same tab is handled the other
way: it makes the tab count as changed, so the tab is kept and the file gets one of its own.

## Decision

To be decided. Either what the code does today is what we want, and the title above is the decision.
Or the choice has to be kept, as the words of #32 say, for the file that opens there or by giving
the file a tab of its own.

## Consequences

- Today someone who picks Python in the empty tab and then opens `notes.txt` sees plain text and has
  to pick again.
- Keeping the choice would show a file in a language that was picked before the file was known.
