# ADR-0083: Floors are checked weekly, never on a PR

Status: accepted
Date: 2026-12-15
Issue: #177, #174
Governs: .github/workflows/os-floors.yml, scripts/os-floors.sh

## Context

`packaging/support-floors.toml` records for each system the date its vendor drops the oldest release
we support, and the date we look at it again. Nothing pointed out that such a date had come. #174
found the reviews of Windows 11 23H2 and Fedora 43 weeks overdue, and the `.msi` still installed on
a Windows that no longer got updates.

The first version of a check also ran on every PR. There it showed a due date as a warning and
failed only when the check itself was broken. The maintainer does not want it on PRs at all.

## Decision

`.github/workflows/os-floors.yml` runs every Monday, and can be started by hand if you want the
answer sooner. It never runs on a PR. A run fails on anything but a clean result.

Everything the check looks at comes from the floors file and from one public database (ADR-0200).

## Consequences

- Raising a floor clears its findings. Nothing in the check has to change with it.
- A PR that changes the floors file, the check or its workflow is not tested by CI in that respect.
  Its author runs the two commands from AGENTS.md §6. The test that keeps every copy of a floor
  equal to the file still runs on every PR.
- After a floor is raised, a run by hand on `main` clears the alarm without waiting for Monday.
- GitHub switches a scheduled workflow off after 60 days without activity in the repository, and
  sends an e-mail before it does (ADR-0109). The look at every floor before a release is the second
  line.
