# ADR-0132: A language chosen in an untouched Untitled tab is dropped when a file opens in it

Status: accepted
Date: 2026-12-25
Issue: #32
Governs: crates/core/src/app/opening.rs

## Context

An untouched Untitled tab gives way to the first file that is opened (ADR-0039). The user may have
chosen a language in that tab before. #32 says that opening a file must not replace a language the
user set by hand on an existing tab.

The code drops it. It treats the opened file as a new document that only takes the empty tab's
place, so the file's own language applies. An encoding chosen in the same tab is handled the other
way: it makes the tab count as changed, so the tab stays and the file opens in a new one.

## Decision

The choice is dropped, and the file gets its own language. The file is a new document, and the choice
was made for the empty one.

The other choice was to keep it, as #32 says: either for the file that opens there, or by giving that
file a new tab.

## Consequences

- If you pick Python in the empty tab and then open `notes.txt`, you see plain text and have to pick
  again.
- No file opens in a language that was picked before anybody knew which file it would be.
- In every other tab, a language chosen by hand stays (ADR-0065).
