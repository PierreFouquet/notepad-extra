# Themes

Status: accepted
Issue: #157, #36, #70, #260, #255, #87

The app has a light and a dark look. The user chooses one, or the app takes the one of the computer.

## Contract

- There are two looks, light and dark. The user can choose `Light`, `Dark` or `System`. Without a
  choice it is `System` (ADR-0349).
- With `System` the app is light or dark as the computer is set, and changes while it runs when that
  changes. If the computer says nothing, the app is light. On Linux the desktop portal says it
  (ADR-0348).
- One button in the toolbar changes the theme. It names the one it changes to: `☾ Dark` in the light
  theme, `☀ Light` in the dark one.
- The change applies at once to the whole window: toolbar, tabs, editor, find bar, questions, status
  bar and About.
- The colours of highlighted code change with it. Each theme has its own set, made for its
  background. All text can be read in both.
- Selected text, and so the match of a search, has a blue background: a pale one in the light theme, a
  dark one in the dark theme. It is easy to see, and the text on it is easy to read.
- It changes nothing in a document: not the text, the unsaved mark, the caret or what Undo does.
- The theme is remembered and used at the next start.
- A preferences file that says light or dark stays so. One without a theme, or with one the app does
  not know, starts with `System`.

## Out of scope

- Your own themes or colours.
- A high-contrast theme (#82).
- A theme for one tab or one language.
- A keyboard shortcut for the theme.
- The title bar and the file dialogs. The system draws those; the app only tells it whether the
  window is light or dark.

## Acceptance

- Changing and remembering: `app::settings::tests::theme_defaults_to_the_system`,
  `app::settings::tests::choosing_a_theme_persists`, `app::settings::tests::apply_preferences_restores_theme`,
  `app::settings::tests::toggling_theme_leaves_documents_untouched`,
  `prefs::tests::theme_serialises_to_a_stable_wire_form`,
  `prefs::tests::a_file_without_a_known_theme_follows_the_system`,
  `prefs::tests::missing_fields_fall_back_per_field`,
  `tests::theme_toggle_flips_core_and_maps_to_iced_theme`.
- Following the system: `prefs::tests::only_a_system_theme_follows_the_system`,
  `tests::the_system_theme_is_followed_only_if_it_is_chosen`.
- No test: that the system is asked at the start and reports a change, on Linux (the portal), Windows
  and a Mac.
- Code colours: `tests::theme_mode_defaults_to_light`,
  `tests::paired_highlight_themes_load_and_differ`, `tests::paired_themes_have_readable_contrast`,
  `highlight::tests::theme_mode_changes_the_palette`.
- Faint code colours made stronger:
  `tests::every_stronger_colour_takes_the_place_of_one_in_the_theme`,
  `highlight::tests::only_blanks_have_the_faint_colour_of_a_markdown_line`.
- No test: the wording of the button.
- Text that can be read: `theme::tests::the_text_of_every_style_stands_out_from_its_background`, for
  the editor with its line numbers, buttons, tabs, fields, dropdowns, cards, pills, the labels in the
  controls bar, the status bar and the message for dropped files, and for selected text in the editor and
  in fields. For selected code, and for the selection itself in the editor:
  `theme::tests::a_selection_can_be_seen_and_code_on_it_can_be_read`.
- Styles in one place: `theme::tests::every_style_is_written_in_this_file`,
  `theme::tests::a_style_that_is_written_elsewhere_is_noticed`. The first leaves out
  `text_editor.rs`, which is iced's file. The band on the caret's line, the boxes behind brackets, the
  line beside the line numbers and the scroll bars get their shades there, from the colours of the theme.
- The corners of the `×` and of the message for dropped files:
  `theme::tests::the_cross_of_a_tab_has_the_corners_of_controls_and_the_drop_message_those_of_cards`.
- No test: every part of the window follows the theme, and the controls from `chrome.rs` have its colours
  (ADR-0108).
- No test: a selection in a text field is easy to see.
- First contact: `evals/themes.md`.

## Changes

| Issue | Change | Status |
| --- | --- | --- |
| #157 | Written down as it is today | accepted |
| #238 | The text on red and on blue buttons has a contrast of at least 4.5 to 1, in both themes and in every state | accepted |
| #239 | The line numbers have a contrast of at least 4.5 to 1, in both themes | accepted |
| #237 | Selected text has a background of its own, pale blue in the light theme and dark blue in the dark one. Plain text has a contrast of at least 4.5 to 1 with it, in the editor and in text fields. Highlighted code keeps its own colours, and some of them have less | accepted |
| #260 | One part of the issue: which colours each theme has, and the `iced::Theme` made of them, are in `crates/iced/src/theme.rs`, not in `main.rs`. No colour changes. The other parts of the issue are changes of their own | accepted |
| #362 | Six faint colours of highlighted code are a little stronger, so that all of it has a contrast of at least 3 to 1 while it is selected, in both themes | accepted |
| #255 | Every style of the app is in `crates/iced/src/theme.rs`, also those of the message for dropped files and of the window's background. The `×` of a tab gets the corners of controls and that message those of cards, as `docs/design/app.md` says. Nothing else looks different. The shades that the editor widget mixes from the colours of the theme stay in `text_editor.rs`, because that is iced's file | accepted |
| #87 | A third theme, `System`, follows the light or dark setting of the computer, also while the app runs. New users start with it, and so does a preferences file that names no theme. A remembered light or dark stays. If the computer says nothing, the app is light. On Linux the app asks the desktop portal, which adds crates to the build (ADR-0348, ADR-0349) | accepted |
| #472 | In place of the button `☾ Dark` or `☀ Light`, the toolbar has a switch with three places: a sun, a screen and a moon, for `Light`, `System` and `Dark`. A filled round knob lies behind the place that is on. A click on a place moves the knob there and changes the theme at once. While the pointer rests on a place, its name shows (ADR-0350) | accepted |
