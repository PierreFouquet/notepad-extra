# ADR-0064: The language is told from the file name, not the content

Status: accepted
Date: 2026-07-07
Issue: #32
Governs: crates/syntax/src/lib.rs

## Context

A file's language can be read from its name, or from its first line, where a script says which
program runs it (`#!/bin/sh`). The app went by the name before its rewrite. Reading the first line
would mean that detection also needs the text of the file.

## Decision

Only the name counts: first the extension, then the whole name, as for `Makefile`, then our own
short list of extensions (ADR-0151). What none of them knows is plain text. First lines were left
out of #32 on purpose.

## Consequences

- For a few files the name does not say enough, such as `~/.ssh/config`. There the folder counts as well
  (ADR-0288).
- Detection needs nothing but a path. It works before a file is read and for one that does not exist
  yet.
- A script without an extension opens as plain text. The user picks its language by hand (ADR-0065).
- Looking at the first line as well could be added later as a step after the name.
