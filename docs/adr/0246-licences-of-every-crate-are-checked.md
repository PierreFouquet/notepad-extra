# ADR-0246: The licences of all crates are checked, but the lists are for Linux on x86_64

Status: superseded by ADR-0265
Date: 2026-12-26
Issue: #271
Governs: scripts/license-audit.sh, scripts/packaging-deps.sh, packaging/CRATE-LICENSES.md, packaging/deps

## Context

The licence list and the lists of dependencies are made for the people who package the app for
Debian, Fedora, openSUSE and Gentoo. They build it on Linux and never build a crate that only
Windows or macOS needs. So the lists are for one system (ADR-0234). They do not depend on the
machine that makes them, because otherwise the checks would fail on every other one.

But the licence check of ADR-0097 looked only at the crates on that list, 246 today. The Windows and
macOS builds use 40 others, and nobody checked those.

`Cargo.lock` has 64 more, for systems that we never build for, such as Android and the web. The
check could leave these out by asking cargo for the targets that we do build for. Four of them cover
everything we use today. But nothing would notice if a target was missing from that list, for example
after we add a system or a processor.

## Decision

The lists hold the crates of `x86_64-unknown-linux-gnu`, whatever machine makes or checks them.
`TARGET=` chooses another.

The licence check looks at every crate in `Cargo.lock`, whatever system it is for.

## Consequences

- A crate that only Windows or macOS uses fails CI if its licence is not allowed.
- So does one that only Android or the web uses, although no package of ours has it. All of them are
  allowed today. If that ever stops an update that we need, naming the targets is the way out.
- The licence script needs the crates of every system. Even on Linux, it needs the network the first
  time, because cargo has only downloaded what it needed for building.
- The lists hold what the packagers have to account for. On the other processors that the
  distributions build for, the app uses the same crates or up to three fewer, so nothing is missing
  there.
- The checks compare the same lists on a Mac or an Arm machine as in CI. There,
  `scripts/packaging-deps.sh` needs the network the first time too, because cargo has only downloaded
  the crates of that system.
- Plain `cargo vendor` fetches the crates of every system. A distribution that ships that whole
  folder makes its list of bundled crates from the folder.
