# ADR-0093: A package passes only when its window appears on a clean system

Status: accepted
Date: 2026-12-24
Issue: #183, #190
Governs: .github/workflows/packaging.yml, packaging/smoke-linux.sh, packaging/smoke-desktop.sh, packaging/smoke-windows.ps1, packaging/smoke-macos.sh, packaging/wayland-window.sh, packaging/smoke-common.sh

## Context

Version 0.6.0 passed every package test and did not start on the Windows, macOS and Linux machines
it was reported from. The tests only checked that the process was still alive after a few seconds,
on machines that had what a user may lack: Visual Studio's runtime on Windows, the graphics
libraries that the test's own X server had pulled in on Linux, and a macOS app that had never been
treated as a download. Nothing looked for a window, and nothing ran on Wayland.

## Decision

A package test starts the app under the conditions of a user, and passes only when the editor's own
window has appeared.

- **Linux:** the package goes into a clean container. The display servers run outside it, so only
  the declared dependencies can supply a library. X11 and Wayland are both tried. The AppImage is
  started through FUSE, and also with FUSE bypassed.
- **Windows:** the Visual C++ runtime is moved out of reach first.
- **macOS:** the app is copied out of the `.dmg`, its signature is verified the way Gatekeeper does,
  and it is opened the way the Finder does.

## Consequences

- A process that only stays alive does not pass. Since ADR-0075 an app that failed to start waits in
  an error dialog, so the tests also read what it wrote to the error output.
- On X11 the test reads the pixels, because an empty window counted as open.
- What a start does not need stays untested, such as the library for file dialogs (ADR-0087).
- The Windows test renames system files, so it runs only on a throwaway machine.
