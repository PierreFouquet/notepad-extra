# ADR-0149: Spaces become tabs everywhere, not only in the indentation

Status: accepted
Date: 2026-07-19
Issue: #54
Governs: crates/core/src/textops.rs

## Context

There are two useful meanings of "spaces to tabs": change only the spaces at the start of a line, or
every run of spaces in the text. Notepad++ has a command for each and calls the second "Space to TAB
(All)".

## Decision

There is one command, and it changes every run that is long enough, wherever it stands in the line.
Spaces left over from a run stay spaces.

## Consequences

- Columns lined up with spaces in the middle of a line are changed too, and so is text in quotes.
- To limit the command to a part of the text, the user selects that part (ADR-0029).
