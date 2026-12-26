# ADR-0203: The licence and dependency lists cover the Linux build

Status: superseded by ADR-0234
Date: 2026-07-18
Issue: #17
Governs: scripts/license-audit.sh, scripts/packaging-deps.sh, packaging/CRATE-LICENSES.md, packaging/deps

## Context

`Cargo.lock` holds the crates of all three systems. The licence list and the lists of dependencies
are made for the people who package the app for Debian, Fedora, openSUSE and Gentoo. They build it
on Linux and never build a crate that only Windows or macOS needs.

## Decision

Both scripts ask cargo for the crates of one system, by default the one they run on. In CI that is
Linux on x86_64. `TARGET=` chooses another.

## Consequences

- The lists hold exactly what those packagers have to account for.
- Generated on a Mac or on Windows they come out different, unless `TARGET=` names the Linux build.
- The licence check of ADR-0097 does not see crates that only the Windows or the macOS build uses.
- Plain `cargo vendor` fetches the crates of every system. A distribution that ships that whole
  folder makes its list of bundled crates from the folder.
