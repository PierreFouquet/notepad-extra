# Close review of the comments

- **Issue:** #206
- **Reviewed:** every comment in `crates/`, `scripts/`, `packaging/`, `.github/` and the manifests at
  `c5e3f43`, together with the code it describes
- **Ran:** Architect, New contributor, Upstream keeper
- **Skipped:** the other specialists, because no code changes. The reviewer reported wording as well

The code is the same as before the move, once the comments are taken out. No warning was lost. Many of
the wrong comments are older than this change, but #206 set out to correct those too.

What comments say about Windows, macOS and GitHub's machines could not be tried, and times and memory
sizes were compared with the decisions but not measured again.

## Findings

Fixed in `3692906` for `main.rs`, `b98c39f` for the core and the languages, and `45c751c` for the rest.

| How bad | Finding | What was done |
| --- | --- | --- |
| major | "There is no `iced::exit()`", but there is | Corrected |
| major | A comment said that scrolling in the editor sends no message. That is only true for an open dropdown | Corrected in both places |
| major | A comment said that a binary file is skipped. It opens | Corrected. The text in the test itself is part of #267 |
| major | A comment called one function the only place that prepares a save. There are three | Corrected |
| major | A comment said that the text on the disk is the one in the editor, which is not so if you type while it is saved | It names the open bug, #163 |
| major | Two comments told the reader to use the slow functions that `AGENTS.md` keeps for tests | They name the ones to use |
| minor | 27 comments were not quite true, or no longer: wrong function names, sizes, colours, times | Corrected |
| minor | A plugin model without its decisions, and two pointers to a decision that does not fit | Corrected |
| minor | One warning stood above the wrong line, others broke off in the middle or led nowhere | Corrected |
| minor | About 7,400 lines of comments, many hard to follow, with the same stock phrases again and again | Rewritten in plain words (ADR-0219) |

While rewriting, the writers found about a dozen more comments that were wrong, and corrected those too.
They also found an effect that nothing sends (added to #264) and a weak test (added to #267).

The older documents were then rewritten for the same reason: the README, `AGENTS.md` §4, the testing
guide, the drawing notes, `THIRD-PARTY.md` and the templates. Texts that are code, such as test names and
error messages of tests, are left for #296.

## The new wording

Two fresh reviewers then compared old and new texts, one for the documents (`b2288d1`) and one for the
comments. No warning and no pointer to a decision got lost, but the new words were not always right:

| Severity | Finding | Response |
| --- | --- | --- |
| major | `AGENTS.md` §4 described comparing two texts byte by byte, the slow way a stress test is there to catch, and no longer clearly forbade counting all words on every keystroke | Corrected in `a4dbd47` |
| major | The pull request template no longer asked that the app can be built without a network | Back in `a4dbd47` |
| major | Three commands in the testing guide did not work as written, and had not before | Corrected in `a4dbd47` |
| minor | Eight more places in the documents were not quite true or weaker than before | Corrected in `a4dbd47` |
| minor | Seven comments were not quite true, such as what happens with a closing bracket that has no partner | Corrected with this file |
| minor | The core called a text operation a "command", and everything else did not | One name everywhere again |

## Wishes

For the maintainer to decide:

- A test that the active tab has the colour of the editor in both themes. Today only a comment asks for
  it.
- CI could fail when a link in a comment leads nowhere.
