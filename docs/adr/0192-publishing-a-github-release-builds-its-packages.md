# ADR-0192: Publishing a GitHub release builds its packages

Status: accepted
Date: 2026-05-31
Issue: none
Governs: .github/workflows/release.yml

## Context

At first every push to `main` made a draft release, and the drafts piled up. Then a version tag
started the build.

## Decision

The packages are built when somebody publishes a release on GitHub, and each job uploads its files
to that release. Starting the workflow by hand builds the same files and keeps them with the run,
without touching a release.

## Consequences

- A person decides when there is a release, and writes its text first.
- For the first minutes a published release has no files. Whatever needs the newest package has to
  look for one that is there, as the Windows package test does.
- A job that fails leaves the release without its files. The jobs for the other systems are not
  stopped.
