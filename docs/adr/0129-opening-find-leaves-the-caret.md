# ADR-0129: Opening the find bar does not move the caret

Status: accepted
Date: 2026-07-11
Issue: #97
Governs: crates/core/src/app.rs

## Context

The find bar remembers the last search, and it takes a selected piece of a line as the new one. When
the bar opened, it also jumped to the first match of that search. Someone who only wanted to open it
lost their place. The first version of the app left the caret alone until a search was started.

## Decision

Opening the bar counts the matches and shows the number, but selects nothing. The caret moves only
when the user searches: with Enter or Find Next, or by typing in the field.

## Consequences

- The bar can be opened and closed without losing one's place.
- The number of matches is there at once, but no match is marked yet.
- The first Find Next after opening the bar selects the first match in the document, not the next
  one after the caret.
