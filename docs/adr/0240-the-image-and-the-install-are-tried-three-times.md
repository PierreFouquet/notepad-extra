# ADR-0240: In a package test, the image and the install are tried three times

Status: accepted
Date: 2026-12-26
Issue: #361
Governs: packaging/pull-image.sh, packaging/smoke-linux.sh, packaging/smoke-desktop.sh, .github/workflows/packaging.yml, AGENTS.md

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

- the download of the system's image, after pauses of 15 seconds and one minute. If the registry says
  that it has no such image, it is not asked again.
- the install, after pauses of one and four minutes. Every try fetches the index of the distribution
  again.

If a check still fails, and its log shows that only a server outside failed, it may be started again
without asking the maintainer, once for a run. AGENTS.md §2 rule 6 has the conditions.

## Consequences

- A package that cannot be installed still fails, with the reason. It takes at least five minutes
  longer.
- Starting the app and looking for its window is never tried again.
- zypper and dnf have to be told to fetch the index, because they would otherwise keep the one they
  have.
- docker and podman tell a missing image from a broken server only in words. If they change those
  words, a missing image is asked for three times as well, and the check fails about a minute later.
- Whoever starts a check once more has to read its log first. `restart-unstarted.yml` cannot do that,
  so it still leaves a run alone in which something failed (ADR-0111).
- On your own machine, `docker run` downloads an image that is missing, in one try.
