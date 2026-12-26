# ADR-0185: An install in a package test is tried three times

Status: superseded by ADR-0240
Date: 2026-12-24
Issue: #200
Governs: packaging/smoke-linux.sh, packaging/smoke-desktop.sh

## Context

A failed test is never tried again until it passes; that is a rule of this project. But the package
tests also install files of the distribution, and its servers can be in the middle of an update.
openSUSE Tumbleweed failed on `main` that way: every server it asked lacked files that its own index
named. With about twenty systems to install on for every change, this was bound to happen again.

## Decision

The install, and only the install, is tried up to three times, after pauses of one and four minutes.
Every try fetches the index of the distribution again.

## Consequences

- A package that cannot be installed still fails, with the reason. It takes at least five minutes
  longer.
- Starting the app and looking for its window is never tried again.
- zypper and dnf have to be told to fetch the index, because they would otherwise keep the one they
  have.
