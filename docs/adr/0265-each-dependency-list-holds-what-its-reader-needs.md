# ADR-0265: Each dependency list holds the crates that its reader needs

Status: accepted
Date: 2026-12-26
Issue: #271, #316, #471
Governs: scripts/license-audit.sh, scripts/packaging-deps.sh, packaging/CRATE-LICENSES.md, packaging/deps

## Context

The licence list and the lists of dependencies are made for the people who package the app for
Debian, Fedora, openSUSE and Gentoo. They held the same crates, those that building and testing the
app uses on Linux (ADR-0246). That did not suit all of them.

The list of bundled crates for an RPM says what is inside the program, so that a security problem in
a crate can be traced to the packages that have it. A crate that only our tests use is not inside.

Gentoo's list says what to download. cargo looks up every crate in `Cargo.lock` before it builds, and
stops if one is missing, also one for Windows or one that only the tests use.

The lists must not depend on the machine that makes them, or the checks would fail on every machine
but CI's. The licence check must not be limited to the systems that we build for: nothing would notice
a system missing from such a list, and before ADR-0246 nobody had checked the crates that only the
Windows and macOS builds use.

## Decision

This replaces ADR-0246.

- The licence list and the report for Debian hold the crates that building and testing the app uses
  on `x86_64-unknown-linux-gnu`.
- The RPM list holds the normal and build dependencies of the app on that system. Build dependencies
  count, because what they write can end up inside the program.
- The Gentoo list holds every crate from crates.io in `Cargo.lock`, whatever system it is for.
- All of them come out the same whatever machine makes or checks them. `TARGET=` chooses another
  system for the three that have one.
- The licence check looks at every crate in `Cargo.lock`, whatever system it is for.

## Consequences

- A crate that only Windows or macOS uses fails CI if its licence is not allowed. So does one that
  only Android or the web uses, although no package of ours has it. All of them are allowed today.
  If that ever stops an update that we need, naming the targets is the way out.
- The licence script needs the crates of every system. Even on Linux, it needs the network the first
  time, because cargo has only downloaded what it needed for building.
- On the other processors that the distributions build for, the app uses the same crates as on
  x86_64 or a few fewer, with one exception: on some, such as ppc64le, s390x and loong64, it also has
  `errno`, which the RPM list lacks. `TARGET=` makes the list for them.
- The checks compare the same lists on a Mac or an Arm machine as in CI. There,
  `scripts/packaging-deps.sh` needs the network the first time, because cargo has only downloaded the
  crates of that system.
- Gentoo downloads crates that it never builds.
- Plain `cargo vendor` fetches the crates of every system. A distribution that ships that whole
  folder makes its list of bundled crates from the folder.
