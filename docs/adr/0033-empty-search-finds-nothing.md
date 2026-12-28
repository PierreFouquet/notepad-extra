# ADR-0033: An empty search finds nothing and is not an error

Status: accepted
Date: 2026-07-05
Issue: #33
Governs: crates/core/src/find.rs, crates/core/src/app/find_bar.rs

## Context

The find field is empty when you are just about to type. To the search engine an empty pattern is
valid, and it matches at every position in the text. Showing an error would be wrong as well,
because you have not made a mistake.

## Decision

An empty search is refused before the engine sees it, with its own name for this case. The core
treats that as no search at all: no matches, no highlight, no message.

## Consequences

- The find bar stays quiet until something is typed.
- Code that starts a search has to tell "empty" from "invalid", because only the second is shown.
