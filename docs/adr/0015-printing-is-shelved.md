# ADR-0015: Printing is shelved

Status: accepted
Date: 2026-07-19
Issue: #83
Governs: none

## Context

Notepad++ can print the open file, with a preview. This app cannot. #83 asked for it, and for a way
to do it on Linux, Windows and macOS that works offline and needs no heavy dependencies. No such way
had been worked out.

## Decision

Printing is not being worked on. The maintainer closed #83 with "shelve this for now".

## Consequences

- A user who wants a file on paper opens it in another program.
- The idea is not rejected. Taking it up again starts with the open question in #83: how to print on
  each system without heavy dependencies.
