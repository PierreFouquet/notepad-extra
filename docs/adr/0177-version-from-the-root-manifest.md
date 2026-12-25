# ADR-0177: The version the app shows comes from the root Cargo.toml, not from git

Status: accepted
Date: 2026-07-18
Issue: #40, #46
Governs: crates/iced/build.rs, Cargo.toml

## Context

The About panel shows the app's version (#40). The first build script looked for it in several
places: an environment variable, then the newest git tag, then the root `Cargo.toml`, which it read
by hand. Because the tag came before the manifest, a build made between raising the number and
tagging it still showed the old one.

## Decision

The About panel shows the version of the workspace (ADR-0179), which is compiled into the app
because it can never look anything up on the network (ADR-0001). git is not asked. When building a
package, you can set another text with the environment variable `NOTEPAD_EXTRA_VERSION`, without
changing the manifest.

## Consequences

- Every build shows the number in its source: a developer's, a tester's and a release, even before
  anything is tagged.
- The build needs neither git nor the network, and no crate that reads TOML.
