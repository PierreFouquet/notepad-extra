# ADR-0204: The Boost licence is allowed for dependencies

Status: accepted
Date: 2026-12-15
Issue: #171
Governs: scripts/license-audit.sh

## Context

Version 9 of notify, which watches files for changes, brought in the crate `xxhash-rust`. Its
licence, BSL-1.0, was not on the list of ADR-0097, so the licence check failed. That list takes a
licence only if it fits GPL-3.0-or-later and both Debian and Fedora accept it.

## Decision

BSL-1.0, the Boost Software License, is on the list. It meets all three conditions:

- The licence list of the GNU project counts it as compatible with the GPL.
- Debian ships code under it in its main archive.
- Fedora has it on its list of allowed licences.

## Consequences

- Any other crate under BSL-1.0 passes as well.
