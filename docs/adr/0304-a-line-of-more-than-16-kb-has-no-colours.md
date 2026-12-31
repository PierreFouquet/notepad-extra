# ADR-0304: A line of more than 16 KB has no colours

Status: accepted
Date: 2026-12-31
Issue: #699
Governs: crates/iced/src/highlight.rs

## Context

syntect 5.3 colours a line in one go and cannot be stopped inside it. A very long line, as in minified
code, holds up the window for as long as it takes, and with each key in it once more. The app asks before it
opens a file with a line of 500 KB (ADR-0298), but a line of 400 KB is slow too.

`bat` leaves out lines of more than 16 KB, and VS Code those of more than 20,000 characters.

## Decision

A line of more than 16 KB is read as if it were empty, and gets no colours. All of it looks like ordinary text.

## Consequences

- JSON in a single line and minified code are in one colour if they are that long. Nothing says why.
- If such a line opens or closes a comment or a string, the lines after it have the wrong colours.
- Colouring in a thread (ADR-0310) does not make a higher limit cheap. Each key in a line of TypeScript takes
  that thread 0.4 s at 16 KB, 1.0 s at 32 KB, and 3.7 s at 64 KB. The window has to paint the colours too:
  about 0.1 s at 32 KB instead of 0.01 s without them. JSON takes a small part of that, 0.1 s at 64 KB.
- The next version of syntect will be able to pause inside a line. The limit can go then.
