# ADR-0275: A crate without a licence file gets the standard text and its authors

Status: proposed
Date: 2026-12-27
Issue: #204
Governs: scripts/license-audit.sh, packaging/licences, packaging/THIRD-PARTY-LICENSES.txt

## Context

The packages carry the licence texts of what is built into the app. They come from the licence files
of the crates, but 28 of the 226 crates ship none: ten of iced, seventeen of objc2 and its
neighbours, which only macOS uses, and clipboard-win, which only Windows uses. MIT asks for its text
and the copyright line with every copy.

The choices are to leave these crates with their name and licence only, to copy each project's licence
file into this repository by hand and keep it current, or to put in the standard text of the licence
and the authors that the crate names. cargo-about falls back to the standard text.
cargo-bundle-licenses marks such a crate as not found, for a person to fill in.

## Decision

A crate without a licence file of its own appears under the standard text of its licence, MIT before
the others that it offers, or BSL-1.0, with the authors from its manifest. The crates of iced appear
under the notice of iced, which `THIRD-PARTY.md` has. The script fails for a crate that offers neither
licence.

## Consequences

- The file stays true without work when a crate is updated.
- The standard text has no copyright line of its own. Where a crate names no authors, the file points
  at its repository.
- A crate under another licence that ships no text stops the script, and a person decides.
- A distribution that wants each project's own file has to ask that project for it.
