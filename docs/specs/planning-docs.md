# Planning and decision docs

Status: proposed
Issue: #157

Notepad Extra gets the planning scaffolding that
[Folio](https://github.com/tinpotnick/folio/tree/main/docs) uses: decisions, specs, reviewer
checklists and first-contact checks as files in the repository. A decision then has one home, and a
plan is agreed before the work starts. Two more lists say how the app and its code are designed, so
that new features follow the same design.

Today both are scattered. The choice of iced is in a comment on #26. The plugin design is in a
comment on #6, whose own text still describes the Tauri app. The reason search cannot hang is a
comment in `find.rs`.

This file follows the format it introduces. Nothing below is built until its status is `accepted`.

## Contract

### Where things go

```text
AGENTS.md               the rules, as today
docs/
  README.md             what each folder is for, and where to start
  adr/                  one file per decision: 0030-linear-time-regex.md
  specs/                one file per feature or area: find-and-replace.md
  reviewers/            one checklist per persona: data-guardian.md, beginner.md
  critiques/            what the review rounds found: 2026-12-28-157-full-1.md
  blockers/             tasks that got stuck, and what was tried
  research/             surveys behind a decision, such as the toolkit comparison in #26
  design/app.md         how the app looks and behaves: principles, colours, elements, words
  design/code.md        how the code is designed, after "A Philosophy of Software Design"
  mockups/              pictures of proposed elements, created when first needed
  testing.md            as today
  native-rendering.md   as today
evals/                  first-contact checks, one per user-visible feature
```

- **Issue:** why a change is wanted, and its progress. Every change still has one.
- **Spec:** what the app or project must do. If an issue and a spec disagree, the spec wins.
- **ADR:** why it is done this way and not another.
- **AGENTS.md:** the rules, the budgets and the checks. Where it also gives the reason for a choice,
  the reason moves to an ADR and the rule links to it.

### Decisions (ADRs)

- One decision per file, numbered in order. Numbers are never reused.
- A short file is fine. Each has the same parts:

  ```markdown
  # ADR-0030: Search uses the linear-time regex crate

  Status: accepted
  Date: 2026-07-05
  Issue: #33
  Governs: crates/core/src/find.rs

  ## Context
  ## Decision
  ## Consequences
  ```

- The status is `proposed`, `accepted`, `rejected` or `superseded by ADR-NNNN`.
- An accepted ADR is not rewritten. A new decision gets a new ADR, and the old one points to it.
- Facts that change with time are not ADRs. The dates and sources behind each supported system go to
  `docs/supported-systems.md`, and the reason for each ignored advisory to `docs/advisories.md`.

### Specs

- Every change needs an accepted spec before its code is written. That includes bug fixes, CI,
  packaging, dependencies and docs.
- There is one spec per feature or area, kept up to date for as long as the feature exists. A change
  does not get a file of its own. It gets a row in the `Changes` table of the spec it touches, and
  edits that spec's contract if the behaviour changes.
- A spec has the parts this file has: status, issue, contract, out of scope, acceptance, changes.
  `Acceptance` names the tests that prove the contract.

### Design

- [`docs/design/app.md`](../design/app.md) lists how the app looks and behaves.
  [`docs/design/code.md`](../design/code.md) lists how its code is designed. Both are written already,
  as `proposed`, and are accepted together with this spec.
- Every new feature follows both. A spec that needs an element the first list does not have proposes
  it with a picture. The maintainer accepts the element with the spec, and it joins the list.
- A deliberate exception is an ADR.
- Anything that breaks a list gets an issue, wherever it is found and however old it is. Breaches that
  one change would fix share an issue. An existing issue that covers one is used instead of a new one.
- A breach is not fixed in passing. Its fix is a change like any other: an issue, and a row in a spec.

### Acceptance

- An agent writes a spec, a row, an ADR or a change to a design list as `proposed`, pushes it, and
  stops.
- Only the maintainer's own words, naming it, turn it into `accepted`. A merged PR, green CI or an
  earlier approval does not. This is the rule AGENTS.md already has for opening and merging PRs.
- A fix that a review asks for within an accepted change is covered by that change. A fix outside it
  needs its own row.

### Comments in code

- A comment says what the code does, or warns what breaks if this exact line is changed.
- A choice between alternatives, a policy or a trade-off goes into an ADR. The comment keeps a
  pointer:

  ```rust
  //! Pure Find / Replace / Go-to-line over the text buffer (#33).
  //! Engine choice: ADR-0030.
  ```

- A comment that does both is split.
- This covers Rust, scripts, workflows, manifests and packaging files. It replaces the AGENTS.md §7
  rule that doc comments explain the reasoning.
- The fork markers in `text_editor.rs` stay as pointers, `// NOTEPAD-EXTRA(#34)`, because a move to a
  newer iced needs them to find each change. Their reasons move to `crates/iced/VENDORED.md`, and the
  tests that read the markers change to match.
- Licence and copyright notices stay where they are.

### Reviews

- The rounds in AGENTS.md §2 stay: two full reviews, then up to four chunked ones. What changes is
  that a reviewer takes on one or more personas and works through their checklists.
- Each persona is a file in `docs/reviewers/`: who they are, what they know and never do, what they
  check, and how they report. Reviewers report; they do not edit.
- **Specialists** read the change. **Users** try the built app and use only what their persona would.
  What they cannot try, such as a Mac from a Linux machine, they list as not tried.
- Each round's findings, and what was done about them, are a file in `docs/critiques/`. It names the
  personas that ran and the ones that were skipped. The PR links to it instead of repeating it.
- After three failed attempts at the same problem, an agent stops and writes `docs/blockers/<task>.md`
  with the exact failure and what it tried.

#### Personas

| Specialist | Asks |
| --- | --- |
| Architect | Is the core still pure and the shell thin? Does the code follow `design/code.md`? Does this contradict an ADR, or hide a new decision in a comment? |
| Tester | Would each test fail if the behaviour broke? Are extremes and error paths covered? |
| Performance | Does anything scan the document on every frame or keystroke? Are the AGENTS.md §4 budgets kept? |
| Security | Is every file, preference and link treated as hostile? Does the app stay offline? |
| Data guardian | Can anything the user typed be lost: a save race, a full disk, a crash or quit halfway (#163)? |
| Simplifier | Does this need to exist? Is there a smaller change, or code that can go? |
| Interface designer | Does it follow `design/app.md`, in both themes and in a narrow window? Is a new element hiding in it? |
| Plain-language editor | Is every text clear to someone who was not there? Do spec, README and app agree? |
| Release engineer | Does it still install and start for someone who downloads it, on every supported system? |
| Distro maintainer | Would Debian or Fedora accept it: licences, vendored code, an offline build (#7, #8)? |
| Upstream keeper | Is each difference from iced and cosmic-text still needed, marked and offered upstream? |
| New contributor | Following the docs word for word, what is missing, wrong or assumed? |
| Translator | Is text built into the code, glued from pieces, or too tight for a longer language? |

| User | Who they are |
| --- | --- |
| Beginner | Knows Windows Notepad and nothing more. Uses only what is visible and never reads the README. |
| Intermediate user | Keeps notes and config files here daily. Knows the common shortcuts, not regex. |
| Advanced user | Comes from Notepad++ or VS Code. Keyboard, regex, encodings, dozens of tabs. |
| Fussy user | Tries to break it: rage clicks, huge pastes, odd input, closing at the worst moment. |
| Prose writer | Writes long texts with wrapping on and watches the word count. Never opens code. |
| Accessibility user | Keyboard only, large text, high contrast or a screen reader (#82). |
| Non-English writer | Writes Arabic, Hebrew, Chinese or accented text and opens old files in other encodings. |
| Log reader | Opens the largest files the app allows, and files that change while they are open. |
| Platform regular | Expects the habits of their own system, whether Windows, macOS or Linux. |
| Returning user | Updates from an old version with old preferences and expects everything to be kept. |
| Locked-down office user | No admin rights: the portable version, network drives, read-only files (#24). |
| Small or old machine | Little memory, no graphics card, a small or oddly scaled screen, on battery. |
| Plugin author | Writes a first plugin from the documentation alone. |

#### Who reviews what

| Change | Specialists | Users |
| --- | --- | --- |
| Every change | Architect, Tester, Simplifier, Plain-language editor | none |
| Files, saving, encodings | Performance, Security, Data guardian | Fussy user, Non-English writer, Log reader, Locked-down office user |
| Editing, find, highlighting | Performance, Data guardian | Intermediate user, Advanced user, Fussy user, Prose writer, Non-English writer |
| Interface | Interface designer | Beginner, Intermediate user, Advanced user, Accessibility user, Platform regular, Small or old machine |
| Preferences, starting, closing | Data guardian | Fussy user, Platform regular, Returning user |
| Packages, supported systems | Release engineer, Distro maintainer, Security | Platform regular, Returning user, Locked-down office user |
| Dependencies, forked code | Upstream keeper, Distro maintainer, Security | none |
| Docs, CI, process | New contributor | none |
| Plugins, from the start of #6 | Security | Plugin author |
| Translation, from the start of #56 | Translator | Non-English writer |

- A change that fits several rows gets the personas of all of them.
- Before a release, every persona runs, except the Plugin author and the Translator until their
  feature has been started.
- **Bugs** found outside the change follow AGENTS.md §2: a small one is fixed under its own issue, a
  larger one becomes an issue.
- **Wishes**, such as "an advanced user would expect split view", are listed in the critique and
  reported to the maintainer. They do not become issues unless the maintainer says so.

### First-contact checks

- Each user-visible feature has a file in `evals/` with steps and expected results. Someone new to
  the app must be able to finish it using only what is on screen.
- The user personas run it on the built app when a change touches that feature, and the critique says
  how it went. CI does not run them.

### The check in CI

`scripts/planning-docs.sh --check` runs in `native-ci.yml`, with a `--self-test` like the other
scripts. It fails when:

- an `ADR-NNNN` anywhere in the repository has no file, or code points to a superseded or rejected one
- two ADRs share a number, or a file's number and heading differ
- a status is not one of the allowed words
- a persona in the tables above has no file, or a persona file is in no table
- a file named under `Governs`, or a test named under `Acceptance`, does not exist
- a colour or style function in `theme.rs` is missing from `docs/design/app.md`, or the other way round
- `docs/adr/README.md` or `docs/specs/README.md` is out of date (`--write` regenerates both)

It cannot tell whether a comment contains a decision, or whether a feature follows the design lists.
Reviewers check that.

## Out of scope

- Any change to what the app does. Breaches of the design lists get issues here, not fixes.
- Specs for features that do not exist yet, such as #81 or #52. Each gets its spec when its work
  starts.
- Copying Folio's text. The structure is Folio's; the wording is written for this project.

## The first change

This section describes the one-time move. It is deleted when the move is done, because the generated
indexes then hold the lists.

### Commits, on one branch

1. Folders, templates, the 26 persona checklists, the check, and the AGENTS.md, README and PR template
   changes (#157).
2. The ADRs, from issues, comments and AGENTS.md (#157).
3. The specs and first-contact checks for what exists today (#157).
4. The comment move, one commit per area: core and syntax, shell, editor widget, build and packaging,
   scripts and CI. This gets an issue of its own, opened once this spec is accepted.

After the last commit, the whole app is checked against `design/app.md` and all code against
`design/code.md`. Every breach gets an issue that names the rule, the place and the evidence. The
result is a list of issues, not a commit.

### How we know no code changed

- **Rust:** each file is compared before and after with its comments removed, and must be identical.
  The only exceptions are the tests that read the fork markers.
- **TOML and YAML:** the parsed content must be identical.
- **Scripts:** every changed line must be a comment.
- The full §6 checks run as well.

### What accepting this spec also accepts

- Both design lists.
- Opening one issue per breach of them. How many is not known yet.
- The ADRs and specs written in this move record what is already true, so they start as `accepted`.
- Where the code, an issue and AGENTS.md disagree, nothing is picked silently. The file is written as
  `proposed`, and the maintainer gets a list of the disagreements.
- After the merge, each issue an ADR came from gets one short comment with a link to it. For the list
  below that is 77 issues.

### Specs to write

| Area | Specs |
| --- | --- |
| The app, each with a first-contact check | tabs; open and save; unsaved changes; changes from outside; encodings; undo and redo; find and replace; text operations; highlighting; editor view (wrapping, scrollbars, line numbers, brackets); zoom and fonts; themes; status bar; preferences; toolbar and menus; keyboard shortcuts; about and links; large files; starting and crashing |
| The project | packages; supported systems; releases; CI; tests; dependencies and licences; this file |

### Breaches found so far

These turned up while the two lists were written, and each was checked in the code or the running app.
The full check comes after the move.

| List | Breach | Where |
| --- | --- | --- |
| App | Selected text is hard to read: 3.1 to 1 in the light theme and 2.9 to 1 in the dark one, and less for coloured code | the editor's `selection` colour |
| App | White button text is too faint: 3.7 to 1 on red in both themes, 3.3 to 1 on blue in the dark theme and 2.8 to 1 while pointed at | `danger`, `accent` |
| App | `#`, `Aa`, `W`, `.*` and `×` have no explanation anywhere | toolbar, find bar |
| App | Cut, copy, paste and select all are only in the right-click menu and on shortcuts | editor |
| App | Ctrl+W does not close a tab, and Ctrl+Tab does not change tabs | `command_shortcut` |
| App | Escape does not close menus or cancel questions, and questions cannot be answered by keyboard (#82) | `Message::Escape` |
| App | Two questions put the red answer first | `disk_change_bar`, `overwrite_confirm_bar` |
| App | Labels are not in sentence case, or name one action in two ways: Save As and Save As…, Don't Save and Discard all | toolbar, text operations, questions |
| App | Errors show the system's wording, such as "os error 2", and do not name the file | `crates/core/src/io.rs` |
| App | At 1,240 px the toolbar moves two buttons to a second row although they fit | `view` |
| App | The zoom buttons have no outline, because their cells paint over it | `segment_group` |
| Code | One file holds the window, the large-file check, the position maths, the text operation labels and the preferences path: about 2,650 lines without comments and tests | `crates/iced/src/main.rs` |
| Code | The width of text is guessed in three places with different numbers, and measured in a fourth | `view`, `tab_split` |
| Code | Each text operation's label is written twice, and both lists must match | `textop_options`, `textop_from_label` |
| Code | Finding a file's name and extension is written twice | `core/src/text.rs`, `syntax/src/lib.rs` |
| Code | Six public functions are used only by tests and fuzz targets | `decode`, `decode_with`, `decode_strict`, `to_lf`, `find_all`, `ordinal_of` |
| Code | The style of the drop message is written outside `theme.rs` | `drop_overlay` |

### Decisions found so far

These 121 come from the issues, AGENTS.md, what was agreed for #157, and a word search of the
comments. The move reads every comment, so there will be more. Titles are short on purpose; the
reasons go into the files.

"Now in" names the main place, not every one.

**Product and architecture**

| ADR | Decision | Issue | Now in |
| --- | --- | --- | --- |
| 0001 | The app never uses the network | #25 | `crates/core/src/io.rs` |
| 0002 | Everything is pure Rust, with no C dependency | #25, #17 | `AGENTS.md` |
| 0003 | Windows and macOS are first-class, not ports | #25 | `AGENTS.md` |
| 0004 | All behaviour lives in a pure update core; the shell only renders | #25, #28 | `crates/core/src/lib.rs`, `crates/iced/src/main.rs` |
| 0005 | The GUI toolkit is iced | #26 | `crates/iced/Cargo.toml` |
| 0006 | Drawing uses the software renderer; no GPU is needed | #26 | `crates/iced/Cargo.toml` |
| 0007 | Questions are asked in the window, not in native dialogs | #31 | `crates/iced/src/main.rs` |
| 0008 | File pickers are native, through rfd and the desktop portal | #25, #131 | `crates/iced/Cargo.toml` |
| 0009 | Links open only over https, in the user's browser | #40 | `crates/core/src/io.rs` |
| 0010 | Official plugins are compiled in; everyone else's are Rhai scripts | #6 | the issue only |
| 0011 | Plugins never use WASM or dynamic libraries | #6 | the issue only |
| 0012 | Every shipped build can run plugins | #6, #25 | the issue only |
| 0013 | A plugin gets only the abilities its plugin.toml declares | #6 | the issue only |
| 0014 | Spell check and Markdown preview are plugins, not core features | #57, #58 | the issue only |
| 0015 | Printing is shelved | #83 | the issue only |
| 0016 | The licence is GPL-3.0-or-later | #15 | the issue only |
| 0017 | The app id is io.github.PierreFouquet.NotepadExtra | #15, #95 | `crates/iced/src/main.rs` |

**Documents and editing**

| ADR | Decision | Issue | Now in |
| --- | --- | --- | --- |
| 0018 | A document owns its text; only its methods change it | #126 | `crates/core/src/document.rs` |
| 0019 | Whether a file is unsaved is an exact comparison, never a hash | #126 | `AGENTS.md` |
| 0020 | A clean document keeps no second copy of its text | #140 | `crates/core/src/document.rs` |
| 0021 | Text is held with `\n`; the file's own line ending returns on save | #29 | `crates/core/src/text.rs` |
| 0022 | Words are counted by Unicode rules, not by spaces | #55 | `crates/core/src/status.rs` |
| 0023 | Undo stores the changed span, not snapshots | #30 | `crates/core/src/history.rs` |
| 0024 | A run of typing is one undo step, and a new line ends it | #30 | `crates/core/src/history.rs` |
| 0025 | Undo puts the caret at the change | #94 | `crates/core/src/app.rs` |
| 0026 | Core rewrites are spliced into the editor's existing buffer | #137 | `crates/iced/src/main.rs` |
| 0027 | Text holding a `\r` is measured by the editor's own lines | #153 | `crates/core/src/document.rs` |
| 0028 | The editor hands the core its whole text, not deltas | #161 | `AGENTS.md` |
| 0029 | Text operations act on the selection, or on everything without one | #54 | `crates/core/src/textops.rs` |

**Find and replace**

| ADR | Decision | Issue | Now in |
| --- | --- | --- | --- |
| 0030 | Search uses the linear-time regex crate | #33 | `crates/core/src/find.rs` |
| 0031 | Backreferences and lookaround come only as an opt-in | #64 | `crates/core/src/find.rs` |
| 0032 | The size of a compiled search pattern is capped | #33 | `crates/core/src/find.rs` |
| 0033 | An empty search finds nothing and is not an error | #33 | `crates/core/src/find.rs` |

**Files and encodings**

| ADR | Decision | Issue | Now in |
| --- | --- | --- | --- |
| 0034 | Every file opens, binary ones too; there is no hex view | #50, #59 | `crates/core/src/encoding.rs` |
| 0035 | Encoding is detected by BOM, then UTF-8, then a guess | #59, #103 | `crates/core/src/encoding.rs` |
| 0036 | A save that would lose characters is refused | #103 | `crates/core/src/encoding.rs` |
| 0037 | Reopening in another encoding is refused if the bytes do not fit | #103 | `crates/core/src/encoding.rs` |
| 0038 | Changing the encoding and reopening are separate controls | #103 | `crates/iced/src/main.rs` |
| 0039 | Opening a file replaces an untouched Untitled tab | #31 | `crates/core/src/document.rs` |
| 0040 | A tab and the window show the file name, not its path | #97 | `crates/core/src/document.rs` |
| 0041 | Each tab keeps its own editor buffer | #94 | `crates/iced/src/main.rs` |
| 0042 | A cancelled save cancels quitting | #69 | `crates/core/src/app.rs` |
| 0043 | A change made outside the app is announced, never loaded by itself | #51 | `crates/core/src/app.rs` |
| 0044 | A changed file is recognised by time and size, then by a hash | #51 | `crates/core/src/app.rs` |
| 0045 | Folders are watched, not single files | #51 | `crates/iced/src/watch.rs` |
| 0046 | Polling stands in where the system's file watcher cannot | #171, #175 | `crates/iced/src/watch.rs` |
| 0047 | Files on the command line load in order, before the window shows | #92 | `crates/iced/src/main.rs` |
| 0048 | Very large files ask before they open | #102, #148 | `crates/iced/src/main.rs` |

**Preferences**

| ADR | Decision | Issue | Now in |
| --- | --- | --- | --- |
| 0049 | Preferences are read and written by the core's pure code | #38 | `crates/core/src/prefs.rs` |
| 0050 | Damaged or older preferences load with defaults | #38 | `crates/core/src/prefs.rs` |
| 0051 | A preference that cannot be saved never interrupts editing | #38 | `crates/core/src/app.rs` |
| 0052 | Preferences are written one at a time, and atomically | #96 | `crates/iced/src/main.rs` |

**Look and layout**

| ADR | Decision | Issue | Now in |
| --- | --- | --- | --- |
| 0053 | The interface uses its own colours, taken from the first version | #70 | `crates/iced/src/theme.rs` |
| 0054 | The controls bar sits above the tabs, so a tab joins its editor | #70 | `crates/iced/src/main.rs` |
| 0055 | Tabs that do not fit go into a menu | #70 | `crates/iced/src/main.rs` |
| 0056 | Bars wrap onto more rows in a narrow window | #70, #169 | `crates/iced/src/main.rs` |
| 0057 | Floating panels have no soft shadow | #70 | `crates/iced/src/theme.rs` |
| 0058 | Zoom runs from 6 to 96 pt | #97 | `crates/core/src/app.rs` |
| 0059 | The selection count shows only while something is selected | #97 | `crates/iced/src/main.rs` |
| 0060 | The app starts in the light theme | #36 | `crates/core/src/prefs.rs` |
| 0061 | One font is bundled; the others come from the system | #61 | `crates/iced/src/fonts.rs` |

**Highlighting**

| ADR | Decision | Issue | Now in |
| --- | --- | --- | --- |
| 0062 | Highlighting is syntect with fancy-regex, not iced's own | #25, #32 | `crates/iced/src/main.rs` |
| 0063 | Languages and themes come from two-face | #32 | `crates/syntax/src/lib.rs` |
| 0064 | The language is told from the file name, not the content | #32 | `crates/syntax/src/lib.rs` |
| 0065 | A language chosen by hand survives loading and saving | #32 | `crates/core/src/document.rs` |
| 0066 | There is no format for custom languages | #25 | the issue only |
| 0067 | The highlighter keeps a checkpoint every 32 lines | #126 | `crates/iced/src/highlight.rs` |

**The editor widget**

| ADR | Decision | Issue | Now in |
| --- | --- | --- | --- |
| 0068 | iced's text editor is forked into this repository | #34, #78 | `crates/iced/src/text_editor.rs` |
| 0069 | Unused upstream code is switched off by private cfgs, not features | #25 | `crates/iced/Cargo.toml` |
| 0070 | Gutter and scrollbar maths live in the core | #79 | `crates/core/src/geometry.rs` |
| 0071 | Without wrapping, the layout width only grows | #126 | `crates/iced/src/text_editor.rs` |
| 0072 | Every update repaints the whole window | #126 | `AGENTS.md` |

**Starting the app**

| ADR | Decision | Issue | Now in |
| --- | --- | --- | --- |
| 0073 | A Windows release opens no console | #185 | `crates/iced/src/main.rs` |
| 0074 | The Windows exe carries its own C runtime | #184 | `.cargo/config.toml` |
| 0075 | A failed start or a crash is shown in a dialog | #187 | `crates/iced/src/failure.rs` |
| 0076 | Panics unwind, also in a release | #100, #187 | `Cargo.toml` |
| 0077 | A dead Wayland display is ignored in favour of X11 | #192 | `crates/iced/src/display.rs` |

**Supported systems**

| ADR | Decision | Issue | Now in |
| --- | --- | --- | --- |
| 0078 | A system release is supported as long as its vendor's standard support | #135 | `packaging/support-floors.toml` |
| 0079 | Paid extensions, LTS add-ons and LTSC do not count | #135 | `packaging/support-floors.toml` |
| 0080 | A Windows version counts while any edition is supported | #135 | `packaging/support-floors.toml` |
| 0081 | Ubuntu 22.04 leaves with GitHub's build machine | #179 | `packaging/support-floors.toml` |
| 0082 | All floors live in one flat file | #135 | `packaging/support-floors.toml` |
| 0083 | Floors are checked weekly, never on a PR | #177 | `.github/workflows/os-floors.yml` |

**Packages and releases**

| ADR | Decision | Issue | Now in |
| --- | --- | --- | --- |
| 0084 | Packages are built with Rust's own packaging tools | #43 | `crates/iced/Cargo.toml` |
| 0085 | Packaging tools are pinned and raised on purpose | #145 | `packaging/tool-versions.env` |
| 0086 | Linux packages are built on the oldest supported glibc | #135 | `.github/workflows/release.yml` |
| 0087 | Libraries opened at run time are listed by hand | #131, #186 | `crates/iced/Cargo.toml` |
| 0088 | The .rpm names libraries by soname | #191 | `crates/iced/Cargo.toml` |
| 0089 | The AppImage ships only inside a .tar.gz | #189 | `.github/workflows/release.yml` |
| 0090 | A failed AppImage does not hold back the .deb and .rpm | #45 | `.github/workflows/release.yml` |
| 0091 | The macOS app is signed ad hoc, not with a paid certificate | #110, #188 | `packaging/build-macos.sh` |
| 0092 | The .msi also replaces an install of the same version | #195 | `crates/iced/wix/main.wxs` |
| 0093 | A package passes only when its window appears on a clean system | #183, #190 | `.github/workflows/packaging.yml` |
| 0094 | Release builds use thin LTO, one codegen unit and no symbols | #100 | `Cargo.toml` |
| 0095 | Only stable tags are published, everywhere at one version | #110 | the issue only |

**Dependencies**

| ADR | Decision | Issue | Now in |
| --- | --- | --- | --- |
| 0096 | New dependencies are the exception | #17 | `AGENTS.md` |
| 0097 | No dependency may be copyleft-only | #17 | `scripts/license-audit.sh` |
| 0098 | Patched crates are kept as a release plus a recorded patch | #149 | `AGENTS.md` |
| 0099 | cosmic-text carries one unreleased upstream fix | #149 | `Cargo.toml` |
| 0100 | An ignored advisory needs a reason and an end condition | #129 | `.cargo/audit.toml` |
| 0101 | The window icon is decoded by the png crate, not iced's image feature | #66 | `crates/iced/Cargo.toml` |
| 0102 | The manifests have no homepage field | #170 | `crates/iced/Cargo.toml` |

**Tests and CI**

| ADR | Decision | Issue | Now in |
| --- | --- | --- | --- |
| 0103 | Features are built test-first, with set kinds of tests | #25, #27 | `docs/testing.md` |
| 0104 | Coverage is at least 99 %, in total and per file | #27 | `scripts/coverage.sh` |
| 0105 | Coverage must hold with a single random case | #142 | `scripts/coverage.sh` |
| 0106 | The fuzz crate is a workspace of its own | #27 | `crates/core/fuzz/Cargo.toml` |
| 0107 | The core does not depend on arbitrary | #27 | `crates/core/fuzz/fuzz_targets/update_sequence.rs` |
| 0108 | The interface is tested through the Simulator, without pixel snapshots | #70 | `crates/iced/Cargo.toml` |
| 0109 | A workflow that gates PRs has no schedule | #133 | `.github/workflows/native-ci.yml` |
| 0110 | Tests run on both chips of every system | #203 | `.github/workflows/native-ci.yml` |
| 0111 | Only a job that never had a machine is restarted | #202 | `scripts/restart-unstarted-jobs.sh` |
| 0112 | cargo-audit is built from source | #173 | `.github/workflows/audit.yml` |

**How we work**

| ADR | Decision | Issue | Now in |
| --- | --- | --- | --- |
| 0113 | Decisions and plans live in docs/, not in comments or issues | #157 | the issue only |
| 0114 | Every change has an issue; PRs open and merge only on express permission | none | `AGENTS.md` |
| 0115 | Every change is reviewed in rounds before its PR | #164 | `AGENTS.md` |
| 0116 | Reviewers are fixed personas, chosen by what changed | #157 | the issue only |

**Design rules**

| ADR | Decision | Issue | Now in |
| --- | --- | --- | --- |
| 0117 | The interface is visible, in words and familiar | #157 | `docs/design/app.md` |
| 0118 | A new kind of interface element is accepted by the maintainer first | #157 | `docs/design/app.md` |
| 0119 | Labels are in sentence case | #157 | `docs/design/app.md` |
| 0120 | Code follows A Philosophy of Software Design, but its reasons live in ADRs | #157 | `docs/design/code.md` |
| 0121 | A breach of a design list gets an issue, not a fix in passing | #157 | this file |

## Acceptance

- `scripts/planning-docs.sh --check` and its `--self-test` pass in CI.
- The comparisons under "How we know no code changed" pass, and their commands and results are in the
  PR.
- A reviewer who had no part in the move reads each area's comments and finds no decision left in
  them.
- Every breach the full check found is in the PR with the number of its issue.

## Changes

| Issue | Change | Status |
| --- | --- | --- |
| #157 | Add the scaffolding and the design lists, and move existing decisions into it | proposed |
