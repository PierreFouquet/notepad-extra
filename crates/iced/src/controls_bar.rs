//! The controls bar (#70): the pickers for the editor font, the font of the interface and
//! the language. The list `Text ops…` and the zoom buttons are not here: they are on the
//! toolbar ([`super::toolbar`]). The encoding pickers are in the status bar.

use super::{Chrome, Message, Shell, core, fonts, theme};
use crate::chrome::group_header;
use iced::widget::{Row, container, pick_list, row};
use iced::{Element, Fill, Length, Task};
use std::fmt;
use std::sync::OnceLock;

impl Shell {
    /// The controls bar, which goes on in more rows if the window is too narrow.
    pub(super) fn controls_bar(&self, chrome: Chrome) -> Element<'_, Message> {
        let t = chrome.tokens;
        // The font pickers (#61), one for the editor and one for the interface. Each
        // lists the built-in family and all installed ones. A choice shows at once, and
        // the UI font also changes these pickers.
        let families = fonts::available_families();
        // The controls bar (#70) holds the pickers for the editor font, the UI font and
        // the language. It lies *above* the tab strip (ADR-0054). A label and its
        // picker are one unit, so they never end up in different rows. Unlike the
        // toolbar, this bar wraps by the real widths of the units (`Row::wrap`), not by
        // estimates (#169, ADR-0056).
        let editor_font_unit = row![
            chrome.text("Editor font:"),
            chrome.dropdown(
                pick_list(
                    families,
                    Some(self.core.preferences().editor_font.clone()),
                    |family| Message::Core(core::Message::SetEditorFont(family)),
                )
                // A fixed width, so that a font with a long name does not make the
                // picker wider and crowd the bar.
                .width(Length::Fixed(200.0)),
            ),
        ]
        .spacing(6)
        .align_y(iced::Alignment::Center);
        let ui_font_unit = row![
            chrome.text("UI font:"),
            chrome.dropdown(
                pick_list(
                    families,
                    Some(self.core.preferences().ui_font.clone()),
                    |family| Message::Core(core::Message::SetUiFont(family)),
                )
                .width(Length::Fixed(200.0)),
            ),
        ]
        .spacing(6)
        .align_y(iced::Alignment::Center);
        let language_unit = row![chrome.text("Language:"), self.language_picker(chrome)]
            .spacing(6)
            .align_y(iced::Alignment::Center);
        let controls_units = [editor_font_unit, ui_font_unit, language_unit]
            .into_iter()
            .zip(CONTROLS_UNIT_IDS)
            .map(|(unit, id)| container(unit).id(id).into());
        container(
            container(
                Row::with_children(controls_units)
                    .spacing(6)
                    .align_y(iced::Alignment::Center)
                    .wrap(),
            )
            .padding([4, 8])
            .width(Fill),
        )
        .style(theme::bar(t.toolbar_bg))
        .width(Fill)
        .into()
    }

    /// The language picker (#32). Closed, it shows the language of the active tab, with
    /// `(detected)` if the user did not choose it (#251). Open, it marks that language.
    fn language_picker(&self, chrome: Chrome) -> Element<'_, Message> {
        let selection = self.language_picker_selection();
        // A `pick_list` is as wide as its widest entry or placeholder, whatever is
        // selected, and `(detected)` can make a long name wider than every entry. The
        // placeholder is never drawn here, because something is always selected.
        let shown = selection.to_string();
        chrome.dropdown(
            pick_list(language_options(), Some(selection), Message::SetLanguage).placeholder(shown),
        )
    }

    /// What the language picker shows as chosen. `language()` only returns languages that
    /// are in [`language_options`].
    fn language_picker_selection(&self) -> LanguageEntry {
        let doc = self.core.active_doc();
        LanguageEntry::Language {
            name: doc.language(),
            detected: doc.manual_lang.is_none(),
        }
    }

    /// The language picker (#32). "Auto-detect" gives up the user's own choice,
    /// a group heading does nothing, and a language sets it. It applies to this tab
    /// only, and the text stays the same.
    pub(super) fn pick_language(&mut self, entry: LanguageEntry) -> Task<Message> {
        let choice = match entry {
            LanguageEntry::Auto => None,
            LanguageEntry::Heading(_) => return Task::none(),
            LanguageEntry::Language { name, .. } => Some(name.to_string()),
        };
        self.apply_core(core::Message::SetLanguage(choice))
    }
}

/// An entry of the language picker, or what it shows while it is closed.
#[derive(Debug, Clone, Copy)]
pub(super) enum LanguageEntry {
    /// Gives up the user's own choice, so that the language is detected again.
    Auto,
    /// The name of a group.
    Heading(&'static str),
    Language {
        name: &'static str,
        /// The user did not choose the language (#251). No entry of the list has this.
        detected: bool,
    },
}

impl LanguageEntry {
    /// The entry of the list for the language `name`.
    pub(super) fn of(name: &'static str) -> Self {
        LanguageEntry::Language {
            name,
            detected: false,
        }
    }
}

/// A language by its name alone, so that the open list marks the current one also when it
/// was detected.
impl PartialEq for LanguageEntry {
    fn eq(&self, other: &Self) -> bool {
        use LanguageEntry::*;
        match (self, other) {
            (Auto, Auto) => true,
            (Heading(a), Heading(b)) => a == b,
            (Language { name: a, .. }, Language { name: b, .. }) => a == b,
            _ => false,
        }
    }
}

impl fmt::Display for LanguageEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LanguageEntry::Auto => f.write_str("Auto-detect"),
            LanguageEntry::Heading(name) => f.write_str(&group_header(name)),
            LanguageEntry::Language {
                name,
                detected: true,
            } => write!(f, "{name} (detected)"),
            LanguageEntry::Language { name, .. } => f.write_str(name),
        }
    }
}

/// The entries of the language picker, built once: "Auto-detect", "Plain Text", then
/// each group of the catalogue as a heading with its languages below it.
fn language_options() -> &'static [LanguageEntry] {
    static OPTS: OnceLock<Vec<LanguageEntry>> = OnceLock::new();
    OPTS.get_or_init(|| {
        let mut opts = vec![
            LanguageEntry::Auto,
            LanguageEntry::of(notepad_syntax::PLAIN_TEXT),
        ];
        for group in notepad_syntax::catalog() {
            opts.push(LanguageEntry::Heading(group.name));
            opts.extend(group.languages.iter().copied().map(LanguageEntry::of));
        }
        opts
    })
}

/// The widget ids of the three "label + picker" units on the controls bar, in their
/// order (#169). Tests use them to find where each unit is.
const CONTROLS_UNIT_IDS: [&str; 3] = [
    "controls-editor-font",
    "controls-ui-font",
    "controls-language",
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;

    // ---- Language selection (#32) ----

    #[test]
    fn set_language_message_pins_then_reverts_and_status_follows() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read("/tmp/x.rs", read_as("fn main() {}\n")));
        assert_eq!(shell.status().language, "Rust"); // auto-detected

        let _ = shell.update(Message::SetLanguage(LanguageEntry::of("Python")));
        assert_eq!(shell.core.active_doc().language(), "Python");
        assert_eq!(
            shell.status().language,
            "Python",
            "status follows the override"
        );
        let _ = shell.view(); // the view with highlighting can still be built

        // "Auto-detect" gives up the user's own choice, and the detected language is
        // back.
        let _ = shell.update(Message::SetLanguage(LanguageEntry::Auto));
        assert_eq!(shell.core.active_doc().language(), "Rust");
        assert_eq!(shell.core.active_doc().manual_lang, None);
    }

    /// The words on the closed language picker.
    fn shown(shell: &Shell) -> String {
        shell.language_picker_selection().to_string()
    }

    #[test]
    fn the_picker_says_whether_the_language_was_detected_or_chosen() {
        let (mut shell, _) = Shell::new();
        // A new Untitled tab has no known language.
        assert_eq!(shown(&shell), "Plain Text (detected)");
        let _ = shell.update(Message::SetLanguage(LanguageEntry::of("Plain Text")));
        assert_eq!(shown(&shell), "Plain Text");

        let _ = shell.update(file_read(
            "/tmp/Cargo.toml",
            read_as("[package]\nname = \"x\"\n"),
        ));
        assert_eq!(shown(&shell), "TOML (detected)");
        // Choosing the language that is detected makes it a chosen one.
        let _ = shell.update(Message::SetLanguage(LanguageEntry::of("TOML")));
        assert_eq!(shown(&shell), "TOML");
        let _ = shell.update(Message::SetLanguage(LanguageEntry::Auto));
        assert_eq!(shown(&shell), "TOML (detected)");
    }

    #[test]
    fn each_tab_says_for_itself_whether_its_language_was_chosen() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read("/tmp/x.rs", read_as("fn main() {}\n")));
        let _ = shell.update(Message::SetLanguage(LanguageEntry::of("Python")));
        let _ = shell.update(file_read("/tmp/y.rs", read_as("fn main() {}\n")));
        assert_eq!(shown(&shell), "Rust (detected)");
        let _ = shell.update(Message::Core(core::Message::TabSelected(0)));
        assert_eq!(shown(&shell), "Python");
    }

    /// The open list marks the entry that is equal to the selection (iced's `pick_list`).
    #[test]
    fn a_detected_language_is_still_marked_in_the_list() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read("/tmp/x.rs", read_as("fn main() {}\n")));
        let selection = shell.language_picker_selection();
        let marked = language_options()
            .iter()
            .find(|entry| **entry == selection)
            .expect("the list has the detected language");
        assert_eq!(marked.to_string(), "Rust", "the list keeps the plain names");
    }

    #[test]
    fn plain_text_selection_disables_highlighting_label() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read("/tmp/x.rs", read_as("fn main() {}\n")));
        let _ = shell.update(Message::SetLanguage(LanguageEntry::of(
            notepad_syntax::PLAIN_TEXT,
        )));
        assert_eq!(shell.core.active_doc().language(), "Plain Text");
    }

    #[test]
    fn selecting_a_group_header_does_nothing() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read("/tmp/x.rs", read_as("code")));
        let _ = shell.update(Message::SetLanguage(LanguageEntry::of("Python")));
        let _ = shell.update(Message::SetLanguage(LanguageEntry::Heading("Popular")));
        assert_eq!(
            shell.core.active_doc().manual_lang,
            Some("Python"),
            "a group header must not change the language"
        );
    }

    #[test]
    fn language_options_lead_with_auto_and_plain_text_and_include_headers() {
        let opts = language_options();
        let shown: Vec<String> = opts.iter().map(ToString::to_string).collect();
        assert_eq!(opts[0], LanguageEntry::Auto);
        assert_eq!(shown[0], "Auto-detect");
        assert_eq!(opts[1], LanguageEntry::of(notepad_syntax::PLAIN_TEXT));
        let group = notepad_syntax::catalog()[0].name;
        assert_eq!(opts[2], LanguageEntry::Heading(group));
        assert_eq!(shown[2], group_header(group));
        assert!(
            opts.contains(&LanguageEntry::of("Rust")),
            "lists real languages"
        );
        assert!(
            shown.iter().all(|entry| !entry.ends_with("(detected)")),
            "the list has the names alone"
        );
    }

    // ---- The font pickers (#61) ----

    #[test]
    fn font_pickers_change_the_core_fonts_independently() {
        // Each picker changes its own setting and leaves the other alone. Both start
        // with the built-in font.
        let (mut shell, _) = Shell::new();
        assert_eq!(shell.core.preferences().editor_font, fonts::BUNDLED_FAMILY);
        assert_eq!(shell.core.preferences().ui_font, fonts::BUNDLED_FAMILY);

        let _ = shell.update(Message::Core(core::Message::SetEditorFont(
            "Iosevka".into(),
        )));
        assert_eq!(shell.core.preferences().editor_font, "Iosevka");
        assert_eq!(
            shell.core.preferences().ui_font,
            fonts::BUNDLED_FAMILY,
            "UI font untouched by the editor picker"
        );

        let _ = shell.update(Message::Core(core::Message::SetUiFont("Noto Sans".into())));
        assert_eq!(shell.core.preferences().ui_font, "Noto Sans");
        assert_eq!(
            shell.core.preferences().editor_font,
            "Iosevka",
            "editor font untouched"
        );
    }
}

#[cfg(test)]
mod ui_tests {
    use super::*;
    use crate::test_support::{file_read, read_as};
    use iced_test::Simulator;

    /// The open list marks the detected language, and a click on it chooses it (#251). The
    /// pointer does not move here, so iced picks the entry that is marked, wherever in the
    /// list the click is.
    #[test]
    fn a_click_on_the_detected_language_chooses_it() {
        let (shell, _) = Shell::new();
        let mut ui = Simulator::new(shell.language_picker(shell.chrome()));
        ui.point_at(iced::Point::new(20.0, 10.0));
        let _ = ui.simulate(iced_test::simulator::click());
        // The list opens below the picker.
        ui.point_at(iced::Point::new(20.0, 60.0));
        let _ = ui.simulate(iced_test::simulator::click());
        let messages: Vec<_> = ui.into_messages().collect();
        assert!(
            matches!(&messages[..], [Message::SetLanguage(entry)] if *entry == LanguageEntry::of("Plain Text")),
            "{messages:?}"
        );
    }

    /// `(detected)` makes some names wider than every entry of the list, and the picker
    /// has to hold them in one row (#251).
    #[test]
    fn the_picker_holds_a_long_name_with_detected_behind_it() {
        use iced::advanced::text::{self, Paragraph as _};
        use iced::advanced::{Layout, layout, mouse, renderer, widget};
        use iced::{Rectangle, Size};
        use iced_graphics::text::Paragraph;

        for path in ["/tmp/a.sh", "/tmp/a.http"] {
            let (mut shell, _) = Shell::new();
            let _ = shell.update(file_read(path, read_as("x\n")));
            let label = shell.language_picker_selection().to_string();
            assert!(label.ends_with(" (detected)"), "{label}");

            let chrome = shell.chrome();
            let mut element = shell.language_picker(chrome);
            let mut renderer = iced::Renderer::new(iced::Font::DEFAULT, 16.0.into());
            let mut tree = widget::Tree::new(&element);
            let window = Size::new(2000.0, 200.0);
            let node = element.as_widget_mut().layout(
                &mut tree,
                &renderer,
                &layout::Limits::new(Size::ZERO, window),
            );
            element.as_widget().draw(
                &tree,
                &mut renderer,
                &shell.iced_theme(),
                &renderer::Style::default(),
                Layout::new(&node),
                mouse::Cursor::Unavailable,
                &Rectangle::with_size(window),
            );
            let room = renderer
                .layers()
                .iter()
                .flat_map(|layer| &layer.text)
                .flat_map(|item| item.as_slice())
                .find_map(|drawn| match drawn {
                    iced_graphics::Text::Cached {
                        content, bounds, ..
                    } if *content == label => Some(bounds.width),
                    _ => None,
                })
                .expect("the label is drawn");
            let needed = Paragraph::with_text(text::Text {
                content: label.as_str(),
                bounds: Size::new(f32::INFINITY, f32::INFINITY),
                size: 14.0.into(),
                line_height: text::LineHeight::default(),
                font: fonts::resolve(&shell.core.preferences().ui_font),
                align_x: text::Alignment::Default,
                align_y: iced::alignment::Vertical::Top,
                shaping: text::Shaping::default(),
                wrapping: text::Wrapping::None,
            })
            .min_width();
            assert!(needed <= room + 0.5, "{label}: {needed} px in {room} px");
        }
    }

    #[test]
    fn the_controls_bar_wraps_a_picker_instead_of_squeezing_it_off_the_edge() {
        // The controls bar used to wrap by estimated widths, which were too small
        // (ADR-0056). In windows 542 to 626 px and 858 to 1038 px wide, its last unit
        // was squeezed: at the default 1024 px, the Language unit got 391 of its 406 px
        // (#169). In every window that has room for the widest unit, each unit has to
        // be as wide as in a wide window, and must not reach into the padding of the
        // bar.
        use iced::{Rectangle, Size};
        use iced_test::selector;

        const BAR_PADDING_X: f32 = 8.0;
        let units_at = |shell: &mut Shell, width: f32| {
            let _ = shell.update(Message::WindowResized(width));
            let mut ui = Simulator::with_size(
                iced::Settings::default(),
                Size::new(width, 768.0),
                shell.view(),
            );
            CONTROLS_UNIT_IDS
                .iter()
                .map(|id| {
                    ui.find(selector::id(*id))
                        .unwrap_or_else(|e| panic!("{id}: {e:?}"))
                        .bounds()
                })
                .collect::<Vec<Rectangle>>()
        };

        let (mut shell, _) = Shell::new();
        let natural = units_at(&mut shell, 4000.0);
        assert!(
            natural.windows(2).all(|pair| pair[0].y == pair[1].y),
            "a wide window holds the whole bar on one row: {natural:?}"
        );
        let widest = natural.iter().map(|unit| unit.width).fold(0.0, f32::max);
        let narrowest_fit = (widest + 2.0 * BAR_PADDING_X).ceil() as u32;
        // In steps of 4 px. The narrowest range of widths in which a unit was squeezed,
        // 612 to 626 px (the UI font unit), is 15 px wide.
        for width in (narrowest_fit..=1400).step_by(4) {
            let width = width as f32;
            let units = units_at(&mut shell, width);
            for ((id, unit), wide) in CONTROLS_UNIT_IDS.iter().zip(&units).zip(&natural) {
                assert!(
                    (unit.width - wide.width).abs() < 0.5,
                    "{id} on a {width} px window: squeezed to {} px of its {} px",
                    unit.width,
                    wide.width
                );
                assert!(
                    unit.x + unit.width <= width - BAR_PADDING_X + 0.5,
                    "{id} on a {width} px window: ends at {} px, past the bar's edge",
                    unit.x + unit.width
                );
            }
        }
    }
}
