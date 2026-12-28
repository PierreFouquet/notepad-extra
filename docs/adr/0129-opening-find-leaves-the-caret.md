# ADR-0129: Opening the find bar does not move the caret

Status: accepted
Date: 2026-07-11
Issue: #97
Governs: crates/core/src/app/find_bar.rs

## Context

The find bar remembers the last search, and it takes a selected piece of a line as the new one. When
the bar opened, it also jumped to the first match of that search. If you only wanted to open it, you
lost your place. The first version of the app left the caret alone until a search was started.

## Decision

Opening the bar counts the matches and shows the number, but selects nothing. The caret moves only
when the user searches: with Enter, Find Next or Find Previous, by typing in the field, or by
switching one of the options.

## Consequences

- The bar can be opened and closed without losing your place.
- The number of matches is there at once, but no match is marked yet.
- The first Find Next after opening the bar goes on from the caret, because the caret has not moved
  (#231). Until then it went to the first match in the document.
