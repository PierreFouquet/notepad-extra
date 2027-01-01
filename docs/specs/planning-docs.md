# Planning and decision docs

Status: accepted
Issue: #157, #206, #265, #303, #626, #660, #672

Notepad Extra gets the planning scaffolding that
[Folio](https://github.com/tinpotnick/folio/tree/main/docs) uses: decisions, specs, reviewer
checklists and first-contact checks as files in the repository. A decision then has one home, and a
plan is agreed before the work starts. Two more lists say how the app and its code are designed, so
that new features follow the same design.

This file follows the format it introduces.

## Contract

### Where things go

```text
AGENTS.md               the rules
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
  testing.md            how the project tests
  native-rendering.md   drawing traps in the shell
  supported-systems.md  the oldest supported release of each system: sources, dates, next steps
  advisories.md         known problems in dependencies that the audit ignores, each with its reason
  writing.md            how we write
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
- What an accepted ADR decides is not changed. Its wording may be. A new decision gets a new ADR,
  and the old one points to it.
- Facts that change with time are not ADRs. The dates and sources behind each supported system go to
  `docs/supported-systems.md`, and the reason for each ignored advisory to `docs/advisories.md`.

### Specs

- Every change needs an accepted spec before its code is written. That includes bug fixes, CI,
  packaging, dependencies and docs.
- There is one spec per feature or area, kept up to date for as long as the feature exists. A change
  does not get its own file. It gets a row in the `Changes` table of the spec it touches, and edits
  that spec's contract if the behaviour changes.
- A bug that contradicts the contract is listed under `Known problems` in it, with the number of its
  issue, until it is fixed.
- A spec has the parts this file has: status, issue, contract, out of scope, acceptance, changes.
  `Acceptance` names the tests that prove the contract.

### Design

- [`docs/design/app.md`](../design/app.md) lists how the app looks and behaves.
  [`docs/design/code.md`](../design/code.md) lists how its code is designed.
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
  Whoever wrote it then changes the word and links to the answer in the commit message.
- A fix that a review asks for within an accepted change is covered by that change. A fix outside it
  needs its own row.

### Wording

- Everything we write is simple, clear and sounds like a person wrote it (ADR-0219): the app's own
  texts, docs, comments, commit messages, issues and reviews. [`docs/writing.md`](../writing.md) says
  how.
- The plain-language editor checks it. No script can.

### Comments in code

- A comment says what the caller can rely on, what the code cannot say itself, or what breaks if this
  exact line is changed.
- A choice between alternatives, a policy or a trade-off goes into an ADR. The comment keeps a
  pointer:

  ```rust
  //! Pure Find / Replace / Go-to-line over the text buffer (#33).
  //! Engine choice: ADR-0030.
  ```

- If a comment does both, split it.
- This covers Rust, scripts, workflows, manifests and packaging files.
- The fork markers in `text_editor.rs` stay as pointers, `// NOTEPAD-EXTRA(#34)`, because a move to a
  newer iced needs them to find each change. Their reasons move to `crates/iced/VENDORED.md`, and the
  tests that read the markers change to match.
- Licence and copyright notices stay where they are.

### Reviews

- The rounds in AGENTS.md §2 stay: two full reviews, then up to four chunked ones. What changes is
  that a reviewer takes on one or more personas and works through their checklists.
- Each persona is a file in `docs/reviewers/` that says who they are and what they check. How to
  report is in the README there. Reviewers report; they do not edit.
- **Specialists** read the change. **Users** try the built app and use only what their persona would.
  What they cannot try, such as a Mac from a Linux machine, they list as not tried.
- Each round's findings, and what was done about them, are a file in `docs/critiques/`. It names the
  personas that ran and the ones that were skipped, with the reasons. The PR links to it instead of
  repeating it.
- After three failed attempts at the same problem, an agent stops and writes `docs/blockers/<task>.md`
  with the exact failure and what it tried.

#### Personas

| Specialist | Asks |
| --- | --- |
| Architect | Is the core still pure and the shell thin? Does the code follow `design/code.md`? Does this contradict an ADR, or hide a new decision in a comment? |
| Tester | Would each test fail if the behaviour broke? Are extremes and error paths covered? |
| Performance | Does anything scan the document on every frame or keystroke? Are the AGENTS.md §4 budgets kept? Does any other path do needless work? |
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
| Every change to Rust code | Performance | none |
| Files, saving, encodings | Security, Data guardian | Fussy user, Non-English writer, Log reader, Locked-down office user |
| Editing, find, highlighting | Data guardian | Intermediate user, Advanced user, Fussy user, Prose writer, Non-English writer |
| Interface | Interface designer | Beginner, Intermediate user, Advanced user, Accessibility user, Platform regular, Small or old machine |
| Preferences, starting, closing | Data guardian | Fussy user, Platform regular, Returning user |
| Packages, supported systems | Release engineer, Distro maintainer, Security | Platform regular, Returning user, Locked-down office user |
| Dependencies, forked code | Upstream keeper, Distro maintainer, Security, Performance | none |
| Docs, CI, process | New contributor | none |
| Plugins, from the start of #6 | Security | Plugin author |
| Translation, from the start of #56 | Translator | Non-English writer |

- A change that fits several rows gets the personas of all of them.
- The table is a suggestion. Before the first round, a list shows which personas will run, and which
  ones from the table will not. Each has a reason, which says what in this change that persona can
  find, or why there is nothing for them. A coding agent shows the list to the person it works for,
  asks in the same message which model the reviewers should use, and waits for the answer. That person
  can add or take out any persona.
- The answer holds for all rounds of the change. If a fix touches something new, the agent shows what
  it would add and asks again.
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
- a file named under `Governs`, or a test named under `Acceptance`, does not exist. A test is named by
  its name alone or by the path that `cargo test` prints, so `tests::` means `main.rs` or `lib.rs`. For
  a test in `tests/stress.rs` the path starts with `stress::`, which `cargo test` leaves out
- a colour or style function in `theme.rs` is missing from `docs/design/app.md`, or the other way round
- an ADR, spec or persona file is empty
- `docs/adr/README.md` or `docs/specs/README.md` is out of date (`--write` regenerates both)

It cannot tell whether a comment contains a decision, or whether a feature follows the design lists.
Reviewers check that.

## Out of scope

- Any change to what the app does. Breaches of the design lists get issues here, not fixes.
- Specs for features that do not exist yet, such as #81 or #52. Each gets its spec when its work
  starts.
- Copying Folio's text. The structure is Folio's; the wording is written for this project.

## Acceptance

- `scripts/planning-docs.sh --check` and its `--self-test` pass in CI.
- No test: that a comment holds no decision, that a text says what is true, that a change was accepted
  before its code, and that the reason for a persona is a good one. Reviewers check these.

## Changes

| Issue | Change | Status |
| --- | --- | --- |
| #157 | Add the scaffolding and the design lists, and move existing decisions into it | accepted |
| #206 | Move decisions out of code comments, one commit per area | accepted |
| #265 | A comment on a public item in the core or the syntax crate says what the caller can rely on, not how it works inside (`docs/design/code.md`, "Comments"). What a reader of the body needs moves inside it. Only comments change. No test: as for #206, reviewers check comments | accepted |
| #157 | All wording is simple, clear and sounds human | accepted |
| #303 | Write the simplest code that does the whole job, and make it fast. The performance reviewer looks at every change to Rust code or to a dependency | accepted |
| #626 | The check compares the whole path of a test named under `Acceptance`, and not only its last part. A test is named by its name alone or by the path that `cargo test` prints, so a path that starts with `tests::` or `ui_tests::` means `main.rs` or `lib.rs`. For a test in `tests/stress.rs` the path starts with `stress::`, which `cargo test` leaves out. Parts at the front of a path may no longer be left out, because then `tests::x` would also fit a test that has moved into another file. The `--self-test` gives it a right name with a wrong path. The maintainer decided on 28 December 2026: "Yes, allow both ways and check each one fully." | accepted |
| #616 | Each part of the window and each group of commands in the core has a file of its own, with its tests, and what several of them use is in a shared file (`docs/design/code.md` rule 7, ADR-0280). Only code moves. Each part has commits and reviews of its own, and several may share a pull request. No test: it is a rule that reviewers check | accepted |
| #660 | Before the first review round, a list shows which personas will run and which ones of the table "Who reviews what" will not, each with its reason in this change. The table is a suggestion. A coding agent shows the list to the person it works for, who can add or take out any persona, asks in the same message which model the reviewers should use, and waits for the answer. It holds for all rounds, unless a fix touches something new. The critique gives the reasons too, also for the personas that ran (ADR-0287). No test: no script can tell whether a reason is a good one, so reviewers check it. The maintainer decided on 29 December 2026: "Please ensure you tell me why the choices happened. Include it in this PR please.", and "I like this, so yes, this." on four points: the table stays as a suggestion; the list is shown before the first round, with reasons, and can be changed; the answer holds for all rounds, unless a fix touches something new; the question about the model comes with it. On the fifth, that the critique gives the reasons for the personas that ran too: "Yes, keep the fifth point." | accepted |
| #672 | The interface designer also checks the window as a whole: nothing is on the screen twice, the strongest colour marks the most important thing, a main action looks like one before you point at it, rows and edges line up with short and with long labels, things that belong together stand closer to each other than to the rest, parts keep their size when they are empty, switched off or show an error, nothing is cut off at 1024 × 768 and the text keeps most of the height, and the pictures from before and after show the same file, selection, window size and theme. `docs/research/design-guides.md` says what we took from the guides of others and what we left out. `docs/design/app.md` wins over all of them (ADR-0291). Only docs change. No test: reviewers check it | accepted |
| #694 | `docs/writing.md` asks for a comma before the "and" or "or" that ends a list of three or more: "Windows, macOS, and Linux". `docs/writing.md`, the README, the man page, the store description, the description of the packages, and the notes for downloads on the page of a release follow it now, and so does every new text. Older docs and comments get the comma when somebody changes that text anyway. The plain-language editor checks it. No test: a script cannot tell such a list from other commas | accepted |
| #709 | `CLAUDE.md` is gone. It only told one tool to read `AGENTS.md`, which that tool now does by itself. An older version of that tool works without the rules (ADR-0212) | accepted |
| #82 | A new document, `docs/research/accessibility.md`, assesses how accessible the app is today: what a screen reader gets from iced and AccessKit, what works with the keyboard alone, and how it copes with large text, high contrast, and colour that is the only sign. It suggests a target that we can reach, for you to decide, and it lists follow-ups. Those do not go into the epic #302, but into one issue about accessibility, with a PR of its own. Only docs change. No test: reviewers check it | accepted |
