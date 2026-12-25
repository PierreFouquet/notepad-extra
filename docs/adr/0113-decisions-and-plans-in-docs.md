# ADR-0113: Decisions and plans live in docs/, not in comments or issues

Status: accepted
Date: 2026-12-25
Issue: #157
Governs: docs, scripts/planning-docs.sh

## Context

Decisions were scattered. The choice of iced stood in a comment on #26. The plugin design stood in a
comment on #6, while the text of that issue still described the first version of the app. The reason
search cannot hang stood in a comment in the code. Whoever wanted to know why something is as it is
had to know where to look, and somebody new could undo a choice without noticing that it was one.

## Decision

Each kind of text has one home:

- An issue says why a change is wanted and tracks its progress.
- A spec in `docs/specs/` says what the app or the project must do. If it and an issue disagree, the
  spec wins.
- An ADR in `docs/adr/` says why it is done this way and not another.
- `AGENTS.md` holds the rules, the budgets and the checks.
- A comment in the code says what a caller can rely on, or warns about a line, and points to an ADR
  for the reason.

The structure follows the docs of the Folio project. The texts are our own.

## Consequences

- A decision is agreed on, reviewed and changed like code, and stays with the version it belongs to.
- A change needs more writing before its first line of code (ADR-0208).
- A script in CI finds pointers that lead nowhere and lists that are out of date. Whether a comment
  hides a decision is something only a reviewer can see.
- Facts that change with time, such as when a system stops being supported, are not ADRs.
