# ADR-0039: Opening a file replaces an untouched Untitled tab

Status: accepted
Date: 2026-07-04
Issue: #31
Governs: crates/core/src/app/opening.rs, crates/core/src/document.rs

## Context

The app always has at least one tab, so it starts with an empty one called Untitled. If you open a
file straight away, you do not want that empty tab left behind. The first version of the app already
handled this, and the rewrite kept it.

## Decision

If the only tab is an untouched Untitled, a file that is opened takes its place. Untouched means
that it has no file, no text and no unsaved change. In every other case the file gets a new tab.

## Consequences

- Several files dropped on a fresh window give exactly that many tabs. The first takes the empty
  one's place.
- A tab in which text was typed and deleted again counts as untouched, and its undo steps go with
  it.
- Choosing an encoding counts as a change, so that tab is kept. Choosing a language does not.
  ADR-0132 is about that.
