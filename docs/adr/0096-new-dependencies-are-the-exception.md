# ADR-0096: New dependencies are the exception

Status: accepted
Date: 2026-10-10
Issue: #17
Governs: Cargo.lock

## Context

Distributions that build from source have to account for every crate, each in its own way. Debian
packages each one separately, Fedora and openSUSE ship copies with a list and a licence check, and
Gentoo keeps a download list. One new crate, with the ones it brings along, is work for all of them.

## Decision

The default is to add nothing. A new crate is added only if it cannot be avoided, and it must be
pure Rust (ADR-0002) with a licence that fits (ADR-0097). One that is already in `Cargo.lock`
because another crate needs it is preferred over a new one.

## Consequences

- Adding a crate is more work than one line: the lockfile of the fuzz crate, the licence list and
  the lists for the distributions change with it. AGENTS.md §6 has the steps, and CI checks them.
- `regex`, `png` and `unicode-segmentation` were chosen partly because they were in the tree already
  (ADR-0030, ADR-0101, ADR-0022).
- Crates that only the tests need count too, though less: they are not in the shipped app, but they
  are in the copies that Fedora, openSUSE and Gentoo keep.
