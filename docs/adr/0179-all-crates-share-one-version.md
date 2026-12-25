# ADR-0179: All crates share one version number

Status: accepted
Date: 2026-07-07
Issue: #32, #99
Governs: Cargo.toml, crates/core/Cargo.toml, crates/iced/Cargo.toml, crates/syntax/Cargo.toml

## Context

The app consists of three crates, and each could have a version of its own. Nobody uses them apart
from the app, and every package shows one number. Version 0.4.0 had shown what happens when a number
is kept in several places: some of them were forgotten.

## Decision

The version is written once, as `[workspace.package].version` in the root `Cargo.toml`. Every crate
inherits it, and so do the packages and the About panel.

## Consequences

- A release raises one number for the code.
- Two files cannot inherit it: the AppStream data and the man page.
  `shipped_metadata_matches_the_crate_version` fails until both are raised too.
- A crate gets a new number even when nothing in it has changed.
