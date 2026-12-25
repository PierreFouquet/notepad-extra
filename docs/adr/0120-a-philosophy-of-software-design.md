# ADR-0120: Code follows A Philosophy of Software Design, but its reasons live in ADRs

Status: accepted
Date: 2026-12-25
Issue: #157
Governs: docs/design/code.md

## Context

The project had rules for speed, for tests and for what belongs in the core, but none for what makes
code good to read and to change. The maintainer asked for John Ousterhout's book *A Philosophy of
Software Design* as the standard.

The book wants the reasons for a design in comments, next to the code. This project keeps decisions
in ADRs (ADR-0113). Both cannot be followed at once.

## Decision

The book is the standard for everything in the repository: the app, the tests, the scripts and the
workflows. `docs/design/code.md` says in our own words what we take from it.

There is one difference. Why something is done this way and not another goes into an ADR, and the
comment points there. A comment keeps what a caller can rely on, what can go wrong, and what breaks
if a line is changed.

## Consequences

- The standard holds for old code too. What breaks it gets an issue (ADR-0121).
- A reader who wants the reason opens a second file. In return the reason exists once, although
  several places depend on it.
- An accepted ADR, or a rule in `AGENTS.md` such as the speed budgets, comes before the book.
- Code taken over from others stays close to its source. The standard applies to our changes in it.
