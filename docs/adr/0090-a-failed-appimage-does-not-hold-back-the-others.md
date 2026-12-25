# ADR-0090: A failed AppImage does not hold back the .deb and .rpm

Status: accepted
Date: 2026-07-03
Issue: #23, #45, #190
Governs: .github/workflows/release.yml, .github/workflows/packaging.yml

## Context

Version 0.4.0 came out without a single Linux package. All three were built in one step, the
AppImage failed, and the finished `.deb` and `.rpm` were thrown away with it. The AppImage is the
likeliest to fail, because its tool, linuxdeploy, is downloaded during the build.

## Decision

The AppImage is built in a separate step that may fail. The `.deb` and `.rpm` must succeed, and they
are released or tested whatever happens to the AppImage.

## Consequences

- A release can come out without an AppImage. The release job then only writes "no AppImage" into
  its log, so you have to look at the list of files to notice.
- On a pull request a failed AppImage does not go unnoticed. Every test that wants to open it fails.
