# ADR-0097: No dependency may be copyleft-only

Status: accepted
Date: 2026-07-18
Issue: #17
Governs: scripts/license-audit.sh, packaging/CRATE-LICENSES.md

## Context

Debian, Fedora, openSUSE and Gentoo build the app from source and account for the licence of every
crate in it before they ship it. When this was decided, all 286 crates had a permissive licence that
fits GPL-3.0-or-later. One new dependency can end that without anybody noticing.

Many crates offer a choice, such as `Apache-2.0 OR GPL-2.0-only`. GPL-2.0-only does not fit
GPL-3.0-or-later, but nobody has to pick that side.

## Decision

`scripts/license-audit.sh` compares the licence of every crate with a list of allowed ones. A
licence is on that list only if it fits GPL-3.0-or-later and both Debian and Fedora accept it.

A crate passes if at least one of the licences it offers is allowed in full, and that is the one we
use it under. A crate that offers nothing but copyleft fails CI until a person has decided.

## Consequences

- `packaging/CRATE-LICENSES.md` lists every crate of the Linux build with its licence, for the people
  who package the app. CI fails when it no longer matches `Cargo.lock`.
- A crate under a new licence fails first, however harmless the licence is. Adding one to the list
  takes evidence for all three conditions, as in ADR-0204.
- The check looks at every crate in `Cargo.lock`, also at those that only Windows or macOS uses
  (ADR-0246).
- Copied code and the bundled font are not crates. `THIRD-PARTY.md` records them.
