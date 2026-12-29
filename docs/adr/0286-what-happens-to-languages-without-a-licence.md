# ADR-0286: Of nine languages without a licence, one goes, two are replaced and six stay

Status: accepted
Date: 2026-12-29
Issue: #652, #659
Governs: crates/syntax, packaging/licences/syntaxes-and-themes-by-hand.txt

## Context

Nine of the sources behind our languages had no licence that we could find (#652). Without one, nobody
has said that their files may be passed on. They reach us through `bat` and `two-face`, which carry
them too. Debian takes all nine out of its package of `bat`'s languages.

Two of the projects have added a licence since: Racket the MIT licence, and SSH the GPL-3.0. The
project for Jinja2 is archived, so nobody can be asked there. F# is a converted copy of
ionide-fsgrammar, which is under the MIT licence. Its converter has given no licence for the small
changes they made.

## Decision

- **Jinja2** is taken out. Its files open as `HTML (Twig)`, which is almost the same language and has
  a licence.
- **Racket and SSH** are replaced by their newer versions.
- **F#** stays, and the notice of ionide-fsgrammar goes into the licence texts.
- **Fortran, INI, Less, Todo.txt and Verilog** stay as they are. If a question about one of them comes
  up, for example from a distribution, it is dealt with then.

A further language without a licence needs a decision of the maintainer. A test fails for one that
nobody has looked up.

## Consequences

- Files in Racket have many more colours, and `sshd_config` has a few more. The other SSH files have
  about as many as before, and Jinja2 files a few less.
- The SSH project ships the text of the GPL, version 3, and says nothing about later versions, so we
  take it as version 3 only. That fits our licence today (ADR-0016). Our own code can still be used
  under a later GPL, but the app as a whole only without these files, or if their authors agree.
- A distribution that wants a licence for every file still has to take out five languages, and may ask
  about F#.
