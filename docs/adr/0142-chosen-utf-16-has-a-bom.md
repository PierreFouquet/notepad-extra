# ADR-0142: UTF-16 chosen by hand is written with a BOM

Status: accepted
Date: 2026-07-13
Issue: #50
Governs: crates/core/src/encoding.rs

## Context

UTF-16 comes in two byte orders, and without a BOM nothing in the file says which one it is. The
list of encodings offers UTF-8 both with and without a BOM. For UTF-16 it had to be settled what an
entry means.

## Decision

UTF-16 LE and UTF-16 BE are offered once each, and both write a BOM, as is usual for UTF-16.

## Consequences

- A file saved this way is recognised for certain when it is opened again (ADR-0035).
- There is no way to ask for UTF-16 without a BOM. A file that came without one keeps it that way
  (ADR-0139).
