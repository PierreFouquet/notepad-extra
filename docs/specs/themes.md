# Themes

Status: accepted
Issue: #157, #36, #70

The app has a light and a dark look, and one button to change between them.

## Contract

- There are two themes, light and dark. The app starts in the light one (ADR-0060).
- One button in the toolbar changes the theme. It names the one it changes to: `☾ Dark` in the light
  theme, `☀ Light` in the dark one.
- The change applies at once to the whole window: toolbar, tabs, editor, find bar, questions, status
  bar and About.
- The colours of highlighted code change with it. Each theme has its own set, made for its
  background. All text can be read in both.
- It changes nothing in a document: not the text, the unsaved mark, the caret or what Undo does.
- The theme is remembered and used at the next start.
- A preferences file from before there were themes starts in the light one.

### Known problems

- #237: selected text, and so the match of a search, is hard to read.

## Out of scope

- Following the light or dark setting of the system (#87).
- Your own themes or colours.
- A high-contrast theme (#82).
- A theme for one tab or one language.
- A keyboard shortcut for the theme.
- The title bar and the file dialogs. The system draws those; the app only tells it whether the
  window is light or dark.

## Acceptance

- Changing and remembering: `app::tests::theme_defaults_to_light`,
  `app::tests::toggle_theme_flips_and_persists`, `app::tests::apply_preferences_restores_theme`,
  `app::tests::toggling_theme_leaves_documents_untouched`,
  `prefs::tests::theme_serialises_to_a_stable_wire_form`,
  `prefs::tests::missing_fields_fall_back_per_field`,
  `tests::theme_toggle_flips_core_and_maps_to_iced_theme`.
- Code colours: `tests::theme_mode_defaults_to_light`,
  `tests::paired_highlight_themes_load_and_differ`, `tests::paired_themes_have_readable_contrast`,
  `highlight::tests::theme_mode_changes_the_palette`.
- No test: the wording of the button.
- Text that can be read: `theme::tests::the_text_of_every_style_stands_out_from_its_background`, for
  the editor with its line numbers, buttons, fields, dropdowns, cards, pills and the status bar.
- No test: every part of the window follows the theme.
- No test: the names of tabs, the labels in the controls bar and the message for dropped files can be
  read.
- First contact: `evals/themes.md`.

## Changes

| Issue | Change | Status |
| --- | --- | --- |
| #157 | Written down as it is today | accepted |
| #238 | The text on red and on blue buttons has a contrast of at least 4.5 to 1, in both themes and in every state | accepted |
| #239 | The line numbers have a contrast of at least 4.5 to 1, in both themes | accepted |
| #237 | Selected text has a background of its own, pale blue in the light theme and dark blue in the dark one, and a contrast of at least 4.5 to 1 with it, in the editor and in text fields | accepted |
