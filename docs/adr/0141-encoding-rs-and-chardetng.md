# ADR-0141: Encodings are handled by encoding_rs and chardetng

Status: accepted
Date: 2026-07-13
Issue: #50, #103
Governs: crates/core/Cargo.toml, crates/core/src/encoding.rs

## Context

Reading and writing old encodings takes large tables, and telling them apart takes statistics about
languages. Both exist as crates. The app has to stay offline and free of C code (ADR-0001,
ADR-0002), and distributions have to be able to package what it uses.

## Decision

`encoding_rs` converts between bytes and text. It follows the WHATWG Encoding Standard, the one web
browsers use. `chardetng`, made to go with it, guesses the encoding of files that do not say
(ADR-0035).

## Consequences

- Both are pure Rust, use no network, and have licences that fit GPL-3.0-or-later
  (`packaging/CRATE-LICENSES.md`).
- Names and rules are those of the standard. A file in ISO-8859-1, for example, is read as
  Windows-1252, which has more characters.
- `encoding_rs` reads UTF-16 but does not write it, so we write UTF-16 ourselves.
- `encoding_rs_io`, which adds reading in pieces, was considered as an extra. It is not used: files
  are read whole.
