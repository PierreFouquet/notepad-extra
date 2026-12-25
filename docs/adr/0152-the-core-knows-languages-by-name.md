# ADR-0152: The core knows languages only by their name

Status: accepted
Date: 2026-07-07
Issue: #32
Governs: crates/syntax/src/lib.rs, crates/core/Cargo.toml

## Context

The core keeps the language of each document, and it finds it out when a file is loaded or saved.
The languages come from syntect (ADR-0062), which has types of its own for them. The question was
how much of that library the core should see.

## Decision

`notepad-syntax` gives the core names, as text that lives as long as the program. No type of syntect
appears in the core's interface. Only the shell asks for the syntax set and the themes themselves,
because it draws the colours.

## Consequences

- Replacing syntect would not change the core.
- A name is small to store and to compare.
- A name that comes from outside, such as one picked in a list, first has to be looked up. An
  unknown one is ignored.
