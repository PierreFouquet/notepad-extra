# ADR-0276: What the file of third-party licences holds

Status: proposed
Date: 2026-12-27
Issue: #204
Governs: scripts/license-audit.sh, packaging/licences, packaging/THIRD-PARTY-LICENSES.txt

## Context

The packages carry the licence texts of what is built into the app. They come from the licence files
of the crates. 28 of the 222 crates of others ship none: ten of iced, sixteen of objc2, which only
macOS uses, `dispatch`, also only macOS, and clipboard-win, only Windows. MIT asks for its text and
the copyright line with every copy.

The 28 come from four projects. iced has one notice, which `THIRD-PARTY.md` already holds. objc2 has
its own, with a copyright line: its releases up to 0.5 say "Copyright (c) Steven Sheldon", and the
file it has had since March 2026 says "Copyright 2026 Mads Marquart". The releases between, 0.6 and
0.3 of its crates, shipped no text. rust-dispatch has no licence file, and clipboard-win's is the
plain Boost text. So the choice is between copying objc2's notice by hand and keeping it, or giving
its crates the standard MIT text and the authors in their manifests, which for some names nobody.
cargo-about falls back to the standard text. cargo-bundle-licenses marks such a crate for a person to
fill in.

Two things the licence files do not show. KDE's blur protocol, in `wayland-protocols-plasma`, is
built into the Linux app and is under the LGPL-2.1-or-later only, while the crate says MIT. ADR-0097
allows no copyleft-only dependency until a person has decided. The LGPL fits the GPL-3. And some
source files carry notices of their own that no licence file repeats, such as those of the Android
Open Source Project in `tiny-skia`, Dan Nicholson in `xkeysym` and W3C in `winit`.

## Decision

- The crates of iced and of objc2 get their project's notice. objc2's has both copyright lines.
- Another crate without a licence file gets the standard text of its licence, MIT before the others
  that it offers, or BSL-1.0, with the authors from its manifest. Today that is `dispatch` and
  clipboard-win. The script fails for a crate that offers neither.
- The app keeps the blur protocol. The file holds the LGPL text. This needs the maintainer's yes.
- Notices at the top of source files are not collected. The Wayland protocol files are the exception,
  because for some of them the file itself is the only place that names a licence.

## Consequences

- The file stays true without work when a crate is updated. A new notice of iced or objc2 has to be
  copied by hand.
- The file is not complete in the strict sense: a notice at the top of a source file can be missing.
  A distribution that wants them reads the sources.
- A no to the blur protocol means a change to winit or its crates, or a build without it.
- libfuse, in the AppImage's runtime, is under the LGPL-2.1 and linked statically. The file holds its
  text. What else the LGPL asks of whoever passes the AppImage on has not been looked at.
