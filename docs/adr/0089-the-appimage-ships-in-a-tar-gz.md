# ADR-0089: The AppImage ships only inside a .tar.gz

Status: accepted
Date: 2026-12-24
Issue: #189
Governs: packaging/appimage/build-appimage.sh, .github/workflows/release.yml, .github/release-downloads.md

## Context

An AppImage is one file that a user downloads and opens. A browser saves it without the permission
to run, because a download cannot carry one. A double-click then does nothing. The first answer was
a note that asks for `chmod +x`, which helps only those who read it.

## Decision

The AppImage is packed into a `.tar.gz`, which keeps the permission, and only that archive is
released.

## Consequences

- The user unpacks the archive and opens what is inside. No terminal is needed.
- The bare file is not offered next to it, because that would keep a file that does not start on the
  download page.
- The package test unpacks the archive and starts the result without touching its permissions, so an
  archive that loses them fails the test.
- The other packages need nothing like it. `.deb`, `.rpm` and `.dmg` keep permissions themselves,
  and Windows has none of this kind.
