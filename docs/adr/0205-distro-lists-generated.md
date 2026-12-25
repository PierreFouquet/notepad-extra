# ADR-0205: The dependency lists for distributions are generated and committed

Status: accepted
Date: 2026-07-18
Issue: #17
Governs: scripts/packaging-deps.sh, packaging/deps

## Context

Each distribution that builds from source wants the crates in a different form, and no one form
suits them all. Debian wants every crate as a separate package. Fedora and openSUSE want them
bundled, with a list of what is inside. Gentoo wants a list of what to download. No single file
serves them all.

Some of these follow from `Cargo.lock` alone. Others need the network: the sources of the crates,
and the answer to which of them Debian already has.

## Decision

`scripts/packaging-deps.sh` generates the Gentoo list and the list of bundled crates from
`Cargo.lock`. Both are committed.

What needs the network is a command of the same script that a packager runs when needed: `vendor`
fetches the sources, and `debian-gap` reports what Debian lacks. Their results are not committed.

## Consequences

- A packager finds the list ready and does not need our tools.
- The committed lists can fall behind `Cargo.lock`, so CI generates them again and fails when they
  differ. Every change of dependencies regenerates them.
- For the same target (ADR-0234) they come out the same on every machine. That needs no network once
  cargo has downloaded the crates for that target.
