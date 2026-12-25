# ADR-0088: The .rpm names libraries by soname

Status: accepted
Date: 2026-12-24
Issue: #191
Governs: crates/iced/Cargo.toml

## Context

The `.rpm` asked for the libraries of ADR-0087 by the names of their Fedora packages, such as
`dbus-libs`. openSUSE calls the same package `libdbus-1-3`. So the package could not be installed
there, although the README offered it. It had only ever been tested on Fedora.

## Decision

The `.rpm` asks for each library by its soname, for example `libdbus-1.so.3()(64bit)`. rpm gives
that name to every package that holds the library, on every distribution.

## Consequences

- One `.rpm` installs on Fedora and on openSUSE.
- The name is exactly what the app opens, so a package with another version of the library does not
  count.
- fontconfig stays a package name, which is the same everywhere, because the app reads its files and
  does not open its library.
- The `.deb` keeps package names, because Debian and Ubuntu share them.
