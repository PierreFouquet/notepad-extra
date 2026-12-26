# ADR-0234: The licence and dependency lists are for Linux on x86_64, wherever they are made

Status: superseded by ADR-0246
Date: 2026-12-25
Issue: #272
Governs: scripts/license-audit.sh, scripts/packaging-deps.sh, packaging/CRATE-LICENSES.md, packaging/deps

## Context

`Cargo.lock` holds the crates of all three systems. The licence list and the lists of dependencies
are made for the people who package the app for Debian, Fedora, openSUSE and Gentoo. They build it
on Linux and never build a crate that only Windows or macOS needs.

Until now (ADR-0203) the scripts took the machine they ran on as the target. The committed lists
come from Linux on x86_64, so on any other machine both checks failed. Their message said to make
the lists again, and doing so replaced them with lists for the wrong system.

## Decision

Both scripts ask cargo for the crates of one system. It is `x86_64-unknown-linux-gnu`, whatever
machine they run on. `TARGET=` chooses another.

## Consequences

- The lists hold what those packagers have to account for. On the other processors that the
  distributions build for, the app uses the same crates or up to three fewer, so nothing is missing
  there.
- The checks compare the same lists on a Mac or an Arm machine as in CI. Such a machine needs the
  network the first time, because cargo has only downloaded the crates of its own system.
- The licence check of ADR-0097 does not see crates that only the Windows or the macOS build uses
  (#271).
- Plain `cargo vendor` fetches the crates of every system. A distribution that ships that whole
  folder makes its list of bundled crates from the folder.
