//! The menu that a right click on the text opens (#97 item 3, ADR-0302): Cut, Copy, Paste and
//! Select All, and what Cut, Copy and Paste do. The arms in `dispatch` that open and close the
//! menu and select all are short and stay there.

use super::{Chrome, Message, Shell, text_editor, theme};
use crate::chrome::lifted;
use crate::clipboard_text::for_clipboard;
use iced::widget::{column, container, scrollable};
use iced::{Element, Fill, Length, Point, Task};

impl Shell {
    /// The right-click menu of the editor (#97 item 3, ADR-0302): a card with cut,
    /// copy, paste and select all. `anchor` is where the click was, counted from the
    /// editor's top left corner. Each button does its action and closes the menu.
    pub(super) fn context_menu_card(&self, chrome: Chrome, anchor: Point) -> Element<'_, Message> {
        let t = chrome.tokens;
        let item = |label: &'static str, msg: Message| {
            chrome
                .button(label, theme::ghost(t))
                .width(Fill)
                .on_press(msg)
        };
        // In a low window the card gets less room than it needs, and the entries scroll.
        let card = container(scrollable(
            column![
                item("Cut", Message::ContextCut),
                item("Copy", Message::ContextCopy),
                item("Paste", Message::ContextPaste(None)),
                item("Select All", Message::ContextSelectAll),
            ]
            .spacing(2),
        ))
        .padding(4)
        .width(Length::Fixed(160.0))
        .style(theme::card(t));
        lifted(card, anchor - Point::ORIGIN)
    }

    /// Copy the selection to the clipboard. If nothing is selected, only close
    /// the menu.
    pub(super) fn context_copy(&mut self) -> Task<Message> {
        self.context_menu = None;
        match self.active_editor().selection() {
            Some(sel) if !sel.is_empty() => {
                iced::clipboard::write(for_clipboard(sel, cfg!(windows)))
            }
            _ => Task::none(),
        }
    }

    /// Cut: copy the selection, then delete it as an ordinary edit. So this
    /// closes an error banner and can be undone, like deleting with the
    /// keyboard. If nothing is selected, only close the menu.
    pub(super) fn context_cut(&mut self) -> Task<Message> {
        self.context_menu = None;
        match self.active_editor().selection() {
            Some(sel) if !sel.is_empty() => {
                let copy = iced::clipboard::write(for_clipboard(sel, cfg!(windows)));
                let delete = self.dispatch(Message::Edit(text_editor::Action::Edit(
                    text_editor::Edit::Delete,
                )));
                Task::batch([copy, delete])
            }
            _ => Task::none(),
        }
    }

    /// Send the text the same way as Ctrl+V, so that it is one step to undo. If
    /// the clipboard is empty or cannot be read, there is nothing to paste.
    pub(super) fn context_paste(&mut self, text: Option<String>) -> Task<Message> {
        self.context_menu = None;
        let may_paste = self.pickers == 0;
        match text.filter(|text| may_paste && !text.is_empty()) {
            Some(text) => self.dispatch(Message::Edit(text_editor::Action::Edit(
                text_editor::Edit::Paste(std::sync::Arc::new(text)),
            ))),
            None => Task::none(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;

    /// What `task` does with the clipboard first, without doing it.
    fn clipboard_action(task: Task<Message>) -> Option<iced_test::runtime::clipboard::Action> {
        use iced_test::futures::futures::executor::block_on_stream;
        use iced_test::runtime::{Action, task::into_stream};
        block_on_stream(into_stream(task)?).find_map(|action| match action {
            Action::Clipboard(action) => Some(action),
            _ => None,
        })
    }

    // ---- Editor context menu (#97 item 3) ----
    // What its messages do: the edits in the buffer, and whether the menu is open. Reading
    // and writing the clipboard are `Task`s, which never run in these tests, so no real
    // clipboard is touched. Opening it with the mouse is in `ui_tests`.

    #[test]
    fn right_click_opens_the_menu_and_every_action_closes_it() {
        // A right-click opens the menu. Every action closes it, and so does a click
        // somewhere else.
        let (mut shell, _) = Shell::new();
        assert!(shell.context_menu.is_none(), "the menu starts hidden");
        for action in [
            Message::MenusDismissed,
            Message::ContextCopy,
            Message::ContextCut,
            Message::ContextPaste(None),
            Message::ContextSelectAll,
        ] {
            let _ = shell.update(Message::ContextMenuOpened(Point::ORIGIN));
            assert!(shell.context_menu.is_some(), "right-click shows the menu");
            let _ = shell.update(action);
            assert!(shell.context_menu.is_none(), "the action closes the menu");
        }
    }

    #[test]
    fn cut_copy_and_paste_close_the_menu_after_they_did_something_too() {
        let (mut shell, _) = Shell::new();
        for action in [
            Message::ContextCopy,
            Message::ContextCut,
            Message::ContextPaste(Some("pasted".to_string())),
        ] {
            let _ = shell.update(Message::Edit(paste("text")));
            let _ = shell.update(Message::Edit(text_editor::Action::SelectAll));
            let _ = shell.update(Message::ContextMenuOpened(Point::ORIGIN));
            let _ = shell.update(action.clone());
            assert!(shell.context_menu.is_none(), "{action:?}");
        }
    }

    #[test]
    fn context_select_all_selects_the_whole_buffer() {
        // Select All in the menu uses the widget's own `SelectAll`, so the whole text
        // has to be selected afterwards.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("pick me")));
        let _ = shell.update(Message::ContextMenuOpened(Point::ORIGIN));
        let _ = shell.update(Message::ContextSelectAll);
        assert_eq!(
            shell.active_editor().selection().as_deref(),
            Some("pick me")
        );
    }

    #[test]
    fn context_paste_inserts_the_clipboard_through_the_core_edit_path() {
        // The text from the clipboard goes in as one ordinary edit: at the caret, *and*
        // it reaches the core as `Edited`, so it can be undone like text that was
        // typed. A clipboard that is empty or cannot be read changes nothing.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("start ")));
        let _ = shell.update(Message::ContextPaste(Some("END".to_string())));
        assert_eq!(shell.active_editor().text().trim_end(), "start END");
        // The core has the same text as the widget. Without that, the paste could not
        // be undone.
        assert_eq!(shell.core.active_doc().content().trim_end(), "start END");

        // With all of it selected, an empty paste could take the selection away.
        let _ = shell.update(Message::Edit(text_editor::Action::SelectAll));
        let before = shell.active_editor().text();
        let _ = shell.update(Message::ContextPaste(None));
        let _ = shell.update(Message::ContextPaste(Some(String::new())));
        assert_eq!(
            shell.active_editor().text(),
            before,
            "an empty paste does nothing"
        );
    }

    #[test]
    fn context_cut_deletes_the_selection_while_copy_leaves_it() {
        // Cut copies the selected text and deletes it. Copy leaves the text alone. If
        // nothing is selected, Cut must do nothing. Above all it must not delete the
        // character at the caret.
        use iced_test::runtime::clipboard::Action::Write;
        let copied = |task| match clipboard_action(task) {
            Some(Write { contents, .. }) => contents,
            other => panic!("nothing is copied: {other:?}"),
        };
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("keepcut")));

        // Nothing selected, and the caret is before the "k": Cut must not change the text.
        let _ = shell.update(Message::Edit(text_editor::Action::Move(
            text_editor::Motion::DocumentStart,
        )));
        let _ = shell.update(Message::ContextCut);
        assert_eq!(
            shell.active_editor().text().trim_end(),
            "keepcut",
            "cut does nothing if nothing is selected"
        );

        // With a selection, Copy leaves the text as it is.
        let _ = shell.update(Message::Edit(text_editor::Action::SelectAll));
        assert_eq!(copied(shell.update(Message::ContextCopy)), "keepcut");
        assert_eq!(
            shell.active_editor().text().trim_end(),
            "keepcut",
            "copy leaves the buffer"
        );

        // With a selection, Cut removes it. The clipboard then has the only copy.
        let _ = shell.update(Message::Edit(text_editor::Action::SelectAll));
        assert_eq!(copied(shell.update(Message::ContextCut)), "keepcut");
        assert_eq!(
            shell.active_editor().text().trim_end(),
            "",
            "cut deletes the selection"
        );

        // #358: lines go out as the system's programs expect them.
        let _ = shell.update(Message::Edit(paste("one\ntwo")));
        let _ = shell.update(Message::Edit(text_editor::Action::SelectAll));
        let lines = if cfg!(windows) {
            "one\r\ntwo"
        } else {
            "one\ntwo"
        };
        assert_eq!(copied(shell.update(Message::ContextCopy)), lines);
        assert_eq!(copied(shell.update(Message::ContextCut)), lines);
    }
}

#[cfg(test)]
mod ui_tests {
    use super::*;
    use crate::keyboard;
    use crate::test_support::ui::*;
    use iced::Vector;
    use iced_test::Simulator;

    /// Its place is counted from the corner of the editor. The line numbers are part of that.
    #[test]
    fn a_right_click_opens_the_menu_at_the_pointer() {
        let (mut shell, _) = Shell::new();
        let text = Simulator::new(shell.view())
            .find(iced_test::selector::id(keyboard::TEXT))
            .expect("the text")
            .bounds();
        for (what, from_the_corner) in [
            ("the text", Vector::new(300.0, 200.0)),
            ("a line number", Vector::new(4.0, 12.0)),
        ] {
            let pointer = text.position() + from_the_corner;
            let mut ui = Simulator::new(shell.view());
            click_with(&mut ui, pointer, iced::mouse::Button::Right);
            send(sent(ui), &mut shell);
            let in_the_editor = pointer - Vector::new(text.x, text.y);
            assert_eq!(shell.context_menu, Some(in_the_editor), "{what}");
            let _ = shell.update(Message::MenusDismissed);
        }
    }

    /// It begins at the pointer. If there is not enough room, it ends there, and if there is
    /// not enough on that side either, it begins at the edge of the window (#230).
    #[test]
    fn the_right_click_menu_is_not_cut_off_at_the_edge_of_the_window() {
        use iced::Size;

        fn window(shell: &Shell, width: f32) -> Simulator<'_, Message> {
            let size = Size::new(width, 768.0);
            Simulator::with_size(iced::Settings::default(), size, shell.view())
        }

        let (mut shell, _) = Shell::new();
        // The width of the window, the pointer in it, and where a menu of this size begins.
        type Begins = fn(Size) -> (f32, f32);
        let cases: [(f32, (f32, f32), Begins); 5] = [
            (1024.0, (400.0, 300.0), |_| (400.0, 300.0)),
            (1024.0, (1000.0, 300.0), |menu| (1000.0 - menu.width, 300.0)),
            (1024.0, (400.0, 700.0), |menu| (400.0, 700.0 - menu.height)),
            (1024.0, (1000.0, 700.0), |menu| {
                (1000.0 - menu.width, 700.0 - menu.height)
            }),
            (300.0, (150.0, 600.0), |_| (0.0, 600.0)),
        ];
        for (width, pointer, begins) in cases {
            let _ = shell.update(Message::WindowResized(width));
            let text = window(&shell, width)
                .find(iced_test::selector::id(keyboard::TEXT))
                .expect("the text")
                .bounds();
            let in_the_text = Point::new(pointer.0 - text.x, pointer.1 - text.y);
            let _ = shell.update(Message::ContextMenuOpened(in_the_text));

            // `find` says where the entries were before the menu was moved, in the corner of
            // the text. The menu goes on below the last one as far as above the first one.
            let [first, last] = ["Cut", "Select All"].map(|entry| {
                let mut ui = window(&shell, width);
                ui.find(entry).expect(entry).bounds()
            });
            let margin = first.y - text.y;
            let menu = Size::new(160.0, last.y + last.height + margin - text.y);
            let (x, y) = begins(menu);
            let end = Point::new(x, y) + Vector::new(menu.width, menu.height);
            // The entries end 4 px from the edge of the menu.
            let corner = Vector::new(5.0, 5.0);
            let messages = [Point::new(x, y) + corner, end - corner].map(|place| {
                let mut ui = window(&shell, width);
                click_at(&mut ui, place);
                sent(ui)
            });
            assert!(
                matches!(
                    [&messages[0][..], &messages[1][..]],
                    [[Message::ContextCut], [Message::ContextSelectAll]]
                ),
                "the pointer at {pointer:?} in a window {width} wide: {messages:?}"
            );
            let _ = shell.update(Message::MenusDismissed);
        }
    }

    #[test]
    fn each_entry_sends_its_own_message() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::ContextMenuOpened(Point::ORIGIN));
        for (entry, message) in [
            ("Cut", "[ContextCut]"),
            ("Copy", "[ContextCopy]"),
            ("Paste", "[ContextPaste(None)]"),
            ("Select All", "[ContextSelectAll]"),
        ] {
            let mut ui = Simulator::new(shell.view());
            let place = ui.find(entry).expect(entry).bounds().center();
            click_at(&mut ui, place);
            assert_eq!(format!("{:?}", sent(ui)), message, "{entry}");
        }
    }

    /// The menu is never higher than the text area (#230).
    #[test]
    fn the_right_click_menu_scrolls_in_a_low_window() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::ContextMenuOpened(Point::ORIGIN));
        // Room for about two of the four entries.
        let low = iced::Size::new(1024.0, 300.0);
        let mut ui = Simulator::with_size(iced::Settings::default(), low, shell.view());
        let first = ui.find("Cut").expect("Cut").bounds().center();
        move_to(&mut ui, first);
        let _ = ui.simulate([wheel(-9.0)]);
        click_at(&mut ui, first + Vector::new(0.0, 40.0));
        let messages = sent(ui);
        assert!(
            matches!(messages[..], [Message::ContextSelectAll]),
            "{messages:?}"
        );
    }
}
