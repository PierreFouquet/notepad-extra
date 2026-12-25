# ADR-0016: The licence is GPL-3.0-or-later

Status: accepted
Date: 2026-06-30
Issue: #15
Governs: LICENSE, Cargo.toml

## Context

The project said only "GPL-3.0". Every distribution asks for an exact licence name, and that text
can mean two things: version 3 alone, or version 3 and any later one.

## Decision

The licence is `GPL-3.0-or-later`. The author is happy for the code to be used under a later version
of the GPL as well, if one appears, so `GPL-3.0-only` is not what is meant.

## Consequences

- This exact name is used in the Cargo manifests, the AppStream metadata, the README and every
  package.
- Every dependency and every copied piece of code or font needs a licence that fits with it
  (ADR-0097). `THIRD-PARTY.md` lists the copied ones.
