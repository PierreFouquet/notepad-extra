# ADR-0140: New files are UTF-8 without a BOM

Status: accepted
Date: 2026-07-13
Issue: #59, #103
Governs: crates/core/src/encoding.rs

## Context

Support for many encodings raised the question which one a new file gets. Until then every file was
UTF-8, because the app knew nothing else.

## Decision

It stays that way. UTF-8 without a BOM is the default, and nothing changes for somebody who never
touches the encoding.

## Consequences

- A new file can hold every character, so saving it never fails because of the encoding (ADR-0036).
- UTF-8 with a BOM can be chosen for programs that ask for one.
