# ADR-0011: Plugins never use WASM or dynamic libraries

Status: accepted
Date: 2026-07-08
Issue: #6, #25
Governs: none

## Context

WebAssembly was the first proposal for plugins: it isolates them well and works with many languages.
It needs a runtime such as `wasmtime`, which is too large to get through Debian's rule that every
crate is packaged separately. The full plugin feature would then exist only in the AppImage and the
Flatpak, while the packages in the distributions would lack it.

Dynamic libraries (`.so`, `.dll`, `.dylib`) are the traditional way. They run with all the rights of
the app and are not isolated, so a crash in one takes the app down and a malicious one can record
what the user types. Rust has no stable binary interface, and an author would have to build one file
per system.

## Decision

Neither is used, for official plugins or for others.

## Consequences

- A plugin written outside this project is a Rhai script (ADR-0010).
- Plugins cannot be written in just any language.
