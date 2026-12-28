# ADR-0240: In a package test, the image and the install are tried three times

Status: superseded by ADR-0281
Date: 2026-12-26
Issue: #361
Governs: packaging/try-again.sh, packaging/smoke-linux.sh, packaging/smoke-desktop.sh, .github/workflows/packaging.yml, AGENTS.md

## Context

A failed test is never tried again until it passes; that is a rule of this project. But the package
tests need servers that nobody here controls, and those are sometimes broken for a moment or in the
middle of an update. For that reason ADR-0185 allowed three tries for the install, and for nothing
else.

In the night before this decision, two checks failed earlier than that, while they downloaded the
image of the system. The connection to quay.io broke off once, and Docker Hub once answered
`502 Bad Gateway`. A third check used up its three tries for the install, because the servers of
openSUSE lacked files for longer than that. Nothing was wrong with the packages.

## Decision

This replaces ADR-0185. Two things are tried up to three times:

- the download of the system's image, after pauses of 15 seconds and one minute.
- the install, after pauses of one and four minutes. Every try fetches the index of the distribution
  again.

The test itself, which starts the app and looks for its window, is never tried again.

A check that still fails after these tries, only because a server outside failed, may be started again
without asking the maintainer, once for a run. AGENTS.md §2 rule 6 has the conditions.

## Consequences

- A package that cannot be installed still fails, with the reason, but at least five minutes later.
  An image that cannot be downloaded fails at least 75 seconds later.
- A download that hangs is not tried again. The check then ends at its time limit, as before.
- zypper and dnf have to be told to fetch the index, because they would otherwise keep the one they
  have.
- Whoever starts a check once more has to read its log first. `restart-unstarted.yml` cannot do that,
  so it still leaves a run alone in which something failed (ADR-0111).
- On your own machine, `docker run` downloads an image that is missing, in one try.
