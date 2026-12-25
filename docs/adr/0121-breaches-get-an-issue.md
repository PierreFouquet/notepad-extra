# ADR-0121: A breach of a design list gets an issue, not a fix in passing

Status: accepted
Date: 2026-12-25
Issue: #157
Governs: docs/design/app.md, docs/design/code.md

## Context

Both design lists are younger than most of the app and its code, so much of it does not follow them.
Holding only new code to the lists was possible. The maintainer decided that they apply to
everything, and that whatever breaks them needs an issue.

## Decision

Anything that breaks one of the two lists gets an issue, wherever it is found and however old it is.
It is not corrected as part of another change. Breaches that one change would fix share an issue,
and an existing issue that covers one is used instead of a new one.

## Consequences

- A fix of an old breach is a change like any other: it has an issue and an accepted row in a spec,
  and it is reviewed.
- A change contains only what it says it contains.
- Many issues open at once, when the whole app and all code are checked against the lists for the
  first time.
- Following an accepted ADR or a rule in `AGENTS.md` is not a breach.
