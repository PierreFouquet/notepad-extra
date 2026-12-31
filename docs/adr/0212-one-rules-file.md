# ADR-0212: People and agents follow one file of rules, AGENTS.md

Status: accepted
Date: 2026-10-10
Issue: #126
Governs: AGENTS.md

## Context

People and several kinds of coding agent work on this repository, and some agents look for a file
with their own name. A set of rules for each would have to be kept equal by hand.

## Decision

All rules for working on the project are in `AGENTS.md`. A file that one particular tool looks for,
such as `CLAUDE.md`, only includes it and adds nothing.

## Consequences

- A rule is changed in one place and then holds for everybody.
- The file is read before every task, so it stays short. Reasons are in ADRs (ADR-0113), and it
  points to them.
- There is no such file at the moment. `CLAUDE.md` went with #709, because the tool that needed it now reads
  `AGENTS.md` by itself. An older version of that tool works without the rules.
