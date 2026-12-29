# ADR-0276: What the file of third-party licences holds

Status: accepted
Date: 2026-12-27
Issue: #204
Governs: scripts/license-audit.sh, packaging/licences, packaging/THIRD-PARTY-LICENSES.txt, crates/syntax/tests/acknowledgements.rs, crates/syntax/tests/sources.txt

## Context

The packages carry the licence texts of what is built into the app. They come from the licence files
of the crates. 28 of the 223 crates of others ship none: ten of iced, sixteen of objc2, which only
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

Two things are built in that no licence file of a crate shows. Some source files carry notices of
their own, such as those of the Android Open Source Project in `tiny-skia`, Dan Nicholson in
`xkeysym` and W3C in `winit`. And Microsoft's C runtime is linked into the Windows program (ADR-0074).
In the section "Distributable Code" of the Visual Studio 2022 Community licence terms
(<https://visualstudio.microsoft.com/license-terms/vs2022-ga-community/>, read on 2026-12-27) we
found no demand for a text or notice with the program. It does ask whoever distributes such code to
have distributors and end users agree to terms that protect it at least as much as that agreement.
The list it points to (<https://aka.ms/vs/17/redistribution>) does not name the static libraries.

## Decision

- The crates of iced and of objc2 get their project's notice. objc2's has both copyright lines.
- Another crate without a licence file gets the standard text of its licence, MIT before the others
  that it offers, or BSL-1.0, with the authors from its manifest. Today that is `dispatch` and
  clipboard-win. The script fails for a crate that offers neither.
- Microsoft's C runtime has no text in the file.
- `two-face` lists the licences of only some of the syntax definitions and themes that are built
  in. The others that ask for a notice have theirs in `syntaxes-and-themes-by-hand.txt`, copied from
  the projects they come from (#650). `crates/syntax/tests/sources.txt` says for each theme and
  language where it comes from, and a test fails for one that is not there.
- Notices at the top of source files are not collected. The Wayland protocol files and the definitions
  of C# and YAML are the exceptions, because for some of the first and both of the others the file
  itself is the only place that names their licence.

## Consequences

- The file stays true without work when a crate is updated. A new notice of iced or objc2 has to be
  copied by hand, and so does the notice of a theme or language that `two-face` does not list.
- The file is not complete in the strict sense: a notice at the top of a source file can be missing,
  and Microsoft's C runtime is not in it. A distribution that wants the notices reads the sources.
- A GPL program may be linked with Microsoft's C runtime and passed on, says the GNU project
  (<https://www.gnu.org/licenses/gpl-faq.html#WindowsRuntimeAndGPL>, read on 2026-12-27). The question
  there is about the DLLs. It says nothing about a runtime that is linked statically, as ours is.
- libfuse, in the AppImage's runtime, is under the LGPL-2.1 and linked statically. The file holds its
  text. ADR-0279 says which source the release page offers for it.
