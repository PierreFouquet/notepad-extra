# ADR-0035: Encoding is detected by BOM, then UTF-8, then a guess

Status: superseded by ADR-0248
Date: 2026-07-13
Issue: #59, #103
Governs: crates/core/src/encoding.rs

## Context

A text file does not say which encoding it is in, except when it starts with a BOM. Most files are
UTF-8, and those must come out of the app byte for byte as they went in. The rest has to be guessed
from the bytes, and a guess can be wrong.

## Decision

The first rule that fits decides:

1. The file starts with a BOM for UTF-8, UTF-16 LE or UTF-16 BE: that encoding.
2. The bytes are valid UTF-8: UTF-8 without a BOM.
3. Otherwise the `chardetng` crate guesses.

The guess may be any encoding the crate knows. It can leave out ISO-2022-JP and UTF-8, because in a
web browser guessing those is harmful. We allow both: these are the user's own files, not web pages
that could run a script. So far this makes no difference, because rule 2 takes all such files first.

## Consequences

- UTF-8, the common case, is never left to a guess.
- A wrong guess is possible, mostly for short files. The user corrects it by reopening the file in
  another encoding (ADR-0037, ADR-0038).
- UTF-16 without a BOM is not recognised.
- A file in ISO-2022-JP consists of ASCII bytes only, so rule 2 takes it. It opens as UTF-8, with
  its escape sequences as text.
- What happens when the guess has nothing to go on is ADR-0144.
