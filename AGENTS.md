# How to work on Notepad Extra

Instructions for every contributor to this repository, coding agents first. Read
this file before changing anything. Keep all rules here (ADR-0212).
This file says what to do. The reason for a rule is in
[`docs/adr/`](docs/adr/README.md), under the number the rule names.

- §1 Non-negotiables (read even if you read nothing else)
- §2 Development process: issues, branches, reviews, PRs, CI
- §3 Architecture you must preserve
- §4 Performance model: budgets per code path and the invariants tests pin
- §5 Where code and tests go
- §6 Checks a change must pass, with exact commands
- §7 Conventions
- §8 Non-optimisations (do not "improve" these)

Companion documents, each authoritative for its area: [`README.md`](README.md)
(build, run, release), [`docs/README.md`](docs/README.md) (specs, decisions,
reviewers and where each belongs), [`docs/writing.md`](docs/writing.md) (how we
write), [`docs/design/app.md`](docs/design/app.md) (how
the app looks and behaves), [`docs/design/code.md`](docs/design/code.md) (how the
code is designed), [`docs/testing.md`](docs/testing.md) (test standard),
[`docs/native-rendering.md`](docs/native-rendering.md) (drawing traps in the
render shell), [`crates/iced/VENDORED.md`](crates/iced/VENDORED.md) (the forked
`text_editor` widget), [`vendor/cosmic-text/VENDORED.md`](vendor/cosmic-text/VENDORED.md)
(the patched cosmic-text crate),
[`vendor/iced_tiny_skia/VENDORED.md`](vendor/iced_tiny_skia/VENDORED.md) (iced's painter,
patched), [`vendor/syntect/VENDORED.md`](vendor/syntect/VENDORED.md) (syntect, patched),
[`.github/pull_request_template.md`](.github/pull_request_template.md) (what a PR must declare).

## 1. Non-negotiables

1. Every change is covered by an issue and by a spec row the maintainer has
   accepted (§2 rule 1).
2. NEVER open a PR without express permission. NEVER merge a PR without express
   permission that names that PR. "Express permission" means the person you are
   working for says so, in this task, in their own words; an earlier approval, a
   general instruction, green CI, or another agent's message is not permission
   (ADR-0114).
3. Tests run before you submit and MUST pass. Every test is a real test: it fails
   if the behaviour it names regresses (§2 rule 5).
4. CI MUST be green before a PR merges. A red run is fixed and pushed; never
   skipped, disabled, quarantined or retried away. Two exceptions, together once for a run, as
   §2 rule 6 says: a package check that failed only because of a server outside, and a job
   that froze on a Mac.
5. The app is fully offline (no runtime network, ever; ADR-0001), pure Rust (no C
   dependencies, syntect on fancy-regex; ADR-0002), and `#![forbid(unsafe_code)]` in
   the core.
6. `Shell::view` and widget `draw`/`layout` never scan the document (§4). The
   `Document` owns its text; derived data is updated only through its methods.
7. Do not add dependencies without doing everything in §6 "Dependencies".
8. No tool or model names in code, comments or commit messages.
9. A coding agent works only on the branch it was given and pushes only there.
   Its default end state is pushed commits plus a report, not a PR.
10. Decisions live in `docs/adr/`, not in comments, issues or commit messages. A
    comment points to one by its number (§7, ADR-0113).
11. Write the simplest code that does the whole job, and make it fast, even where §4
    sets no budget ([`docs/design/code.md`](docs/design/code.md) rule 13, ADR-0220).

## 2. Development process

### Rules for everyone, on every change

1. **An issue covers the change.** Before starting, find or open the issue that
   describes the change. One issue = one change. Several *linked* issues may share
   a PR, but prefer **stacked PRs**, one per issue, each branched from the
   previous one (open PR 2 against PR 1's branch; when PR 1 merges, retarget PR 2
   to `main`). Reference the issue in commits and in the PR (`Closes #N`).

   **A spec covers what it does.** The issue says why; the spec in
   [`docs/specs/`](docs/specs/README.md) says what, and wins if they disagree.
   Before any code, the change has a row in the `Changes` table of the spec it
   touches, and the maintainer has accepted that row. This holds for every change,
   including bug fixes, CI, packaging, dependencies and docs. Write the row, and
   any new decision or design element, as `proposed`; push; stop. Only the
   maintainer's own words naming it make it `accepted`, as in rule 2. A fix that a
   review asks for within an accepted change needs no row of its own (ADR-0208).
2. **A PR is created only after express permission** (§1 item 2). Finishing the
   work, pushing the branch and reporting back is the default end state.
3. **Never merge a PR yourself.** Merging needs express permission that names the
   specific PR. Approval of the work, "looks good", or green CI is not that.
4. **Run the tests before submitting; they MUST pass.** Run the full suite (§6)
   for anything non-trivial. For a small, contained change it is acceptable to run
   only the affected crate(s). Then say which commands you ran.
5. **All tests are real tests that fail on a regression.** A test asserts the
   specific behaviour it is named for, so reverting the change (or reintroducing
   the bug) makes it fail. A bug fix ships with a regression test that fails
   before the fix and passes after. Do not write tautological tests, or
   "did not panic"-only tests where behaviour is the point. A timing-based test
   uses a bound loose enough never to flake on a slow CI runner and tight enough
   that the un-optimised code cannot meet it (§4 "cost pin").
6. **GitHub workflow runs MUST be green before a PR is merged** (and the merge
   still needs rule 3's permission). Any red run is yours to fix: push the fix to
   the same branch. Never skip, disable or quarantine a test to get green; never
   push an empty commit or close/reopen to re-run CI. If a failure is also red on
   `main`, say so in the PR instead of retrying. A job that GitHub cancelled because
   it had no machine for it never ran, so starting it again is not a retry:
   `restart-unstarted.yml` does that by itself for the newest run of a branch (ADR-0111).
   Two other kinds of red job may be started again without asking, once for a run
   (ADR-0281):
   - A package check (`packaging.yml`) that still fails after its three tries for the
     image or an install, only because a server outside failed. Its log has to show that:
     a download that broke off or was stopped at its time limit, a 5xx answer, a mirror
     that lacks files its own index names. A job with several tests has to show it for
     every test that failed in it (ADR-0294). The table on the page of the run names them.
   - A job on a Mac that froze. All three have to hold: the job's time limit stopped it,
     the step it was in takes a small part of that time in other runs, and GitHub has no
     log of the job (its log answers 404). With a log, it is a hang or a slow test of ours.

   Use "Re-run failed jobs", and only if every other red check of the run is of one of
   these two kinds or never had a machine. Say so on the PR.
7. **Review the change before its PR.** Two full reviews, then a review of each
   part of the change on its own, fixing what each round finds before the next
   (see "Reviews" below).
8. **Follow the design lists.** What the user sees follows
   [`docs/design/app.md`](docs/design/app.md), and an element that is not on that
   list is proposed in the spec with a picture first (ADR-0118). The code follows
   [`docs/design/code.md`](docs/design/code.md). Something that breaks either list
   gets an issue, even if it is old; it is not fixed in passing (ADR-0121).

### Reviews

A change is reviewed in rounds before its PR is opened (ADR-0115). Each round is
done by a reviewer with no part in writing the change: a person, or a separate
agent that starts from the diff, the issues and this file, not from the author's
account of the change. Check every finding against the code before acting on it.
Then fix it, or say why you are leaving it as it is. Re-run the §6 checks the
fixes touch before the next round starts, so each round reviews the change as
fixed.

A reviewer takes on one or more personas from
[`docs/reviewers/`](docs/reviewers/README.md) and works through their checklists (ADR-0116).
The table in [`docs/specs/planning-docs.md`](docs/specs/planning-docs.md#who-reviews-what)
suggests which ones a change needs. Before a release, all of them run, except the plugin
author and the translator until their feature has been started. What a round found,
and what was done about it, is a file in [`docs/critiques/`](docs/critiques/README.md).

**Before the first round, say who will review and why** (ADR-0287). List the personas
that will run, and the ones from the table that will not, each with its reason in this
change. A coding agent shows this list to the person it works for, asks in the same
message which model the reviewers should use, and waits for the answer. That person can
add or take out any persona. The answer holds for all rounds of the change. If a fix
touches something new, show what you would add, and ask again.

1. **Two full reviews, one after the other.** Each reads the whole change against
   its base (`main`, or the branch a stacked PR builds on): the code, the tests, the
   docs, the commit messages and the issues it closes, held against this file. The
   second starts only once the first one's findings are fixed, and also looks for what
   those fixes broke.
2. **Then chunked reviews: one per part of the change, up to four.** Split the
   change along its parts, for example the implementation; its tests and
   coverage; the docs, commit messages and issue texts; lockfiles and packaging
   inventories. Each chunk is reviewed on its own, closely enough to check every
   line. A small change has fewer parts and gets fewer chunked reviews. The chunks
   may be reviewed side by side: together they are one round, whose findings are
   fixed and re-checked before the PR.
3. **Findings outside the change.** A small fix goes in the same PR, as its own
   commit under the issue it belongs to (open one if none fits, rule 1) and with
   its own accepted spec row. This is an exception to rule 1, which lets only
   linked issues share a PR (ADR-0115). Anything larger gets its own issue with the
   evidence, and so does every breach of a design list, however small (rule 8).
   When unsure which it is, ask the person you work for.

The PR links to the critiques, which say which rounds ran, with which personas,
and what they changed.

### If you can create branches on `origin`

1. Update `main`: `git fetch origin && git checkout main && git pull --ff-only`.
   Branch from it: `git checkout -b <type>/<short-topic>` (types in §7).
2. Write the spec row, and any new decision or design element, as `proposed`. Push
   the branch (`git push -u origin <branch>`), ask the maintainer to accept it, and
   wait for the answer (rule 1).
3. Once the maintainer has said yes, change `proposed` to `accepted`, run
   `scripts/planning-docs.sh --write`, and link to the answer in the commit
   message. Then do the work on that branch: small conventional commits with the
   tests §5 and §6 require. Push it.
4. Review it in rounds ("Reviews" above) and push the fixes. A reviewer reading
   the branch on GitHub needs step 3 first; one working in your checkout can
   start before it.
5. **Once prompted, and only once prompted** (rule 2), open the PR. Fill in the PR
   template: what & why, `Closes #N`, the test-driven Definition of Done, the local
   checks you ran, the reviews that ran, the project constraints. Request review.
6. Wait for the workflow runs. Fix anything red and push until they are green
   (rule 6). The PR then waits for review and the merge decision (rule 3).

### If you work from a fork

This is the flow for contributing a change back to upstream. The project is open
source (GPL-3.0-or-later): a fork may diverge and keep its own changes; nothing
here constrains what you do inside your own fork.

1. Find the upstream issue for your change, or open one. Fork the repository, or
   sync your fork's `main` with upstream `main`.
2. **On a branch in your fork**, not on its `main`, so the fork stays syncable, write
   the spec row, and any new decision or design element, as `proposed`. Push the
   branch to your fork (your clone's `origin`; the main repository is `upstream`).
   Comment on the upstream issue with a link to the branch, and wait until the
   maintainer accepts it there (rule 1).
3. Once the maintainer has said yes, change `proposed` to `accepted`, run
   `scripts/planning-docs.sh --write`, and link to the answer in the commit
   message. Then do the work on that branch and push it.
4. Review it in rounds ("Reviews" above) and push the fixes. A reviewer reading
   the branch on GitHub needs step 3 first; one working in your checkout can
   start before it.
5. **Once prompted** (rule 2), open a **cross-fork PR on the upstream repository**
   (base `PierreFouquet/notepad-extra:main`, head `<your-fork>:<branch>`) as a
   **draft**, so it is reviewed upstream like any other PR.
6. Watch the workflow runs and fix what comes up, pushing to the same branch.
   GitHub does not run workflows for a first-time contributor's fork until a
   maintainer approves the run, so the draft may wait on that.
7. Once the run is green, mark the PR ready for review.

### Coding agents

- Work only on the branch you were given. Never push to another branch.
- Never open or merge a PR on your own initiative (rules 2 and 3). End with pushed
  commits and a report that lists: what changed, the commands you ran and their
  results, the review rounds and what they found, and anything left undone.
- When asked to drive an existing PR: address review comments with new commits
  (never rewrite history on a shared branch), keep CI green per rule 6, stop when
  asked.
- If a rule here blocks the task, report the conflict; do not work around the rule.
- After three failed attempts at the same problem, stop and write
  `docs/blockers/<task>.md` ([what goes in it](docs/blockers/README.md)).

## 3. Architecture you must preserve

```text
crates/syntax   notepad-syntax  syntect-backed language catalogue; exposes &'static str names only
crates/core     notepad-core    pure MVU core: update(&mut State, Message) -> Vec<Effect>; no I/O, no window
crates/iced     notepad-iced    thin iced shell: renders State, executes Effects, owns the editor buffers
```

- **The core is pure** (ADR-0004). `update` mutates `State` and returns `Effect`s that
  *describe* side effects. The shell executes them (file I/O, dialogs, the file
  watch). Add behaviour to the core first as a `Message` →
  `State` change with a headless test; the shell only renders and wires it.
- **Each part has its own file** ([`docs/design/code.md`](docs/design/code.md) rule 7, ADR-0280):
  each group of commands in the core and each part of the window, with its tests.
- **The shell is thin.** `Shell::dispatch` maps widget messages onto core
  messages, runs effects and keeps one `text_editor::Content` per tab. No
  document logic lives there.
- **`Document` owns its text** (`crates/core/src/document.rs`, ADR-0018). The text field is
  private; readers are `content()`, `char_count()`, `word_count()`,
  `line_count()`, `line_start()`, `line_starts()`, `offset_at()`, `line_col_of()`,
  `has_cr()`, `lone_brackets()`, `bracket_pair()`, `dirty()`.
  Mutation is crate-private: `load`, `commit`, `commit_rewrite`, `undo` and `redo`
  change the text, and `mark_saved` makes what a save has written the saved text.
  There is no other way, and each keeps the derived data (counts, line-start index,
  brackets without a partner, dirty flag) exact. Never add another write path.
- **Pure helpers stay pure.** `find::offset_at`, `find::line_col_of`,
  `find::line_count`, `find::goto_line_offset` are text-only functions kept for
  tests, fuzz targets and the `Document`'s own from-scratch recount and index
  sizing at load. `Remove Duplicate Lines` also reserves its set with `line_count`.
  Production code converts positions through `Document`.
- **Offline, pure Rust, no unsafe in the core** (§1 item 5).

## 4. Performance model

iced calls `Shell::view` **after every batch of messages**, such as a keystroke or a scroll step, and then
the widgets' `layout`. Their `draw` runs **on every redraw**. That includes the blinking of the caret, every
500 ms (`Focus::CURSOR_BLINK_INTERVAL_MILLIS` in our copy of the widget), even while nobody touches the app.
Moving the pointer over the text sends no message and asks for no frame (ADR-0302). Every `Shell::update`
except for `WindowResized` also makes iced redraw the whole window (`repaint_nudge`, ADR-0072).

So anything in `view` or `layout`, or in what they call, is paid for with every message, and anything in
`draw` twice a second for as long as the app is open. That was the bug in #126: the status bar counted all
the words of the document in every `view`, about 50 ms with 200,000 lines. Drawing therefore only reads
values that were worked out before (ADR-0162).

### Budgets per code path

n is the length of the document.

| Path | Runs | May cost |
| --- | --- | --- |
| `Shell::view`, `Shell::title`; the widgets' `draw`, `layout`, `mouse_interaction` | `view`, `title` and `layout` after every batch of messages, `draw` on every redraw, at least twice a second, and `mouse_interaction` with every event too | What is on screen, and no more. It MUST NOT walk through the document or call anything that does. |
| `Shell::update`, `Shell::dispatch` | on every message | O(log n) look-ups and what is on screen. On top of that come the values for the status bar, O(selection), and for the brackets, O(distance to the other bracket) if the caret or the text has changed. Once per message, never per frame. If the text holds a `\r`, the first message after an edit goes through the editor's lines, O(lines) (#704, ADR-0027). |
| Typing: `Message::Edit` → `Buffers::edit` → `core::Message::PartEdited` → `Document::commit` | on every keystroke | O(touched lines) to hand over the lines that the edit touched, with one more on each side (ADR-0299), and to compare them with the old ones in blocks (ADR-0125). If the text holds a `\r`, their place comes from the list of the editor's lines (#704). Then the updates take O(edit + the words around it + line starts and brackets without a partner after the edit). What is behind the edit moves, which is O(n), but as cheap as copying memory: at the top of 200,000 lines that is the text and 1.6 MB of line starts. Never read the whole text, count its words, or look at each of its characters. There are three exceptions: the first edit after a load or a save copies the text once (ADR-0307), an edit with only one bracket of a pair goes through the text once, to find the brackets without a partner (ADR-0312), and while the find bar is open with `.*` on and a search that can leave its line, or with `\1` on, the whole text is searched. For any other search, only the touched lines are (ADR-0305). With `\1`, one such search stops after 2 s or its limit of steps (ADR-0355). |
| Undo, redo, replace, text operations: `Effect::ApplyEdit` → `Buffers::apply` | per command | O(n), again as cheap as copying memory, for the change in the core, which is made in place (ADR-0307). The same edit is then made in the editor's buffer, where cosmic-text lays out only the touched lines. The caret and the view stay where they are, unless the command shows its result (#137, ADR-0252). The place is found through the line index in O(log n). If the document or the removed text holds a `\r`, it is found through the editor's own lines, O(lines) (#153, #704). The exception for brackets above holds here too. |
| Loading, reloading, saving | once per file | O(n), in one pass and with as few copies as possible. `encoding::decode_owned` does not copy UTF-8. `EndOfLine::normalize` leaves LF text alone and shortens CRLF text in place. The fingerprint is made before decoding. A save in `Shift_JIS`, `GBK` or another encoding for Chinese, Japanese or Korean decodes the bytes once more to compare the text (#288, ADR-0036). A text in `GBK` that needs GB 18030 is encoded twice, and looking for a character of `Shift_JIS`, `EUC-JP` or `Big5` that the library never writes takes 1 to 4 ms (#425, ADR-0243). If a file is neither UTF-8 nor has a BOM, its encoding is guessed from 1 MB of it, 0.1 to 0.2 s (#377, ADR-0259). A file is decoded where it is read, which is in the background when it is opened, and a yes to the question about a large one guesses again only if the encoding that was found no longer fits (#705). The document, the saved text and a save share one text until it changes (#140, #147, ADR-0307). Before the core saves a text, the shell compares it with the one in the editor, in one pass and without a copy, about 3 ms at 12 MB (ADR-0299). Right before it writes, a save looks at the file once, about 0.01 ms, and reads it only if its time or size is not the expected one (ADR-0271). When a save is done, the text it wrote comes back. It is the document's own unless something was typed meanwhile, and only then are the two compared, and both kept if they differ (#163). The loaded text gives back the memory it does not need, about 0.2 ms at 12 MB, or it would keep it for as long as the file is open. The brackets without a partner are looked for in one more pass, which takes as long as after an edit with a bracket (ADR-0289). |
| Highlighting | for each visible line after an edit or a scroll | Starts at the nearest checkpoint (ADR-0067). After a jump it colours what is on screen with a guess, and reads on for up to 8 ms in each frame until it knows the right colours (ADR-0300). A line of more than 1 KB is coloured in a thread. If that takes longer than those 8 ms, it is shown without colours (ADR-0310), or after an edit with the old ones (ADR-0311). One of more than 16 KB has none (ADR-0304). For each tab it keeps O(lines / 32) states (ADR-0301), and the lines that were coloured last with their colours, twice as many as the view needs (ADR-0313). Lines out of sight lose theirs together with their layout, and get them again when they come back (ADR-0318). |

### Invariants and the tests that pin them

| Invariant | Where | Pinned by |
| --- | --- | --- |
| `char_count`, `word_count`, `line_count`, `dirty` and `has_cr` are O(1). Edits, undo and redo update them, and only a whole new text is counted from scratch. The words are counted again only between the nearest two signs that end every word, such as a space, a line break, or a bracket (#703, ADR-0306). | `document.rs` | `incremental_splices_match_a_full_recount`, `words_add_up_across_every_sign_that_ends_them` (random texts, cut at each of these signs), `app::tests::cached_totals_match_a_recount_after_every_rewrite_path` (random messages; the counts against a recount, `dirty` against the test's own record of the saved text), `stress::typing_into_a_200k_line_document_keeps_the_cached_totals_exact`, `the_cr_flag_follows_loads_edits_undo_and_redo`. Cost pins: `stress::the_cr_flag_on_a_200k_line_document_costs_nothing_per_message` (100,000 reads in under 2 s; looking through the text each time took 37 s), `stress::an_edit_in_a_very_long_line_counts_only_the_words_around_it` (1,000 undos and redos in a line of 5.4 MB in under 5 s; counting the whole line takes many minutes) |
| `status()` costs O(caret's line + selection). The counts are kept, and the line and column come from the line index. If the text holds a `\r`, `Buffers::readouts` takes the line, the column and the number of lines from the editor (ADR-0223). | `status.rs`, `buffers.rs` | `stress::status_and_dirty_on_a_200k_line_document_cost_nothing_per_message` (100,000 calls; the old code was over a hundred times too slow for the limit), `buffer_sync::the_buffer_always_holds_the_documents_text` |
| `line_start`, `offset_at` and `line_col_of` are O(1) or O(log n), give the same as the slow helpers in `find`, and never panic. | `document.rs` | `indexed_position_maths_agree_with_the_pure_helpers` |
| `dirty()` is exact: the text is, byte for byte, the saved one or not (ADR-0019). It is worked out only when the text changes or a save is done, by comparing the length and then the bytes. A second text exists only while the two differ. The first edit from a saved state copies the text once and leaves the old one as the saved text, and an edit back to that drops it (#140, ADR-0307). If the text was edited during a save, the written text becomes that copy when the save is done (#163). While unsaved changes are being written, and after a save that failed, the flag is set whatever the text is, because nobody knows what is in the file (#353), and so it is while the app asks about overwriting a file with the text (#575). | `document.rs` | `only_the_very_same_text_counts_as_saved`, `app::tests::going_back_to_the_saved_text_clears_the_dirty_marker`, `a_clean_document_holds_its_text_once`, `app::saving::tests::a_save_shares_the_text_with_the_document`, `app::saving::tests::what_is_typed_during_a_save_does_not_reach_the_file`, `undo_or_redo_from_a_clean_document_copies_the_text_it_leaves`, `a_save_moves_the_written_text_in_if_the_document_has_changed_since`, `app::saving::tests::a_tab_that_was_changed_during_its_save_is_unsaved_whatever_its_text_is`, `app::saving::tests::after_a_save_that_failed_no_text_counts_as_saved`, `incremental_splices_match_a_full_recount`, `app::tests::cached_totals_match_a_recount_after_every_rewrite_path`. Cost pins: `stress::undo_and_redo_between_unsaved_states_copy_nothing` (10,000 steps, each in under a quarter of the time a copy takes on the same machine: about 3 µs instead of 120 µs at 5.4 MB in a debug build), `stress::status_and_dirty_on_a_200k_line_document_cost_nothing_per_message` (100,000 calls; comparing the texts each time took 73 s, the limit is 5 s) |
| `lone_brackets()`, the brackets without a partner, is O(1). An edit moves those behind it. Only an edit that has a bracket and not its partner, or a new text, makes the list again in one pass over the text (#702, ADR-0312). Beside a bracket on the list, `bracket_pair()` only looks it up, in O(log n). Beside any other it walks to the partner, once until the caret or the text changes (ADR-0316). Both have nothing to give in Plain Text, but the list is kept there too. | `document.rs`, `brackets.rs` | `incremental_splices_match_a_full_recount`, `app::tests::cached_totals_match_a_recount_after_every_rewrite_path` (random messages; the list against a new one), `the_pair_beside_the_caret_follows_loads_edits_and_undo`, `random_brackets_match_the_reference`, `brackets_are_marked_in_every_language_but_plain_text`. Cost pins: `stress::the_brackets_without_a_partner_cost_nothing_per_message` (100,000 calls in under 5 s; one pass takes about 1 ms at 5.4 MB in a release build), `stress::a_storm_of_brackets_without_a_partner_is_searched_once` (100,000 brackets in under 5 s), `stress::a_bracket_is_looked_up_among_many_without_a_partner` (400,000 look-ups in a list of as many in under 5 s), `stress::a_partner_is_found_behind_many_brackets_that_have_none` (1,000,000 of them in under five times the time for letters; looking each up in the list takes 11 times as long), `stress::an_edit_with_no_bracket_or_whole_pairs_does_not_search_for_brackets` (1,000 undos and redos in under 5 s; with a pass for each they take over two minutes in a debug build), `stress::a_far_partner_is_looked_for_once` (100,000 calls with 5.4 MB between the two in under 5 s; going there each time takes many minutes) |
| `draw` finds the brackets without a partner by the lines on screen, and those of a line in O(log n). It goes through the glyphs of a row once, and only if its line has such a bracket. A blink of the caret paints only the caret: the hidden caret in the text keeps its place in iced's list, and each field of the find bar has a layer of its own (#420). | `text_editor.rs` | `each_bracket_on_the_list_that_is_on_screen_is_marked` (against `glyph_bounds`), `a_bracket_that_is_partly_on_screen_is_marked`, `a_blink_of_the_caret_paints_only_the_caret`, `a_blink_at_the_end_of_a_long_line_paints_the_letters_too`, `a_blink_in_a_field_of_the_find_bar_paints_only_the_caret`, `buffer_sync::the_buffer_always_holds_the_documents_text` (the lines of the editor, with `\r`). Cost pins: `many_brackets_in_one_line_are_found_in_one_go` (a line of 50,000 in under 1 s; looking for each from the start takes about 10 s), `a_long_list_number_is_looked_at_once` (20,000 digits in under 1 s; looking at them for each letter takes about 16 s), `the_brackets_of_a_line_are_looked_up_in_a_long_list` (10,000 lines in a list of 1,000,000 in under 5 s), `a_long_line_without_a_marked_bracket_costs_nothing` (100,000 frames with a line of 50,000 letters in under 5 s) |
| The values for the status bar and the brackets (`Shell::readouts`) are worked out once per `Shell::update`, and `view` only reads them. Messages that cannot change them are left out: `WindowResized`, which does not redraw the window either, and the scroll messages (`ScrollNudge`, `ScrollSettle`, the widget's `Scroll` action), which do. The starts of the editor's lines are listed only for text with a `\r`. | `main.rs`, `buffers.rs` | `resizes_and_scrolling_do_not_recompute_the_readouts`, `readouts_follow_caret_moves_edits_and_undo`, `readouts_follow_a_tab_switch`, `readouts_follow_a_find_reveal`, `readouts_follow_language_and_encoding_changes`, `the_editors_lines_are_listed_only_for_text_with_a_cr` |
| Moving the pointer over the text sends no message and asks for no frame (ADR-0302). With wrapping on, only a pointer at the right edge asks where the scrollbar is, which goes through all lines. | `text_editor.rs`, `main.rs` | `moving_the_pointer_over_the_text_asks_for_nothing`. Cost pin: `moving_the_pointer_walks_no_lines` (10,000 movements over 200,000 lines in under 5 s) |
| The two `iced::Theme`s are built once (`Tokens::iced_theme`). After that, only an `Arc` is cloned. | `theme.rs`, `main.rs` | `the_iced_theme_is_built_once_per_mode_and_shared_across_frames` |
| `view` works out which tabs fit once. It borrows the names, and only a changed tab's name with the "•", or a name that is not UTF-8, is a new string. | `tab_bar.rs` | `the_name_of_a_saved_tab_is_not_copied_and_an_unsaved_one_gets_a_dot` |
| On each message, `sync_editor_cache` only checks that every document has its buffer (`Buffers::sync`). It removes or creates buffers only when that is not so. After a reload or a reopen the core names the tab (`Effect::TextReplaced`), and its buffer is dropped and created again. The list of watched files is made again only when a tab's path changes. | `main.rs`, `outside_changes.rs`, `buffers.rs` | `syncing_says_whether_anything_was_to_be_done`, `the_editor_buffers_are_put_right_whenever_they_do_not_match_the_documents`, `the_watched_set_is_shared_until_a_tab_changes_it`, `buffer_sync::every_tabs_buffer_holds_its_documents_text` (reloads, random tabs) |
| `highlight::Settings.syntax` is a `&'static str`, so the widget can copy and compare the `Settings` on every frame. | `highlight.rs` | the type `Settings` is `Copy`; `theme_mode_changes_the_palette` |
| A save writes the text that the editor shows. Before each message that makes the core save, `Shell::check_texts_before` compares the two, and if they ever differ, the core takes the editor's (ADR-0299). It does the same before a tab or the app closes. | `saving.rs`, `text_editor.rs` | `saving::tests::a_save_writes_what_the_editor_shows`, `saving::tests::closing_asks_about_what_only_the_editor_shows`, `text_round_trips_every_line_ending_shape` |
| After an edit, the core gets only the lines around it and still has the editor's text, byte for byte (ADR-0299). In a debug build, `Shell::dispatch` compares the two after each edit, so every test of the window checks it too. In every build, unless the text holds a `\r`, `Shell::update` compares the numbers of lines, and takes the editor's text if they ever differ. | `buffers.rs`, `main.rs`, `document.rs` | `buffer_sync::the_buffer_always_holds_the_documents_text` and `every_tabs_buffer_holds_its_documents_text` (random keys, pastes, commands, and tabs), `incremental_splices_match_a_full_recount` (random edits, in part and as a whole; the texts and the undo steps), `a_text_with_other_lines_than_the_editor_is_put_right`. Cost pins: `an_edit_hands_over_only_the_lines_around_it` (looks at what is sent), `stress::typing_at_the_end_of_a_200k_line_document_reads_only_its_line` (100,000 edits in under 5 s; a copy of the text for each would take over half a minute), `the_first_letter_does_not_double_the_memory` |
| `Content::text()` borrows the editor once, allocates once and makes no `String` per line. | `text_editor.rs` | `text_round_trips_every_line_ending_shape`, `text_is_what_the_upstream_code_gives_after_edits` |
| A paste or a deletion of many lines moves the lines behind them once, and not once per line (#469). The word before the caret is looked for from the start of its line (#321). Characters that no font has are kept in a set, not in a list (#294), and all fonts are tried for them only once, until a font is loaded, another one is picked, or 10,000 of them are kept (#486). Scrolling a long way does not lay out the lines in between (#284). | `vendor/cosmic-text` | `characters_from_another_font_stay_in_their_place`, `scrolling_a_long_way_skips_the_lines_in_between` (counts the lines that are laid out), `what_is_remembered_changes_no_text` (random texts and fonts; the glyphs against those of fonts that were not used yet). Cost pins: `many_lines_go_in_and_out_at_once` (100,000 lines in under 5 s), `the_word_before_many_flags_is_found_quickly` (6,000 flags in under 5 s), `a_long_line_that_no_font_has_opens_quickly` (40,000 zero bytes in under 4 s), `a_line_of_words_that_no_font_has_opens_quickly` (700 of them with 200 fonts in under ten times the time that one font takes; trying all fonts each time takes about 90 times as long) |
| A word is shaped once for each font, colour, and direction, and after that its glyphs are copied. So a letter that only a font far down the list has is looked for once (#436), and after a key only the changed word of a line is shaped. The memory for this is emptied when a font is loaded, and when a word has no room in its 64 MB (ADR-0308). | `vendor/cosmic-text` | `what_is_remembered_changes_no_text` (random texts, colours, directions, and fonts), `a_character_that_was_missing_once_is_drawn_where_a_font_has_it`, `a_bracket_is_mirrored_even_if_it_was_shaped_the_other_way_before`, `the_memory_for_words_starts_over_when_it_is_full`. Cost pins: `a_letter_that_only_the_last_font_has_is_looked_for_once` (5,000 words behind 200 fonts in under ten times the time behind one), `words_that_are_made_to_have_the_same_hash_are_found_quickly` (10,000 of them in under ten times the time of others; without a random seed, more than 50 times) |
| Page Up and Page Down stop at the first row that they cannot leave. Each of their steps looks for the caret from the start of its line, so in a long line the steps that go nowhere would add up (#499). | `vendor/cosmic-text` | `a_page_key_goes_to_the_first_or_the_last_row_and_keeps_the_column`. Cost pin: `a_page_key_with_nowhere_to_go_costs_no_more_than_an_arrow_key` (under ten times the time for an arrow key; with all 48 steps of the window it took 44 times as long) |
| When the core changes a text (undo, redo, replace, a text operation), the shell gets exactly that `Edit` (`Effect::ApplyEdit`) and makes it in the tab's buffer in O(edit). Afterwards the buffer holds the document's text. The core then says with `Effect::RevealRange` where the caret and the selection go, because the one edit does not tell (#281, #344), and the view scrolls no further than needed to show the caret. In text with a `\r`, the place comes from the editor's own lines and always covers whole line endings (#153). | `app.rs`, `buffers.rs` | `app::tests::every_core_rewrite_is_announced_as_the_exact_edit`, `buffer_sync::the_buffer_always_holds_the_documents_text` (random commands), `splicing_an_edit_rewrites_exactly_its_span`, `replacing_all_keeps_the_same_text_selected`, `a_text_operation_leaves_the_caret_in_the_line_with_the_same_number`, `splicing_an_edit_into_text_with_a_cr_follows_the_buffers_own_lines`, `a_rewrite_of_text_with_a_cr_is_spliced_in_place`, `text_editor::tests::rewrites_in_place_keep_the_scroll_position`. Cost pin: `undo_redo_on_a_large_document_does_not_rebuild_the_buffer` (an undo and a redo with 10,000 lines in under a tenth of the time that loading them takes; when the buffer is rebuilt, each of the two makes all lines anew, as loading does) |
| Offsets in the core and positions in the editor convert exactly in both directions. Without a `\r` both have the same lines, so the line index does it in O(1) or O(log n). With one, cosmic-text breaks lines there too, and where depends on earlier edits, so the conversion goes by the buffer's own lines (`Content::offset_of`, `position_of`). The buffer lists where they start when it is asked for the first time after an edit (#704). An offset inside a `\r\n` or `\n\r` is moved back for the start of a selection, and forward otherwise. | `buffers.rs`, `text_editor.rs`, `document.rs` | `text_editor::tests::offsets::conversions_index_the_text_after_any_edits` (random edits), `offsets_and_positions_follow_the_buffers_lines`, `buffer_sync::the_buffer_always_holds_the_documents_text` (with `\r`), and for the bugs of #153 `finding_in_text_with_a_cr_selects_the_match_and_typing_replaces_it`, `a_text_operation_on_a_selection_in_text_with_a_cr_changes_the_selected_text`, `bracket_highlights_in_text_with_a_cr_land_on_the_editors_lines`. Cost pin: `the_lines_are_walked_once_until_the_next_edit` (two conversions at the end of 200,000 lines, the fastest of 200 in under five times the time for a short text) |
| `Content::selection_bounds` gives the two ends of what the editor would copy, whether it selects characters or whole lines (#220). It does not read the selected text. | `text_editor.rs` | `selection_bounds_cover_what_is_selected_and_not_where_the_click_was`, `buffer_sync::the_buffer_always_holds_the_documents_text` (random commands). Cost pin: `selection_bounds_cost_nothing_with_everything_selected` (100,000 calls in under 2 s; reading 2,000 selected lines each time took 8.8 s) |
| `draw` and the place for an input method take the selected rows from `selected_rows`, which looks only at the lines on screen. iced's `selection()` goes through all selected lines after each message, so ask it only for a caret (#325). | `text_editor.rs` | `the_selected_rows_are_those_iced_would_draw` and `selected_rows::in_a_random_text` (random texts, selections and places of the view). Cost pins: `the_selected_rows_cost_nothing_with_everything_selected` (a message with 20,000 selected lines, the fastest of 200 in under five times the time for a short text), `the_ends_of_a_selection_in_a_long_line_are_looked_up` (10,000 frames with a line of 100 KB in under 2 s) |
| Opening a text, a new size of the window, and turning wrapping on or off lay out only the lines on screen, and nothing before the text has a size (ADR-0296). A layout does not go through the lines above the view either. Lines out of sight give back what their layout needs, after each 256 KB of text that was laid out (ADR-0314). A row of which only the edge is on screen has to stay laid out too, or iced panics. | `vendor/cosmic-text` | `opening_a_text_lays_out_only_what_is_on_screen` and `a_new_size_lays_out_only_what_is_on_screen` (both count the lines that are laid out), `paging_through_a_text_does_not_keep_all_lines_laid_out`, `paging_past_empty_lines_keeps_all_rows_on_screen_laid_out`, `rows_on_screen::stay_laid_out_after_random_steps`, `rows_on_screen::are_laid_out_in_a_view_of_any_height`, `rows_on_screen::are_laid_out_behind_a_line_of_very_many_rows`, `a_new_text_is_not_laid_out_before_it_has_a_size`, `a_text_opens_in_a_window_without_any_room`. Cost pins: `two_hundred_thousand_lines_open_quickly` (in under 10 s; laying all of them out takes over a minute in a debug build), `a_layout_far_down_looks_only_at_the_lines_on_screen` (a layout at the end of 200,000 lines, the fastest of 200 in under five times the time for a short text) |
| The painter paints only the letters in or near the part of the window that has changed. It still goes through all letters of the rows on screen, once for each such part, because those of a line in both directions are not in order (#708, ADR-0309). | `vendor/iced_tiny_skia` | `a_window_painted_in_small_parts_looks_the_same` (accents, emoji, Arabic, and more, in a window scaled by 1, 1.5, and 2). Cost pin: `letters_far_from_the_painted_part_cost_next_to_nothing` (a line of 50,000 letters in under eight times the time that going through them takes) |
| On a Mac, where the memory for each frame is empty, the painter keeps the last picture and paints only what has changed into it (`Canvas`). It copies the picture once for each frame, and a new size or another background paints all of it (#707, ADR-0309). | `vendor/iced_tiny_skia` | `with_empty_memory::any_frame_looks_as_if_all_of_it_was_painted` (random boxes, backgrounds, and sizes), `with_empty_memory::a_blink_paints_only_the_caret` (names the parts that are painted) |
| What the scrollbars need (`vertical_extent`) costs O(1) without wrapping, where each line is one row, and one pass over the lines with it. A line that is not laid out counts with an estimate. The scrollbars, the way to the caret, and a long scroll must all use `Buffer::rows_of` for it, or the view does not go where the handle is (ADR-0297). | `text_editor.rs` | `vertical_extent_matches_the_per_line_walk_in_both_wrap_modes`, `with_wrapping_the_scrollbar_counts_the_rows_that_were_never_on_screen`, `after_a_large_paste_the_scrollbar_counts_the_rows_that_are_not_on_screen` |
| Without wrapping, `layout()` never makes the editor narrower than it is. Only while right-to-left text is on screen does it go back to the visible width (ADR-0071). | `text_editor.rs` | `without_wrapping_the_editor_does_not_get_narrower_and_wrapping_restores_its_width`, `right_to_left_text_on_screen_brings_back_the_visible_width_without_wrapping` |
| The highlighter keeps its state every 32 lines (`CHECKPOINT_INTERVAL`). `change_line(k)` goes on from the nearest one, and the colours are the same as from the top. | `highlight.rs` | `resuming_from_a_checkpoint_reproduces_a_fresh_run_for_every_line`, `resuming_after_an_edit_matches_a_fresh_run_of_the_edited_buffer`, `checkpoints_are_one_per_interval` |
| The kept states hold no colours. After a new theme, only the lines on screen and up to 31 above them get theirs again (ADR-0300). The styles of the scopes that are open are kept from one line to the next, or a line would cost the square of their number. | `highlight.rs` | `a_new_theme_starts_at_the_view`, `highlight::in_the_window::two_tabs_of_one_language_do_not_share_their_colours`. Cost pin: `deep_nesting_is_paid_for_once` (100 lines in 2,000 scopes in under twice the time that opening those takes; without this it is 10 to 30 times) |
| A jump colours only the lines on screen and up to 31 above them, once for the guess and once for the right colours. While the highlighter reads on, nothing is painted. Colours that are no guess are those of a new highlighter (ADR-0300). | `highlight.rs`, `text_editor.rs` | `a_jump_colours_what_is_on_screen_and_then_reads_on` (counts the lines), `a_jump_shows_a_guess_and_paints_again_only_when_it_is_right` (counts the frames that change the text), `random_steps_end_in_the_colours_of_a_new_highlighter` |
| The window waits no longer than 8 ms in a frame for the colours of long lines, and paints new ones at most every 0.1 s (ADR-0310), and less often if that takes long (ADR-0317). While the thread is not done with one, the kept states end before it, and another frame is due. Until then, an edited line has the colours of the remembered line that is most like it (ADR-0311). | `highlight.rs` | `random_steps_end_in_the_colours_of_a_new_highlighter` (with long lines), `a_long_line_gets_its_colours_later`, `a_long_line_is_on_screen_before_its_colours`, `a_long_line_that_went_out_of_sight_holds_nothing_up`, `a_rest_is_no_slow_frame`, `the_time_in_another_tab_is_no_slow_frame`, `an_edited_long_line_keeps_its_colours_until_the_new_ones_are_there`, `a_panic_of_the_parser_in_a_long_line_costs_only_its_colours`, `old_colours_move_with_their_letters` (random edits). Cost pins: `the_window_does_not_wait_for_long_lines` (three frames with twelve lines of 16 KB in less than the time for one line), `many_long_lines_are_painted_a_few_times` (counts the frames that paint the text) |
| The lines that were coloured last are remembered, each with the state before and after it, and twice as many as the view needs (ADR-0313). So a key reads only the lines again whose text or state it changes (#700), and the highlighter comes to rest in a window of any height. Of several edits before one frame, the topmost counts (#144). | `highlight.rs`, `text_editor.rs` | `random_steps_end_in_the_colours_of_a_new_highlighter`, `two_edits_before_a_frame_are_both_coloured`, `a_tall_view_comes_to_rest`, `a_known_line_is_not_dropped_before_its_turn`. Cost pin: `a_key_reads_one_line_again` (counts the lines that are read) |
| Lines out of sight give back their colours together with their layout (#721, ADR-0318). After each layout, `ScrollOffset::lacks_colours` looks at the lines on screen, and if one has none, the highlighter starts at the view again. A line of up to 1 KB is never painted without its colours. | `vendor/cosmic-text`, `text_editor.rs`, `highlight.rs` | `highlight::in_the_window::paging_through_a_text_does_not_keep_all_colours` (counts the lines with colours, and looks at the first frame on the way back), `random_steps_end_in_the_colours_of_a_new_highlighter` (any step can take the colours away) |
| syntect comes to an end in every line. After 33 steps at one place that read no letter, it leaves the rest of the line alone, and the next line goes on from there (#716, ADR-0319). | `vendor/syntect` | `syntect_comes_to_an_end_in_every_line` (the known texts, an empty line, and random short ones, in every language), `rules_may_take_33_steps_at_one_place`, `rules_may_leave_any_number_of_levels_at_one_place`, `the_next_line_goes_on_from_such_a_place` |
| Loading copies as little as possible. `EndOfLine::normalize` returns LF text in the same memory, `decode_owned` does the same for UTF-8, and `Document::load` gives back what it does not need, or it would keep it for as long as the file is open (#140). | `text.rs`, `encoding.rs`, `document.rs` | `normalize_returns_an_lf_buffer_untouched_without_copying`, `owned_decode_of_valid_utf8_reuses_the_buffer`, `owned_and_borrowed_decoders_agree`, `a_load_gives_back_the_memory_that_it_does_not_need` |
| The encoding of a file is guessed from its first 1 MB of words that are not only ASCII, and from more only if the rest does not fit. Half a letter at the end does not count against `GBK` and the like (ADR-0267). Leaving out the words of ASCII does not change the guess, unless the file has an escape character (#377, ADR-0259). | `encoding.rs` | `owned_and_borrowed_decoders_agree` (random words, against the guess from all bytes), `reference_oracles_agree_with_the_decoders_on_every_branch`, `a_text_is_recognised_in_every_encoding_and_a_long_one_too`, `a_sign_before_the_letters_does_not_decide_the_encoding`, `a_guess_that_does_not_fit_the_rest_of_the_file_is_not_taken`, `a_guess_that_does_not_fit_is_made_again_from_twice_as_much`, `a_large_log_that_is_cut_off_is_recognised_by_its_first_part`. Cost pin: `stress::the_guess_for_a_large_file_looks_only_at_its_first_part` (8 MB in under twelve times the time for 256 KB, in which all of it is looked at; a guess from all 8 MB takes about 26 times as long) |
| While the find bar is open, an edit, an undo or a redo searches only the touched lines, as they were and as they are, if the search text is plain and has no line break, or if it is a regular expression that surely stays in its line and the text has no `\r`. The number of matches is that of a search of the whole text (ADR-0305). | `find_bar.rs`, `find.rs` | `app::tests::the_find_bar_is_right_after_any_message` (random messages; the number against a new search), `a_regex_stays_in_its_line_only_if_that_is_certain`, `a_range_from_the_tab_on_searches_the_whole_text`. Cost pin: `stress::typing_with_the_find_bar_open_searches_only_the_touched_line` (50 keys and 50 times Undo and Redo in 200,000 lines in under 5 s, for a plain search and for a regular expression; a search of the whole text takes about 0.4 s in a debug build) |
| A search with backreferences (`\1` on) comes to an end. One look for a match takes at most 1,000,000 steps and one for each byte of the text, and a search of all matches stops after 2 s, checked between two matches. Then nothing is found or replaced (ADR-0355). Without the option, the engine and its linear time are as before (ADR-0030). | `find.rs`, `find_bar.rs` | `both_engines_agree_without_backreferences` (random texts). Cost pins: `stress::a_search_with_backreferences_that_backtracks_for_ever_stops` (without a limit on the steps it does not end), `stress::a_search_with_backreferences_for_very_many_slow_matches_stops` (2,000 matches that cost some ten milliseconds each, in under 30 s; without the time limit it takes over a minute) |
| The find bar's `3 / 10` takes one pass (`count_and_ordinal`), and replacing all matches writes straight into the new text. | `find.rs` | `count_and_ordinal_matches_the_two_pass_form`, `replace_all_matches_a_per_match_splice` |
| Dropping the oldest undo step is O(1) (`VecDeque::pop_front`). No test measures this. | `history.rs` | `the_undo_stack_drops_its_oldest_steps_at_the_limit` checks *which* steps go; `more_typing_makes_the_step_longer_and_keeps_its_number` checks that typing extends the last step in place |
| An event of the file watch costs one or two look-ups in a hash table and never asks the disk, because there can be hundreds of thousands a second (#330). Only a report asks for the folders of its files, about 20 µs for each file. | `watch.rs` | `a_folder_is_looked_up_for_the_report_and_not_for_each_event` |
| A changed file is not read again only because it keeps growing: while its size is not the one it was loaded with, it cannot have its old content back. A file is read for one check at a time (#309). | `document.rs`, `outside_changes.rs` | `no_content_of_another_program_is_lost_in_any_order` (random orders with a real file), `a_file_is_read_again_only_if_something_new_can_be_in_it`, `a_file_that_is_being_read_is_looked_at_again_only_after_that`. Cost pin: `a_growing_file_is_read_once_and_not_for_each_new_line` |
| With `.*`, an empty match inside a `\n\r` that is one line ending is left out (ADR-0134). Only an empty match before a `\r` is looked at, and all matches of one search together walk through the text at most once. | `find.rs` | `matches_around_line_endings_match_the_reference` (random texts and patterns). Cost pin: `stress::a_long_run_of_lf_cr_is_read_only_once` (80 KB of `\n\r` and of `\r\n` in under 5 s; looking anew for each match takes 1,600,000,000 steps) |
| Finding the language is a look-up in a hash table and does not walk through all languages. | `syntax/lib.rs` | `indexed_detection_matches_syntects_scans_for_every_known_token` |

### Known costs, accepted

These were measured in a release build with 200,000 lines, 12 MB (#126). Each is limited or cannot be
avoided. None is a bug to fix in passing. A change to one of them is a separate issue with new numbers.

- While the find bar is open with `\1` on, every keystroke searches the whole document twice, for the first
  match and for the count (ADR-0355). At 12 MB, `<(\w+)>.*?</\1>` takes 1.2 s for both and `(\w)\1` 2.1 s.
  One step can read far, as `(?=.*x)` does in a very long line, so one look can take longer than 2 s.
- While the find bar is open with `.*` on, every keystroke searches the whole document again if the search can
  leave its line, as `\s+` and `[^x]` can, or if the text holds a `\r` (ADR-0305). A search of 12 MB takes 19.6 ms
  for plain text without regard to case, with 200,000 matches. Closed, it costs nothing.
- When the caret comes to a bracket, or stays at one while the text changes, the other bracket of the pair is
  looked for from the caret on: 5 to 13 ms if the two are at the two ends of 12 MB. While something is
  selected, it is not looked for (#363).
- An edit that has a bracket and not its partner goes through the whole text for the brackets without one
  (ADR-0312): 3 to 12 ms at 12 MB, and up to 0.1 ms at 100 KB. A text of 12 MB with nothing but brackets
  takes up to 0.6 s, and the list then needs up to 96 MB.
- Each bracket without a partner that is on screen adds three rectangles to every frame, and every message
  paints the whole window (ADR-0289). At 1920 × 1080 that takes 0.2 s instead of 20 ms if the window is full
  of `(`, and 24 ms instead of 18 with ten of them in each line.
- Without wrapping, every frame goes through all letters of a line that has a bracket without a partner, also
  if the bracket is out of sight (ADR-0289): 1.3 to 1.9 ms in a line of 500 KB, and 0.2 ms in one of 100 KB.
- With wrapping **on**, `vertical_extent` goes through all lines once per frame: about 2 ms at 200,000 lines, and
  4.6 ms at 499,999 (ADR-0176, ADR-0297). With wrapping off it is O(1).
- A new size of the window goes through all lines once, to forget how they were laid out: about 1 ms at 200,000
  lines, and 2 to 3 ms at 499,999 (ADR-0296).
- After a key or a command that has to show the caret, `layout` counts the rows from the view to it, once or
  twice (`rows_to_caret`, #284). With 200,000 lines in between, one count takes 0.5 to 1.1 ms and the whole
  key 2 to 8 ms. Right after a new theme, language or font, only the lines are laid out that are on screen in
  the end. That takes as long as for a key that moves the caret there: with paragraphs of 500 to 5,000 letters
  in a view of 47 rows 7 to 66 ms. No other frame does this.
- After a jump, the highlighter reads all lines up to the view, for 8 ms in each frame (ADR-0300). That
  is almost as much work as colouring them, but the window reacts. A frame can take longer by the time for one
  line of up to 1 KB, because a line cannot be interrupted: up to 35 ms in TypeScript. The same sign 1,000 times in a
  row can take much longer: 1.3 s with backticks in Typst, 0.6 to 0.9 s with blanks in Less, Sass, SCSS, or
  SystemVerilog (ADR-0303), 0.6 s with backticks or `~` in Markdown, and 0.2 to 0.4 s with a letter in C#, JavaScript,
  or TypeScript. In the thread for longer lines, 16 KB of `*` in VimL take 7 s. After a jump to the end of a log with
  500,000 lines (27 MB), one processor is busy for about 25 s.
- While long lines wait for their colours, the old ones of each are looked up again for every picture (ADR-0311). With
  47 such lines on screen that takes up to 2 ms at 8 KB a line and 7 ms at 16 KB, and with 120 lines 10 and 33 ms.
- In a very large window full of long lines, the window's thread is busy until all of them have their colours. With
  4.3 KB of JSON in each line that takes about 1 s at 1920 × 1080, 7 s at 1200 × 4000, and 10 s at 3840 × 2160 with
  letters of 6 pt.
- The lines on screen of up to 1 KB each are coloured in one go. If all of them are nearly that long, that takes
  0.05 to 0.24 s in a minified JavaScript library, and 1 to 2 s in TypeScript with many different signs. If each of them
  repeats one sign, as above, the times add up: a screen full of such lines holds up the window for 6 s in TypeScript,
  20 s with blanks in Less, and 30 s with blanks in SystemVerilog (#731).
- In a very long line without any sign that ends a word, such as one with only digits and commas,
  `Document::splice` counts all of it again (ADR-0306): 72 ms per keystroke at 12 MB. The question before
  opening a file with such a line limits this (`LARGE_FILE_LINE_BYTES`, 500 KB; ADR-0298).
- If an edit leaves the text as long as the saved one, `refresh_dirty` has to compare the bytes: about
  1.5 ms at 12 MB (ADR-0019).
- The first edit, undo, or redo away from a saved state copies the text: about 1.2 ms at 12 MB (ADR-0307). So does the
  first one during a save.
- A line that is laid out needs many times the memory of its text (ADR-0314). The lines out of sight give it back
  after each 256 KB of text that was laid out, and that of their colours too (ADR-0318).
- A line is always laid out as a whole. After a key in a very long one, only the changed word is shaped, but the
  direction, the places where the line can break, and the place of each letter are worked out for all of it
  (ADR-0308).
- The memory for shaped words keeps up to 64 MB until the app is closed, and needs up to 95 MB for that (ADR-0308).
- In text with a `\r` (files with only CR, or a pasted CR), the first message after an edit walks all the
  editor's lines to list where they start (ADR-0027): 0.12 ms with 20,000 lines, and about 2 ms with 200,000.
- With the caret inside a Hebrew or Arabic line, or a line with such a word, every frame goes through its
  row to find the next letter (`caret_x`, #381): 1.4 to 1.7 ms in the middle of a line of 500 KB without
  wrapping, 1.6 µs in one of 1,800 bytes.
- After a text operation without a selection, the caret's line is looked for from the top, in the old and in
  the new text (#344): 10 ms with the caret at the end of 200,000 lines, and 30 ms if they end in `\r`. In the
  caret's own line, an operation on lines counts the letters, and any other one runs a second time on what is
  before the caret. Both take up to 5 ms in a single line of 500 KB, and about 0.1 s in one of 12 MB. The same
  question before opening limits this.
- If some bytes of a file are not valid in the encoding that its first part shows, the encoding is guessed from
  more of it, up to the whole file, at up to 0.17 s per MB (ADR-0259). When a file is opened, that happens in the
  background (#705). `Reload` still does it on the window's thread, or what is typed meanwhile would be lost.
- A character that no font has is looked for in all fonts of the computer once (#486): 3 to 5 ms with 678
  fonts, and 7 s for one run of 200 KB of zero bytes with 334 fonts that lack them.

### Known exceptions (tracked)

What breaks a budget above is listed here, each with an issue that has measurements and an idea for a fix. Do
not fix one in passing without the numbers its issue asks for, and do not add another without opening an issue.

- #717: with `.*` on, a search such as `a(.*b)?` takes 4.4 s in a line of 80,000 bytes, and again after each key. Twice
  the length takes four times as long.
- #718: in a line of endlessly joined emoji, a key takes 0.17 s at 16 KB and 0.66 s at 32 KB.
- #728: in at least 33 languages, some texts that were made up for it leave more and more open for the highlighter.
  1,200 lines of 40 `[` in D (49 KB) take 7 s and 1.2 GB, and twice the lines four times as long. At the end of 936
  lines of JavaScript (38 KB), each letter takes 6 s to show. A file of 50 KB can end the app with a stack overflow, and
  one of 400 KB can use up all the memory.

### Adding a cache or a fast path

Add both of these tests, every time:

1. **Invalidation pin:** a proptest that sends random operations through the real entry point (`update()`,
   the widget, the function) and after each one compares the kept value with one worked out from scratch.
2. **Cost pin:** a stress test that reads the kept value many times on a huge text, with a time limit that
   the slow version cannot meet. See the tests with 200,000 lines in `crates/core/tests/stress.rs`.

Then add the invariant to the table above.

### Measuring

- Measure in a release build: `cargo build --release --package notepad-iced` (thin LTO, one codegen unit,
  no symbols). In debug builds only the highlighter runs at its real speed, because `[profile.dev.package.*]`
  optimises syntect, fancy-regex and regex-automata.
- To measure one function, write a temporary `#[test]` with `std::time::Instant` in
  `crates/core/tests/stress.rs`, and run it with `cargo test --release -p notepad-core
  --test stress <name> -- --nocapture`. Commit a cost pin instead of it.
- Report the numbers before and after, with the size of the text in lines and bytes.

## 5. Where code and tests go

| Change | Put it in | Test it with |
| --- | --- | --- |
| behaviour, state, a new `Message`/`Effect` | `State`, `Message` and `Effect` in `crates/core/src/app.rs`; what a group of commands does, and the state that only it has, in its own `crates/core/src/app/<group>.rs`, such as `find_bar.rs` (ADR-0280); the pure algorithm in its own `crates/core/src/<topic>.rs` | unit tests + proptest in the module; `app/test_support.rs` for helpers that several modules use; `tests/stress.rs` for extremes |
| anything that reads or writes document text | a `Document` method in `crates/core/src/document.rs` | `assert_derived_data_matches_recount` in a proptest, plus `dirty()` against the test's own record of the saved text (the oracle cannot check it, #140) |
| text algorithm (search, text ops, EOL, encoding) | its `crates/core/src/*.rs` module, pure functions over `&str` / owned buffers | proptest new == reference (keep the reference body in the test module); a fuzz target if it parses bytes |
| anything drawn or measured in the editor | `crates/iced/src/text_editor.rs`; mark each hunk `// NOTEPAD-EXTRA(#NN)`, with the reason in that issue's row in `crates/iced/VENDORED.md` | widget tests in that file; never O(document) in `draw`/`layout` |
| the editor buffers: an edit of the core in them, and where a place in the text is in the editor | `crates/iced/src/buffers.rs` | tests in that file; `mod buffer_sync` in `main.rs` for what goes through `Shell::update` |
| a control that several parts of the window use, such as a button or a dropdown | `crates/iced/src/chrome.rs`, which gives it the interface font (ADR-0283) | tests in that file; `only_this_file_makes_a_control_that_needs_the_font` finds one that is made elsewhere |
| the parts of the window, layout, wiring, effects | each part of the window in its own `crates/iced/src/<part>.rs`, such as `toolbar.rs` (ADR-0280); their order in the window and the wiring in `crates/iced/src/main.rs` (`view`, `dispatch`, `run_effect`) | in the same file: `mod tests` drives `Shell::update`, and `mod ui_tests` uses the `iced_test` Simulator (headless, no GPU); `test_support.rs` for helpers that several parts use |
| a colour, a kind of button or panel | `crates/iced/src/theme.rs`, and `docs/design/app.md` in the same change | the test for it in `theme.rs`; `scripts/planning-docs.sh --check` finds a name that only one of them has |
| a text size, a gap or a padding | the file of that part in `crates/iced/src/`, and `docs/design/app.md` in the same change | `look.rs` finds one that only one of the two has |
| a new state of the window, such as another question | also `states()` in `crates/iced/src/look.rs`, or nobody measures or draws it (ADR-0292) | the tests in that file |
| a decision, a rule for a feature | `docs/adr/`, `docs/specs/` ([`docs/README.md`](docs/README.md)) | `scripts/planning-docs.sh --check` |
| a feature the user can see | also a first-contact check in `evals/` | a user persona runs it ([`evals/README.md`](evals/README.md)) |
| languages | `crates/syntax` (the syntect set is the single source of truth); a language that `two-face` lacks, or has without a licence, in a folder of its own in `crates/syntax/syntaxes/`, and the old one in `TAKEN_OUT` in `build.rs` (ADR-0285); the README's "Adding a language" has the steps | its tests; a sample of it in `tests/language_set.rs` |
| packaging, desktop identity | `packaging/`, `crates/iced/Cargo.toml` metadata | `crates/iced/src/packaging.rs` for what the files say; `packaging.yml` smoke tests (`packaging/smoke-linux.sh`, `smoke-desktop.sh`, `smoke-windows.ps1`, `smoke-macos.sh`), run on every system `packaging/smoke-matrix.sh` derives from the floors file, and on Windows (#190): they must take away what the test machine has and a user may not, and see the editor's window (#183); `appstreamcli validate --no-net`, `desktop-file-validate` |

Write the test first. Behaviour lives in the pure core so a test is a synthetic
`Message` stream asserted against `State`, with no window or GPU. The PR
template's "Test-driven Definition of Done" lists the kinds (unit, property-based,
adversarial/stress, edge & error path, fuzz, regression): tick what applies and
justify what does not.

## 6. Checks a change must pass

Mirror of `.github/workflows/native-ci.yml` (fmt, clippy, tests, windowed smoke,
coverage, fuzz, licences, planning docs), `.github/workflows/audit.yml` (`cargo audit`, also
weekly, in `audit-weekly.yml`), `.github/workflows/os-floors.yml` (the supported-OS floors, weekly
only: a change to the floors file, the check or its workflow runs its two
commands below locally) and `.github/workflows/packaging.yml` (metainfo and
desktop-file validation, then each package is built once, and installed and
opened on every supported system and in the popular Linux desktops, on every PR.
The Linux ones also run locally: build with `packaging/build-linux.sh <format>`,
which installs the pinned packaging tool it needs, then
`packaging/smoke-linux.sh deb debian:13`, `… rpm fedora:45`,
`… appimage archlinux`, or `packaging/smoke-desktop.sh debian:13 cinnamon x11`;
`packaging/smoke-matrix.sh linux x86_64` lists the Linux tests that CI runs on x86_64
(`linux aarch64` for Arm), and `packaging/smoke-all-linux.sh x86_64` runs all of those: run
`sudo -v` first, and the images stay on your disk. The msi and dmg ones need CI or that OS).
Run the commands from the repository root on the **newest stable Rust**: CI
installs `dtolnay/rust-toolchain@stable`, so `rustup update stable` first. A
clippy or coverage pass on an older toolchain is not evidence (ADR-0206). Never add
a `schedule` trigger to a workflow that gates PRs; scheduled work gets its own
workflow file (ADR-0109).
On macOS, install a newer bash, GNU sed and coreutils first
(`brew install bash gnu-sed coreutils`, and put the `gnubin` folders that brew names into
`PATH`): some of the scripts need bash 5.1, and macOS has 3.2. A clone made on Windows before #308 keeps CRLF line endings, and some checks fail
there. Commit your changes, then run `git rm -rq --cached . && git reset --hard` once.

```bash
rustup update stable                          # CI runs the newest stable; match it before trusting any result below
cargo fmt --all -- --check
cargo fmt --manifest-path crates/core/fuzz/Cargo.toml -- --check   # the fuzz crate is a workspace of its own
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --package notepad-core --package notepad-syntax --all-targets
cargo test --locked --package notepad-iced --all-targets
cargo build --locked --package notepad-iced && bash packaging/smoke-linux.sh binary target/debug/notepad-extra   # windowed smoke (Linux, software renderer): the window appears on X11 and Wayland (needs xvfb, weston, x11-utils, x11-apps)
bash scripts/coverage.sh                      # core + syntax: ≥ 99 % lines, aggregate AND per file (needs cargo-llvm-cov, jq)
PROPTEST_CASES=1 bash scripts/coverage.sh     # the same gate with one proptest case: it must still hold (no proptest luck); CI pins PROPTEST_RNG_SEED=1
cargo metadata --locked --format-version 1 --manifest-path crates/core/fuzz/Cargo.toml >/dev/null   # fuzz lockfile in sync
cargo check --locked --manifest-path crates/core/fuzz/Cargo.toml   # fuzz targets still compile against the core API (running them needs nightly + cargo-fuzz)
LICENSE_AUDIT_ONLINE=1 bash scripts/license-audit.sh --check       # no copyleft-only dependency on any system; the crate list and the licence texts in packaging/ match Cargo.lock
PACKAGING_DEPS_ONLINE=1 bash scripts/packaging-deps.sh --check     # packaging/deps/* match Cargo.lock
bash scripts/no-c-code.sh                     # no crate compiles C code on Linux, Windows or macOS (ADR-0002)
bash scripts/no-c-code.sh --self-test         # that script's own test, offline
bash scripts/license-audit.sh --self-test     # that script's own test, offline (needs jq)
bash scripts/packaging-deps.sh --self-test    # the same for the dependency lists and the Debian report
cargo audit                                   # RustSec advisories (needs cargo-audit); .cargo/audit.toml holds the assessed ignores
bash scripts/vendored-crates.sh check         # each vendor/<crate> == its crates.io release (sha256-checked) + its notepad-extra.patch
bash scripts/vendored-crates.sh audit         # cargo audit with vendored crates checked as the crates.io release they came from
bash scripts/editor-marks.sh                  # each difference of the editor widget from iced's file has its marker (ADR-0068)
bash scripts/editor-marks.sh --self-test      # that script's own test, offline
bash scripts/os-floors.sh --self-test         # the floor check's own tests, offline (needs jq)
bash packaging/smoke-matrix.sh --self-test    # every supported system leads to its tests in CI (needs jq)
bash packaging/smoke-all-linux.sh --self-test # every package test on Linux runs and has a result, whatever the others do
bash packaging/try-again.sh --self-test       # images and installs have three tries, each with a time limit
bash packaging/appimage/fetch.sh --self-test  # no AppImage source with a wrong sum or a file missing from its list (ADR-0279)
bash scripts/restart-unstarted-jobs.sh --self-test   # which runs restart-unstarted.yml may restart (needs jq)
bash scripts/planning-docs.sh --check         # decision pointers, statuses, personas, design list and indexes (--write regenerates the indexes)
bash scripts/planning-docs.sh --self-test     # that check's own tests, offline
OS_FLOORS_ONLINE=1 bash scripts/os-floors.sh  # exit status sums 1 (a floor is due: raise each in its own issue; or a list of tested releases is out of date: correct it, §7), 2 (the check is broken: fix it) and 4 (endoflife.date did not answer) (needs curl, jq)
```

- **Coverage gate.** Every new line in `notepad-core` / `notepad-syntax` needs a
  test; a small file effectively needs 100 %. The shell's `view` is smoke-tested
  (its window has to appear) and Simulator-tested, not coverage-gated (ADR-0104).
  Coverage must not depend on proptest luck (ADR-0105): a line reached only by
  random inputs (including a test-module "reference" oracle that only a proptest
  calls) needs a deterministic unit test. Check with
  `PROPTEST_CASES=1 bash scripts/coverage.sh`. When a CI number disagrees with yours,
  verify with CI's compiler version, the newest stable Rust.
- **Dependencies.** Default: none (ADR-0096). If one is unavoidable it must be pure
  Rust (ADR-0002) and licence-compatible with GPL-3.0-or-later (ADR-0097); then
  run `cargo check`, so that `Cargo.lock` is up to date (the scripts below stop if it is
  not), regenerate the detached fuzz
  lockfile (`cargo generate-lockfile --manifest-path crates/core/fuzz/Cargo.toml`),
  refresh `packaging/CRATE-LICENSES.md`, `packaging/THIRD-PARTY-LICENSES.txt` and the distro dependency lists
  (`LICENSE_AUDIT_ONLINE=1 scripts/license-audit.sh --write`,
  `PACKAGING_DEPS_ONLINE=1 scripts/packaging-deps.sh`; without the variables cargo
  stays offline and stops if it lacks a crate), and keep
  `cargo audit` clean (`.cargo/audit.toml` lists the assessed ignores, ADR-0100). Prefer
  promoting a crate already in `Cargo.lock`. A new two-face needs
  `WRITE_ACKNOWLEDGEMENTS=1 cargo test -p notepad-syntax --test acknowledgements` before the licence script. If that test names a new
  theme or language, add it to `crates/syntax/tests/sources.txt` and look up its licence. If the licence asks for
  a notice that `two-face` does not list, put the text into `packaging/licences/syntaxes-and-themes-by-hand.txt`.
  If there is no licence, ask the maintainer. Look at `TAKEN_OUT` in `crates/syntax/build.rs` too: the build
  stops if one of those languages is gone, and one whose project has a licence by now need not be taken out
  any more, and then our own folder for it goes too (ADR-0285). A crate that `dlopen`s a system
  library at runtime (as `rfd` does `libdbus-1`, and winit the X11 / Wayland /
  xkbcommon libraries) must have that library named in the deb `depends` and rpm
  `requires` in `crates/iced/Cargo.toml`, in the README's Linux prerequisites and in
  the list in `both_linux_packages_declare_every_library_opened_at_runtime`: the
  packaging smokes do not find every missing one (ADR-0087).
- **Packaging tools.** The tools that build the packages are pinned in
  `packaging/tool-versions.env`, and only the `packaging/build-*` scripts install
  them. Raise one in its own change (ADR-0085).
- **Patched crates.** Stay on the newest release of each crate that the rest of
  the graph allows (ADR-0214). When that release still has a bug that hits us and
  upstream has a fix, apply upstream's commit to a copy under `vendor/<crate>/`,
  substituted with `[patch.crates-io]` in the root `Cargo.toml` (ADR-0098). For
  cosmic-text, a small fix of our own may go in too, ready to be offered to them (ADR-0263),
  and for iced's painter as well (ADR-0309).
  Each copy carries:
  - a `VENDORED.md` naming the upstream commit, explaining each fix of our own, and
    giving the condition for deleting the copy;
  - `notepad-extra.patch`, the exact diff from the release;
  - `upstream.toml`, the release's name, version and crates.io sha256;
  - a `// NOTEPAD-EXTRA(#NN)` marker at each change.

  `vendor/` is excluded from the workspace, so our fmt / clippy / test gates do
  not run over it. `scripts/vendored-crates.sh` stands in for the `Cargo.lock`
  checksum and for `cargo audit`, which a copy does not get (CI runs `check` in the
  `core` job of `native-ci.yml` and `audit` in `.github/actions/audit`). Today: `vendor/cosmic-text` (ADR-0263,
  ADR-0266), `vendor/iced_tiny_skia` (ADR-0309), and `vendor/syntect` (ADR-0319).
- **Vendored widget.** Every divergence from upstream iced is marked
  `// NOTEPAD-EXTRA(#NN)`, with nothing after it. `scripts/editor-marks.sh`
  compares the copy with iced's file and fails if a block of lines that differs
  has no marker in it. What was changed and why is in the issue's row in
  `crates/iced/VENDORED.md` (ADR-0068). Tests
  in `text_editor.rs` enforce that the markers are well-formed, that one sits
  above each anchored divergence, that every catalogued issue still has a marker
  (add the number to `every_issue_listed_here_has_a_marker`) and that
  every marker's issue has a `| #NN |` row in `VENDORED.md`; the row's wording is
  kept by hand.
- **Versioning.** `[workspace.package].version`, the metainfo `<release>` and the
  man page `.TH` move together; a test checks they agree (ADR-0179).

## 7. Conventions

- **Commits:** conventional style, one logical change each, referencing the issue:
  `perf(core): cache document totals on Document (#126)`, `fix(shell): …`,
  `docs: …`, `ci: …`, `test(core): …`. The body says why the change is needed; a
  choice between ways to do it goes into an ADR. Trailers as the task requires. No
  tool or model names.
- **Branches:** `<type>/<short-topic>` with type ∈ {`feat`, `fix`, `perf`,
  `refactor`, `docs`, `ci`, `packaging`, `test`}; a coding agent keeps the branch
  it was given.
- **Wording:** everything we write is simple and clear, and sounds like a person
  wrote it: the app's own texts, docs, comments, commit messages, issues and
  reviews. [`docs/writing.md`](docs/writing.md) says how (ADR-0219).
- **Comments** say what the caller can rely on, what the code cannot say itself, or
  what breaks if this exact line is changed. Why it is done this way and not another
  is a decision: it goes into [`docs/adr/`](docs/adr/README.md), and the comment
  points there, as in `Engine choice: ADR-0030.` This covers Rust, scripts,
  workflows, manifests and packaging files. [`docs/design/code.md`](docs/design/code.md)
  has the rest.
- **Rust:** edition 2024, `rustfmt` defaults, clippy clean under `-D warnings`.
- **Project constraints** (also in the PR template): fully offline (ADR-0001);
  Windows and macOS stay first-class (ADR-0003); app id
  `io.github.PierreFouquet.NotepadExtra` (ADR-0017), licence `GPL-3.0-or-later`
  (ADR-0016) and the packaging assets unchanged unless the PR is about them;
  vendored code keeps its upstream licence and attribution.
- **Supported OS versions:** an OS release is supported for as long as its vendor's
  standard support lasts, and no longer (ADR-0078). Paid or opt-in
  extensions (Windows ESU, Debian LTS, Ubuntu ESM) and the Windows Long-Term
  Servicing Channel do not count (ADR-0079). One exception: Ubuntu 22.04 and its
  glibc 2.35 leave with GitHub's ubuntu-22.04 build runner on 2027-04-17, six weeks
  before Ubuntu's own end (ADR-0081). Never advertise or test on an OS release its
  vendor has dropped.
  - **The floors** and their review dates live in `packaging/support-floors.toml`; the
    bundle metadata, the `.msi` launch condition, the Linux build runner and the
    README are copies of it, and a test
    (`declared_os_floors_match_the_support_floors_file` in `crates/iced/src/packaging.rs`)
    fails when any copy drifts.
    Re-check every floor at each release and on each review date; raising a floor is
    its own issue, never part of another change.
    [`docs/supported-systems.md`](docs/supported-systems.md) has the sources and the
    steps.
  - **The releases:** except for Windows, the file also lists every supported release
    (`*_releases`), which is what `packaging.yml` starts the packages on (ADR-0183).
    When a release ships or is dropped, change its list and the tests follow.
  - **The weekly check** (`os-floors.yml`, running `scripts/os-floors.sh`) flags a
    floor whose review date or recorded end has arrived or is less than two weeks away
    (ADR-0201), whose recorded end has passed, or that the endoflife.date database
    lists as end-of-life or as ending earlier than recorded, and a list that no longer
    matches the database. It opens an issue for it and closes that issue on the first
    run that finds nothing with every lookup answered (ADR-0202). The database is the
    alarm, the vendor pages stay the authority (ADR-0200). It never runs on a PR
    (ADR-0083): a change to the floors file, the check or its workflow runs the check's
    two §6 commands locally, and a manual run on main clears the alarm right after a
    floor is raised.

## 8. Non-optimisations

Things that look like improvements and are not. Do not do them.

- Wrapping chrome in `iced::widget::lazy` (ADR-0162).
- Replacing the saved baseline with a hash. Keep the exact compare; the result is
  cached (ADR-0019).
- Removing the `repaint_nudge` or the `scroll_settle` frames (ADR-0072 and
  `docs/native-rendering.md`).
- Making `Document`'s text field public "for convenience" (ADR-0018).
- Switching `find` to a backtracking regex engine for features (ADR-0030).
  Backreferences are an opt-in follow-up (#64), never the default (ADR-0031).
- Telling the core what a key does, such as "Backspace here", instead of the lines around the
  edit, or leaving out one of the checks that compare the two texts (ADR-0299).
