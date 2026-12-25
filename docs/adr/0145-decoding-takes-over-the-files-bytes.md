# ADR-0145: Decoding takes over the file's bytes instead of copying them

Status: accepted
Date: 2026-10-10
Issue: #126
Governs: crates/core/src/encoding.rs, crates/iced/src/main.rs

## Context

A file is read into memory as bytes and then becomes text. For UTF-8, which is nearly every file,
bytes and text are the same thing, and only a check is needed. The first version checked and then
copied, so for a moment every file was in memory twice.

## Decision

Each decoder has a form that takes the bytes over from the caller, with `_owned` in its name. If
they are valid UTF-8, the same memory becomes the text. A BOM is removed in place.

## Consequences

- Other encodings have to be converted, so they still need a second buffer.
- The forms that only borrow the bytes remain. They copy once and then call the others. Tests and
  fuzz targets use them. The app itself uses the owned ones.
- Whoever needs the raw bytes as well, for instance to recognise a change on disk (ADR-0044), has to
  look at them before decoding.
