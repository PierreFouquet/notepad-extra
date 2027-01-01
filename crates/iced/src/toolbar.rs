//! The toolbar, the row of buttons at the top of the window: the file and edit buttons, the
//! list `Text ops…`, zoom, wrap, line numbers, theme and About (ADR-0056). What a button does
//! is not here, except for `Text ops…`: most send the core's message, Save As has its arm in
//! `dispatch`, Find is in `find_bar.rs` and About in `about.rs`.

use super::{Chrome, Message, Shell, core, theme};
use crate::chrome::{PICKER_TEXT_SIZE, group_header};
use iced::widget::{Button, Column, Row, Space, button, container, pick_list, row};
use iced::{Element, Fill, Length, Task, border};
use std::fmt;

impl Shell {
    /// The toolbar, in one row, or in more if the window is too narrow.
    pub(super) fn toolbar<'a>(&'a self, chrome: Chrome) -> Element<'a, Message> {
        let t = chrome.tokens;
        // The theme button (#36) names the theme it switches *to* (ADR-0167). Both
        // symbols, moon and sun, are in the built-in DejaVu Sans Mono. The 🌙 emoji is
        // not, so the moon is ☾.
        let (theme_label, other_theme) = if self.mode() == core::ThemeMode::Dark {
            ("\u{2600} Light", core::ThemeChoice::Light) // ☀
        } else {
            ("\u{263E} Dark", core::ThemeChoice::Dark) // ☾
        };
        // New, Open and Save are filled buttons, most others are plain ones (ghost).
        // The toggles have the accent colour while they are on.
        // A thin vertical line between groups of buttons.
        let sep = || {
            container(Space::new())
                .width(Length::Fixed(SEPARATOR))
                .height(Length::Fixed(20.0))
                .style(theme::bar(t.divider))
        };
        // The toolbar has two groups: file and edit actions, and the view toggles. Each
        // control comes with its width (ADR-0326). If the window is wide enough, both
        // groups are in one row, with the view group at the right end. If not, the
        // controls go on in further rows (ADR-0056).
        const SPACING: f32 = 6.0;
        let item = |label: &str, button: Button<'a, Message>, message: Message| -> Item<'a> {
            let width = chrome.width(label) + button::DEFAULT_PADDING.x();
            (width, button.on_press(message).into())
        };
        // A `pick_list` is as wide as its widest option, even while it shows the
        // placeholder. The width is set, so that it cannot differ from the one counted.
        let picker_w = text_ops_width(chrome);
        let tb = |label: &'static str, message| {
            item(label, chrome.button(label, theme::btn(t)), message)
        };
        let gh = |label: &'static str, message| {
            item(label, chrome.button(label, theme::ghost(t)), message)
        };
        let toggle = |label: &'static str, is_on, message| {
            item(
                label,
                chrome.button(label, theme::toggle(t, is_on)),
                message,
            )
        };
        let edit_items: Vec<Item<'a>> = vec![
            tb("New", Message::Core(core::Message::NewTab)),
            tb("Open", Message::Core(core::Message::OpenRequested)),
            tb("Save", Message::Core(core::Message::SaveRequested)),
            gh("Save As", Message::SaveAs),
            (SEPARATOR, sep().into()),
            tb("Undo", Message::Core(core::Message::Undo)),
            tb("Redo", Message::Core(core::Message::Redo)),
            // Find (#33), in the accent colour while the find bar is open.
            toggle("Find", self.core.find.open, Message::ToggleFind),
            (
                // Line and text operations (#54). Every entry is an action, so none is
                // ever shown as chosen and the placeholder stays. The action changes
                // the selection, or the whole document if nothing is selected.
                picker_w,
                chrome.dropdown(
                    pick_list(TEXT_OPS, None::<TextEntry>, |entry: TextEntry| {
                        Message::SelectTextOp(entry.op())
                    })
                    .placeholder(TEXT_OPS_PLACEHOLDER)
                    .width(Length::Fixed(picker_w)),
                ),
            ),
        ];
        let view_items: Vec<Item<'a>> = vec![
            // Zoom (#35): smaller, back to the normal size, larger, as one control.
            (self.zoom_width(chrome), self.zoom_group(chrome)),
            // Word wrap (#34), in the accent colour while it is on.
            toggle(
                "Wrap",
                self.core.preferences().word_wrap,
                Message::Core(core::Message::ToggleWordWrap),
            ),
            // Line numbers (#41), in the accent colour while they show.
            toggle(
                "#",
                self.core.preferences().show_line_numbers,
                Message::Core(core::Message::ToggleLineNumbers),
            ),
            // The theme button (#36), named after the theme it switches *to*.
            gh(
                theme_label,
                Message::Core(core::Message::SetTheme(other_theme)),
            ),
            // The About panel (#40), in the accent colour while it is open.
            toggle("About", self.core.about_open(), Message::ToggleAbout),
        ];
        // The width of a group in one row, with the gaps between its items.
        let group_w = |items: &[Item<'_>]| -> f32 {
            items.iter().map(|(w, _)| *w).sum::<f32>()
                + SPACING * items.len().saturating_sub(1) as f32
        };
        // Do both fit in one row, with the usual gap between them?
        let available = self.window_width.max(1.0) - 2.0 * BAR_PADDING;
        let one_row = group_w(&edit_items) + SPACING + group_w(&view_items) <= available;
        let toolbar_rows: Element<'_, Message> = if one_row {
            let edit = Row::with_children(edit_items.into_iter().map(|(_, e)| e))
                .spacing(SPACING)
                .align_y(iced::Alignment::Center);
            let view = Row::with_children(view_items.into_iter().map(|(_, e)| e))
                .spacing(SPACING)
                .align_y(iced::Alignment::Center);
            row![edit, Space::new().width(Fill), view]
                .align_y(iced::Alignment::Center)
                .into()
        } else {
            let mut all = edit_items;
            all.extend(view_items);
            wrap_items(all, available, SPACING)
        };
        container(
            container(toolbar_rows)
                .padding([6.0, BAR_PADDING])
                .width(Fill),
        )
        .style(theme::bar(t.toolbar_bg))
        .width(Fill)
        .into()
    }

    /// The zoom control (`A− │ A │ A+`, #35): three [`theme::segment`] buttons side by
    /// side within one rounded border ([`theme::segment_group`]). The middle one shows
    /// the font size. A click on it sets the normal size again, like Ctrl+0 (#39).
    fn zoom_group<'a>(&self, chrome: Chrome) -> Element<'a, Message> {
        let t = chrome.tokens;
        let seg = |label: String, msg: Message, corners: border::Radius| {
            chrome
                .button(label, theme::segment(t, corners))
                .padding([4.0, SEGMENT_PADDING])
                .on_press(msg)
        };
        let [smaller, size, larger] = self.zoom_labels();
        let left = border::left(theme::SEGMENT_CORNER);
        let right = border::right(theme::SEGMENT_CORNER);
        container(
            row![
                seg(smaller, Message::Core(core::Message::ZoomOut), left),
                seg(size, Message::Core(core::Message::ZoomReset), 0.into()),
                seg(larger, Message::Core(core::Message::ZoomIn), right),
            ]
            .spacing(0),
        )
        .padding(ZOOM_OUTLINE)
        .style(theme::segment_group(t))
        .clip(true)
        .into()
    }

    /// The words on the buttons of [`Shell::zoom_group`].
    fn zoom_labels(&self) -> [String; 3] {
        let size = format!("{} pt", self.core.preferences().font_size);
        ["A\u{2212}".to_owned(), size, "A+".to_owned()]
    }

    /// How wide [`Shell::zoom_group`] is.
    fn zoom_width(&self, chrome: Chrome) -> f32 {
        let labels = self.zoom_labels();
        let segments = labels.iter().map(|label| chrome.width(label));
        segments.map(|w| w + 2.0 * SEGMENT_PADDING).sum::<f32>() + 2.0 * ZOOM_OUTLINE
    }

    /// Line and text operations (#54). A group heading, which has no operation, does
    /// nothing. The core changes the selection, or the whole text if there is
    /// none. Its `ApplyEdit` makes the same change in the buffer (#137). Its
    /// `RevealRange` then selects the changed text, or only moves the caret (#344).
    pub(super) fn select_text_op(&mut self, op: Option<core::TextOp>) -> Task<Message> {
        match op {
            Some(op) => self.text_operation(op),
            None => Task::none(),
        }
    }
}

/// A control of the toolbar with its width.
type Item<'a> = (f32, Element<'a, Message>);

/// The room left and right of the rows of the toolbar.
const BAR_PADDING: f32 = 8.0;
/// The width of the line between two groups of buttons.
const SEPARATOR: f32 = 1.0;
/// The room left and right of the words on a zoom button, and around the three.
const SEGMENT_PADDING: f32 = 9.0;
const ZOOM_OUTLINE: f32 = 1.0;

/// Put the controls of the toolbar into as many rows as `available` makes necessary,
/// each filled from the left (ADR-0056). Each item comes with its width. If everything
/// fits, there is one row.
fn wrap_items<'a>(items: Vec<Item<'a>>, available: f32, spacing: f32) -> Element<'a, Message> {
    let mut rows: Vec<Element<'a, Message>> = Vec::new();
    let mut current: Vec<Element<'a, Message>> = Vec::new();
    let mut used = 0.0f32;
    for (w, el) in items {
        let extra = if current.is_empty() { w } else { spacing + w };
        if !current.is_empty() && used + extra > available {
            rows.push(
                Row::with_children(std::mem::take(&mut current))
                    .spacing(spacing)
                    .align_y(iced::Alignment::Center)
                    .into(),
            );
            used = w;
            current.push(el);
        } else {
            used += extra;
            current.push(el);
        }
    }
    if !current.is_empty() {
        rows.push(
            Row::with_children(current)
                .spacing(spacing)
                .align_y(iced::Alignment::Center)
                .into(),
        );
    }
    Column::with_children(rows).spacing(spacing).into()
}

// ---- Line & text operations picker (#54) ----

/// The placeholder of the picker for line and text operations. Every entry is an action
/// and none stays chosen, so the picker looks like a menu and not like a setting.
const TEXT_OPS_PLACEHOLDER: &str = "Text ops…";

/// An entry of that picker: the heading of a group, as in the language picker
/// ([`group_header`]), or an operation and the words it is listed with.
#[derive(Debug, Clone, Copy, PartialEq)]
enum TextEntry {
    Heading(&'static str),
    Op(&'static str, core::TextOp),
}

impl TextEntry {
    fn op(self) -> Option<core::TextOp> {
        match self {
            TextEntry::Heading(_) => None,
            TextEntry::Op(_, op) => Some(op),
        }
    }
}

impl fmt::Display for TextEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TextEntry::Heading(name) => f.write_str(&group_header(name)),
            TextEntry::Op(label, _) => f.write_str(label),
        }
    }
}

const fn sort(descending: bool, case_insensitive: bool) -> core::TextOp {
    core::TextOp::SortLines {
        descending,
        case_insensitive,
    }
}

const TAB_WIDTH: usize = core::textops::DEFAULT_TAB_WIDTH;

/// The entries of that picker.
const TEXT_OPS: &[TextEntry] = {
    use TextEntry::{Heading, Op};
    use core::TextOp::*;
    &[
        Heading("Sort"),
        Op("Sort Lines A→Z", sort(false, false)),
        Op("Sort Lines Z→A", sort(true, false)),
        Op("Sort Lines A→Z (ignore case)", sort(false, true)),
        Op("Sort Lines Z→A (ignore case)", sort(true, true)),
        Heading("Lines"),
        Op("Reverse Lines", ReverseLines),
        Op("Remove Duplicate Lines", RemoveDuplicateLines),
        Op("Remove Blank Lines", RemoveBlankLines),
        Heading("Case"),
        Op("UPPERCASE", Uppercase),
        Op("lowercase", Lowercase),
        Op("Title Case", TitleCase),
        Op("tOGGLE cASE", ToggleCase),
        Heading("Whitespace"),
        Op("Trim Trailing Whitespace", TrimTrailingWhitespace),
        Op("Tabs → Spaces", TabsToSpaces { width: TAB_WIDTH }),
        Op("Spaces → Tabs", SpacesToTabs { width: TAB_WIDTH }),
    ]
};

/// What picking the text operation `label` sends.
#[cfg(test)]
pub(crate) fn text_op(label: &str) -> Message {
    let entry = TEXT_OPS.iter().find(|entry| entry.to_string() == label);
    Message::SelectTextOp(Some(entry.and_then(|entry| entry.op()).expect(label)))
}

/// How wide the picker is: its widest entry at the text size of a dropdown, and what iced
/// puts around it, which is the padding of a `pick_list` and room for the arrow, as wide
/// as the text is high.
fn text_ops_width(chrome: Chrome) -> f32 {
    let entries = TEXT_OPS.iter().map(ToString::to_string);
    let words = entries.chain([TEXT_OPS_PLACEHOLDER.to_owned()]);
    let widest = words
        .map(|words| chrome.picker_text_width(&words))
        .fold(0.0, f32::max);
    widest + PICKER_TEXT_SIZE + button::DEFAULT_PADDING.left + button::DEFAULT_PADDING.x()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;

    #[test]
    fn every_text_operation_in_the_list_does_what_it_says_and_headers_do_nothing() {
        // Every entry of the picker does what it says.
        let ops = [
            ("Sort Lines A→Z", "b\nC\na", "C\na\nb"),
            ("Sort Lines Z→A", "b\nC\na", "b\na\nC"),
            ("Sort Lines A→Z (ignore case)", "b\nC\na", "a\nb\nC"),
            ("Sort Lines Z→A (ignore case)", "b\nC\na", "C\nb\na"),
            ("Reverse Lines", "b\nC\na", "a\nC\nb"),
            ("Remove Duplicate Lines", "a\n\na", "a\n"),
            ("Remove Blank Lines", "a\n\na", "a\na"),
            ("UPPERCASE", "aBc d", "ABC D"),
            ("lowercase", "aBc d", "abc d"),
            ("Title Case", "aBc d", "Abc D"),
            ("tOGGLE cASE", "aBc d", "AbC D"),
            ("Trim Trailing Whitespace", " a ", " a"),
            ("Tabs → Spaces", "\ta", "    a"),
            ("Spaces → Tabs", "    a", "\ta"),
        ];
        let (headers, entries): (Vec<TextEntry>, Vec<TextEntry>) =
            TEXT_OPS.iter().partition(|entry| entry.op().is_none());
        let labels: Vec<String> = entries.iter().map(ToString::to_string).collect();
        assert_eq!(labels, ops.map(|(label, ..)| label));
        for (entry, (label, text, result)) in entries.into_iter().zip(ops) {
            assert_eq!(entry.op().expect(label).apply(text), result, "{label}");
        }
        let headings: Vec<String> = headers.iter().map(ToString::to_string).collect();
        assert_eq!(
            headings,
            ["Sort", "Lines", "Case", "Whitespace"].map(group_header)
        );
        // A heading does nothing.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("b\na")));
        let _ = shell.update(Message::SelectTextOp(None));
        assert_eq!(shell.core.active_doc().content(), "b\na");
    }

    #[test]
    fn zoom_messages_change_the_core_font_size_without_touching_the_buffer() {
        // Zooming only changes the font size in the core (#35). The editor buffer must
        // not be built again or emptied, so text that was typed is still there
        // afterwards.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("keep me")));
        let base = shell.core.preferences().font_size;

        let _ = shell.update(Message::Core(core::Message::ZoomIn));
        assert_eq!(shell.core.preferences().font_size, base + 1);
        let _ = shell.update(Message::Core(core::Message::ZoomReset));
        assert_eq!(
            shell.core.preferences().font_size,
            core::State::DEFAULT_FONT_SIZE
        );

        // The text and the dirty flag are as before.
        assert_text_and_caret_kept(&shell);
        assert!(shell.core.active_doc().dirty());
    }

    #[test]
    fn wrap_toggle_flips_core_state_without_touching_the_buffer() {
        // The Wrap button only changes the setting in the core (#34). As with zooming,
        // the text that was typed has to stay.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("keep me")));
        assert!(!shell.core.preferences().word_wrap, "starts off");

        let _ = shell.update(Message::Core(core::Message::ToggleWordWrap));
        assert!(shell.core.preferences().word_wrap);
        let _ = shell.update(Message::Core(core::Message::ToggleWordWrap));
        assert!(!shell.core.preferences().word_wrap);

        // The text and the dirty flag are as before, and the view can be built with and
        // without word wrap.
        assert_text_and_caret_kept(&shell);
        assert!(shell.core.active_doc().dirty());
        let _ = shell.view();
        let _ = shell.update(Message::Core(core::Message::ToggleWordWrap));
        let _ = shell.view();
    }

    // ---- Line numbers (#41) ----

    #[test]
    fn line_numbers_toggle_flips_core_state_and_the_view_still_builds() {
        // The "#" button only changes the setting in the core, like Wrap, and the text
        // has to stay. At the start the line numbers show.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("keep me")));
        assert!(shell.core.preferences().show_line_numbers, "starts on");

        let _ = shell.update(Message::Core(core::Message::ToggleLineNumbers));
        assert!(!shell.core.preferences().show_line_numbers);
        let _ = shell.view(); // the view without line numbers can be built
        let _ = shell.update(Message::Core(core::Message::ToggleLineNumbers));
        assert!(shell.core.preferences().show_line_numbers);
        let _ = shell.view(); // the view with line numbers can be built

        assert_text_and_caret_kept(&shell);
        assert!(shell.core.active_doc().dirty());
    }
}

#[cfg(test)]
mod ui_tests {
    use super::*;
    use crate::test_support::ui::*;
    use iced_test::simulator;

    #[test]
    fn clicking_new_opens_a_second_tab() {
        let (mut shell, _) = Shell::new();
        assert_eq!(shell.core.docs.len(), 1, "starts with one tab");

        let mut ui = simulator(shell.view());
        ui.click("New").expect("the New toolbar button");
        send(ui.into_messages(), &mut shell);

        assert_eq!(shell.core.docs.len(), 2, "New opened a second tab");
    }

    /// What the list sends is the operation of the entry, and not its words (#257).
    #[test]
    fn picking_a_text_operation_sends_the_operation() {
        let (shell, _) = Shell::new();
        let mut ui = simulator(shell.view());
        let find = ui.find("Find").expect("Find").bounds();
        let picker = iced::Point::new(find.x + find.width + 40.0, find.center_y());
        click_at(&mut ui, picker);
        // The second entry of the list, below its heading.
        click_at(&mut ui, picker + iced::Vector::new(0.0, 57.0));
        let sorted = core::TextOp::SortLines {
            descending: false,
            case_insensitive: false,
        };
        let messages = sent(ui);
        assert!(
            matches!(messages[..], [Message::SelectTextOp(Some(op))] if op == sorted),
            "{messages:?}"
        );
    }

    /// The widths used to be guessed, too generously (#254).
    #[test]
    fn buttons_that_fit_stay_in_one_row() {
        let (mut shell, _) = Shell::new();
        let size = iced::Size::new(1240.0, 768.0);
        let _ = shell.update(Message::WindowResized(size.width));
        let mut ui = iced_test::Simulator::with_size(iced::Settings::default(), size, shell.view());
        let [first, last] = ["New", "About"].map(|label| ui.find(label).expect(label).bounds());
        assert_eq!(first.center_y(), last.center_y(), "{first:?} {last:?}");
    }

    /// The zoom buttons start inside the outline around them, and the ones at its ends
    /// follow its round corners. Otherwise they cover it (#253).
    #[test]
    fn the_zoom_buttons_leave_their_outline_visible() {
        use iced::widget::button::Status;
        use iced_test::selector::Candidate;

        let t = theme::LIGHT;
        let outline = theme::segment_group(t)(&iced::Theme::Light).border;

        // Goes through all widgets and keeps the boxes: the outline is the first one, and
        // the row of buttons in it the second.
        let mut boxes = Vec::new();
        let (shell, _) = Shell::new();
        let _ = simulator(shell.zoom_group(shell.chrome())).find(|found: Candidate<'_>| {
            if let Candidate::Container { bounds, .. } = found {
                boxes.push(bounds);
            }
            None::<()>
        });
        let inset = boxes[1].position() - boxes[0].position();
        assert_eq!(inset, iced::Vector::new(outline.width, outline.width));

        let corners = border::left(theme::SEGMENT_CORNER);
        let button = theme::segment(t, corners)(&iced::Theme::Light, Status::Active);
        let inside = border::left(outline.radius.top_left - outline.width);
        assert_eq!(button.border.radius, inside);
    }
}
