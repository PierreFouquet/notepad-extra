# Undo and redo

Status: accepted
Issue: #157, #30, #94, #126, #137

Every change to the text can be taken back, one step at a time, and brought back again.

## Contract

### Using it

- `Undo`, or Ctrl+Z, takes back the last step. `Redo`, or Ctrl+Shift+Z or Ctrl+Y, brings it back.
- With the cursor in a field of the find bar, the shortcuts change that field and not the text, except
  right after a replacement (see [keyboard shortcuts](keyboard-shortcuts.md#in-the-find-bar)). The
  buttons always change the text.
- With nothing to undo or redo, nothing happens.
- The caret goes to the end of the text that changed, and the view scrolls only as far as needed to
  show it (ADR-0025).
- Undoing everything and redoing everything gives exactly the same text again.
- Undo and redo update the count in the find bar. No match is selected afterwards.

### What one step is

- Letters typed one after another are one step (ADR-0024), also right before the same letters. When you
  type a word behind another word, its space comes right before the space that is already there.
- A new line ends that step. So do typing at another place, an undo, a redo and a save. Only if typing on
  would have given the same text, the step does not end: `Xa` pasted in front of a new `X` joins it.
- Each deletion is a separate step, even with the Backspace key held down.
- Typing over a selection starts a new step: the first letter, which replaces the selected text. The
  letters after it are the next step.
- A paste, a `Replace`, an `All` with every match it changed, and a text operation are one step
  each, however large they are.
- What was typed right before or right after a `Replace`, an `All` or a text operation is never part
  of its step, and two of them one after the other are two steps (ADR-0024).
- A paste without a line break counts as typing, unless it replaces selected text. It belongs to the
  same step as the typing, or another such paste, right before or after it (ADR-0024). A single
  carriage return, as in text from the classic Mac OS, is a line break too (ADR-0223).

### What is kept

- Each tab has its own steps. They stay when another tab is selected.
- The last 500 steps of a tab are kept. Older ones are dropped.
- A new edit after an undo removes the steps that could be redone.
- Saving keeps the steps, so a change can be undone after it was saved. The tab is then unsaved.
- Undoing or redoing back to the saved text makes the tab saved again.
- `Reload` and `Reopen as…` empty the steps of the tab, and closing the tab removes them.

## Out of scope

- Undoing a change of the encoding, the language or a setting.
- Bringing back a tab that was closed.
- A list of the steps, and keeping them for the next start.

## Acceptance

- Using it: `app::tests::undo_and_redo_reveal_the_edit_site`,
  `app::tests::undo_and_redo_hand_the_shell_the_exact_edit_first`,
  `app::tests::redo_with_nothing_to_redo_changes_nothing_and_reveals_nothing`,
  `app::tests::undo_all_then_redo_all_round_trips`,
  `app::find_bar::tests::undo_and_redo_clear_the_old_find_highlight`,
  `tests::undo_then_redo_resyncs_the_editor_buffer`,
  `tests::undo_then_redo_reveals_the_edit_site_not_the_top`,
  `tests::undo_with_nothing_to_undo_is_harmless`,
  `shortcuts::tests::letters_with_ctrl_or_cmd_send_their_commands`,
  `shortcuts::tests::shift_picks_the_second_command_of_a_key`.
- Steps: `history::tests::letters_typed_one_after_the_other_are_one_step`,
  `history::tests::typing_before_the_same_letters_is_one_step`,
  `history::tests::redo_of_a_moved_step_brings_back_what_was_pasted`,
  `history::tests::typing_a_word_anywhere_is_one_step`,
  `history::tests::typing_at_another_place_is_another_step`,
  `history::tests::a_replacement_is_never_moved`,
  `history::tests::a_new_line_stays_where_it_was_put`,
  `find_bar::tests::a_word_typed_in_a_field_before_the_same_letters_is_one_step`,
  `history::tests::a_newline_breaks_the_typing_run`,
  `history::tests::a_paste_with_a_line_break_joins_no_typing`,
  `history::tests::a_deletion_is_its_own_step_and_ends_the_run_of_typing`,
  `history::tests::typing_after_a_save_starts_a_new_step`,
  `history::tests::typing_after_an_undo_or_a_redo_is_a_new_step`,
  `app::find_bar::tests::replace_all_replaces_everything_in_one_undo_step`,
  `app::find_bar::tests::a_replacement_joins_neither_the_typing_around_it_nor_another_replacement`,
  `app::text_operations::tests::text_operation_is_a_single_undo_step_that_restores_exactly`,
  `stress::million_line_paste_is_a_single_undo_step`.
- What is kept: `history::tests::the_undo_stack_drops_its_oldest_steps_at_the_limit`,
  `history::tests::a_new_edit_after_undo_clears_the_redo_future`,
  `history::tests::undo_and_redo_with_nothing_to_undo_or_redo_do_nothing`,
  `app::opening::tests::a_reloaded_file_replaces_the_text_and_its_line_ending`,
  `document::tests::undo_and_redo_apply_in_place_and_track_the_dirty_flag`.
- Long documents: `stress::edit_storm_then_full_undo_walks_back_consistently`,
  `tests::undo_redo_on_a_large_document_does_not_rebuild_the_buffer`.
- No test: each tab keeps its own steps when another tab is selected.
- First contact: `evals/undo-and-redo.md`.

## Changes

| Issue | Change | Status |
| --- | --- | --- |
| #157 | Written down as it is today | accepted |
| #289 | A replacement always starts a new step, as undo and redo do | accepted |
| #415 | A paste whose lines end in a single carriage return is a step of its own, like any other paste with a line break | accepted |
| #426 | Letters typed one after another are one step also right before the same letters, as in a new word behind another word in the middle of a line | accepted |
| #421 | Two conditions for joining a step are gone, because they never decided anything. Every step stays as it was | accepted |
