# ADR-0034: Every file opens, binary ones too; there is no hex view

Status: accepted
Date: 2026-07-04
Issue: #50, #59
Governs: crates/core/src/encoding.rs

## Context

At first the app read UTF-8 only, and any other file ended in an error. Notepad++, which the app
wants to keep up with, opens files in older encodings too. That left the files whose encoding cannot
be told, and the ones that are not text at all. For those the choice was between a separate hex view
and letting the encodings deal with them.

## Decision

- Opening a file never fails because of what is in it. The bytes are decoded with the encoding that
  fits best (ADR-0248), and a sequence that is not valid in it becomes the replacement character
  U+FFFD.
- There is no hex view. Bytes that are not text are shown through the chosen encoding.

## Consequences

- Only the disk can make opening fail: a missing file, no permission.
- No bytes may crash the decoder. A fuzz target feeds it arbitrary ones.
- A binary file looks like nonsense, and the app does not say why.
- A file that was opened with replacement characters and is then saved has lost the bytes behind
  them. So the app asks before the first save (ADR-0224).
