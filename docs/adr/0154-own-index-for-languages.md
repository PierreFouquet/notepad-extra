# ADR-0154: Languages are looked up in an index of our own

Status: accepted
Date: 2026-10-10
Issue: #126
Governs: crates/syntax/src/lib.rs

## Context

syntect can find a language by extension or by name, but it goes through its whole list each time,
about 750 comparisons. Recognising one file did that up to three times.

## Decision

The first lookup builds an index of all extensions, file names and language names. Every lookup
after that is a single step.

## Consequences

- The index is built from the set the highlighter uses, so the two cannot disagree (ADR-0151).
- It has to give the answers syntect would. Where two languages claim the same extension, the later
  one in the list wins. A test compares both for every extension and name in the set (ADR-0137).
