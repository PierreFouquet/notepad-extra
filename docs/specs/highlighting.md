# Highlighting

Status: accepted
Issue: #157, #25, #32, #36, #97

Code and other structured text is coloured by language. The app tells the language from the file
name, and the user can choose another one.

## Contract

### Which language a file gets

- The language comes from the file name alone, except for some settings of SSH, where the folder counts
  too. What is inside the file is never looked at (ADR-0064).
- A name that is not valid UTF-8 (on Linux) counts too, with `�` where it cannot be read. For some
  names in old encodings this does not work yet (#515).
- The folder counts for some settings of SSH, and it is looked at first (ADR-0288). `config` in a folder
  called `.ssh` is `SSH Config`. Files that end in `.conf` are `SSH Config` in a folder called
  `ssh_config.d`, and `SSHD Config` in `sshd_config.d`. Upper and lower case are the same. Everywhere else,
  `.conf` is `nginx` and `config` is `Plain Text`. Every file in a folder called `config.d` that is itself
  in a folder called `.ssh` is `SSH Config`, whatever its name (ADR-0335).
- Files that end in `.key` or `.csr` are `Private Encrypted Mail (PEM) Key`, and so are keys of a security
  key that start with `id_ed25519_sk_rk_` or `id_ecdsa_sk_rk_`, but not their `.pub` files (#669).
- That also works for a file that is named on the command line without its folder, as in
  `notepad-extra config`. On Linux and macOS it does not work for a name with `../` right in front of the
  file, such as `../config`, and not if the current folder is a link to one with another name.
- For all other files, the extension is tried first, in upper or lower case: `script.PY` is Python.
- If the extension is missing or unknown, the whole file name is tried: `Dockerfile`, `Makefile`,
  `.gitignore`, `.bashrc`, `.zshrc` and `.profile` are all recognised.
- A few extensions use the language they are closest to: `.jsonc`, `.json5` and `.ndjson` as JSON,
  `.mjs`, `.cjs` and `.jsx` as JavaScript, `.mkd` as Markdown, and `.j2`, `.jinja` and `.jinja2` as
  `HTML (Twig)` (ADR-0286).
- Private keys (`id_rsa`, `id_ed25519` and the like, and those of a server, such as
  `ssh_host_rsa_key`) and files that end in `.crt`, `.cer`, `.cert` or `.asc` get the same language as
  `.pem` files.
- Everything else is `Plain Text`: `.txt`, an unknown extension, a name without an extension such as
  `README`, and `bashrc` without its dot.
- A new tab is `Plain Text` until it is saved as a file whose language the app knows.
- Save As tells the language again from the new name and folder, unless the user chose one.

### Choosing a language

- The `Language:` dropdown shows the language of the active tab. Until the user chooses one,
  `(detected)` stands behind it, as in `Rust (detected)`, or `Plain Text (detected)` in a new tab. A
  language that the user chose has nothing behind it. Choosing the language that is detected turns it
  into a chosen one.
- The dropdown is wider while a long name with `(detected)` is shown, such as
  `Bourne Again Shell (bash) (detected)`.
- The list holds the names alone, and the current language is marked in it.
- Its first two entries are `Auto-detect` and `Plain Text`. The languages follow in groups: Popular,
  Web · Markup, Scripting, Systems · Compiled, Data · Config, Other.
- Popular holds Rust, Python, JavaScript, TypeScript, Java, C#, Go, C, C++, HTML, CSS, JSON and
  Markdown.
- Every language is in exactly one group, and each group is in alphabetical order. There are over
  200 of them (ADR-0063, ADR-0285). `SSH Common` and `SSH Crypto` are not in the list, because no file
  is written in them.
- The names of the groups are rows in the list too, such as `──  Popular  ──`. Choosing one does
  nothing.
- A chosen language is used in that tab only, whatever the file is called (ADR-0065).
- It stays through editing, saving, Save As, reloading, and switching tabs. It is gone when the tab
  is closed.
- `Auto-detect` drops the choice, and the app tells the language itself again.
- `Plain Text` turns the colours off for that tab, and the marks of [brackets](editor-view.md#brackets).
- Choosing a language changes neither the text nor the unsaved mark.
- Opening a file into the one untouched `Untitled` tab replaces that tab, and a language chosen
  there goes with it (ADR-0132).

### Colours

- Colours change as the user types. If an edit changes the meaning of what follows, such as the
  start of a long comment, the lines after it change colour as well.
- Every tab is coloured from its own first line, whatever the other tabs hold (ADR-0301).
- After a jump over many lines that were not shown yet, the lines on screen have colours at once. They can
  be wrong at first, for example inside a long comment that began further up. The app reads the text in
  between while the user goes on working, and then puts them right (ADR-0300).
- Only the colour differs between words. Nothing is drawn bold or italic.
- `Plain Text` has one colour.
- The light and the dark theme each have their own set of colours. Changing the theme changes them
  at once.
- Text that is not valid in its language is still shown and coloured as far as it goes. It is never
  an error.
- A line of more than 1 KB shows its text at once. If its colours take longer than a moment, they follow, and
  the app reacts to keys all the time (ADR-0310). That can also happen when such a line comes back into view after
  some pages (ADR-0318). With 2 KB of TypeScript in every line, all colours of a page are there after up to
  2 s in a window of 1280 × 800, and up to 3 s at 1920 × 1080. In a very large window, where painting takes long, the
  colours come in fewer steps (ADR-0317).
- While the user types in such a line, it keeps its old colours for up to about a second, until the new ones are
  there. A new letter has the colour of the one before it. So the line and those after it can have wrong colours
  for that time (ADR-0311).
- A line of more than 16 KB has no colours (ADR-0304).
- No line keeps the app busy for ever. In a few odd ones, such as `mail: me@-` in Scala, the rules of the language get
  no further at one place. Everything behind it in that line has one colour, and the next line goes on from there
  (ADR-0319). So the lines behind it can have other colours than without it.

### Known problems

- #515: on Linux, some Japanese and Chinese names that are not UTF-8 are cut off in the middle of a
  letter, and the file gets no language.
- #728: a small file that was made for it can need over 1 GB of memory and several seconds for its
  colours, for example one in D with very many `[` that are never closed. In some of these files, the
  window also stands still for seconds after each key, and some make the app crash. At least 33
  languages have this problem, such as JavaScript and TOML.
- #731: if every line on the screen repeats one sign almost 1,000 times, the window can stand still for
  up to 30 s, for example with blanks in SystemVerilog.

## Out of scope

- Telling the language from the content, such as a `#!` line (ADR-0064).
- Adding your own language or colour scheme (ADR-0066).
- Remembering a chosen language after the tab is closed.
- Folding, completion, error checking and other features that need to understand the code.

## Acceptance

- Telling the language, in the syntax crate: `tests::detects_common_languages_by_extension`,
  `tests::detects_modern_languages_the_default_set_lacks`,
  `tests::extension_aliases_fill_gaps_in_the_bundled_set`,
  `tests::every_alias_target_exists_in_the_set`, `tests::detects_well_known_files_by_full_name`,
  `tests::shell_dotfiles_detect_as_a_shell_not_plain_text`,
  `tests::some_files_get_their_language_from_their_folder`,
  `tests::dotless_shell_config_names_are_intentionally_plain_text`,
  `tests::unknown_and_extensionless_paths_are_plain_text`,
  `tests::detect_never_panics_and_returns_known`, `the_files_get_the_languages_from_our_folder`,
  `our_languages_take_no_names_from_the_others`.
- The app looks at the folder too: `app::saving::tests::opening_and_saving_look_at_the_folder_for_the_language`,
  and for a file on the command line `opening::tests::boot_opens_a_file_that_is_named_twice_once`.
- A name that is not UTF-8: `app::tests::a_file_whose_name_is_not_utf_8_gets_its_language`.
- The list: `tests::bundled_syntaxes_load`, `tests::catalog_covers_every_syntax_exactly_once`,
  `tests::only_the_placeholder_and_two_ssh_helpers_are_not_in_the_list`,
  `every_package_describes_the_app_in_the_same_words` (that there are over 200),
  `tests::popular_group_leads_and_contains_rust`,
  `tests::group_languages_are_sorted_case_insensitively`,
  `controls_bar::tests::language_options_lead_with_auto_and_plain_text_and_include_headers`,
  `controls_bar::tests::selecting_a_group_header_does_nothing`.
- Detected or chosen: `controls_bar::tests::the_picker_says_whether_the_language_was_detected_or_chosen`,
  `controls_bar::tests::each_tab_says_for_itself_whether_its_language_was_chosen`,
  `controls_bar::tests::a_detected_language_is_still_marked_in_the_list`,
  `controls_bar::ui_tests::a_click_on_the_detected_language_chooses_it`,
  `controls_bar::ui_tests::the_picker_holds_a_long_name_with_detected_behind_it`.
- The set that is put together from `two-face` and our own files:
  `every_other_language_is_the_one_of_two_face`,
  `every_reference_between_the_languages_leads_somewhere`, `no_two_languages_have_the_same_name`,
  `every_line_has_the_colours_it_has_with_a_line_end`,
  `each_of_our_languages_has_its_colours`, `a_private_key_has_its_colours`,
  `a_file_path_has_a_colour_in_both_themes`, `a_very_long_line_of_jump_hosts_is_quick`,
  `a_long_key_is_quick`, `a_command_behind_many_blanks_has_its_colour`,
  `many_blanks_behind_the_name_of_a_command_are_quick`,
  `the_bash_rules_find_the_same_as_those_of_two_face`,
  `the_numbered_parts_of_a_pattern_have_their_colours`,
  `a_line_that_is_not_finished_changes_no_colours_after_it`.
- No line keeps the app busy for ever: `syntect_comes_to_an_end_in_every_line`,
  `rules_may_take_33_steps_at_one_place`, `rules_may_leave_any_number_of_levels_at_one_place`,
  `the_next_line_goes_on_from_such_a_place`.
- A choice by hand: `app::language_and_encoding::tests::set_language_overrides_detection_without_losing_it`,
  `app::language_and_encoding::tests::set_language_none_reverts_to_auto_detect`,
  `app::language_and_encoding::tests::plain_text_override_disables_highlighting`,
  `app::language_and_encoding::tests::language_override_is_per_tab_and_restored_on_switch`,
  `app::language_and_encoding::tests::the_language_and_the_encoding_leave_each_other_alone`,
  `app::language_and_encoding::tests::manual_override_survives_edits_and_save_as`,
  `app::opening::tests::a_reloaded_file_replaces_the_text_and_its_line_ending`,
  `app::language_and_encoding::tests::unknown_language_leaves_the_current_choice_untouched`,
  `app::saving::tests::file_saved_clears_dirty_and_updates_language`,
  `controls_bar::tests::set_language_message_pins_then_reverts_and_status_follows`,
  `controls_bar::tests::plain_text_selection_disables_highlighting_label`.
- Colours: `highlight::tests::rust_keyword_is_coloured_distinctly`,
  `highlight::tests::toml_highlights_with_multiple_colours`,
  `highlight::tests::plain_text_is_single_coloured`,
  `highlight::tests::unknown_syntax_falls_back_to_plain_text`,
  `highlight::tests::theme_mode_changes_the_palette`,
  `highlight::tests::resuming_after_an_edit_matches_a_fresh_run_of_the_edited_buffer`,
  `highlight::tests::resuming_from_a_checkpoint_reproduces_a_fresh_run_for_every_line`,
  `highlight::tests::malformed_input_does_not_panic`,
  `highlight::tests::huge_input_highlights_without_panic`,
  `highlight::tests::a_very_long_line_has_no_colours`,
  `highlight::tests::deep_nesting_is_paid_for_once`.
- A key: `highlight::tests::a_key_reads_one_line_again`,
  `highlight::tests::a_tall_view_comes_to_rest`,
  `highlight::tests::a_known_line_is_not_dropped_before_its_turn`,
  `highlight::in_the_window::two_edits_before_a_frame_are_both_coloured`.
- A new theme: `highlight::tests::a_new_theme_starts_at_the_view`.
- After a jump: `highlight::tests::a_jump_colours_what_is_on_screen_and_then_reads_on`,
  `highlight::tests::an_edit_above_a_guess_starts_it_again`,
  `highlight::tests::random_steps_end_in_the_colours_of_a_new_highlighter`,
  `highlight::in_the_window::a_jump_shows_a_guess_and_paints_again_only_when_it_is_right`.
- Long lines: `highlight::in_the_window::a_long_line_is_on_screen_before_its_colours`,
  `highlight::tests::many_long_lines_are_painted_a_few_times`,
  `highlight::tests::the_window_does_not_wait_for_long_lines`,
  `highlight::tests::a_long_line_gets_its_colours_later`,
  `highlight::tests::an_edited_long_line_keeps_its_colours_until_the_new_ones_are_there`,
  `highlight::tests::a_long_line_takes_the_colours_of_the_line_that_is_most_like_it`,
  `highlight::tests::old_colours_move_with_their_letters`,
  `highlight::tests::a_long_line_has_the_colours_of_the_theme`,
  `highlight::tests::a_panic_of_the_parser_in_a_long_line_costs_only_its_colours`.
- Two tabs: `highlight::in_the_window::two_tabs_of_one_language_do_not_share_their_colours`,
  `highlight::in_the_window::a_tab_goes_on_reading_where_it_was`.
- A file that takes the place of the untouched `Untitled` tab:
  `app::language_and_encoding::tests::a_language_chosen_in_the_untouched_tab_is_dropped_when_a_file_takes_its_place`.
- No test: words are never bold or italic.
- No test: the system has no thread for the long lines. The window then works out their colours itself.
- First contact: `evals/highlighting.md`.

## Changes

| Issue | Change | Status |
| --- | --- | --- |
| #157 | Written down as it is today | accepted |
| #199 | A file whose name is not valid UTF-8 gets its language | accepted |
| #251 | The `Language:` dropdown says `Rust (detected)` if the app worked the language out, and `Rust` if the user chose it; `Plain Text` the same way. The list keeps its names, and choosing the detected language turns it into a chosen one | accepted |
| #659 | Files that end in `.j2`, `.jinja` or `.jinja2` open as `HTML (Twig)`, and `Jinja2` and `HTML (Jinja2)` are gone. Racket and the SSH files get the newer versions of their languages. `.rktl` and `.rktd` open as Racket, `.pub` as `Public Key`, and `.pem` as `Private Encrypted Mail (PEM) Key`, which replaces `Private Key`. `SSH Common` and `SSH Crypto` are no longer in the list, because no file is written in them. All other languages stay in it (ADR-0285, ADR-0286) | accepted |
| #661 | `config` in a folder called `.ssh` opens as `SSH Config`. So do `.conf` files in a folder called `ssh_config.d`, and those in `sshd_config.d` open as `SSHD Config` instead of `nginx`. This also works for a file that is named on the command line without its folder. Private keys (`id_rsa`, `id_dsa`, `id_ecdsa`, `id_ed25519` and the like, `ssh_host_rsa_key` and the like) and files that end in `.crt`, `.cer`, `.cert` or `.asc` open as `Private Encrypted Mail (PEM) Key`, as `.pem` files do. All other names keep their language (ADR-0288) | accepted |
| #144 | Each tab has its own colours. An open comment in one tab no longer colours the text of another one in the same language, and a long file keeps its colours after a change of tab (ADR-0301) | accepted |
| #138 | A new theme colours only the lines on screen again, and no longer the whole text above them (ADR-0300) | accepted |
| #138 | A jump far down, such as Ctrl+End in a long file, no longer waits until all lines in between are coloured. The lines on screen get their colours at once. If those depend on something further up, such as an open comment, they can be wrong at first, and the app puts them right as soon as it has read the text in between (ADR-0300) | accepted |
| #663 | A line of Bash with many spaces in a row gets its colours quickly, and a command behind more than about 1,000 of them gets the right ones too (ADR-0303) | accepted |
| #699 | A line of more than 16 KB has no colours, so that typing in it does not wait for them (ADR-0304) | accepted |
| #710 | The window no longer waits for the colours of a line of more than 1 KB, as in minified code or a log. The text is there at once, and the colours follow (ADR-0310) | accepted |
| #710 | While the user types in a line of more than 1 KB, it keeps its old colours until the new ones are there, and no longer turns black with each key (ADR-0311) | accepted |
| #710 | In a very large window full of lines of more than 1 KB, the colours are there up to four times sooner, because the window is painted less often until then (ADR-0317) | accepted |
| #700 | After a key, only the lines whose colours can have changed are read again, and no longer all from there to the end of the view | accepted |
| #144 | If a text changes twice before the window is drawn again, the colours follow both changes | accepted |
| #716 | No text freezes the app for good any more while it gets its colours. Until now, an empty line in a `.help` file did, as in `/usr/share/X11/xman.help`, and so did a few short lines of Fish or Scala. If the rules of a language get no further at one place, everything behind it in that line has one colour, and the next line goes on from there, so the lines behind it can have other colours than without it (ADR-0319) | accepted |
| #663 | The known costs in `AGENTS.md` also name other lines that are slow to colour, such as 1,000 backticks in Typst, or 16 KB of `*` in VimL, each with its time | accepted |
| #669 | Files that end in `.key` or `.csr` open as `Private Encrypted Mail (PEM) Key`, as `.pem` files do. Names that start with `id_ed25519_sk_rk_` or `id_ecdsa_sk_rk_`, such as `id_ed25519_sk_rk_work`, open as that language too. Names that end in `.pub` keep their language. Every file in a folder called `config.d` that is itself in a folder called `.ssh` opens as `SSH Config`, also one with no extension, such as `work`. That folder above `config.d` counts for this one rule (ADR-0335). All other names keep their language (ADR-0288) | accepted |
