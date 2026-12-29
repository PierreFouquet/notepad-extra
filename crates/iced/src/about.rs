//! The About panel (#40): the name and version of the app, its licence, the licences of
//! its libraries and the links of the project.
//!
//! Not here: `APP_NAME` is in `main.rs`, because the themes have it too, and the licence
//! texts are in `licences.rs`. A link is opened by `Shell::run_effect`, once the core
//! has checked it. The `About` button is in the toolbar, and `Shell::view` puts the layer
//! that dims the window behind the panel.

use super::{APP_NAME, Message, Shell, core, licences, theme};
use iced::widget::{column, container, opaque, row};
use iced::{Element, Fill, Task};

/// The licence of the project, shown in the About panel. The crate metadata and the
/// packaging `metainfo.xml` name the same one.
const LICENSE: &str = "GPL-3.0-or-later";
/// The project homepage, opened from the About panel (#40).
pub(super) const HOMEPAGE_URL: &str = "https://github.com/PierreFouquet/notepad-extra";
/// The project issue tracker, opened from the About panel (#40).
pub(super) const ISSUES_URL: &str = "https://github.com/PierreFouquet/notepad-extra/issues";
/// The full text of the licence (the `LICENSE` file of the repository), opened from the
/// About panel (#40).
pub(super) const LICENSE_URL: &str =
    "https://github.com/PierreFouquet/notepad-extra/blob/main/LICENSE";

impl Shell {
    /// Show or hide the About panel.
    pub(super) fn toggle_about(&mut self) -> Task<Message> {
        let msg = if self.core.about_open() {
            core::Message::AboutClosed
        } else {
            core::Message::AboutOpened
        };
        self.apply_core(msg)
    }

    /// The About panel (#40): the name and version of the app, its licence, the licences
    /// of its libraries and the links of the project. The version is
    /// `NOTEPAD_EXTRA_VERSION`, which `build.rs` takes from `[workspace.package]`, so it
    /// needs no network. A link sends [`core::Message::OpenUrl`]. The core checks the
    /// URL, and only then asks the shell to give it to the system's browser
    /// ([`core::io::open_external`]). The app itself never uses the network.
    ///
    /// This is a panel in the window, not a native dialog (ADR-0007).
    pub(super) fn about_panel(&self) -> Element<'_, Message> {
        let chrome = self.chrome();
        let t = chrome.tokens;
        let heading = format!("{APP_NAME} {}", env!("NOTEPAD_EXTRA_VERSION"));
        let card = container(
            column![
                chrome.text(heading).size(20),
                chrome.text(LICENSE),
                row![
                    chrome
                        .button("Homepage", theme::ghost(t))
                        .on_press(Message::Core(core::Message::OpenUrl(
                            HOMEPAGE_URL.to_string()
                        ))),
                    chrome
                        .button("License", theme::ghost(t))
                        .on_press(Message::Core(core::Message::OpenUrl(
                            LICENSE_URL.to_string()
                        ))),
                    chrome
                        .button("Third-party licenses", theme::ghost(t))
                        // Unpacked on the click, and not each time the panel is drawn.
                        .on_press_with(|| {
                            Message::Core(core::Message::LicencesOpened(licences::text()))
                        }),
                    chrome
                        .button("Report an issue", theme::ghost(t))
                        .on_press(Message::Core(core::Message::OpenUrl(
                            ISSUES_URL.to_string()
                        ))),
                    chrome
                        .button("Close", theme::accent(t))
                        .on_press(Message::Core(core::Message::AboutClosed)),
                ]
                .spacing(8)
                .wrap(),
            ]
            .spacing(8),
        )
        .padding(16)
        .style(theme::card(t));
        // In the middle of the window. `view` puts a layer behind it that dims the rest
        // and closes the panel on a click beside it (#40). `opaque` keeps a click on the
        // panel from getting there (#293).
        container(opaque(card)).center(Fill).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;

    // ---- The About panel and its links (#40) ----

    #[test]
    fn about_button_toggles_the_panel() {
        let (mut shell, _) = Shell::new();
        assert!(!shell.core.about_open());
        let _ = shell.update(Message::ToggleAbout);
        assert!(shell.core.about_open());
        let _ = shell.update(Message::ToggleAbout);
        assert!(!shell.core.about_open());
        // Close works too, and the view can be built with the panel open.
        let _ = shell.update(Message::ToggleAbout);
        let _ = shell.view();
        let _ = shell.update(Message::Core(core::Message::AboutClosed));
        assert!(!shell.core.about_open());
    }

    #[test]
    fn only_a_safe_link_starts_a_task_and_none_changes_the_document() {
        // The browser would start when the task is run. This only looks whether there
        // is one, so nothing opens in a test.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("body")));
        for url in [HOMEPAGE_URL, LICENSE_URL, ISSUES_URL] {
            let task = shell.update(Message::Core(core::Message::OpenUrl(url.to_string())));
            assert_eq!(task.units(), 1, "accepts {url}");
        }
        let task = shell.update(Message::Core(core::Message::OpenUrl(
            "javascript:alert(1)".to_string(),
        )));
        assert_eq!(task.units(), 0, "refuses an unsafe link");
        let _ = shell.update(Message::LinkOpened);
        assert_eq!(shell.core.docs.len(), 1);
        assert_eq!(shell.core.active_doc().content().trim_end(), "body");
        assert!(shell.error.is_none());
    }

    #[test]
    fn the_licence_in_the_panel_is_that_of_the_crate() {
        assert_eq!(LICENSE, env!("CARGO_PKG_LICENSE"));
    }

    #[test]
    fn about_version_is_resolved_from_the_workspace_version() {
        // `build.rs` puts the version of `[workspace.package]` into the app when it is
        // built, so the About panel needs no network.
        assert_eq!(
            env!("NOTEPAD_EXTRA_VERSION"),
            env!("CARGO_PKG_VERSION"),
            "the version in the About panel, unless this was built with another one in the \
             environment variable NOTEPAD_EXTRA_VERSION"
        );
    }
}

#[cfg(test)]
mod ui_tests {
    use super::*;
    use crate::test_support::ui::*;
    use iced::Point;
    use iced_test::{Simulator, simulator};
    use std::time::Instant;

    #[test]
    fn the_button_in_the_about_panel_shows_the_licences_in_a_tab() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::ToggleAbout);
        let mut ui = simulator(shell.view());
        ui.click("Third-party licenses").expect("the button");
        for message in ui.into_messages() {
            let _ = shell.update(message);
        }
        assert!(!shell.core.about_open(), "the panel is closed");
        let doc = shell.core.active_doc();
        assert_eq!(doc.title(), "THIRD-PARTY-LICENSES.txt");
        assert!(
            doc.content() == licences::text(),
            "the text of the licences"
        );
        assert!(!doc.dirty());
        assert!(
            shell.active_editor().text() == doc.content(),
            "the editor shows it"
        );
        let mut ui = simulator(shell.view());
        ui.find("THIRD-PARTY-LICENSES.txt").expect("the tab");
    }

    /// `view` runs with every movement of the mouse, so it must not unpack the licences. In
    /// a debug build a view takes 0.6 ms and unpacking 10 ms, so both are about four times
    /// away from the limit. A busy computer gets three tries.
    #[test]
    fn the_about_panel_unpacks_the_licences_only_on_the_click() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::ToggleAbout);
        let mut times = Vec::new();
        let is_quick = (0..3).any(|_| {
            let start = Instant::now();
            std::hint::black_box(licences::text());
            let once = start.elapsed();
            let start = Instant::now();
            for _ in 0..40 {
                std::hint::black_box(shell.view());
            }
            let views = start.elapsed();
            times.push((views, once));
            views < once * 10
        });
        assert!(is_quick, "40 views, and unpacking once: {times:?}");
    }

    /// The app has no smallest size. So the buttons have to be whole in every window
    /// that is wide enough for the widest one of them.
    #[test]
    fn the_buttons_of_the_about_panel_wrap_in_a_narrow_window() {
        use iced::{Rectangle, Size};

        const BUTTONS: [&str; 5] = [
            "Homepage",
            "License",
            "Third-party licenses",
            "Report an issue",
            "Close",
        ];
        /// The padding of the panel, and that of a button beside its text.
        const AROUND_A_TEXT: f32 = 16.0 + 10.0;
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::ToggleAbout);
        let texts_at = |shell: &mut Shell, width: f32| {
            let _ = shell.update(Message::WindowResized(width));
            let size = Size::new(width, 768.0);
            let mut ui = Simulator::with_size(iced::Settings::default(), size, shell.view());
            BUTTONS.map(|label| ui.find(label).expect(label).bounds())
        };

        let natural = texts_at(&mut shell, 4000.0);
        assert!(
            natural.windows(2).all(|pair| pair[0].y == pair[1].y),
            "a wide window has one row: {natural:?}"
        );
        let widest = natural.iter().map(|text| text.width).fold(0.0, f32::max);
        let narrowest_fit = (widest + 2.0 * AROUND_A_TEXT).ceil() as u32;
        // A row that does not wrap squeezes a button in every window that is too narrow for
        // it, so wide steps find that.
        for width in (narrowest_fit..=800).step_by(40) {
            let width = width as f32;
            let texts: [Rectangle; 5] = texts_at(&mut shell, width);
            for ((label, text), wide) in BUTTONS.iter().zip(texts).zip(natural) {
                assert!(
                    (text.width - wide.width).abs() < 0.5
                        && (text.height - wide.height).abs() < 0.5,
                    "{label} on a {width} px window: squeezed to {text:?}"
                );
                assert!(
                    text.x >= AROUND_A_TEXT - 0.5
                        && text.x + text.width <= width - AROUND_A_TEXT + 0.5,
                    "{label} on a {width} px window: at {text:?}, past the edge"
                );
            }
        }
    }

    #[test]
    fn clicking_about_opens_the_centred_modal() {
        let (mut shell, _) = Shell::new();
        assert!(!shell.core.about_open(), "about starts closed");

        let mut ui = simulator(shell.view());
        ui.click("About").expect("the About toolbar button");
        send(ui.into_messages(), &mut shell);
        assert!(shell.core.about_open(), "About opened the panel");

        // Build the view again. Now the buttons with the links are there.
        let mut ui = simulator(shell.view());
        assert!(
            ui.find("Homepage").is_ok(),
            "the About modal should be visible once open"
        );
        let version = concat!("Notepad Extra ", env!("NOTEPAD_EXTRA_VERSION"));
        assert!(ui.find(version).is_ok(), "the name and the version");
    }

    /// So that the version can be pointed at, and a click that misses a button does no harm.
    #[test]
    fn a_click_on_the_about_panel_leaves_it_open() {
        use iced::mouse::Button;

        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::ToggleAbout);
        let mut ui = simulator(shell.view());
        let licence = ui.find(LICENSE).expect("the licence").bounds();
        let close = ui.find("Close").expect("Close").bounds();
        for button in [Button::Left, Button::Right] {
            // The empty space is to the right of the licence, which is a short line.
            for place in [licence.center(), Point::new(close.x, licence.center_y())] {
                click_with(&mut ui, place, button);
            }
        }
        let messages = sent(ui);
        assert!(messages.is_empty(), "a click on the panel: {messages:?}");

        for button in [Button::Left, Button::Right] {
            let mut ui = simulator(shell.view());
            let beside = Point::new(close.x + close.width + 40.0, close.y);
            click_with(&mut ui, beside, button);
            let messages = sent(ui);
            assert!(
                matches!(messages[..], [Message::Core(core::Message::AboutClosed)]),
                "a click beside the panel with {button:?}: {messages:?}"
            );
        }
    }
}
