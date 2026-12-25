# ADR-0144: Bytes that nothing recognises open as Windows-1252

Status: proposed
Date: 2026-07-13
Issue: #59, #103
Governs: crates/core/src/encoding.rs

## Context

For a binary file the guess of ADR-0035 has nothing to go on. The issues and the code do not agree
on what happens then:

- #59 and a comment on #50 say: open it as UTF-8, with replacement characters for what is not valid.
- #103, written a week later, calls Windows-1252 "a sensible default", as it is in the WHATWG
  standard.
- The code does what #103 says. `chardetng` always names an encoding, and with nothing to go on it
  names Windows-1252.

## Decision

Not decided yet. Today it is Windows-1252. The other choice is UTF-8 with replacement characters, as
#59 says.

## Consequences

- In Windows-1252 every byte stands for some character. A binary file that is opened and saved
  therefore keeps its bytes, except that mixed line endings become one kind. As UTF-8, every byte
  that is not valid would be lost on saving.
- A binary file shows as odd letters instead of replacement characters.
- The status bar says Windows-1252 for a file that is not text at all.
