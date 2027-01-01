# ADR-0098: Patched crates are kept as a release plus a recorded patch

Status: accepted
Date: 2026-10-10
Issue: #149
Governs: vendor, scripts/vendored-crates.sh, Cargo.toml

## Context

A bug in a crate can hit this app after its authors have corrected it but before they have released
the correction. A newer release may also be out of reach because another crate requires the older
one. #149 was both: some files with right-to-left text crashed the editor. Working around it in the
app was considered first.

## Decision

The app stays on the newest release that its other crates allow. If that release has a bug that hits
us and its authors have a fix, their fix is applied to a copy of the release under `vendor/`. The
copy records which release it came from, with its checksum, and the exact difference as a patch
file.

## Consequences

- CI downloads the release, checks its checksum, applies the patch and compares the result with the
  copy. An edit that is missing from the record fails the build. `Cargo.lock` cannot do this for a
  copy, because it keeps a checksum only for crates from crates.io.
- `cargo audit` skips copies, so the same script checks them for known security problems as if they
  were the release.
- Our formatting, lint and test checks do not run over the copy. It is not our code.
- The `VENDORED.md` in every copy says when it can be deleted.
- In the lists for the distributions (`scripts/packaging-deps.sh`), the copy is missing from the
  downloads for Gentoo, is still named among the bundled crates for Fedora and openSUSE, and is
  marked PATCHED in the report for Debian, which has to apply the same patch to its own package.
- The copies today are cosmic-text (ADR-0263), iced's painter (ADR-0309), and syntect (ADR-0319).
