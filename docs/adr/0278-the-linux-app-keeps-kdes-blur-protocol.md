# ADR-0278: The Linux app keeps KDE's blur protocol, which is LGPL only

Status: accepted
Date: 2026-12-27
Issue: #204
Governs: crates/iced/Cargo.toml

## Context

ADR-0097 allows no dependency that is only under a copyleft licence until a person has decided.
KDE's blur protocol is under the LGPL-2.1-or-later only. It comes with `wayland-protocols-plasma`,
whose own licence is MIT, so the licence check does not see it. It is built into the Linux app: the
`wayland` feature of winit brings the crate, and no other feature of winit leaves it out. The other
KDE protocols in the crate are not in the program. The LGPL fits the GPL-3.

The choices are:

- keep it, and carry the LGPL text in the packages,
- build winit without its `wayland` feature. The app then runs on a Wayland desktop through XWayland
  only, and not at all where XWayland is missing.
- a change that winit has to accept first, so that the protocol can be left out. We change other
  people's crates only for bugs that are already fixed upstream (ADR-0098), so it cannot be a patch
  of our own.

## Decision

The app keeps the protocol. `packaging/THIRD-PARTY-LICENSES.txt` holds the LGPL text, and the crate
list for the distributions names the exception.

## Consequences

- One part of the Linux app is under the LGPL-2.1-or-later.
- The licence check still does not see licences inside a crate. A new protocol under another
  licence would pass it.
- A winit that can leave the protocol out makes this needless.
