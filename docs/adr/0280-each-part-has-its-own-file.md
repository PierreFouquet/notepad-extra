# ADR-0280: Each part of the window and each group of commands has a file of its own

Status: accepted
Date: 2026-12-28
Issue: #616
Governs: crates/core/src/app.rs, crates/iced/src/main.rs, docs/design/code.md

## Context

`crates/core/src/app.rs` and `crates/iced/src/main.rs` held nearly all commands and all parts of the
window, so almost every change edited one of them, and two changes at the same time got in each other's
way. `docs/design/code.md` says that length alone is no reason to split, and for that reason #260 left the
bars, menus and panels in `main.rs`. On 28 December 2026 the maintainer decided otherwise: "the
application should be modular - so anything which is shared can go into a shared file, but each
individual thing should go into it's own."

## Decision

Each part of the window, and each group of commands in the core, has a file of its own, with its tests.
What several of them use is in a shared file.

In the core:

- `app.rs` keeps `State`, `Message`, `Effect`, `update` and `apply`, and the tests that send every kind
  of message. It also keeps what belongs to no single group: a new tab and the choice of a tab, typing,
  undo and redo, and the functions that several groups use, such as `rewrite` and `title_effect`.
- The groups are modules in `app/`, private to `app`, so they see the private fields of `State`:

  | Module | Messages |
  | --- | --- |
  | `find_bar.rs` | find, replace and go to line: `Find…`, `Replace…`, `GoToLine` |
  | `text_operations.rs` | `TextOperation` |
  | `settings.rs` | zoom, word wrap, line numbers, theme and fonts |
  | `language_and_encoding.rs` | `SetLanguage`, `SetEncoding` |
  | `about.rs` | `AboutOpened`, `AboutClosed`, `OpenUrl` |
  | `opening.rs` | `OpenRequested`, `OpenPathChosen`, `FileLoaded`, `FileReloaded`, `ReopenAs`, `LicencesOpened` |
  | `saving.rs` | `Save…`, `FileSaved`, `OverwriteConfirmed` |
  | `closing.rs` | `TabClosed`, `TabCloseDiscard`, `TabCloseSave`, `Quit…` |
  | `outside_changes.rs` | `DiskChanged`, `ReloadFromDisk`, `KeepMine` |

- A group changes its own fields of `State`. Others call a function there, as `after_rewrite` calls
  `find_bar::recount`. The documents and the active tab belong to no group, so every group may change
  them.
- `app/test_support.rs` holds the helpers that the tests of several of them use.
- `apply` has one short line for each message of a group, which calls one function of its module.

In the shell:

- `tab_bar.rs`, `toolbar.rs`, `controls_bar.rs`, `find_bar.rs`, `status_bar.rs`, `context_menu.rs`,
  `about.rs`, `questions.rs` and `opening.rs` each hold how their part is drawn, what its messages do, and
  its tests.
- `saving.rs` (the save dialog, writing a file and what comes after it) and `outside_changes.rs` (what
  the file watch reports, and the bar about it) do the same for what the core has under these names.
- `main.rs` keeps the start of the app, `Shell` itself, the editor and the order of the parts in the
  window, and it hands each message to the right part. Each part has a fixed place in that order, even
  while it is not shown (ADR-0226).
- The controls that several parts use have a shared file of their own (#261). The helpers that the tests
  of several parts use are in `test_support.rs`.

## Consequences

The files move one part at a time, and only code moves. Each part has commits and reviews of its own, but
several parts may share a pull request: on 28 December 2026 the maintainer agreed to three of them for the
nineteen parts after find and replace. A new part or group starts in its own file. A group that is added to `app.rs` and not to its own file is a breach of this decision.

Two other ways were looked at.

- Nesting the messages, such as `Message::Find(find_bar::Message)`, so that `apply` has one line for each
  group. `app.rs` would get shorter still, because the messages of a group would be in its file too. But it
  changes the public interface of the core, so the shell, the fuzz target and the tests would all change
  with it, and the random tests would have to draw two levels of messages. That is more than a move.
- Methods on the state of a group, such as `FindState::next(text, selection)`, that return what they
  found and leave the effects to `apply`. Their interface is smaller, but the bodies would have to be
  written again and `apply` would keep part of each command.
