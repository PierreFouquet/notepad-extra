# ADR-0138: Positions in the text are byte offsets

Status: accepted
Date: 2026-07-04
Issue: #30, #33
Governs: crates/core/src

## Context

A place in a text can be given as a number of bytes or as a number of characters. They differ as
soon as a character such as `é` takes more than one byte. Cutting text in Rust, the search engine
and the editor's caret all work with bytes. To find the character with a given number, a program has
to count from the start.

## Decision

Matches, edits, selections and columns inside the code are byte offsets. Only what the user reads,
such as the column in the status bar, is counted in characters.

## Consequences

- No conversion is needed between the document, the search and the editor.
- An offset can fall inside a character, and cutting there would crash. A function that takes one
  from outside first moves it back to the start of the character.
