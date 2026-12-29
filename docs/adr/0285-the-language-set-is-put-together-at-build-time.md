# ADR-0285: The language set is put together when the app is built

Status: accepted
Date: 2026-12-29
Issue: #659
Governs: crates/syntax

## Context

The languages come ready-made from `two-face` (ADR-0063), as one file that holds them all. Some of
them have to go or be replaced, because their projects have no licence (ADR-0286).

One language cannot simply be left out of that file. The languages refer to each other by their
position, so without it others would point to the wrong one.

The set could be put together at one of three times:

- **When the app starts.** That takes 0.3 to 0.9 seconds each time.
- **Once, by hand, with the finished file in the repository.** Nobody can read or review a file of
  1.2 MB like that, and distributions want to build it from its sources.
- **When the app is built.** The build takes 6 to 8 seconds longer.

## Decision

A build script in `crates/syntax` loads the set from `two-face`, puts an empty, hidden language in the
place of each one that goes, adds our own files at the end and writes the result. The app loads that
file.

Our own files are in `crates/syntax/syntaxes/`, one folder for each project they come from. In it are
the licence and a note with the project, the commit and what we changed. The SSH files use features
that syntect does not know, so a script in their folder converts them. It is run by hand when we take
a newer version. The repository holds its result and, in `ssh/original/`, the project's own files, which
are easier to read.

The language list leaves out the empty languages, `SSH Common` and `SSH Crypto`, by name. It does not
leave out everything that is marked as hidden. That would take 25 more languages out of the list, such
as `JSON (Terraform)`, which `.tfstate` files open in, and `PHP Source`. 192 would be left, and we say
that there are over 200.

## Consequences

- ADR-0063 still holds for the themes and for all other languages. ADR-0155 holds too, except that the
  three kinds of entries above are not in the list.
- No crate is added. `syntect` and `two-face` are also used by the build script.
- A language that `two-face` lacks can be added as a file.
- A new `two-face` can rename or drop a language that we replace. The build then fails, so that
  somebody looks at it. A test compares all other languages with those of `two-face`.
- The file grows from 981 KB to 1,168 KB. Loading it takes about 1 to 2 ms longer in a release build.
- syntect prepares each pattern when it first needs it. So the first `sshd_config` in a run of the app
  takes about 0.18 seconds to colour, where it was 0.1, and the first Racket file 0.1 seconds, where
  it was 0.003. After that, both are quick, except for a line of Racket with a very long number: with
  1,000 digits or more it takes about 0.15 seconds after each edit of that line. The
  pattern is only slow in our engine and not in Sublime Text, so there is nothing for the project to fix.
  We leave it, because our copy of its file has no changes, and such numbers are rare.
- Language files are written for Sublime Text. What syntect does not know in them, or what counts on
  the end of a line, which our editor leaves out, gives no error but wrong colours. So a test compares
  a sample in each of our languages with and without line ends. Another one cuts each line of the SSH
  samples off after each letter, and the line after it has to keep its colours.
