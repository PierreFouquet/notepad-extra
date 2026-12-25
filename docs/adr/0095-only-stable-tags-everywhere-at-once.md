# ADR-0095: Only stable tags are published, everywhere at one version

Status: accepted
Date: 2026-07-12
Issue: #110
Governs: .github/workflows/release.yml

## Context

The app should reach its users through many places: GitHub, the AUR, Snap, Flathub, Debian, Fedora,
Arch, openSUSE and Gentoo. If each is served by hand, they drift apart, and one of them gets
forgotten.

## Decision

Only a tagged stable release is published. There are no nightly or preview builds for now; that may
change later. One build goes to every place, at the same version and with the same features. CI does
it once the build and its installation tests have passed, and no place is served by hand. Each place
has its own workflow file, because each has its own rules and secrets.

## Consequences

- Once this is built, a failed installation test holds back all of them.
- CI can publish directly only to the AUR, Snap and Flathub. For Debian, Fedora, Arch, openSUSE and
  Gentoo it can only offer a clean source package; their maintainers decide when it appears.
- To try a change before its release, you have to build it from source.
- Not all of this is built yet. Today a release goes to GitHub only. Its files are built once more
  after the tests (ADR-0182), and no test holds them back. #110 and the issue of each place track
  the rest.
