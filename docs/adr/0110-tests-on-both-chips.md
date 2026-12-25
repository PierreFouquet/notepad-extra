# ADR-0110: Tests run on both chips of every system

Status: accepted
Date: 2026-12-24
Issue: #203, #25
Governs: .github/workflows/native-ci.yml

## Context

The packages are for two kinds of chip on Linux, Windows and macOS. The tests of the shell ran on
one of them for each system, and the tests of the core only on Linux with an Intel or AMD chip. The
rest got no more than a check that the window opens.

Our own code has nothing in it that depends on the chip. Libraries it uses do: tiny-skia, which
draws the window, memchr, which the search uses, and simdutf8, which the decoding uses, have
separate code for ARM and for x86_64.

## Decision

`native-ci.yml` runs the tests of the shell, the core and the syntax crate on six machines: Linux,
macOS and Windows, each with both chips.

## Consequences

- A fault in the code one chip uses shows up in a test before a user meets it.
- Every PR needs six machines for this job. GitHub sometimes has no Mac with an Apple chip free.
  ADR-0111 says what happens then.
- The tests need no screen and no graphics card, so they are the same everywhere. The started window
  is looked at only on Linux in this workflow; `packaging.yml` does it on the other systems.
