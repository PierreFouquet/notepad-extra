# ADR-0081: Ubuntu 22.04 leaves with GitHub's build machine

Status: accepted
Date: 2026-12-15
Issue: #179
Governs: packaging/support-floors.toml, .github/workflows/packaging.yml, .github/workflows/release.yml, docs/supported-systems.md

## Context

The Linux packages are built on GitHub's Ubuntu 22.04 machine, because a package runs only where
glibc is at least as new as on the machine that built it (ADR-0086). GitHub retires that machine on
2027-04-17. Ubuntu supports 22.04 until 2027-05-31.

For the six weeks between, the packages could be built inside an Ubuntu 22.04 container on a newer
machine. Without that, packages built on 24.04 would not start on a release we still list.

## Decision

Ubuntu 22.04 and glibc 2.35 leave the list together with the machine, on 2027-04-17. Six weeks of a
container build are not worth it. This is the maintainer's decision, and the only exception to
ADR-0078.

## Consequences

- The floor and the machine move in one change, to Ubuntu 24.04 and glibc 2.39. One is never changed
  without the other.
- The README and AGENTS.md name the exception and its dates.
- The next Ubuntu release follows ADR-0078 again.
