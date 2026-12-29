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

- Files in Racket have many more colours.
- `ssh_config` and `sshd_config` have about as many as before in the dark theme, and fewer in the light
  one. There, file paths such as the one after `HostKey` were blue and are plain now. The new version
  calls them names and not strings, and the light theme has no colour for such names. In a sample
  `sshd_config`, 506 of 615 letters have a colour in the light theme, where 604 had one. The other SSH
  files are as before.
- Jinja2 files have fewer colours in the dark theme and a few more in the light one: 332 and 227 of the
  505 letters of a sample, where it was 429 and 199.
- The SSH project ships the text of the GPL, version 3, and says nothing about later versions, so we
  take it as version 3 only. That fits our licence today (ADR-0016). Our own code can still be used
  under a later GPL, but the app as a whole only without these files, or if their authors agree.
- Whoever gets these files has to get the text of the GPL as well. The portable `.exe` comes without
  our `LICENSE` file, so the text is in `THIRD-PARTY-LICENSES.txt` too, which is built into the app.
- A distribution that wants a licence for every file still has to take out five languages, and may ask
  about F#.
