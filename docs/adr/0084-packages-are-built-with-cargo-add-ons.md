# ADR-0084: Packages are built with cargo's packaging add-ons

Status: accepted
Date: 2026-07-12
Issue: #43
Governs: crates/iced/Cargo.toml, crates/iced/wix/main.wxs, packaging

## Context

The first version of the app was built with Tauri, whose bundler made every package from one
configuration file. The rewrite in Rust and iced (#25) does not use Tauri, so its packages needed
another way.

## Decision

Each package format has its own small tool, and its settings live in or next to the app's manifest:

- `.deb`: cargo-deb
- `.rpm`: cargo-generate-rpm
- `.app` and `.dmg`: cargo-bundle, then macOS's own `hdiutil`
- `.msi`: cargo-wix, which drives the WiX Toolset
- AppImage: linuxdeploy, which is not a cargo add-on

## Consequences

- The version comes from the manifest. The other facts, such as the name and the description, are
  written once per format, so they are in several places. Tests compare them.
- Each tool has its own rules, for example about which folder a path starts from. Comments at each
  place say which.
- These packages are for downloading from GitHub. Debian, Fedora and other distributions build their
  own from the source (#7, #8).
