# ADR-0155: The language list is grouped by hand

Status: accepted
Date: 2026-07-07
Issue: #32
Governs: crates/syntax/src/lib.rs

## Context

Over 200 languages in one long list are hard to look through. The first version showed them in
groups such as Popular, Web and Scripting, and the new picker should do the same. syntect has no
groups.

## Decision

A list in the code names the groups and the better-known languages in each. All other languages go
into a last group called Other. Plain Text and Auto-detect are in no group and stand at the top.

## Consequences

- Every language of the set is in the picker exactly once, even if it has not been put in a group
  yet. Only `SSH Common`, `SSH Crypto` and the empty placeholders are left out (ADR-0285).
- The list may name a language that the set does not have. It is left out without a message, so a
  spelling mistake shows only as a language under Other.
