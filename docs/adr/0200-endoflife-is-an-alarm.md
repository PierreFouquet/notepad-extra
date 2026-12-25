# ADR-0200: endoflife.date raises the alarm; the vendor's page decides

Status: accepted
Date: 2026-12-15
Issue: #177, #190
Governs: scripts/os-floors.sh, packaging/support-floors.toml

## Context

The dates in `packaging/support-floors.toml` are written down by hand from each vendor's page, and
vendors move them. The weekly check (ADR-0083) needs something to compare them with. endoflife.date
is the one source that covers macOS, Windows, Debian, Ubuntu, Fedora, openSUSE and Linux Mint in a
form a script can read. It is not the vendors' own word.

## Decision

The check compares every floor and every list of tested releases (ADR-0183) with endoflife.date.
Each finding asks the reader to confirm it on the vendor's page that the floors file names, and only
that page can change the file.

A floor is reported when the database calls it ended, or gives an earlier end than the file. A later
end is not reported.

## Consequences

- Vendors do postpone an end, Fedora for example. The review date in the file catches that case, so
  the check stays quiet about it.
- For each system the check reads the date that matches our policy (ADR-0079, ADR-0080), such as
  Debian's regular security support and not its LTS.
- No answer from the database says nothing about a floor. It is reported apart from the findings,
  and so is an answer the script cannot read, which means that the check itself needs repair.
