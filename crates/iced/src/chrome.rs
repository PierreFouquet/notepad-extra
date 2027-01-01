//! The controls that several parts of the window use (#261). They get the font of the
//! interface here, so that no part can forget it (ADR-0283). The headings in a dropdown and
//! the place of a menu's card are here too.

use crate::dropdown::guarded;
use crate::measure::kept_width;
use crate::theme::{self, Tokens};
use iced::widget::text::IntoFragment;
use iced::widget::{Button, PickList, Space, Text, TextInput, button, container, mouse_area};
use iced::widget::{text, text_input};
use iced::{Element, Fill, Font, Theme, Vector, mouse};
use std::borrow::Borrow;

/// The size of the text in a dropdown.
pub const PICKER_TEXT_SIZE: f32 = 14.0;

/// The interface font and the colours of one frame, which make the controls that carry text or
/// close a menu. Each comes back as the widget of iced, so its caller sets what is its own, such
/// as a padding or the message of a press.
#[derive(Debug, Clone, Copy)]
pub struct Chrome {
    font: Font,
    pub tokens: Tokens,
    closes: u64,
}

impl Chrome {
    pub fn new(font: Font, tokens: Tokens) -> Self {
        let closes = 0;
        Self {
            font,
            tokens,
            closes,
        }
    }

    /// Open dropdowns close when `closes` changes (#419).
    pub fn closing_lists(self, closes: u64) -> Self {
        Self { closes, ..self }
    }

    /// How wide [`Chrome::text`] makes `words`, and with it the label of a button.
    pub fn width(self, words: &str) -> f32 {
        let size = iced::Settings::default().default_text_size.0;
        kept_width(words, self.font, size)
    }

    /// How wide `words` are in a dropdown.
    pub fn picker_text_width(self, words: &str) -> f32 {
        kept_width(words, self.font, PICKER_TEXT_SIZE)
    }

    /// A piece of text of the interface.
    pub fn text<'a>(self, words: impl IntoFragment<'a>) -> Text<'a> {
        text(words).font(self.font)
    }

    /// A button with `label` on it, in the `style` of its kind, such as [`theme::ghost`].
    pub fn button<'a, Message>(
        self,
        label: impl IntoFragment<'a>,
        style: impl Fn(&Theme, button::Status) -> button::Style + 'a,
    ) -> Button<'a, Message> {
        button(self.text(label)).style(style)
    }

    /// The same, and the label is never broken onto a second line.
    pub fn button_on_one_line<'a, Message>(
        self,
        label: impl IntoFragment<'a>,
        style: impl Fn(&Theme, button::Status) -> button::Style + 'a,
    ) -> Button<'a, Message> {
        button(self.text(label).wrapping(text::Wrapping::None)).style(style)
    }

    /// A text field.
    pub fn input<'a, Message: Clone>(
        self,
        placeholder: &str,
        value: &str,
    ) -> TextInput<'a, Message> {
        text_input(placeholder, value)
            .font(self.font)
            .style(theme::input(self.tokens))
    }

    /// A dropdown with the look of the app. While its list is open, nothing beside the list
    /// reacts to the pointer, and a click there only closes the list (#292).
    pub fn dropdown<'a, T, Message>(
        self,
        list: PickList<'a, T, &'a [T], impl Borrow<T> + 'a, Message>,
    ) -> Element<'a, Message>
    where
        T: ToString + PartialEq + Clone + 'static,
        Message: Clone + 'static,
    {
        guarded(
            list.style(theme::picker(self.tokens))
                .menu_style(theme::picker_menu(self.tokens))
                .font(self.font)
                .text_size(PICKER_TEXT_SIZE),
            self.closes,
        )
    }

    /// A layer that lies under an open menu and covers the window. A click on it, with either
    /// button, sends `message` and does nothing else. What is below does not see the pointer
    /// (#291).
    pub fn dismiss_layer<'a, Message: Clone + 'a>(self, message: Message) -> Element<'a, Message> {
        dismissing(Space::new().width(Fill).height(Fill), message)
    }

    /// The same layer under a panel: it also dims the window (#388).
    pub fn dimmed_dismiss_layer<'a, Message: Clone + 'a>(
        self,
        message: Message,
    ) -> Element<'a, Message> {
        let dim = container(Space::new())
            .width(Fill)
            .height(Fill)
            .style(theme::bar(self.tokens.overlay));
        dismissing(dim, message)
    }
}

fn dismissing<'a, Message: Clone + 'a>(
    area: impl Into<Element<'a, Message>>,
    message: Message,
) -> Element<'a, Message> {
    mouse_area(area)
        .on_press(message.clone())
        .on_right_press(message)
        // A shape for the pointer is what makes iced hide it from the widgets below.
        .interaction(mouse::Interaction::Idle)
        .into()
}

/// The name of a group as a heading in the flat list of a picker. Choosing it does
/// nothing (ADR-0168).
pub fn group_header(name: &str) -> String {
    format!("──  {name}  ──")
}

/// Move the card of a menu `by` so much, and lift it above the whole window. There it is
/// drawn last and gets the clicks first, also before the layer in `Shell::view` that
/// closes it. If it would reach past the right or the bottom edge of the window, it ends
/// where it would have begun (#230).
pub fn lifted<'a, Message: 'a>(
    card: impl Into<Element<'a, Message>>,
    by: Vector,
) -> Element<'a, Message> {
    // Where the card begins, along one side of the window.
    let begin = |at: f32, length: f32, window: f32| {
        if at + length <= window {
            at
        } else {
            (at - length).max(0.0)
        }
    };
    iced::widget::float(card)
        .translate(move |card, window| {
            let by = Vector::new(
                begin(card.x + by.x, card.width, window.width) - card.x,
                begin(card.y + by.y, card.height, window.height) - card.y,
            );
            // iced only lifts what it moves.
            if by == Vector::ZERO {
                Vector::new(1.0, 0.0)
            } else {
                by
            }
        })
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fonts;
    use crate::test_support::{code_of, sources};
    use iced::widget::{Id, pick_list};
    use iced::{Point, Size};
    use iced_test::Simulator;

    /// How wide `control` is laid out.
    fn width<'a>(control: impl Into<Element<'a, String>>) -> f32 {
        const ID: &str = "control";
        let mut ui = Simulator::new(container(control).id(ID));
        ui.find(Id::new(ID))
            .expect("the control")
            .visible_bounds()
            .expect("on screen")
            .width
    }

    /// The text of the field after an `X` was typed where a click landed, 50 px from its left
    /// edge.
    fn typed_at_50_px(chrome: Chrome) -> String {
        let field: TextInput<'_, String> = chrome.input("", "0123456789").on_input(|s| s);
        let mut ui = Simulator::with_size(iced::Settings::default(), Size::new(400.0, 50.0), field);
        ui.point_at(Point::new(50.0, 10.0));
        let _ = ui.simulate(iced_test::simulator::click());
        let _ = ui.typewrite("X");
        ui.into_messages().next().expect("the field has the focus")
    }

    #[test]
    fn every_control_is_laid_out_in_the_chosen_font() {
        // The fonts are the same for the whole process, so this needs one of its own.
        if !crate::test_support::alone(
            "chrome::tests::every_control_is_laid_out_in_the_chosen_font",
        ) {
            return;
        }
        let normal = Chrome::new(fonts::resolve(fonts::BUNDLED_FAMILY), theme::LIGHT);
        let wide = Chrome::new(fonts::resolve(fonts::load_wide()), theme::LIGHT);
        let words = "MMMMMMMMMMMMMMMMMMMM";
        let options = [words.to_owned()];

        for (name, of) in [
            (
                "text",
                (&|c: Chrome| width(c.text(words))) as &dyn Fn(Chrome) -> f32,
            ),
            ("button", &|c| {
                width(c.button(words, theme::ghost(c.tokens)))
            }),
            ("dropdown", &|c| {
                width(c.dropdown(pick_list(&options[..], None::<String>, |s| s)))
            }),
        ] {
            let (narrow, broad) = (of(normal), of(wide));
            assert!(broad > narrow * 1.5, "{name}: {narrow} px and {broad} px");
        }
        // Wider letters: the same place in the field lies earlier in its text.
        let at = |text: String| text.find('X').expect("an X");
        assert!(
            at(typed_at_50_px(wide)) < at(typed_at_50_px(normal)),
            "input"
        );
    }

    /// The picture of a 200 x 200 window with an open list, after its wheel was turned by
    /// `turned` px.
    fn open_list(turned: f32) -> Vec<u8> {
        use iced::advanced::renderer::{Headless, Style};
        use iced::advanced::{clipboard, mouse};
        use iced_test::runtime::user_interface::{Cache, UserInterface};

        let chrome = Chrome::new(fonts::resolve(fonts::BUNDLED_FAMILY), theme::LIGHT);
        let options: Vec<String> = (0..40).map(|i| format!("MMMMMMMM {i}")).collect();
        let renderer = <iced::Renderer as Headless>::new(Font::DEFAULT, iced::Pixels(16.0), None);
        let mut renderer = iced_test::futures::futures::executor::block_on(renderer)
            .expect("the software renderer");
        let list = pick_list(&options[..], None::<String>, |s| s);
        let field: Element<'_, String> = chrome.dropdown(list.width(Fill));
        let mut cache = Cache::default();
        let mut ui = UserInterface::build(
            container(field).padding([40, 0]),
            Size::new(200.0, 200.0),
            std::mem::take(&mut cache),
            &mut renderer,
        );
        let mut messages = Vec::new();
        let mut send = |ui: &mut UserInterface<'_, _, _, _>, event, at| {
            let cursor = mouse::Cursor::Available(at);
            let clipboard = &mut clipboard::Null;
            let _ = ui.update(&[event], cursor, &mut renderer, clipboard, &mut messages);
        };
        let field = Point::new(100.0, 50.0);
        let pressed = mouse::Event::ButtonPressed(mouse::Button::Left);
        send(&mut ui, iced::Event::Mouse(pressed), field);
        let delta = mouse::ScrollDelta::Pixels { x: 0.0, y: -turned };
        let wheel = iced::Event::Mouse(mouse::Event::WheelScrolled { delta });
        send(&mut ui, wheel, Point::new(100.0, 120.0));
        let style = Style::default();
        ui.draw(
            &mut renderer,
            &iced::Theme::Light,
            &style,
            mouse::Cursor::Unavailable,
        );
        let size = iced::Size::new(200, 200);
        renderer.screenshot(size, 1.0, iced::Color::WHITE)
    }

    /// An entry of a list that is cut in half at the edge is not drawn outside the list, such
    /// as over the closed dropdown (#354).
    #[test]
    fn an_entry_that_is_cut_in_half_stays_inside_the_list() {
        let (unmoved, scrolled) = (open_list(0.0), open_list(12.0));
        // The list opens below the field. Everything above it has to stay as it was.
        let rows_of = |picture: &[u8]| {
            picture
                .chunks(200 * 4)
                .map(<[u8]>::to_vec)
                .collect::<Vec<_>>()
        };
        let (unmoved, scrolled) = (rows_of(&unmoved), rows_of(&scrolled));
        assert!(unmoved[75..] != scrolled[75..], "the list did not scroll");
        // The field ends in row 68.
        let changed: Vec<usize> = (0..68).filter(|&y| unmoved[y] != scrolled[y]).collect();
        assert!(
            changed.is_empty(),
            "drawn above the list, in rows {changed:?}"
        );
    }

    /// The test above and those of the window only see the controls that they build. This one
    /// also sees those that no test builds.
    #[test]
    fn only_this_file_makes_a_control_that_needs_the_font() {
        for (name, source) in sources() {
            if name == "chrome.rs" {
                continue;
            }
            assert_eq!(
                bare_controls(&source),
                Vec::<String>::new(),
                "{name}: take it from `Chrome`, and put a `pick_list` right into its `dropdown`"
            );
        }
    }

    #[test]
    fn a_control_that_is_made_by_hand_is_noticed() {
        for made in [
            "button(\"Save\")",
            "iced::widget::button(name)",
            "iced::widget::Text::new(name)",
            "Button::new(name)",
            "TextInput::new(\"Find\", q)",
            "PickList::new(a, b, c)",
            "text!(\"{n} lines\")",
            "row![text(\"a\")]",
            "widget::text(a)",
            "let f = text_input(\"Find\", q);",
            "dropdown(\n pick_list(a, b, c))",
            "row![pick_list(a, b, c)]",
            // A module of its own file for the tests does not end the code.
            "#[cfg(test)]\nmod packaging;\ntext(a)",
        ] {
            assert_eq!(bare_controls(made).len(), 1, "{made}");
        }
        for fine in [
            "chrome.text(label)",
            "chrome.button(\"Save\", theme::ghost(t))",
            "fn option_button(label: &str) {",
            "self.active_editor().text()",
            "licences::text()",
            "fn text(&self) -> String {",
            "// a text(label) in a comment",
            "chrome.dropdown(\n    pick_list(a, b, c),\n)",
            "a_text(label); set_text(label)",
            "#[cfg(test)]\nmod tests {\n    text(a)\n}",
            "#[cfg(test)]\npub(crate) mod ui_tests {\n    text(a)\n}",
        ] {
            assert_eq!(bare_controls(fine), Vec::<String>::new(), "{fine}");
        }
    }

    /// The calls in `source`, above its first test module, that make a text, a button, a field
    /// or a dropdown without [`Chrome`]. A string that stands in a row or a container as it is,
    /// such as `row!["Name"]`, is not among them. The test of the window sees those in the parts
    /// that it builds.
    fn bare_controls(source: &str) -> Vec<String> {
        let code = code_of(source);
        let is_name = |c: char| c.is_alphanumeric() || c == '_';
        let mut found = Vec::new();
        for call in [
            "text(",
            "text!(",
            "button(",
            "text_input(",
            "pick_list(",
            "Text::new(",
            "Button::new(",
            "TextInput::new(",
            "PickList::new(",
        ] {
            for (at, _) in code.match_indices(call) {
                let before = &code[..at];
                // A method, part of a longer name, the definition of a function, or one of
                // that name in another module than iced's widgets.
                if before.ends_with(|c| c == '.' || is_name(c))
                    || before.ends_with("fn ")
                    || (before.ends_with("::") && !before.ends_with("widget::"))
                {
                    continue;
                }
                if call == "pick_list(" && before.trim_end().ends_with(".dropdown(") {
                    continue;
                }
                let line = before.rsplit('\n').next().unwrap_or_default();
                found.push(format!("{line}{call}"));
            }
        }
        found
    }
}
