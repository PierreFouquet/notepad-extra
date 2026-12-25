# ADR-0118: A new kind of interface element is accepted by the maintainer first

Status: accepted
Date: 2026-12-25
Issue: #157
Governs: docs/design/app.md

## Context

`docs/design/app.md` lists the design of the app so that new features follow it. Sooner or later a
feature needs something the list does not have, such as a side panel, a new colour or a new kind of
button. If every feature brings its own, the list no longer describes the app.

## Decision

A feature that needs only what is on the list uses it and asks nobody. A feature that needs
something else proposes it in its spec, with a picture. Nothing is built until the maintainer has
accepted it. The element then joins the list, and the next feature uses it too.

## Consequences

- Features that stay on the list go faster, because their look needs no discussion.
- The list and `theme.rs` say the same; `scripts/planning-docs.sh` fails if one has a colour or a
  style that the other lacks.
- A deliberate exception from the list is an ADR of its own.
