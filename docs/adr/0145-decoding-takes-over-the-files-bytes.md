# ADR-0145: Decoding takes over the file's bytes instead of copying them

Status: accepted
Date: 2026-10-10
Issue: #126
Governs: crates/core/src/encoding.rs, crates/iced/src/main.rs, crates/iced/src/opening.rs

## Context

A file is read into memory as bytes and then becomes text. For UTF-8, which is nearly every file,
bytes and text are the same thing, and only a check is needed. The first version checked and then
copied, so for a moment every file was in memory twice.

## Decision

Each decoder has a form that takes the bytes over from the caller, with `_owned` in its name. If
they are valid UTF-8, the same memory becomes the text. A BOM is removed in place.

## Consequences

- Other encodings have to be converted, so they still need a second buffer.
- Tests and fuzz targets that still need the bytes pass a copy.
- Code that also needs the raw bytes, for instance to recognise a change on disk (ADR-0044), has to
  use them before decoding.
