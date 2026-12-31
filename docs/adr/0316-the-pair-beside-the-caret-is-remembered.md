# ADR-0316: The pair of brackets beside the caret is remembered until the caret or the text changes

Status: accepted
Date: 2026-12-31
Issue: #702
Governs: crates/core/src/document.rs

## Context

The app looked for the partner of the bracket beside the caret after every message, even after a letter that
was typed into the find bar. That takes 5 to 13 ms if the two are at both ends of 12 MB.

## Decision

The document remembers the pair that it was asked for last, until it is asked about another caret or the text
changes.

## Consequences

- A message that changes neither the caret nor the text, such as a letter in the find bar, no longer waits for
  the partner to be found again.
- Whatever changes the text has to make the document forget the pair.
