# ADR-0209: The app is native and has no web view

Status: accepted
Date: 2026-07-03
Issue: #25, #16, #17
Governs: crates/iced

## Context

Until version 0.4.0 the app was a web page inside a native window, built with Tauri and the editor
CodeMirror 5. That kept it out of Debian and Fedora. CodeMirror was included minified, which means
squeezed together by a tool so that people can no longer read or edit it. Debian does not count that
as source code. Its version 5 was also no longer developed. The web view also brought in hundreds of
crates and the system's web engine.

Shipping CodeMirror in readable form (#16) and finding a way to package all the crates (#17) would
have solved only one problem each. Both had the same cause.

## Decision

The interface was rewritten in Rust and draws itself. No part of the app is a web page, and no web
engine is used, not even for a single feature.

## Consequences

- #16 disappeared, and #17 became a small task.
- Toolkits that show a web page were ruled out from the start, such as Dioxus on the desktop. The
  choice among the others is ADR-0005.
- What a browser gives for free had to be built, such as the right-click menu, or is still missing,
  such as support for screen readers (#82).
- The Markdown preview has to draw its text with the app's own toolkit (ADR-0014).
