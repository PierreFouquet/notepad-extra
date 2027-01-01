# Dependencies and licences

Status: accepted
Issue: #157, #17, #47, #129, #131, #145, #149, #159, #168, #198, #204, #266, #316, #471

Which code from others the project uses, under which conditions, and how that is checked.

## Contract

### Adding and updating

- A new dependency is the exception (ADR-0096). It is pure Rust (ADR-0002), uses no network when the
  app runs (ADR-0001) and has a licence that fits GPL-3.0-or-later (ADR-0097).
- Every dependency stays on the newest release that the others allow (ADR-0214).
- When `Cargo.lock` changes, these change with it: the lockfile of the fuzz crate,
  `packaging/CRATE-LICENSES.md` and the lists in `packaging/deps/`.
- The licence list and the RPM list are for Linux on x86_64, whatever machine makes or checks them
  (ADR-0265).
- `gentoo-crates.txt` names every crate from crates.io in `Cargo.lock`, whatever system it is for,
  because cargo does not build without one of them.
- `rpm-bundled-provides.txt` names only the crates that the release build uses: the normal and
  build dependencies of `notepad-iced`.
- Git writes every text file with LF line endings, on Windows too (`.gitattributes`), so the checks
  compare the same bytes everywhere.
- The report on what Debian lacks (ADR-0205) calls a crate missing only if Debian says so. Without
  an answer it says so and fails.
- A library that a crate opens at run time is named in the `.deb`, in the `.rpm` and in the README
  (ADR-0087).

### Licences

- The app is GPL-3.0-or-later (ADR-0016).
- No crate in `Cargo.lock` is copyleft-only, whatever system it is for (ADR-0097, ADR-0265).
- `packaging/CRATE-LICENSES.md` lists every crate of the Linux build with its licence.
- The check reads AND, OR and brackets in the licence of a crate, and `/`, the old way to write a
  choice. It reads `MIT/Zlib AND ISC` as `(MIT OR Zlib) AND ISC`, because that is stricter. If a crate
  names no licence, or one that the check cannot read, it fails until a person has looked at it
  (ADR-0097).
- `packaging/THIRD-PARTY-LICENSES.txt` holds the notices and licence texts of everything that is
  built into the app on Linux, Windows or macOS: the crates that the app is linked with, the copies
  of other people's code, the fonts, the syntaxes and themes, and Rust's standard library with the
  crates in it. A text that several of them share is in it once. Crates that only the tests or the
  build use are not. It also holds the texts of the AppImage's runtime, in a part that says so.
- The texts are the crates' own files. For a crate that ships none, the file holds the notice of
  its project, or else the standard text of its licence and its authors (ADR-0276).
- It does not collect notices that stand only at the top of source files, with a few exceptions
  (ADR-0276).
- Microsoft's C runtime is linked into the Windows program (ADR-0074) and has no text in the file
  (ADR-0276).
- The check fails for a font in a crate that the script does not know, and for a release of the
  AppImage's runtime whose texts are not there. It does not notice new texts in a new Rust.
- `THIRD-PARTY.md` lists code, languages and fonts that are copied into this repository, with where they come
  from, their licence and what was changed.

### Copies and patches

- A crate is patched only if its newest usable release has a bug that hits the app. The patch is the
  fix of its authors (ADR-0098). The copy of cosmic-text also holds small ones of our own, which can be
  offered to them (ADR-0263), and two changes that are no fixes: how wide a tab is drawn (ADR-0266), and how
  many rows a line counts for that was never on screen (ADR-0297). The copy
  of iced's painter holds only small ones of our own (ADR-0309). The copy of syntect holds one change, a limit
  from its authors' main branch, and one corrected line that stops a warning (ADR-0319).
- Each copy under `vendor/` is exactly that release plus the recorded patch, and says when it can
  go.
- The editor widget is a copy of iced's with every change marked (ADR-0068). A check compares it with
  iced's file and fails if a difference has no marker.

### Known security problems

- Every pull request and every week, the dependencies are checked against the RustSec database
  (ADR-0196). A patched crate is checked as the release it came from.
- An advisory is ignored only if it cannot be fixed here. [`docs/advisories.md`](../advisories.md)
  gives the reason and what ends it (ADR-0100).

### Tools that build packages

- They have a fixed version in `packaging/tool-versions.env`, and a new one is a separate change
  (ADR-0085).

## Out of scope

- How the distributions package the crates for themselves.

## Acceptance

- Licences: `scripts/license-audit.sh --check`, `scripts/license-audit.sh --self-test`.
- Licence texts: `scripts/license-audit.sh --check` fails when the file is out of date, and its
  self-test makes the texts of made-up crates. The notices of the syntaxes and themes:
  `the_notices_of_the_syntaxes_and_themes_are_up_to_date` and
  `every_built_in_theme_and_language_has_a_known_licence`.
- Lists for distributions: `scripts/packaging-deps.sh --check`, `scripts/packaging-deps.sh --self-test`.
- LF line endings: `declared_os_floors_match_the_support_floors_file` fails on Windows without them.
- Patched crates: `scripts/vendored-crates.sh check`, `scripts/vendored-crates.sh audit`.
- Security: `.github/workflows/audit.yml`, every week `audit-weekly.yml`.
- Libraries opened at run time: `both_linux_packages_declare_every_library_opened_at_runtime`.
- Marked changes in the editor widget: `scripts/editor-marks.sh`, `scripts/editor-marks.sh --self-test`,
  `every_issue_listed_here_has_a_marker`.
- Tools: `the_packaging_tools_are_installed_at_their_pinned_versions`.
- No crate compiles C code with `cc`: `scripts/no-c-code.sh`, `scripts/no-c-code.sh --self-test`.
- That a new crate is needed, is pure Rust and opens no connection is checked by a reviewer.

## Changes

| Issue | Change | Status |
| --- | --- | --- |
| #157 | Written down as it is today | accepted |
| #272 | The licence and dependency checks compare the lists for Linux on x86_64 on every machine (ADR-0234), and the report for Debian says so when it cannot reach Debian | accepted |
| #308 | Git writes the text files with LF line endings on Windows too (`.gitattributes`), so the checks compare the same bytes there | accepted |
| #271 | The licence check reads the brackets in a licence, and asks a person to look at one that it cannot read (ADR-0097) | accepted |
| #271 | The licence check covers the crates of all three systems (ADR-0246, in place of ADR-0234) | accepted |
| #469 | Our copy of cosmic-text may also carry small fixes of our own (ADR-0263) | accepted |
| #316 | `rpm-bundled-provides.txt` names only the crates that the release build uses: the normal and build dependencies of `notepad-iced` | accepted |
| #471 | `gentoo-crates.txt` names every crate from crates.io in `Cargo.lock`, because cargo does not build without one of them (ADR-0265) | accepted |
| #473 | The crates are on their newest releases, `notify` 9.0.1 among them (ADR-0214) | accepted |
| #488 | `proc-macro2` is on its newest release, 1.0.112 (ADR-0214) | accepted |
| #204 | One generated file holds the licence texts of everything that is built into the app, and the licence check fails when it is out of date | accepted |
| #266 | Every difference between our editor widget and iced's has its marker, and a script that compares the two checks it | accepted |
| #296 | The scripts for licences and dependency lists, the files they make, and the descriptions of our crates say in plain words what they mean. The lists themselves are the same | accepted |
| #461 | Our copy of cosmic-text also estimates how many rows a line takes that was never on screen, for the scrollbar with wrapping on (ADR-0297) | accepted |
| #707 | The app keeps a copy of iced's painter with small fixes of our own. The first one lets a Mac paint only what has changed (ADR-0309) | accepted |
| #708 | Our copy of iced's painter also leaves out the letters that are far outside the part of the window that is painted (ADR-0309) | accepted |
| #716 | The app keeps a copy of syntect with one change, a limit for rules that get no further in a line, and one corrected line that stops a warning. Its authors have the same one on their main branch. Nine crates that only read theme files are gone (ADR-0319) | accepted |
| #129 | The note about `bincode` says that it goes when syntect stops using it. Until now it named bincode 2, but syntect's main branch uses another crate instead | accepted |
