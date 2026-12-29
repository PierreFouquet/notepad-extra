# ADR-0151: One set of languages serves detection, the picker and the colours

Status: accepted
Date: 2026-07-07
Issue: #32
Governs: crates/syntax

## Context

The first version had a table of languages kept by hand, and each language also needed its own file
for the editor. The table and the files had to be kept in step.

## Decision

The syntax set of ADR-0063 is the only list of languages. Recognising a file, the language picker
and the highlighter all read it. It lives in a separate crate, `notepad-syntax`, which both the core
and the shell use.

## Consequences

- A language is added in one crate. Outside it, only its licence has to be named.
- A language that is detected or picked can always be highlighted.
- The set lacks a few file extensions, such as `.jsonc` and `.mjs`. A short list maps each to a
  language of the set. It is asked last, so it only fills gaps and never overrules the set.
