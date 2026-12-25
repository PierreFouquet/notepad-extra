# ADR-0085: Packaging tools are pinned and raised on purpose

Status: accepted
Date: 2026-12-24
Issue: #145, #134
Governs: packaging/tool-versions.env, packaging/build-linux.sh, packaging/build-macos.sh, packaging/build-windows.ps1, packaging/appimage/build-appimage.sh

## Context

The build used to take the newest version of each packaging tool. On 2026-09-20 cargo-bundle 0.12
came out with another form of its settings, and from then on the macOS package failed on every
change. The other tools could have done the same at any time, also in the middle of a release.
linuxdeploy and the part that starts an AppImage came from downloads that change in place, so our
packages could change without any change of ours.

## Decision

`packaging/tool-versions.env` names the exact version of every tool that builds a package. Downloads
that carry no checksum of their own get one there. Only the `packaging/build-*` scripts install
these tools. A version is raised in a change of its own.

## Consequences

- A new version arrives when we choose it, and `packaging.yml` then builds, installs and opens every
  package with it.
- Nobody tells us about a new version. We have to look.
- The file holds only `NAME=value` lines and comments, because both bash and PowerShell read it.
- `the_packaging_tools_are_installed_at_their_pinned_versions` fails when a script or a workflow
  installs one of the cargo tools in any other way.
- WiX comes from the pinned download on every Windows machine, although GitHub's x86-64 ones have it
  installed. The Arm ones do not, and this way both use the same.
- cargo-audit is not pinned (ADR-0112). It has to keep up with the database it reads.
