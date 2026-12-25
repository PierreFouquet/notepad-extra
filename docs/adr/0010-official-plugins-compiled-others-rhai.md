# ADR-0010: Official plugins are compiled in; everyone else's are Rhai scripts

Status: accepted
Date: 2026-07-08
Issue: #6, #25
Governs: none

## Context

Two kinds of plugin were asked for: official ones that come with the app, and ones a user puts into
a `plugins` folder. The second kind must work without a compiler and without rebuilding the app, on
every system, and it is code the project has not read. An early proposal ran all of them as
WebAssembly. Four ways without it were compared: dynamic libraries, separate processes, a scripting
language, and compiled-in modules only.

## Decision

- Official plugins are Rust modules in this repository, switched on by Cargo features and reviewed
  like any other change.
- Everyone else's are scripts in Rhai, a scripting language written in Rust. A script is dropped
  into the `plugins` folder.
- Both use the same set of functions to talk to the app: read and change the text, register a
  command, read the theme, store data, write to the log.

## Consequences

- A script can call only the functions the app gives it. It cannot reach files or the network unless
  such a function exists.
- Rhai can limit how much work a script does, so a runaway script cannot freeze the app.
- The same script file works on every system.
- Authors have to learn Rhai, and scripts are slower than compiled code.
- Compiled-in modules alone would have been simplest, but users could not add a plugin without
  building the app themselves.
- Not built yet. #6 tracks it. ADR-0011, ADR-0012 and ADR-0013 hold the rest of the design.
