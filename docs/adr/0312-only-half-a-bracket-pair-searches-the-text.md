# ADR-0312: Only an edit with half a pair of brackets searches the text for brackets

Status: accepted
Date: 2026-12-31
Issue: #702
Governs: crates/core/src/document.rs

## Context

After every edit with a bracket in it, the core went through the whole text for the brackets without a partner
(ADR-0289): 3 to 12 ms at 12 MB. It did so for a pasted `foo(bar)` too, which changes nothing for any other
bracket.

The app also looked for the partner of the bracket beside the caret after every message, even after a letter that
was typed into the find bar. That takes 5 to 13 ms if the two are at both ends of 12 MB.

Not taken: a quicker pass that skips blocks without any bracket. In a trial it made logs, Rust and JSON two to
three times slower.

## Decision

An edit goes through the text only if what it takes out or what it puts in has a bracket without its partner. If
all brackets of such a piece have their partner in it, no other bracket gets or loses one, because a closing
bracket takes the nearest open one of its kind (ADR-0290). Then the places in the list only move.

The document remembers the pair that it was asked for last, until it is asked about another caret or the text
changes.

This narrows ADR-0289, which goes through the text after every edit with a bracket.

## Consequences

- To paste, cut or undo text with whole pairs costs as much as without brackets.
- Typing `foo()` still goes through the text twice, because the `(` and the `)` are two edits.
- If the rule in ADR-0290 ever changes, this shortcut has to be looked at again. A test compares the list with a
  new one after random edits.
