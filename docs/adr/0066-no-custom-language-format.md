# ADR-0066: There is no format for custom languages

Status: accepted
Date: 2026-07-03
Issue: #25, #32
Governs: none

## Context

With the move to syntect the app got its languages from a ready-made set (ADR-0063). The open
question was whether users should be able to describe a language of their own as well, for instance
in a JSON file.

## Decision

No. The rewrite brings no such format. If users are to add languages, that is a matter for plugins
(#6).

## Consequences

- There is no file format to document, to test against damaged input, and to keep working for ever.
- A language that the built-in set lacks cannot be highlighted.
- When plugins are built, they are the place to reconsider this.
