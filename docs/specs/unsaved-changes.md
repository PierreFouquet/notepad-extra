# Unsaved changes

Status: accepted
Issue: #157, #31, #69, #93, #97, #126, #140

The app shows which files have unsaved edits and asks before it throws any of them away.

## Contract

### What counts as unsaved

- A tab is unsaved when its text differs from the text that was last opened or saved, or when
  another encoding was chosen for the next save.
- The comparison is exact (ADR-0019): typing something and taking it away again, by hand or with
  Undo, makes the tab saved again. This also holds for a new, empty tab.
- Only what a save has written counts as saved. What is changed while the file is still being
  written, the text or the encoding, is unsaved when the save is done.
- While unsaved edits are being written, the tab stays unsaved, even if Undo brings back the text
  that was saved before. The file is about to get the other one.
- After a save that failed, the tab is unsaved until a save or `Reload` works; see [opening and
  saving](open-and-save.md). That is also so if unsaved edits were not written because another program
  has changed the file.
- A tab whose file another program has deleted or moved is unsaved, also after `Keep in editor`, because
  its text may be in no file. That ends when the tab is saved or the file is there again (ADR-0133).
- After `Keep mine`, for a file that another program has changed, the tab is unsaved until it is saved or
  loaded again, because its text is in no file (ADR-0250).
- While the app asks whether to overwrite a file with the text of a tab, that tab is unsaved, even if
  its text is the loaded one. That lasts until the text is being written or the question is cancelled. After
  `Save As…` it lasts until a file is picked or the file picker is closed. After `Cancel` all is as it was
  before the save. During that time closing the tab, quitting and `Save all` ask as for every unsaved tab.
  `Reopen as…` asks too, if another program has changed the file since the tab has read it.
- If the `Save As…` of an `Untitled` tab fails while that question is open, the tab has no file. `Overwrite`
  then asks for a place, like `Save` on an `Untitled` tab.
- Changing the language, the zoom or any other setting does not make a tab unsaved.
- An unsaved tab has ` •` after its name, and the window title has `• ` in front of it.

### Closing a tab

- A tab without unsaved edits closes at once. If its file is just being written, it closes when that
  is done, and stays open if the save fails.
- Closing an unsaved tab asks `“name” has unsaved edits.` with the answers `Save`, `Don’t Save`
  and `Cancel`. The question is in the window (ADR-0007).
- `Save` saves the file and then closes the tab. An `Untitled` tab asks for a place first. If
  another program has changed the file, or parts of it could not be read, the app asks before it
  overwrites it; see [changes from outside](changes-from-outside.md) and [encodings](encodings.md).
- The tab stays open and unsaved if the file picker is closed without a choice, if the question about
  overwriting is cancelled, or if the save fails. A later save does not close it.
- The tab also stays open if its file is opened again before it is written; see [tabs](tabs.md).
- Several tabs can be closed with `Save` one right after the other. Each one closes when its own file
  is written, and a save that is cancelled or fails keeps only its own tab open.
- The text can still be edited while the file is being written. If the tab is unsaved when that is
  done, the app asks again instead of closing it.
- If the file is being written already, `Save` waits for that and then writes the text of the tab. The
  app does not ask in between.
- Closing the tab again before it is saved starts over: the question comes back, and the earlier
  answer no longer closes the tab.
- No answer counts until the question has been on the screen for half a second. So a double click on
  one question does not answer the next (ADR-0273). If a list, a menu or a panel is above it at
  the pointer, that time begins when that is gone. It also begins again when the window comes to the
  front, because another window can have been above the question.
- `Don’t Save` closes the tab and throws the changes away. A save that is still running goes on. If it does
  not work, its text comes back as a new tab; see [opening and saving](open-and-save.md).
- `Cancel` leaves everything as it was.
- The question is about the tab it names, even if another tab was selected in the meantime. The answer
  is for that tab too. If the app has just asked about another tab, that question stays open.
- If the tab gets another name through `Save As`, the question has the new one.
- The text can still be edited while the question is shown. When nothing is left to save, because Undo
  has taken the changes back or the file was saved, the question goes away and the tab stays open.
- If another unsaved tab is closed while the question is open, the app asks about that one first; see
  [several questions](#several-questions).

### Quitting

- Closing the window, Alt+F4 and Ctrl+Q (Cmd+Q on a Mac) all quit in the same way. If the About panel is
  open, the first two close it, and Ctrl+Q does nothing; see [About and links](about-and-links.md).
- With nothing unsaved, the app closes at once. If a file is still being written, it closes when that
  is done, and stays open if the save fails. It never cuts a save off, not even for a tab that is
  already closed (ADR-0249).
- Otherwise it asks `1 unsaved document.` or `N unsaved documents.` with the answers `Save all`,
  `Discard all` and `Cancel`. Only unsaved tabs are counted.
- The text can still be edited while the question is shown, and the number follows. When nothing is
  unsaved any more, the question goes away and the app stays open.
- This question can also be answered only after half a second, and that time begins again when other
  documents are unsaved.
- `Save all` saves every unsaved tab, asks for a place for each `Untitled` one, and closes the app
  after the last file is written.
- Files that another program has changed, or with parts that could not be read, come last. The app
  asks about them one after the other, and overwrites none without an answer.
- If two unsaved tabs have the same file, the app writes the first one and then asks before it
  overwrites that with the text of the second (ADR-0221).
- The app stays open (ADR-0042) if one of the file pickers is closed without a choice, if a question
  about overwriting is cancelled, or if one save fails. Files that were already written stay saved. For
  `Save all` that also goes for a question about overwriting that was open before.
- A tab that is closed in the meantime needs no saving any more. This holds for the one the app asks
  about, and for an `Untitled` one while its file picker is open. Quitting goes on with the next file. If
  there is none, the app closes.
- If a file is opened or dropped while the app waits for a save or an answer before it closes, the app stays
  open with that file. The same goes for `Open anyway` in the question about a large file. Saves that are
  running go on, and a question that is open stays. If `Save all` has not asked about a changed file yet, it no
  longer does. That file is not overwritten, and its tab stays unsaved.
- The text can still be edited in the meantime. If something is unsaved when the last file is written,
  the app asks again instead of closing.
- Quitting again before everything is saved starts over too, so that `Cancel` keeps the app open.
- `Discard all` closes the app without saving anything more. What was saved before is still written
  to its file first. That answer no longer counts if something is changed before that, if the user
  saves, or if a tab with unsaved edits is being closed. The app then asks again if anything is
  still unsaved (ADR-0171). If another program has changed a file that is still to be written, the app asks
  before it overwrites that, and waits for the answer. `Overwrite` counts as a save, so after that the app
  asks again about everything that is still unsaved.
- `Discard all` only counts for the documents that the question was about when the user clicked. If another
  one is unsaved by then, which can happen in a busy app, the app asks again, even if the number is the same.
- `Cancel` leaves everything as it was.

### Waiting to close

- If the app or a tab has waited 1 second for a save before it closes, a card under the tabs says so
  (ADR-0345): `Saving “notes.txt”. The app closes when it is done.`, or
  `Saving “notes.txt”. Its tab closes when it is done.` With more files, the app's card says
  `Saving “notes.txt” and 1 more file.` (or `2 more files.`).
- After 10 seconds of waiting to close, the app's card adds
  `If you quit now, your changes may be lost.` and the red button `Quit anyway`, which closes the app
  at once. It can be pressed once it has been on the screen for half a second (ADR-0273). A tab's card
  has no button.
- The app also waits for the newest settings to be written; see [preferences](preferences.md).
- There is no time limit. While the app waits for an answer, it shows the question and no card for it.

### Several questions

- A question's answers stand beside its words. If there is no room for that, they all move to a new
  row together, and long words break into lines.
- The window shows one question at a time, whatever it is about (ADR-0275). The others wait. Only for
  [large files](large-files.md) does it say how many.
- What the user has just asked for comes first: closing a tab, quitting, a save over a changed file,
  `Reopen as…`, `Reload` or opening a large file. The question that was open comes back after the answer.
- A question that comes up by itself waits until the others are answered. That is so when a file has been
  written and its tab was edited meanwhile, when `Save all` goes on with the next changed file, and when
  quitting asks once more.
- If a save finds out only right before it writes that the file has changed, its question comes first too.
- Each question is there once. If it comes up again, `Overwrite` is still about the file as it was the first
  time.
- A question that waits goes away when it has no point any more, for example because its tab was closed
  or saved.
- A tab or the app that waits for the answer to a question does not close before that. Files that wait to
  be opened do not hold up quitting.
- The message that the file of the active tab has changed is no question of this kind. It stays below the
  question; see [changes from outside](changes-from-outside.md).

### Known problems

- #465: if two tabs have the same file by different paths, which happens with hard links or after
  `Save As` onto a link to an open file, one does not know that the other is being saved. `Save all`
  can lose one of the two texts. If the two writes overlap, the file ends up with a mix of both.
- #217: on a Mac, the system may end the app on Cmd+Q before the question can be asked.
- #233: with several `Untitled` tabs, `Save all` asks for all places at once, and nothing
  says which file picker belongs to which tab.

## Out of scope

- Saving automatically, and keeping unsaved text for the next start or after a crash (#81).
- Choosing file by file, when quitting, what to save.

## Acceptance

- The answers in any width: `look::every_label_has_the_room_it_needs`,
  `look::the_answers_to_a_question_stay_in_one_row`,
  `look::a_question_about_a_name_without_spaces_keeps_its_words_and_answers_in_the_window`.
- What counts as unsaved: `app::tests::an_edit_makes_a_clean_document_unsaved`,
  `app::tests::going_back_to_the_saved_text_clears_the_dirty_marker`,
  `document::tests::undo_and_redo_apply_in_place_and_track_the_dirty_flag`,
  `tests::emptying_a_new_doc_again_clears_the_dirty_dot`,
  `tests::going_back_to_the_saved_text_clears_the_dirty_dot`,
  `app::language_and_encoding::tests::set_encoding_on_a_clean_titled_tab_converts_and_marks_it_unsaved`,
  `document::tests::mark_saved_makes_the_text_and_encoding_the_saved_ones`.
- A file that is gone: `app::outside_changes::tests::a_tab_whose_file_is_gone_is_unsaved_until_the_file_is_back`,
  `outside_changes::tests::a_deleted_file_marks_the_tab_gone_and_keeps_the_text`.
- Changes during a save: `app::saving::tests::an_edit_during_a_save_stays_unsaved_until_it_is_undone`,
  `app::saving::tests::an_encoding_chosen_during_a_save_stays_unsaved`,
  `app::saving::tests::after_a_save_an_undo_during_it_is_compared_with_the_written_text`,
  `app::saving::tests::a_reload_during_a_save_is_compared_with_the_written_text`,
  `app::saving::tests::a_tab_that_was_changed_during_its_save_is_unsaved_whatever_its_text_is`,
  `app::saving::tests::after_a_save_that_failed_no_text_counts_as_saved`,
  `app::closing::tests::closing_asks_again_about_what_was_typed_during_its_save`,
  `app::closing::tests::quitting_asks_again_about_what_was_typed_during_the_last_save`,
  `app::closing::tests::a_tab_closes_and_the_app_quits_only_while_the_files_hold_the_text`,
  `saving::tests::an_edit_during_a_write_keeps_the_dot_and_the_tab`.
- The marker: `ui_tests::typing_in_the_editor_marks_the_document_dirty`,
  `tests::title_keeps_dirty_marker_and_app_name_across_updates`.
- Closing a tab: `app::closing::tests::closing_a_dirty_tab_asks_before_discarding`,
  `questions::tests::cancelling_the_close_keeps_the_tab_and_clears_the_prompt`,
  `app::closing::tests::discarding_a_dirty_tab_closes_it`,
  `app::closing::tests::discard_targets_the_document_by_id_not_index`,
  `app::closing::tests::saving_a_titled_dirty_tab_before_close_writes_then_closes`,
  `app::closing::tests::saving_an_untitled_dirty_tab_before_close_picks_a_path_then_closes`,
  `app::closing::tests::abandoning_the_save_during_close_keeps_the_tab`,
  `app::closing::tests::saving_before_close_asks_before_overwriting_a_changed_file`,
  `app::closing::tests::closing_and_quitting_ask_before_they_save_over_unreadable_bytes`,
  `app::closing::tests::cancelling_the_overwrite_during_close_keeps_the_tab`,
  `app::closing::tests::saving_a_changed_file_elsewhere_during_close_closes_the_tab_once_it_is_written`,
  `questions::tests::cancelling_the_overwrite_question_calls_off_the_close_that_waits_for_it`,
  `questions::tests::saving_the_file_that_is_being_asked_about_does_not_call_off_its_close`,
  `app::closing::tests::closing_another_unsaved_tab_does_not_call_off_the_first_close`,
  `app::closing::tests::each_tab_closed_with_save_waits_for_its_own_file`,
  `app::closing::tests::closing_with_save_during_a_save_asks_nothing_more`,
  `questions::tests::an_answer_about_one_tab_leaves_the_question_about_another_open`,
  `questions::tests::the_question_about_a_tab_goes_away_when_nothing_is_left_to_save`,
  `questions::tests::the_question_about_closing_a_tab_has_the_name_that_the_tab_has_now`,
  `questions::tests::cancelling_the_save_picker_during_close_does_not_close_later`,
  `tests::dialogs_writes_and_the_watcher_answer_for_their_own_tab`,
  `questions::tests::a_tab_closed_with_save_goes_once_the_file_is_written`.
- Quitting: `app::closing::tests::quitting_asks_exactly_when_something_is_unsaved`,
  `app::closing::tests::quit_confirm_counts_only_the_dirty_documents`,
  `app::closing::tests::discard_all_on_quit_exits`,
  `app::closing::tests::discard_all_asks_again_about_a_document_that_the_question_had_not_counted`,
  `questions::ui_tests::discard_all_does_not_drop_what_the_question_had_not_counted`,
  `keyboard::tests::discard_all_right_after_a_letter_in_another_tab_asks_again`,
  `keyboard::tests::discard_all_right_after_a_letter_in_the_same_tab_quits`,
  `keyboard::tests::discard_all_that_waits_twice_is_about_what_the_window_said_first`,
  `keyboard::tests::a_click_right_after_ctrl_q_does_not_discard_anything`,
  `questions::tests::the_question_about_quitting_counts_again_when_a_save_ends`,
  `questions::ui_tests::the_question_about_quitting_says_how_many_documents_are_unsaved_now`,
  `app::closing::tests::save_all_on_quit_writes_every_titled_doc_then_exits`,
  `app::closing::tests::save_all_on_quit_picks_a_path_for_an_untitled_doc_then_exits`,
  `app::closing::tests::save_all_fires_only_for_dirty_docs`,
  `app::closing::tests::abandoning_a_save_during_quit_aborts_the_whole_quit`,
  `app::closing::tests::save_all_on_quit_asks_about_one_changed_file_after_the_other`,
  `app::closing::tests::save_all_on_quit_asks_before_one_tab_overwrites_what_another_has_saved`,
  `app::closing::tests::cancelling_an_overwrite_on_quit_keeps_the_app_open`,
  `app::closing::tests::quitting_leaves_out_a_waiting_file_that_was_closed_or_saved_in_the_meantime`,
  `app::closing::tests::closing_the_tab_that_quitting_waits_for_goes_on_with_the_next_file`,
  `app::closing::tests::closing_a_tab_does_not_quit_before_the_other_tabs_are_done`,
  `app::closing::tests::a_save_that_was_held_back_does_not_end_the_wait_for_another_tab`,
  `app::opening::tests::a_file_that_is_opened_while_the_app_waits_to_close_keeps_it_open`,
  `questions::tests::a_file_that_is_dropped_or_agreed_to_while_the_app_waits_to_close_keeps_it_open`,
  `questions::tests::the_overwrite_question_goes_away_with_its_tab_and_quitting_goes_on`,
  `app::closing::tests::quitting_asks_again_about_what_was_typed_while_a_question_was_open`,
  `app::closing::tests::asking_again_to_close_or_quit_starts_over`,
  `app::closing::tests::cancelling_a_question_from_before_save_all_keeps_the_app_open_too`,
  `app::closing::tests::quitting_waits_for_a_save_that_is_running`,
  `app::closing::tests::what_is_typed_after_discard_all_is_asked_about`,
  `app::closing::tests::whoever_goes_on_saving_after_discard_all_is_asked_again`,
  `app::closing::tests::answering_an_older_question_takes_discard_all_back_too`,
  `app::closing::tests::picking_a_file_with_unreadable_bytes_takes_discard_all_back_too`,
  `app::closing::tests::only_save_all_asks_about_overwriting_before_the_app_quits`,
  `app::closing::tests::save_all_waits_for_a_save_that_the_user_adds`,
  `app::saving::tests::the_save_of_another_tab_does_not_decide_for_one_that_failed`,
  `saving::tests::the_app_closes_before_it_looks_at_the_saved_file`,
  `app::closing::tests::save_all_asks_one_question_at_a_time_when_pairs_of_tabs_have_one_file`,
  `app::closing::tests::a_save_that_has_waited_and_fails_calls_save_all_off`,
  `app::closing::tests::a_save_that_fails_keeps_the_app_open_even_if_nothing_is_unsaved`,
  `app::closing::tests::after_discard_all_was_called_off_by_a_failed_save_the_app_asks_as_before`,
  `questions::tests::an_answer_to_a_question_that_is_gone_does_nothing`,
  `questions::tests::a_late_click_leaves_the_question_of_another_tab_about_the_same_file`,
  `tests::closing_the_window_does_not_end_the_app_by_itself`,
  `tests::closing_the_window_and_ctrl_q_go_through_the_check_for_unsaved_changes`,
  `keyboard::tests::closing_the_window_asks_about_what_was_typed_right_before`,
  `questions::tests::cancelling_quit_keeps_the_app_and_clears_the_prompt`,
  `questions::tests::quitting_clean_exits_without_a_prompt`, `questions::tests::discarding_all_on_quit_exits`,
  `questions::tests::saving_all_on_quit_writes_each_dirty_doc`,
  `questions::tests::cancelling_a_save_picker_during_quit_keeps_the_app`.
- While the app or a tab waits: `app::closing::tests::the_app_says_which_files_it_waits_for_before_it_quits`,
  `app::closing::tests::a_tab_says_which_file_it_waits_for_before_it_closes`,
  `app::closing::tests::quit_anyway_quits_at_once_and_only_while_the_app_waits`,
  `waiting::tests::the_app_says_after_a_while_what_it_waits_for_and_offers_to_quit_later`,
  `waiting::tests::the_card_appears_by_itself`, `waiting::tests::an_app_that_waits_for_nothing_has_no_timer`,
  `waiting::tests::a_tab_says_what_it_waits_for_and_has_no_button`,
  `waiting::tests::the_timer_of_a_wait_that_is_over_counts_for_nothing`,
  `waiting::tests::the_card_counts_the_other_files_and_keeps_directions_to_the_names`.
- Saving new tabs, with late file pickers:
  `saving::tests::pickers::no_text_is_lost_with_new_tabs_and_late_file_pickers` (random orders).
- Several questions:
  `questions::tests::what_the_user_asks_for_comes_first_and_the_open_question_comes_back`,
  `questions::tests::a_question_that_comes_up_by_itself_waits_for_the_answer_to_the_open_one`,
  `questions::tests::a_save_that_finds_a_changed_file_asks_at_once`,
  `questions::tests::a_question_that_comes_up_again_by_itself_stays_where_it_is`,
  `questions::tests::a_question_that_waits_goes_away_when_it_has_no_point_any_more`,
  `questions::tests::a_question_that_gets_its_turn_closes_an_open_menu`,
  `questions::tests::a_question_about_overwriting_hides_the_message_about_the_file_only_while_it_is_shown`,
  `questions::tests::every_question_gets_its_turn` (random orders).
- Half a second before an answer: `pause::tests::no_button_does_anything_before_the_pause_is_over`,
  `pause::tests::what_takes_the_place_of_a_question_has_a_pause_of_its_own`,
  `pause::tests::a_question_with_the_same_words_can_be_another_one`,
  `pause::tests::a_question_about_a_tab_that_gets_another_name_has_a_new_pause`,
  `pause::tests::a_message_that_is_pushed_down_has_a_new_pause`,
  `pause::tests::a_question_that_was_covered_has_a_pause_when_it_can_be_seen`,
  `pause::tests::a_question_has_a_pause_when_the_window_comes_to_the_front`,
  `pause::tests::what_leaves_the_question_as_it_is_does_not_begin_the_pause_again`,
  `pause::tests::a_click_that_waited_while_the_app_was_busy_does_nothing`,
  `pause::tests::a_button_that_is_held_down_since_before_the_question_does_nothing`,
  `pause::tests::the_button_looks_the_same_during_the_pause`,
  `pause::tests::a_button_goes_down_during_the_pause_too`.
- Many tabs: `stress::quitting_with_thousands_of_dirty_tabs_confirms_with_the_full_count`,
  `stress::save_all_quit_across_many_tabs_exits_exactly_once`.
- While the app asks about overwriting a file: `app::closing::tests::quitting_waits_for_the_answer_about_overwriting`,
  `app::closing::tests::closing_the_tab_waits_for_the_answer_about_overwriting`,
  `app::closing::tests::save_all_waits_for_the_answer_about_overwriting`,
  `app::saving::tests::the_tab_has_a_dot_while_the_app_asks_about_overwriting_its_file`,
  `app::saving::tests::after_cancel_the_loaded_text_is_saved_again`,
  `app::saving::tests::an_answer_that_writes_ends_the_wait_and_a_failed_write_is_unsaved`,
  `app::saving::tests::save_as_waits_until_a_file_is_picked_or_not`,
  `app::saving::tests::a_question_about_another_file_stays_when_a_save_is_done`,
  `app::saving::tests::a_save_of_another_file_leaves_the_question_about_overwriting`,
  `questions::tests::a_save_of_another_file_that_ends_leaves_the_question_about_overwriting`,
  `app::saving::tests::an_older_save_leaves_the_question_while_another_tab_waits_to_write_the_file`,
  `app::saving::tests::a_save_that_finds_a_changed_file_makes_the_loaded_text_unsaved`,
  `app::saving::tests::overwrite_of_another_file_that_was_held_back_leaves_the_tab_unsaved`,
  `app::saving::tests::overwrite_that_asks_again_takes_back_discard_all`,
  `app::closing::tests::save_all_writes_a_file_that_was_asked_about_if_it_needs_no_answer`,
  `app::closing::tests::discard_all_gives_up_a_text_that_waits_for_an_answer`,
  `app::closing::tests::cancelling_the_overwrite_after_save_all_keeps_the_app_open`,
  `app::closing::tests::cancelling_an_older_question_about_the_loaded_text_keeps_the_app_open`,
  `saving::tests::a_closed_file_picker_leaves_the_question_that_came_up_meanwhile`,
  `saving::tests::a_save_as_that_fails_takes_back_the_question_that_it_came_after`,
  `saving::tests::a_closed_file_picker_calls_off_closing_and_quitting_although_the_question_stays`,
  `saving::tests::a_closed_file_picker_ends_the_wait_of_its_tab_while_another_tab_is_asked_about`,
  `app::saving::tests::a_closed_file_picker_leaves_the_tab_unsaved_while_the_question_stays`,
  `app::saving::tests::reading_again_loses_nothing_while_the_file_has_what_was_read`,
  `opening::tests::a_reload_can_find_bytes_that_the_tab_could_not_have_before`,
  `outside_changes::tests::the_message_about_a_changed_file_offers_save_as_while_the_app_asks_about_overwriting`,
  `questions::tests::undo_takes_no_question_away_while_the_app_asks_about_overwriting`,
  `questions::tests::reopening_asks_while_the_app_asks_about_overwriting_the_file`,
  `questions::tests::reopening_does_not_ask_if_the_file_still_has_the_text_that_a_save_asks_about`,
  `questions::ui_tests::a_tab_does_not_close_while_the_window_asks_about_overwriting_its_file`.
- `Overwrite` after a failed `Save As…`: `app::saving::tests::overwrite_after_the_save_as_has_failed_asks_for_a_place`,
  `app::saving::tests::overwrite_after_discard_all_and_a_failed_save_as_does_not_quit_without_the_text`,
  `app::saving::tests::overwrite_after_save_all_and_a_failed_save_as_saves_and_keeps_the_app_open`,
  `app::closing::tests::no_mark_stays_behind_when_the_save_as_fails_while_the_app_asks_about_overwriting`,
  `app::closing::tests::no_text_is_lost_when_overwrite_takes_back_discard_all_after_the_save_as_has_failed`.
- A text that was kept with `Keep mine`: `app::outside_changes::tests::a_text_that_was_kept_is_unsaved`,
  `questions::tests::reopening_asks_before_it_loses_a_text_that_was_kept`.
- The buttons of the two questions, clicked in the window:
  `questions::ui_tests::save_in_the_question_about_closing_writes_the_file_and_closes_the_tab`,
  `questions::ui_tests::dont_save_in_the_question_about_closing_closes_the_tab_and_writes_nothing`,
  `questions::ui_tests::cancel_in_the_question_about_closing_keeps_the_tab_and_its_text`,
  `questions::ui_tests::save_all_in_the_question_about_quitting_writes_the_file_and_quits`,
  `questions::ui_tests::cancel_in_the_question_about_quitting_keeps_the_app_and_the_text`.
- No test: the wording of the question about closing a tab.
- First contact: `evals/unsaved-changes.md`.

## Changes

| Issue | Change | Status |
| --- | --- | --- |
| #157 | Written down as it is today | accepted |
| #207 | `Save` in the question about closing a tab, and `Save all` when quitting, ask before they overwrite a file that another program has changed. `Save all` asks about one file after the other. Every answer, `Save As…` too, is about the file that the question names (ADR-0007) | accepted |
| #163 | A save marks as saved only what it has written. What is changed while the file is being written, the text or the encoding, is unsaved when the save is done. If the tab was to close after the save, the app then asks again, as it already does when quitting | accepted |
| #234 | Several tabs can wait for their saves at once. Each one that was closed with `Save` closes when its own file is written. A save that is cancelled or fails keeps only its own tab open (ADR-0042), and an answer to the question about one tab leaves a question about another tab open (ADR-0007) | accepted |
| #209 | If two tabs have the same file, `Save all` asks before it writes the text of one over what the other has just saved (ADR-0221) | accepted |
| #353 | Only one save of a file runs at a time. A save that comes while the file is being written waits, and then only the newest text is written, or nothing if nothing has changed since. After `Save As` the tab belongs to the new file, whichever save ends last. While a save is running, a tab that was changed since it started counts as unsaved, and quitting waits for the save | accepted |
| #214 | If parts of a file could not be read, the app asks before the first save over it. This also holds for closing and quitting (ADR-0224); see [encodings](encodings.md) | accepted |
| #211 | Closing with `Save` and quitting also ask about a change that was not reported yet, because the app looks at each file right before it saves it (ADR-0271); see [changes from outside](changes-from-outside.md) | accepted |
| #448 | While the app asks about quitting, the question always says how many documents are unsaved now, and it goes away when none is. `Discard all` only counts for the documents the user was asked about. If another one has changed, the app asks again | accepted |
| #338 | The question about closing a tab goes away when nothing is left to save, for example because Undo has taken the changes back. The tab stays open | accepted |
| #313 | If a tab that quitting waits for is closed, quitting goes on with the next file instead of stopping, and closes the app if there is none. That is so for the tab the app asks about, and for an `Untitled` one while its file picker is open | accepted |
| #516 | If a file is opened while the app waits for a save or an answer before it closes, the app stays open with that file. That is so too if the file takes the place of the last tab that quitting waited for | accepted |
| #305 | The app ignores an answer that comes within about half a second after a question or message with buttons appears (ADR-0273). So a double click on `Overwrite` or `Don’t Save` no longer answers the next question too | accepted |
| #305 | The half second before an answer also begins again when the window comes to the front, because another window can have been above the question (ADR-0273). So the click that brings the window to the front does not answer it | accepted |
| #305 | The window shows one question at a time (ADR-0275). What the user has just asked for comes first. A question that comes up by itself waits until the open one is answered, and no question takes the place of another one any more | accepted |
| #575 | While the app asks whether to overwrite a file, its tab counts as unsaved. So closing the tab, quitting and `Save all` wait for the answer, also if the text is the loaded one. After `Cancel` all is as it was before the save | accepted |
| #558 | If the `Save As…` of an `Untitled` tab fails while the app asks whether to overwrite that file, `Overwrite` asks for a place, like `Save` on an `Untitled` tab. Until now it did nothing, and after `Discard all` the app then quit without the text | accepted |
| #616 | The questions of the app (closing, quitting, overwriting and loading a large file) are drawn, listed and answered in a file of their own, `crates/iced/src/questions.rs`, with their tests (ADR-0280). The app does the same as before. The tests move with the code. Three are new, because no test noticed if `Don’t Save` saved, if a late click took away the question of another tab about the same file, or if `Reopen as…` spoke of unsaved changes that are none | accepted |
| #616 | Closing a tab and quitting are handled in a file of their own in the core, `crates/core/src/app/closing.rs`, with their tests (ADR-0280). The app does the same as before. The tests move with the code. Three of the random tests that stay in `app.rs` now also run the same random steps every time, because with one case the coverage check fails for that file (ADR-0105). These runs share one helper, and a test makes sure that it fails with the steps that went wrong. Two more tests are new: one for the find bar after a tab closes or a file is read again, which only random tests noticed, and one that the app still waits for the other tabs after a save was held back | accepted |
| #405 | The app always says `unsaved edits`, also before closing a tab and before `Reopen as…`, where it said `unsaved changes`. The list of words in the design list gets it too | accepted |
| #452 | If the app or a tab has waited 1 second for a save before it closes, a card under the tabs says `Saving “notes.txt”. The app closes when it is done.`, or `Saving “notes.txt”. Its tab closes when it is done.` for a tab. With more files, the app’s card says `Saving “notes.txt” and 1 more file.` (or `2 more files.`). After 10 seconds of waiting to close, the app’s card adds `If you quit now, your changes may be lost.` and a red button `Quit anyway`, which closes the app at once. A tab’s card has no button (ADR-0345) | accepted |
| #208 | A tab whose file another program has deleted or moved counts as unsaved, also after `Keep in editor`. It shows ` •`, and closing it or quitting asks first. That ends when the tab is saved or the file is back as the app knows it (ADR-0133) | accepted |
| #256 | One function draws the questions about closing, quitting, overwriting and loading a large file, and the bar about a file that changed on disk. They look and answer as before, except that in a narrow window all five move their answers together to a new row, as the question about a large file does now. This fixes part of #244 | accepted |
| #244 | Buttons are no longer cut off in a narrow window or with a very long file name. A question’s text breaks into lines, with its answers whole below it. The find bar moves what does not fit to another row, and the status bar measures its texts to know when it needs a second one. Long names in the tabs are left to #690 | accepted |
