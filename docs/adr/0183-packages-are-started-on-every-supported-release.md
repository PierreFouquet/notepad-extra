# ADR-0183: Packages are started on every supported release, taken from the floors file

Status: accepted
Date: 2026-12-24
Issue: #190
Governs: packaging/support-floors.toml, packaging/smoke-matrix.sh, .github/workflows/packaging.yml

## Context

Each package used to be started on one system: the `.deb` on one Debian, the `.rpm` on one Fedora,
and so on. The reports in #183 came from other systems, and the `.rpm` could not even be installed
on openSUSE. The packages for Arm on Linux, the `.exe` for Arm and the Intel `.dmg` were released
without ever having been started.

## Decision

Every package is installed and started on every supported release it is meant for. The releases are
listed only in `packaging/support-floors.toml`, and `packaging/smoke-matrix.sh` turns the lists into
the jobs of `packaging.yml`.

Distributions without releases are tested as they are on that day: openSUSE Tumbleweed, Arch Linux
and Gentoo. So is Bazzite. Silverblue and Kinoite follow the newest Fedora.

## Consequences

- Dropping or adding a release in that file changes the tests with it. The weekly check (ADR-0083)
  reports a list that no longer matches what the vendors support.
- A job that got lost would leave the run green. The script therefore has a self-test with every job
  it has to print, and it runs before the list is used.
- Windows has no list, because GitHub offers no choice of Windows 11 releases.
  `docs/supported-systems.md` says what stands in.
- A change waits for about fifty jobs.
