# About and links

Status: accepted
Issue: #157, #4, #40, #204

A small panel says which version of the app this is and under which licence, shows the licences of
the libraries in the app, and leads to the project's pages.

## Contract

### The panel

- `About` in the toolbar opens it in the middle of the window. The rest of the window is dimmed.
- It shows `Notepad Extra` with the version, such as `Notepad Extra 0.6.1`, and the licence,
  `GPL-3.0-or-later`.
- The version is that of the installed release.
- Its buttons are `Homepage`, `License`, `Third-party licenses`, `Report an issue` and `Close`. In a
  narrow window they go on to the next row.
- `Close`, Escape, or a click outside the panel closes it. A click on its text or its empty space
  does nothing.
- While it is open, clicks, typing and shortcuts do not reach the rest of the window. So Ctrl+Q does
  nothing either.
- Nothing behind it reacts to the pointer either: no button lights up, and the wheel does not scroll
  the text.
- Closing the window closes the panel too, so that the question about unsaved changes is in front
  ([Unsaved changes](unsaved-changes.md#quitting)). A question that comes by itself, such as the one
  about a file that another program has changed, waits behind the panel.
- If the find bar is open as well, the first Escape closes the panel and the second one the find
  bar.
- Opening and closing it changes nothing in the documents or in the preferences.

### The licences of the libraries

- `Third-party licenses` closes the panel and opens the licence texts of the libraries in the app, in
  a tab named `THIRD-PARTY-LICENSES.txt` (ADR-0277). The text is that of the file of the same name in
  the packages (ADR-0276), and it is built into the program, so no file and no network is needed. The
  GPL, which the app itself is under, is near its end (ADR-0286).
- The tab is like that of a file that has just been opened: it has no unsaved changes, and it takes
  the place of an untouched `Untitled` tab. It has no file, so `Save` asks where to.
- If the tab is there already, the button goes to it, with whatever has been typed into it. Once it
  has been saved, it is a file like any other, and the button opens a new tab.
- Like opening a file, it calls off a quit that is waiting for a save, and the closing of its own tab
  that is waiting for one.

### The links

- `Homepage` leads to the project on GitHub, `License` to the text of the licence there, and
  `Report an issue` to its list of issues.
- They open in the user's own browser (ADR-0009). The panel stays open.
- The app itself does not go online for this, or for anything else (ADR-0001).
- Only `https` addresses are ever handed to the browser. Anything else is ignored.
- If no browser can be started, nothing happens, and the app goes on working.

## Out of scope

- Looking for a newer version.
- Naming the authors.
- Opening links that are in a document.

## Acceptance

- The panel: `app::about::tests::about_panel_opens_and_closes_without_side_effects`,
  `app::about::tests::about_panel_does_not_disturb_the_buffer`, `about::tests::about_button_toggles_the_panel`,
  `about::ui_tests::clicking_about_opens_the_centred_modal`,
  `tests::escape_closes_about_then_find_then_does_nothing`,
  `about::ui_tests::a_click_on_the_about_panel_leaves_it_open`.
- Typing while it is open: `keyboard::tests::typing_does_not_reach_a_field_behind_the_about_panel`,
  `keyboard::tests::typing_goes_into_the_text_once_the_about_panel_is_closed`.
- Shortcuts while it is open: `keyboard::tests::no_shortcut_does_anything_behind_the_about_panel`,
  `keyboard::tests::keys_right_after_the_escape_that_closes_the_about_panel_are_not_lost`.
- The licences of the libraries:
  `about::ui_tests::the_button_in_the_about_panel_shows_the_licences_in_a_tab`,
  `about::ui_tests::the_about_panel_unpacks_the_licences_only_on_the_click`,
  `app::opening::tests::the_licences_open_in_an_unchanged_tab_and_close_the_about_panel`,
  `app::opening::tests::the_licences_keep_crlf_apart_from_the_text`,
  `app::opening::tests::the_licences_that_are_open_are_shown_again_and_not_opened_twice`,
  `app::opening::tests::licences_saved_as_a_file_are_a_file_like_any_other`,
  `app::opening::tests::asking_for_the_licences_calls_off_quitting_and_closing_their_tab`,
  `licences::tests::the_text_in_the_program_is_the_packaged_file`,
  `licences::tests::the_licences_are_built_in_compressed`.
- The buttons in a narrow window: `about::ui_tests::the_buttons_of_the_about_panel_wrap_in_a_narrow_window`.
- The wheel while it is open: `ui_tests::the_wheel_does_not_scroll_the_text_beside_an_open_menu`.
- Closing the window while it is open: `app::closing::tests::quitting_closes_the_about_panel`,
  `keyboard::tests::the_question_about_quitting_is_not_behind_the_about_panel`.
- A click outside the panel: `keyboard::tests::a_click_beside_the_about_panel_only_closes_it`.
- The version: `about::tests::about_version_is_resolved_from_the_workspace_version`,
  `about::ui_tests::clicking_about_opens_the_centred_modal`,
  `packaging::shipped_metadata_matches_the_crate_version`.
- The links: `app::about::tests::open_url_emits_an_effect_only_for_a_safe_https_link`,
  `app::about::tests::open_url_drops_unsafe_links_in_the_core`, `io::tests::safe_url_accepts_https_only`,
  `io::tests::opener_argv_builds_a_command_for_safe_https`,
  `io::tests::open_external_refuses_unsafe_urls_without_spawning`,
  `about::tests::only_a_safe_link_starts_a_task_and_none_changes_the_document`.
- No test: no button behind the panel lights up (ADR-0108).
- No test: the address of a link reaches the browser.
- No test: the panel says nothing when no browser can be started.
- First contact: `evals/about-and-links.md`.

## Changes

| Issue | Change | Status |
| --- | --- | --- |
| #157 | Written down as it is today | accepted |
| #226 | While the panel is open, the shortcuts do nothing. Only Escape still works, and closes it | accepted |
| #293 | A click on the text or the empty space of the panel does nothing. Only `Close`, Escape and a click outside the panel close it | accepted |
| #388 | While the panel is open, nothing behind it reacts to the pointer: no button lights up, and the wheel does not scroll the text | accepted |
| #460 | Closing the window while the panel is open closes the panel too, so the question about unsaved changes is in front | accepted |
| #204 | A button `Third-party licenses` in the panel opens the licence texts of the libraries in the app in a new tab (ADR-0277) | accepted |
| #616 | What the core does with the About panel and its links is in a file of its own, `crates/core/src/app/about.rs`, with its tests (ADR-0280). The app does the same as before. No new test: the tests move with the code | accepted |
| #616 | The About panel is in a file of its own, `crates/iced/src/about.rs`, with its tests (ADR-0280). The app does the same as before. The tests move with the code. One is new and one checks more, because no test noticed if the panel did not show the version, or named another licence than the packages do | accepted |
