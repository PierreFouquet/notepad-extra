# Zoom and fonts

Status: accepted
Issue: #157, #35, #61, #97, #261

The user sets how large the text in the editor is, and which fonts the editor and the rest of the
window use.

## Contract

### Zoom

- The toolbar shows `A−`, the current size such as `14 pt`, and `A+`. `A−` makes the text one step
  smaller, `A+` one step larger, and the size in the middle goes back to 14.
- The three look like one group. A thin outline with round corners goes around them, also while one of
  them is pointed at or pressed.
- Ctrl+`=` or Ctrl+`+`, Ctrl+`-` and Ctrl+`0` do the same (Cmd on a Mac), wherever the cursor is.
- Ctrl (Cmd on a Mac) and the mouse wheel do the same as `A+` and `A−`, one step for each notch,
  everywhere in the window, also over a closed dropdown. On a touchpad, small moves add up to one step.
  While a dropdown, a menu, the list of tabs or the About panel is open, the size does not change, and
  the list still scrolls.
- The size runs from 6 to 96 in steps of 1 (ADR-0058). At either end, going further does nothing.
- The size is the same in every tab. It changes the text in the editor and the line numbers, not the
  toolbar, the tabs or the status bar.
- Zooming changes neither the text nor the unsaved mark, and cannot be undone with Undo.
- The size is remembered.

### Fonts

- `Editor font:` sets the font of the text and its line numbers. `UI font:` sets the font of
  everything else in the window. Each is independent of the other.
- Both are `DejaVu Sans Mono` at first. It comes with the app and is always in the list (ADR-0061).
- The rest of the list is the fonts installed on the system, each one once, sorted by name. Names
  that start with a small letter come last.
- Every installed font is offered, even those whose letters differ in width.
- `Iced-Icons` is not in the lists. It has no letters and comes with iced, which draws a few symbols
  in it. If the saved settings name it, `DejaVu Sans Mono` is used instead.
- A choice applies at once, to every tab, and is remembered.
- A font installed while the app runs appears after the next start.
- If a remembered font is no longer installed, its name stays in the dropdown and the text is shown
  in another font. Once it is installed again, it is used from the next start on.
- Chinese characters that the chosen font lacks are taken from the font for the language of the system:
  Japanese, Korean, Traditional Chinese for Taiwan (also `zh-Hant`) or Hong Kong, and else Simplified Chinese.

### Known problems

- #245: the size says `pt`, but the number is used as pixels, so 14 is smaller than 14 pt in
  a word processor.
- #367: on a few keyboards, Ctrl+`=` and Ctrl+`-` only work on the number pad, see
  [Keyboard shortcuts](keyboard-shortcuts.md#known-problems).

## Out of scope

- A size for one tab only, or for the toolbar, tabs and status bar.
- Choosing bold, italic, line spacing, or ligatures.
- Loading a font from a file that is not installed.

## Acceptance

- Zoom: `app::settings::tests::fresh_state_opens_at_the_default_font_size`,
  `app::settings::tests::zoom_in_and_out_step_by_a_point_and_persist`,
  `app::settings::tests::zoom_reset_returns_to_the_default_from_either_side`,
  `app::settings::tests::zoom_out_clamps_at_the_minimum_never_zero_or_negative`,
  `app::settings::tests::zoom_in_clamps_at_the_maximum_and_cannot_overflow`,
  `app::settings::tests::zoom_stays_in_range_and_reset_is_exact`,
  `toolbar::tests::zoom_messages_change_the_core_font_size_without_touching_the_buffer`,
  `shortcuts::tests::both_characters_of_each_zoom_key_work`.
- The wheel: `keyboard::tests::ctrl_and_the_wheel_change_the_text_size`,
  `keyboard::tests::small_moves_on_a_touchpad_add_up_to_one_step`,
  `keyboard::tests::the_wheel_leaves_the_text_size_alone_while_something_is_open`,
  `ui_tests::ctrl_and_the_wheel_only_change_the_text_size`.
- No test: how far a real wheel or touchpad has to move for one step.
- The outline: `toolbar::ui_tests::the_zoom_buttons_leave_their_outline_visible`.
- No test: the outline looks whole on screen and the buttons in it touch each other, also while one is
  pointed at or pressed.
- Choosing fonts: `app::settings::tests::default_fonts_are_the_bundled_defaults`,
  `app::settings::tests::set_editor_and_ui_fonts_change_independently_and_persist`,
  `controls_bar::tests::font_pickers_change_the_core_fonts_independently`,
  `app::settings::tests::unknown_font_name_is_kept_verbatim_for_the_shell_to_resolve`,
  `app::settings::tests::empty_or_whitespace_font_name_falls_back_to_default`,
  `app::settings::tests::font_name_is_trimmed`.
- The bundled font and the list: `fonts::tests::all_bundled_faces_are_real_fonts`,
  `fonts::tests::available_families_always_contains_the_bundled_family`,
  `fonts::tests::resolve_maps_a_name_to_that_family`,
  `fonts::tests::resolve_trims_and_defaults_empty_to_the_bundled_family`.
- `Iced-Icons`: `fonts::tests::the_font_for_iceds_symbols_is_not_offered`,
  `prefs_file::tests::saved_settings_with_the_font_for_iceds_symbols_get_the_built_in_one`.
- Remembering: `tests::preferences_persist_across_a_simulated_restart`.
- The whole window in the chosen font: `ui_tests::every_text_of_the_window_is_in_the_picked_font`,
  `chrome::tests::every_control_is_laid_out_in_the_chosen_font`,
  `chrome::tests::only_this_file_makes_a_control_that_needs_the_font`,
  `chrome::tests::a_control_that_is_made_by_hand_is_noticed`.
- No test: which font is shown when the remembered one is missing.
- The font for Chinese characters:
  `text_editor::tests::the_font_for_chinese_characters_follows_the_language_of_the_system`.
- Not tried: what it looks like on a Japanese or Korean system.
- No test: `UI font:` leaves the editor alone on screen, and the size leaves the toolbar alone.
- First contact: `evals/zoom-and-fonts.md`.

## Changes

| Issue | Change | Status |
| --- | --- | --- |
| #157 | Written down as it is today | accepted |
| #253 | `A−`, the size and `A+` look like one group: a thin outline with round corners goes around all three | accepted |
| #280 | `Iced-Icons`, a font without letters that comes with iced, is not in the lists. If the saved settings name it, the built-in font is used instead | accepted |
| #261 | The controls that several parts of the window use are made in one shared file, which gives each one the font of `UI font:`. The app looks and behaves as before | accepted |
| #706 | On a system set to Japanese or Korean, Chinese characters that the chosen font lacks are taken from the Japanese or Korean font, and no longer from the one for Simplified Chinese. A system set to Traditional Chinese with the script named, as in `zh-Hant-TW`, gets the font for Taiwan. This holds on Linux, Windows and macOS | accepted |
| #333 | Ctrl (Cmd on a Mac) and the mouse wheel make the text larger or smaller in the same steps as `A+` and `A−`, everywhere in the window, also over a closed dropdown. On a touchpad, small moves add up to one step. An open list or menu goes on scrolling, and while the About panel is open the text size does not change | accepted |
