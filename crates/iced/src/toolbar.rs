//! The toolbar, the row of buttons at the top of the window: the file and edit buttons, the
//! list `Text ops…`, zoom, wrap, line numbers, theme and About (ADR-0056). What a button does
//! is not here, except for `Text ops…`: most send the core's message, Save As has its arm in
//! `dispatch`, Find is in `find_bar.rs` and About in `about.rs`.

use super::{Chrome, Message, Shell, core, theme};
use crate::chrome::group_header;
use iced::widget::{Column, Row, Space, container, pick_list, row};
use iced::{Element, Fill, Length, Task, border};
use std::fmt;
use std::sync::OnceLock;

impl Shell {
    /// The toolbar, in one row, or in more if the window is too narrow.
    pub(super) fn toolbar(&self, chrome: Chrome) -> Element<'_, Message> {
        let t = chrome.tokens;
        // The theme button (#36) names the theme it switches *to* (ADR-0167). Both
        // symbols, moon and sun, are in the built-in DejaVu Sans Mono. The 🌙 emoji is
        // not, so the moon is ☾.
        let theme_label = if self.core.preferences().theme == core::ThemeMode::Dark {
            "\u{2600} Light" // ☀, a click switches to light
        } else {
            "\u{263E} Dark" // ☾, a click switches to dark
        };
        // New, Open and Save are filled buttons, most others are plain ones (ghost).
        // The toggles below have the accent colour while they are on.
        let tb = |label: &'static str| chrome.button(label, theme::btn(t));
        let gh = |label: &'static str| chrome.button(label, theme::ghost(t));
        // A thin vertical line between groups of buttons.
        let sep = || {
            container(Space::new())
                .width(Length::Fixed(1.0))
                .height(Length::Fixed(20.0))
                .style(theme::bar(t.divider))
        };
        // The toolbar has two groups: file and edit actions, and the view toggles. Each
        // control comes with an estimate of its width, `GLYPH_W` for each character, as
        // on the tab strip. If the window is wide enough, both groups are in one row,
        // with the view group at the right end. If not, the controls go on in further
        // rows (ADR-0056).
        const GLYPH_W: f32 = 9.5;
        const BTN_CHROME: f32 = 28.0;
        const SEP_W: f32 = 13.0;
        const ZOOM_W: f32 = 168.0; // the three-button "A− 16 pt A+" group
        const PICKER_CHROME: f32 = 46.0; // pick_list padding + the arrow
        const SPACING: f32 = 6.0;
        let bw = |chars: usize| chars as f32 * GLYPH_W + BTN_CHROME;
        // A pick_list is as wide as its widest option, even while it shows the
        // placeholder.
        let picker_w = textop_widest_label() as f32 * GLYPH_W + PICKER_CHROME;
        let edit_items: Vec<(f32, Element<'_, Message>)> = vec![
            (
                bw(3),
                tb("New")
                    .on_press(Message::Core(core::Message::NewTab))
                    .into(),
            ),
            (
                bw(4),
                tb("Open")
                    .on_press(Message::Core(core::Message::OpenRequested))
                    .into(),
            ),
            (
                bw(4),
                tb("Save")
                    .on_press(Message::Core(core::Message::SaveRequested))
                    .into(),
            ),
            (bw(7), gh("Save As").on_press(Message::SaveAs).into()),
            (SEP_W, sep().into()),
            (
                bw(4),
                tb("Undo")
                    .on_press(Message::Core(core::Message::Undo))
                    .into(),
            ),
            (
                bw(4),
                tb("Redo")
                    .on_press(Message::Core(core::Message::Redo))
                    .into(),
            ),
            (
                // Find (#33), in the accent colour while the find bar is open.
                bw(4),
                chrome
                    .button("Find", theme::toggle(t, self.core.find.open))
                    .on_press(Message::ToggleFind)
                    .into(),
            ),
            (
                // Line and text operations (#54). Every entry is an action, so none is
                // ever shown as chosen and the placeholder stays. The action changes
                // the selection, or the whole document if nothing is selected.
                picker_w,
                chrome.dropdown(
                    pick_list(TEXT_OPS, None::<TextEntry>, |entry: TextEntry| {
                        Message::SelectTextOp(entry.op())
                    })
                    .placeholder(TEXT_OPS_PLACEHOLDER),
                ),
            ),
        ];
        let view_items: Vec<(f32, Element<'_, Message>)> = vec![
            // Zoom (#35): smaller, back to the normal size, larger, as one control.
            (ZOOM_W, self.zoom_group(chrome)),
            (
                // Word wrap (#34), in the accent colour while it is on.
                bw(4),
                chrome
                    .button("Wrap", theme::toggle(t, self.core.preferences().word_wrap))
                    .on_press(Message::Core(core::Message::ToggleWordWrap))
                    .into(),
            ),
            (
                // Line numbers (#41), in the accent colour while they show.
                bw(1),
                chrome
                    .button(
                        "#",
                        theme::toggle(t, self.core.preferences().show_line_numbers),
                    )
                    .on_press(Message::Core(core::Message::ToggleLineNumbers))
                    .into(),
            ),
            (
                // The theme button (#36), named after the theme it switches *to*.
                bw(theme_label.chars().count()),
                gh(theme_label)
                    .on_press(Message::Core(core::Message::ToggleTheme))
                    .into(),
            ),
            (
                // The About panel (#40), in the accent colour while it is open.
                bw(5),
                chrome
                    .button("About", theme::toggle(t, self.core.about_open()))
                    .on_press(Message::ToggleAbout)
                    .into(),
            ),
        ];
        // The width of a group in one row, with the gaps between its items.
        let group_w = |items: &[(f32, Element<'_, Message>)]| -> f32 {
            items.iter().map(|(w, _)| *w).sum::<f32>()
                + SPACING * items.len().saturating_sub(1) as f32
        };
        // Do both fit in one row? With a little to spare, so that the bar wraps just
        // before something would be cut off.
        let one_row = group_w(&edit_items) + SPACING + group_w(&view_items) + 20.0
            <= self.window_width.max(1.0);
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
            wrap_items(all, self.window_width.max(1.0) - 20.0, SPACING)
        };
        container(container(toolbar_rows).padding([6, 8]).width(Fill))
            .style(theme::bar(t.toolbar_bg))
            .width(Fill)
            .into()
    }

    /// The zoom control (`A− │ A │ A+`, #35): three [`theme::segment`] buttons side by
    /// side within one rounded border ([`theme::segment_group`]). The middle one shows
    /// the font size. A click on it sets the normal size again, like Ctrl+0 (#39).
    fn zoom_group(&self, chrome: Chrome) -> Element<'_, Message> {
        let t = chrome.tokens;
        let seg = |label: String, msg: Message, corners: border::Radius| {
            chrome
                .button(label, theme::segment(t, corners))
                .padding([4, 9])
                .on_press(msg)
        };
        let size = format!("{} pt", self.core.preferences().font_size);
        let left = border::left(theme::SEGMENT_CORNER);
        let right = border::right(theme::SEGMENT_CORNER);
        container(
            row![
                seg(
                    "A\u{2212}".to_owned(),
                    Message::Core(core::Message::ZoomOut),
                    left
                ),
                seg(size, Message::Core(core::Message::ZoomReset), 0.into()),
                seg("A+".to_owned(), Message::Core(core::Message::ZoomIn), right),
            ]
            .spacing(0),
        )
        .padding(1)
        .style(theme::segment_group(t))
        .clip(true)
        .into()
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

/// Put the controls of the toolbar into as many rows as `available` makes necessary,
/// each filled from the left (ADR-0056). Each item comes with an *estimate* of its
/// width, a little on the wide side, so that a row ends just before something would be
/// cut off. If everything fits, there is one row.
fn wrap_items<'a>(
    items: Vec<(f32, Element<'a, Message>)>,
    available: f32,
    spacing: f32,
) -> Element<'a, Message> {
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

/// The length of the longest label of [`TEXT_OPS`], in characters. The `pick_list`
/// is as wide as that label. Counted once (ADR-0162).
fn textop_widest_label() -> usize {
    static WIDEST: OnceLock<usize> = OnceLock::new();
    *WIDEST.get_or_init(|| {
        TEXT_OPS
            .iter()
            .map(|entry| entry.to_string().chars().count())
            .max()
            .unwrap_or(0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;

    #[test]
    fn the_widest_textop_label_matches_the_options() {
        // The toolbar works out the width of the text-ops picker from this number,
        // which is only counted once (#126). It has to be the length of the picker's
        // longest option.
        let expected = TEXT_OPS
            .iter()
            .map(|entry| entry.to_string().chars().count())
            .max()
            .expect("the picker has options");
        assert_eq!(textop_widest_label(), expected);
        assert_eq!(
            textop_widest_label(),
            "Sort Lines A\u{2192}Z (ignore case)".chars().count(),
            "the widest entry today"
        );
    }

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
