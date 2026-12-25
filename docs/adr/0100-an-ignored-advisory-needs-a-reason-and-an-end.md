# ADR-0100: An ignored advisory needs a reason and an end condition

Status: accepted
Date: 2026-07-24
Issue: #129
Governs: .cargo/audit.toml, docs/advisories.md

## Context

CI checks the dependencies against the RustSec database of security advisories. When the check was
added it had five findings, and none could be fixed from this repository, because each was in a
crate that one of our dependencies uses. A check that is always red is soon ignored, which is worse
than no check. A list of exceptions that only grows is no better.

## Decision

A finding may be ignored only if we cannot fix it here. Each ignored one is listed by its own number
in `.cargo/audit.toml`. `docs/advisories.md` says why it is accepted and what would let us drop it.

## Consequences

- A new advisory still fails the check, because the list names single advisories and not crates.
- An advisory that a newer version of a direct dependency would fix is not ignored. The dependency
  is updated.
- The list is looked at whenever `Cargo.lock` is regenerated. Two of the first five went that way
  when the crate they were about left the tree (#131).
- An entry that nobody can justify is removed.
