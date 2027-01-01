//! The row of tabs (#70): the tabs on the strip, the `▾ N more` button and the menu of the
//! tabs that do not fit, with a `×` on each tab. What the messages of a click do is not here:
//! their arms in `dispatch` are short enough to stay. Nor is what a tab keeps, such as its
//! text and caret.

use super::{Chrome, Message, Shell, core, theme};
use crate::chrome::lifted;
use crate::close_guard::{Closed, guard};
use iced::widget::{Space, button, column, container, row, scrollable};
use iced::{Element, Fill, Length, Vector};
use notepad_core::TabId;
use notepad_core::text::isolated;
use std::borrow::Cow;
use std::cell::Cell;
use std::collections::HashSet;

/// The sign on the button that closes a tab.
const CLOSE: &str = "\u{00d7}";

/// The room left and right of the two buttons of a tab, and between them.
const TAB_PADDING: f32 = 10.0;
const BUTTON_GAP: f32 = 2.0;

/// The room left and right of the words on `▾ N more`.
const MORE_PADDING: f32 = 10.0;

/// The words on the button for the `count` tabs that are not on the strip.
fn more(count: usize) -> String {
    format!("\u{25be} {count} more")
}

/// The tabs of one frame (#70): the name of each, which ones are on the strip and which
/// behind `▾ N more`. Worked out once per [`Shell::view`], for [`Shell::tab_strip`] and
/// for [`Shell::tabs_overflow_menu`] (ADR-0162). A tab without unsaved changes borrows
/// the document's title. Only a tab with changes needs its own string, for its
/// "•".
pub(super) struct TabSplit<'a> {
    /// The name of each tab, by tab index.
    names: Vec<Cow<'a, str>>,
    /// The tabs on the strip, in order.
    visible: Vec<usize>,
    /// The tabs in the overflow menu, in order.
    pub(super) overflow: Vec<usize>,
}

impl Shell {
    /// One tab (#70): a button to choose it, a `×` to close it, and a line of 2px along
    /// the top, which has the accent colour on the active tab. The two buttons only
    /// look like one, because iced does not allow a button inside a button. The active
    /// tab has the colour `tab_active_bg`, which equals `app_bg`, so it joins the
    /// editor right below it (ADR-0054).
    ///
    /// The width has to be set to `Shrink`. A column takes over `Fill` from its
    /// children, and the line along the top is `Fill`. Without `Shrink` every tab would
    /// get an equal share of the window, and in narrow tabs there would be no room for
    /// the `×`. With it, a tab is as wide as its name and the `×`, and the line still
    /// goes across the whole tab.
    ///
    /// `name` comes from the frame's [`TabSplit`]. For a tab without unsaved changes it
    /// is the borrowed title, so no new string is needed (#126), unless the name is not
    /// UTF-8.
    fn tab_widget<'a>(
        id: TabId,
        name: Cow<'a, str>,
        active: bool,
        chrome: Chrome,
        closed: &'a Cell<Option<Closed>>,
    ) -> Element<'a, Message> {
        let t = chrome.tokens;
        let strip = container(Space::new())
            .width(Fill)
            .height(Length::Fixed(2.0))
            .style(theme::tab_top(active, t));
        let body = container(
            row![
                chrome
                    .button(name, theme::tab_label(active, t))
                    .on_press(Message::TabSelected(id)),
                guard(
                    closed,
                    chrome
                        .button(CLOSE, theme::tab_close(t))
                        .on_press(Message::Core(core::Message::TabClosed(id))),
                ),
            ]
            .spacing(BUTTON_GAP)
            .align_y(iced::Alignment::Center)
            .padding([5.0, TAB_PADDING]),
        )
        .style(theme::tab_body(active, t));
        column![strip, body].width(Length::Shrink).into()
    }

    /// The name of each tab, and which tabs are on the strip and which in the overflow
    /// menu (#70, ADR-0055). The names are measured as [`Shell::tab_widget`] and the
    /// button of [`Shell::tab_strip`] will draw them (ADR-0326).
    /// [`Shell::view`] calls this once per frame and gives the result to
    /// [`Shell::tab_strip`] and [`Shell::tabs_overflow_menu`], so that both agree. While
    /// the menu is open, [`Shell::update`] calls it as well, to close it once all tabs fit.
    pub(super) fn tab_split(&self) -> TabSplit<'_> {
        let names: Vec<Cow<'_, str>> = self
            .core
            .docs
            .iter()
            .map(|doc| {
                // `dirty()` only reads flags (#126). Only the marker, and a name that
                // is not ASCII (#319), need a new string.
                if doc.dirty() {
                    Cow::Owned(format!("{} \u{2022}", isolated(doc.title())))
                } else {
                    isolated(doc.title())
                }
            })
            .collect();
        let chrome = self.chrome();
        // Each button has its padding on both sides, and so has the tab around its two.
        let button = button::DEFAULT_PADDING.x();
        let around = 2.0 * TAB_PADDING + 2.0 * button + BUTTON_GAP + chrome.width(CLOSE);
        let widths: Vec<f32> = names
            .iter()
            .map(|name| chrome.width(name) + around)
            .collect();
        // No `▾ N more` is wider than one that counts all tabs.
        let more_width = chrome.width(&more(names.len())) + 2.0 * MORE_PADDING;
        let (visible, overflow) =
            split_tabs_for_width(&widths, self.window_width, more_width, self.core.active);
        TabSplit {
            names,
            visible,
            overflow,
        }
    }

    /// The tab strip (#70): the tabs from the left, each as wide as its name needs.
    /// Those that do not fit are in [`Shell::tabs_overflow_menu`], which a `▾ N more`
    /// button opens (ADR-0055). The active tab is always on the strip. The strip is as
    /// wide as the window and has the colour `tabs_bg`, so the active tab (`app_bg`)
    /// stands out.
    pub(super) fn tab_strip<'a>(
        &'a self,
        chrome: Chrome,
        split: &TabSplit<'a>,
    ) -> Element<'a, Message> {
        let t = chrome.tokens;
        let active = self.core.active;
        let mut tabs = row![].spacing(0).align_y(iced::Alignment::Center);
        for &i in &split.visible {
            // Cloning a borrowed name only copies a pointer. Only the name of a tab
            // with unsaved changes, or one that is not ASCII, is a real `String` clone
            // (#126).
            tabs = tabs.push(Self::tab_widget(
                self.core.docs[i].id,
                split.names[i].clone(),
                i == active,
                chrome,
                &self.closed_by_click,
            ));
        }
        if !split.overflow.is_empty() {
            // In the accent colour while the menu is open, like the toggles in the
            // toolbar.
            tabs = tabs.push(
                chrome
                    .button_on_one_line(
                        more(split.overflow.len()),
                        theme::toggle(t, self.tabs_menu_open),
                    )
                    .padding([6.0, MORE_PADDING])
                    .on_press(Message::ToggleTabsMenu),
            );
        }
        container(tabs)
            .width(Fill)
            .style(theme::bar(t.tabs_bg))
            .into()
    }

    /// The menu with the tabs that do not fit on the strip (#70, ADR-0055), each with a
    /// button to choose it and a `×` to close it. `view` floats this card over the top
    /// right corner of the editor, so that it hangs below the `▾ N more` button. The
    /// card has a fixed width and cuts off longer names.
    pub(super) fn tabs_overflow_menu<'a>(
        &'a self,
        chrome: Chrome,
        split: &TabSplit<'a>,
    ) -> Element<'a, Message> {
        let t = chrome.tokens;
        let mut list = column![].spacing(2);
        for &i in &split.overflow {
            list = list.push(
                row![
                    chrome
                        .button(split.names[i].clone(), theme::ghost(t))
                        .width(Fill)
                        .on_press(Message::TabSelected(self.core.docs[i].id)),
                    guard(
                        &self.closed_by_click,
                        chrome
                            .button(CLOSE, theme::tab_close(t))
                            .on_press(Message::Core(core::Message::TabClosed(
                                self.core.docs[i].id
                            ))),
                    ),
                ]
                .spacing(4)
                .align_y(iced::Alignment::Center),
            );
        }
        // Limit the height of the card and let a longer list scroll inside it. `ROW_H`
        // is an estimate of the height of a row, and `MAX_H` is the limit.
        const ROW_H: f32 = 34.0;
        const MAX_H: f32 = 360.0;
        let list_h = (split.overflow.len() as f32 * ROW_H).min(MAX_H);
        // The scroll bar gets room beside the entries, or it would cover their `×`.
        let bar = scrollable::Scrollbar::default().spacing(4);
        let list = scrollable(list)
            .direction(scrollable::Direction::Vertical(bar))
            .height(Length::Fixed(list_h));
        let card = container(list)
            .padding(6)
            .width(Length::Fixed(260.0))
            .clip(true)
            .style(theme::card(t));
        // Put the card in the top right corner of the editor, a few pixels in, so that it
        // hangs below the `▾ N more` button.
        container(lifted(card, Vector::new(-8.0, 0.0)))
            .width(Fill)
            .align_x(iced::alignment::Horizontal::Right)
            .padding(iced::padding::top(4))
            .into()
    }
}

/// Decide which tabs go on the strip and which into the overflow menu (#70, ADR-0055).
/// Returns their indices as `(strip, menu)`. If all tabs fit into `avail`, all are on
/// the strip. If not, the strip is filled from the left up to `avail - reserve`, where
/// `reserve` is the room for the `▾` button. The `active` tab always gets a place: if it
/// does not fit after the tabs on the left, the tabs at the end make room for it. Only
/// numbers go in and come out, so tests need no window.
fn split_tabs_for_width(
    widths: &[f32],
    avail: f32,
    reserve: f32,
    active: usize,
) -> (Vec<usize>, Vec<usize>) {
    let n = widths.len();
    let total: f32 = widths.iter().sum();
    if total <= avail {
        return ((0..n).collect(), Vec::new());
    }
    let budget = (avail - reserve).max(0.0);
    let mut used = 0.0;
    let mut visible: Vec<usize> = Vec::new();
    for (i, &w) in widths.iter().enumerate() {
        if used + w <= budget {
            used += w;
            visible.push(i);
        } else {
            break;
        }
    }
    // The active tab has to be visible. If it does not fit after the tabs on the left, the
    // tabs at the end give up their places until it does.
    if !visible.contains(&active) {
        while used + widths[active] > budget {
            let Some(last) = visible.pop() else { break };
            used -= widths[last];
        }
        visible.push(active);
    }
    let shown: HashSet<usize> = visible.iter().copied().collect();
    let overflow: Vec<usize> = (0..n).filter(|i| !shown.contains(i)).collect();
    (visible, overflow)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;
    use proptest::prelude::*;

    // ---- Tab-strip overflow (#70) ----

    #[test]
    fn tab_overflow_splits_inline_vs_dropdown_and_keeps_active_visible() {
        // Five tabs of 100px each in a strip of 250px. The `▾` button takes 40px, which
        // leaves 210px, so two tabs fit.
        let widths = [100.0_f32; 5];

        // The active tab is one of those that fit: two are on the strip, three in the
        // menu.
        let (visible, overflow) = split_tabs_for_width(&widths, 250.0, 40.0, 0);
        assert_eq!(visible, vec![0, 1], "two 100px tabs fit the 210px budget");
        assert_eq!(
            overflow,
            vec![2, 3, 4],
            "the rest collapse into the dropdown"
        );

        // The active tab does not fit after tab 0. Tab 1 gives up its place to it, as
        // the tabs at the end do. Otherwise nobody could see which tab is active.
        let (visible, overflow) = split_tabs_for_width(&widths, 250.0, 40.0, 4);
        assert!(visible.contains(&4), "the active tab is always kept inline");
        assert_eq!(visible, vec![0, 4]);
        assert_eq!(overflow, vec![1, 2, 3]);

        // With 310px a third tab would fit, but then there would be no room for the `▾`
        // button, and nobody could reach the other two.
        let (visible, overflow) = split_tabs_for_width(&widths, 310.0, 40.0, 0);
        assert_eq!((visible, overflow), (vec![0, 1], vec![2, 3, 4]));

        // All tabs just fit: all are on the strip and none in the menu, so there is no
        // button that needs room.
        let (visible, overflow) = split_tabs_for_width(&widths, 500.0, 40.0, 3);
        assert_eq!(visible, vec![0, 1, 2, 3, 4]);
        assert!(overflow.is_empty(), "no dropdown when the tabs all fit");
    }

    proptest! {
        /// Whatever the widths, the window and the active tab, every tab is in one list, the
        /// active one is on the strip, and the strip fits unless it holds the active tab
        /// only. No tab is left out while the next one in order would still fit (#648).
        #[test]
        fn the_strip_keeps_the_active_tab_and_as_many_others_as_fit(
            widths in prop::collection::vec((20u32..=400).prop_map(|w| w as f32), 1..=12),
            avail in (0u32..=1500).prop_map(|w| w as f32),
            reserve in (0u32..=200).prop_map(|w| w as f32),
            pick in any::<prop::sample::Index>(),
        ) {
            let n = widths.len();
            let active = pick.index(n);
            let (visible, overflow) = split_tabs_for_width(&widths, avail, reserve, active);

            let mut all: Vec<usize> = visible.iter().chain(&overflow).copied().collect();
            all.sort_unstable();
            prop_assert_eq!(all, (0..n).collect::<Vec<_>>(), "each tab is in one list");
            prop_assert!(visible.contains(&active), "the active tab is on the strip");

            let total: f32 = widths.iter().sum();
            let budget = (avail - reserve).max(0.0);
            let shown: f32 = visible.iter().map(|&i| widths[i]).sum();
            if total > avail {
                prop_assert!(
                    shown <= budget || visible == [active],
                    "the strip is {shown} wide, the budget {budget}: {visible:?}"
                );
                // The first tab left out, with the next one in order added, would not fit.
                // (A single tab wider than the window has nothing left out.)
                if let Some(&next) = overflow.first() {
                    prop_assert!(
                        shown + widths[next] > budget,
                        "tab {next} was left out although it fits: {visible:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_name_of_a_saved_tab_is_not_copied_and_an_unsaved_one_gets_a_dot() {
        // `tab_split` runs once per frame (#126). The name of a tab without unsaved
        // changes has to be the document's own title, borrowed. Only a name with the
        // "•", or one that is not ASCII, may be a new string. The `Cow` variant tells
        // which it is.
        let (mut shell, _) = Shell::new();
        open_file(&mut shell, "/tmp/clean.txt", "clean");
        let _ = shell.update(Message::Core(core::Message::NewTab));
        let _ = shell.update(Message::Edit(paste("x")));
        let split = shell.tab_split();
        assert_eq!(split.names.len(), 2);
        assert!(
            matches!(split.names[0], Cow::Borrowed("clean.txt")),
            "a clean tab borrows its title: {:?}",
            split.names[0]
        );
        assert!(
            matches!(&split.names[1], Cow::Owned(name) if name == "Untitled \u{2022}"),
            "a dirty tab owns its marked name: {:?}",
            split.names[1]
        );
        // Both fit into the default width: both are on the strip and none is in the
        // menu.
        assert_eq!(split.visible, vec![0, 1]);
        assert!(split.overflow.is_empty());
    }
}

#[cfg(test)]
mod ui_tests {
    use super::*;
    use crate::keyboard::tests::{App, opened};
    use crate::test_support::{ui::*, *};
    use iced::Point;
    use iced_test::{Simulator, simulator};
    use std::time::Duration;

    #[test]
    fn clicking_the_close_button_in_a_tab_closes_a_clean_tab() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Core(core::Message::NewTab)); // two clean tabs
        assert_eq!(shell.core.docs.len(), 2);

        let mut ui = simulator(shell.view());
        // The first `×` in the view is the one that closes the first tab.
        ui.click("\u{00d7}").expect("an in-tab close glyph");
        send(ui.into_messages(), &mut shell);

        assert_eq!(shell.core.docs.len(), 1, "the close button closed a tab");
    }

    /// A tab before the clicked one can close before the click is handled, such as when a
    /// save is done (#543).
    #[test]
    fn a_click_on_a_tab_picks_that_tab_even_if_one_closes_first() {
        let clicked = |shell: &Shell| {
            let mut ui = simulator(shell.view());
            ui.click("file-1.txt").expect("the tab");
            sent(ui)
        };
        let mut shell = shell_with_ten_files();
        let click = clicked(&shell);
        let _ = shell.update(close_tab(&shell, 0));
        send(click, &mut shell);
        assert_eq!(shell.core.active_doc().title(), "file-1.txt");

        // The clicked tab itself can be gone, and then nothing happens.
        let mut shell = shell_with_ten_files();
        let click = clicked(&shell);
        let _ = shell.update(close_tab(&shell, 1));
        let active = shell.core.active_doc().id;
        send(click, &mut shell);
        assert_eq!(shell.core.active_doc().id, active);
    }

    /// The second click of a double-click lands on the `×` that has moved into the place of
    /// the first one (#542).
    #[test]
    fn a_second_click_on_a_close_button_in_the_same_place_does_nothing_for_a_moment() {
        let after = Duration::from_millis;
        let open = |app: &App| app.shell.core.docs.len();
        let mut app = App::start();
        for name in ["a.txt", "b.txt", "c.txt", "d.txt"] {
            app.send(opened(&format!("/no such folder/{name}"), "text"));
        }
        // The first `×` is the one of `a.txt`.
        let close = app.place_of("\u{00d7}");
        app.clicks_at(close);
        app.waits(after(120));
        app.clicks_at(close);
        assert_eq!(open(&app), 3, "a double-click");
        // The ignored click has not started the time again.
        app.waits(after(200));
        app.clicks_at(close);
        assert_eq!(open(&app), 2, "after 300 ms");
        // The `×` of another tab works at once.
        let other = close + (app.place_of("d.txt") - app.place_of("c.txt"));
        app.clicks_at(other);
        assert_eq!(open(&app), 1, "somewhere else");
    }

    /// Every entry of the menu has its `×` in the same column (#542).
    #[test]
    fn the_same_holds_in_the_menu_of_the_other_tabs() {
        let mut app = App::start();
        for i in 0..20 {
            app.send(opened(&format!("/no such folder/file-{i:02}.txt"), "text"));
        }
        app.send(Message::ToggleTabsMenu);
        let count = app.shell.core.docs.len();
        let first = app.shell.tab_split().overflow[0];
        let name = app.place_of(format!("file-{first:02}.txt").as_str());
        // The `×` is at the right end of the entry, in a card of a fixed width.
        let close = Point::new(1280.0 - 8.0 - 6.0 - 20.0, name.y);
        app.clicks_at(close);
        assert_eq!(
            app.shell.core.docs.len(),
            count - 1,
            "the click is on a `×`"
        );
        app.waits(Duration::from_millis(120));
        app.clicks_at(close);
        assert_eq!(app.shell.core.docs.len(), count - 1, "a double-click");
        app.waits(Duration::from_millis(350));
        app.clicks_at(close);
        assert_eq!(app.shell.core.docs.len(), count - 2, "after 300 ms");
    }

    /// A Chinese letter is about twice as wide as a Latin one (#648).
    #[test]
    fn with_long_chinese_names_the_button_for_more_tabs_stays_in_the_window() {
        let mut shell = Shell::new().0;
        for i in 0..4 {
            let name = format!("/tmp/{i}{}.txt", "\u{6f22}".repeat(20));
            let _ = shell.update(file_read(name, read_as(b"text")));
        }
        let size = iced::Size::new(1024.0, 768.0);
        let _ = shell.update(Message::WindowResized(size.width));
        let more = format!("\u{25be} {} more", shell.tab_split().overflow.len());
        let mut ui = Simulator::with_size(iced::Settings::default(), size, shell.view());
        let button = ui.find(more.as_str()).expect("the button").bounds();
        // Pushed out of the window, it has no width left.
        assert!(
            button.width > 40.0 && button.x + button.width <= size.width,
            "{button:?}"
        );
    }

    /// The active tab is wide and comes last. It takes the room of the tabs in front of it,
    /// and its `×` stays in the window, with the button for the others (#648).
    #[test]
    fn a_wide_active_tab_takes_the_room_of_as_many_tabs_as_it_needs() {
        use iced_test::selector::Candidate;

        let mut shell = Shell::new().0;
        for i in 0..9 {
            let _ = shell.update(file_read(format!("/tmp/short-{i}.txt"), read_as(b"text")));
        }
        let name = format!("/tmp/{}.txt", "\u{6f22}\u{5b57}".repeat(7));
        let _ = shell.update(file_read(name, read_as(b"text")));
        let size = iced::Size::new(1024.0, 768.0);
        let _ = shell.update(Message::WindowResized(size.width));
        let more = format!("\u{25be} {} more", shell.tab_split().overflow.len());
        let mut ui = Simulator::with_size(iced::Settings::default(), size, shell.view());
        let button = ui.find(more.as_str()).expect("the button").bounds();
        // The `×` of the active tab is the rightmost one on the strip.
        let mut closes = Vec::new();
        let _ = ui.find(|found: Candidate<'_>| {
            if let Candidate::Text {
                content: "\u{00d7}",
                bounds,
                ..
            } = found
            {
                closes.push(bounds);
            }
            None::<()>
        });
        let close = closes
            .into_iter()
            .max_by(|a, b| a.x.total_cmp(&b.x))
            .expect("a close button");
        assert!(
            button.width > 40.0 && button.x + button.width <= size.width,
            "the button: {button:?}"
        );
        assert!(
            close.width > 0.0 && close.x >= 0.0 && close.x + close.width <= size.width,
            "the close button of the active tab: {close:?}"
        );
    }

    /// The button stands in the middle of the strip, and stays on one line also if the
    /// active tab leaves it too little room (#252).
    #[test]
    fn the_button_for_more_tabs_is_in_line_with_the_tabs() {
        let mut shell = shell_with_ten_files();
        let label = |shell: &Shell| format!("\u{25be} {} more", shell.tab_split().overflow.len());
        let mut ui = simulator(shell.view());
        let tab = ui.find("file-9.txt").expect("the active tab").bounds();
        let more = ui
            .find(label(&shell).as_str())
            .expect("the button")
            .bounds();
        // The line of 2 px along the top of a tab puts its name 1 px below the middle.
        assert_eq!(more.center_y() + 1.0, tab.center_y(), "{more:?} {tab:?}");
        drop(ui);

        let name = format!("/tmp/{}.txt", "m".repeat(36));
        let _ = shell.update(file_read(name, read_as(b"text")));
        let size = iced::Size::new(600.0, 768.0);
        let _ = shell.update(Message::WindowResized(size.width));
        let mut ui = Simulator::with_size(iced::Settings::default(), size, shell.view());
        let squeezed = ui
            .find(label(&shell).as_str())
            .expect("the button")
            .bounds();
        assert_eq!(squeezed.height, more.height, "{squeezed:?}");
    }

    /// The scroll bar of the menu has room of its own beside the `×` of the entries (#252).
    #[test]
    fn the_scroll_bar_of_the_menu_covers_no_close_button() {
        use iced_test::selector::Candidate;

        let mut shell = shell_with_ten_files();
        for _ in 0..20 {
            let _ = shell.update(Message::Core(core::Message::NewTab));
        }
        let _ = shell.update(Message::ToggleTabsMenu);
        let mut right_ends = Vec::new();
        let mut ui = simulator(shell.view());
        let _ = ui.find(|found: Candidate<'_>| {
            if let Candidate::Text {
                content: "\u{00d7}",
                bounds,
                ..
            } = found
                && bounds.y > 190.0
            {
                right_ends.push(bounds.x + bounds.width);
            }
            None::<()>
        });
        assert!(right_ends.len() > 10, "{right_ends:?}");
        // The window is 1024 px wide, and the card, before it is moved 8 px to the left,
        // ends with it. It has 6 px of padding, the scroll bar is 10 px wide, and the
        // button 10 px around its sign.
        let clear = 1024.0 - 6.0 - 10.0 - 10.0;
        assert!(right_ends.iter().all(|&end| end <= clear), "{right_ends:?}");
    }

    #[test]
    fn the_wheel_scrolls_a_long_list_of_tabs() {
        let mut shell = shell_with_ten_files();
        for _ in 0..10 {
            let _ = shell.update(Message::Core(core::Message::NewTab));
        }
        let hidden = shell.tab_split().overflow[0];
        let _ = shell.update(Message::ToggleTabsMenu);
        // Choose what is at the place of the first entry after the `events`.
        let chosen_after = |events: Vec<iced::Event>| {
            let mut ui = simulator(shell.view());
            let name = format!("file-{hidden}.txt");
            let entry = ui.find(name.as_str()).expect("the entry").bounds();
            move_to(&mut ui, entry.center());
            let _ = ui.simulate(events);
            click_at(&mut ui, entry.center());
            match sent(ui)[..] {
                [Message::TabSelected(tab)] => index_of(&shell, tab),
                ref other => panic!("{other:?}"),
            }
        };
        assert_eq!(chosen_after(vec![]), hidden);
        assert!(chosen_after(vec![wheel(-3.0)]) > hidden);
    }

    #[test]
    fn the_active_tab_is_on_the_strip_even_if_it_is_the_last_one() {
        let shell = shell_with_ten_files();
        let split = shell.tab_split();
        assert!(!split.overflow.is_empty(), "not all of them fit");
        assert!(split.visible.contains(&shell.core.active));
    }

    #[test]
    fn choosing_a_tab_in_the_list_closes_the_list() {
        let mut shell = shell_with_ten_files();
        let _ = shell.update(Message::ToggleTabsMenu);
        let hidden = shell.tab_split().overflow[0];
        let _ = shell.update(select_tab(&shell, hidden));
        assert_eq!(shell.core.active, hidden);
        assert!(!shell.tabs_menu_open);
    }

    /// So that several tabs can be closed one after the other. When the last one is gone, no
    /// list is left that could take a click.
    #[test]
    fn closing_a_saved_tab_in_the_list_leaves_the_list_open() {
        let mut shell = shell_with_ten_files();
        let _ = shell.update(Message::ToggleTabsMenu);
        while let Some(&hidden) = shell.tab_split().overflow.first() {
            assert!(shell.tabs_menu_open);
            let _ = shell.update(close_tab(&shell, hidden));
        }

        let mut ui = simulator(shell.view());
        let _ = ui.click("New").expect("New");
        let messages = sent(ui);
        assert!(
            matches!(messages[..], [Message::Core(core::Message::NewTab)]),
            "{messages:?}"
        );
    }

    /// Otherwise it would lie on the text and take the next click, although nobody has
    /// opened it (#356).
    #[test]
    fn a_list_that_is_no_longer_needed_does_not_come_back_by_itself() {
        type MakeRoom = fn(&mut Shell);
        let ways: [(&str, MakeRoom); 2] = [
            ("closing the only tab in the list", |shell| {
                let hidden = shell.tab_split().overflow[0];
                let _ = shell.update(close_tab(shell, hidden));
            }),
            ("a save, which takes the \u{2022} off a name", |shell| {
                written(shell, shell.core.active_doc().id);
            }),
        ];
        for (what, make_room) in ways {
            let mut shell = shell_with_ten_files();
            // As wide as the ten names, so that one `•` is too much.
            let mut width = 600.0;
            while !shell.tab_split().overflow.is_empty() {
                width += 1.0;
                let _ = shell.update(Message::WindowResized(width));
            }
            let _ = shell.update(Message::Edit(paste("x")));
            assert_eq!(shell.tab_split().overflow.len(), 1, "one does not");

            let _ = shell.update(Message::ToggleTabsMenu);
            assert!(shell.tabs_menu_open);
            make_room(&mut shell);
            assert!(shell.tab_split().overflow.is_empty(), "{what}");
            assert!(!shell.tabs_menu_open, "{what}");

            while shell.tab_split().overflow.is_empty() {
                let _ = shell.update(Message::Core(core::Message::NewTab));
            }
            assert!(!shell.tabs_menu_open, "{what}");
        }
    }

    #[test]
    fn the_tabs_follow_the_size_of_the_window_and_more_lists_the_others() {
        let mut shell = shell_with_ten_files();
        let shows = |shell: &Shell, label: &str| {
            let size = iced::Size::new(shell.window_width, 768.0);
            let mut ui = Simulator::with_size(iced::Settings::default(), size, shell.view());
            ui.find(label).is_ok()
        };
        assert!(!shows(&shell, "file-7.txt"), "at first there is no room");
        let _ = shell.update(Message::WindowResized(4000.0));
        assert!(shows(&shell, "file-7.txt"), "a wide window has every tab");

        let _ = shell.update(Message::WindowResized(600.0));
        assert!(!shows(&shell, "file-2.txt"), "a narrow one does not");

        let more = format!("\u{25be} {} more", shell.tab_split().overflow.len());
        let size = iced::Size::new(600.0, 768.0);
        let mut ui = Simulator::with_size(iced::Settings::default(), size, shell.view());
        ui.click(more.as_str()).expect("the button");
        send(ui.into_messages(), &mut shell);
        assert!(shows(&shell, "file-2.txt"), "the menu lists it");
    }
}
