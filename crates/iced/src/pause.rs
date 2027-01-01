//! A pause before a question can be answered (#305, ADR-0273).
//!
//! A question often appears where another one was. Without the pause, the second click of a
//! double click would answer it.

use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget};
use iced::advanced::{layout, mouse, renderer};
use iced::{Element, Event, Length, Rectangle, Renderer, Size, Theme};
use iced::{touch, window};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::{Duration, Instant};

/// How long a question has to be on the screen before a click can answer it.
pub const PAUSE: Duration = Duration::from_millis(500);

/// Put the pause around `question`, which can be any message with buttons. `asked` is what it
/// says, and which document it is about if the words do not tell. When that changes, the question
/// moves, something is above it at the pointer, or the window comes to the front, the pause begins
/// again.
pub fn pause<'a, Message: 'a>(
    asked: impl Hash,
    question: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let mut hasher = DefaultHasher::new();
    asked.hash(&mut hasher);
    Element::new(Pause {
        question: question.into(),
        asked: hasher.finish(),
    })
}

struct Pause<'a, Message> {
    question: Element<'a, Message>,
    asked: u64,
}

/// What is remembered of the question from one event to the next.
struct State {
    asked: u64,
    place: Rectangle,
    seen: Seen,
    /// The button of the mouse last went down when the question could be answered.
    pressed: bool,
}

/// How long something has been on the screen. Only frames tell the time: iced does not say
/// when a click was made, and in a busy app that can be long ago.
#[derive(Clone, Copy)]
pub(crate) enum Seen {
    NotYet,
    /// The frame of this moment draws it. That can take a while.
    IsDrawn(Instant),
    /// It has been there at least since this moment.
    Since(Instant),
    /// The time was up in the frame of this moment. A click from before that, which has waited
    /// while the app was busy, comes before the next frame.
    LongEnough(Instant),
    /// The pause is over.
    Ready,
}

impl State {
    fn new(asked: u64, place: Rectangle) -> Self {
        State {
            asked,
            place,
            seen: Seen::NotYet,
            pressed: false,
        }
    }
}

impl Seen {
    /// The frame of the moment `now` is drawn. iced can announce the same one several times.
    pub(crate) fn after_frame(self, now: Instant, pause: Duration) -> Self {
        match self {
            Seen::NotYet => Seen::IsDrawn(now),
            Seen::IsDrawn(first) if first < now => Seen::Since(now),
            Seen::Since(seen) if seen + pause <= now => Seen::LongEnough(now),
            Seen::LongEnough(frame) if frame < now => Seen::Ready,
            unchanged => unchanged,
        }
    }

    /// When the next frame is needed.
    pub(crate) fn next_frame(self, pause: Duration) -> window::RedrawRequest {
        match self {
            Seen::NotYet | Seen::IsDrawn(_) | Seen::LongEnough(_) => {
                window::RedrawRequest::NextFrame
            }
            Seen::Since(seen) => window::RedrawRequest::At(seen + pause),
            Seen::Ready => window::RedrawRequest::Wait,
        }
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Pause<'_, Message> {
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        mut cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        // An open list, a menu or a panel is above the question at the pointer, so perhaps
        // nobody can read it yet.
        let is_hidden =
            matches!(cursor, mouse::Cursor::Levitating(at) if layout.bounds().contains(at));
        if is_hidden || state.place != layout.bounds() {
            *state = State::new(self.asked, layout.bounds());
        }
        match event {
            // Another window can have been above it until now.
            Event::Window(window::Event::Focused) => {
                *state = State::new(self.asked, layout.bounds());
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerPressed { .. }) => {
                state.pressed = matches!(state.seen, Seen::Ready);
            }
            // Without the pointer, the button is let go somewhere else, and does nothing.
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerLifted { .. })
                if !state.pressed =>
            {
                cursor = mouse::Cursor::Unavailable;
            }
            Event::Window(window::Event::RedrawRequested(now)) if !is_hidden => {
                state.seen = state.seen.after_frame(*now, PAUSE);
                shell.request_redraw_at(state.seen.next_frame(PAUSE));
            }
            _ => {}
        }
        self.question.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::new(self.asked, Rectangle::default()))
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        if state.asked != self.asked {
            *state = State::new(self.asked, state.place);
        }
        tree.diff_children(std::slice::from_ref(&self.question));
    }

    // The rest is only handed on.

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.question)]
    }

    fn size(&self) -> Size<Length> {
        self.question.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let question = self.question.as_widget_mut();
        question.layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let question = self.question.as_widget_mut();
        question.operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let question = self.question.as_widget();
        question.mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let question = self.question.as_widget();
        let tree = &tree.children[0];
        question.draw(tree, renderer, theme, style, layout, cursor, viewport);
    }
}

#[cfg(test)]
mod tests {
    use super::PAUSE;
    use crate::keyboard::tests::{App, changed_on_disk, click_at, moved, opened, tap};
    use crate::large_file::tests::long_line;
    use crate::test_support::{enc, select_tab};
    use crate::test_support::{file_read, file_read_again, read_as};
    use crate::test_support::{keep, onto_an_open_file, overwrite_click, overwrite_question};
    use crate::{CloseChoice, Message, OverwriteChoice, QuitChoice};
    use iced::{Event, Point, Vector, window};
    use iced_test::simulator::click;
    use notepad_core::io::NotSaved;
    use notepad_core::{self as core, Decode, DiskMeta, FileEncoding, FileToRead, TabId};
    use std::path::PathBuf;
    use std::time::Duration;

    /// The time between the two clicks of a slow double click.
    const DOUBLE_CLICK: Duration = Duration::from_millis(120);

    /// The path of a file that is not on this computer, so that nothing here is written.
    fn path(name: &str) -> String {
        format!("/no such folder/{name}")
    }

    impl App {
        /// Open a file with unsaved edits.
        fn opens(&mut self, name: &str) -> TabId {
            self.send(opened(&path(name), "text"));
            self.types("x");
            self.shell.core.active_doc().id
        }

        /// The first tab and a new one are saved as `name`, and Ctrl+S in the first one asks
        /// about that file. The window is drawn only after all of that, so that a question
        /// about another file takes the place of an open one with nothing in between.
        fn saves_behind_another_tab(&mut self, name: &str) {
            let pick = |id| {
                let path = Some(path(name).into());
                onto_an_open_file(Message::SavePicked { id, path })
            };
            let ids = self.shell.core.docs.iter().map(|doc| doc.id);
            let (first, next) = (self.shell.core.docs[0].id, ids.max().unwrap() + 1);
            self.carry_out(vec![
                pick(first),
                Message::Core(core::Message::NewTab),
                pick(next),
                select_tab(&self.shell, 0),
                Message::Core(core::Message::SaveRequested),
            ]);
            self.draws();
        }

        /// The same, and another program has changed the file.
        fn opens_changed(&mut self, name: &str) -> TabId {
            let id = self.opens(name);
            self.send(changed_on_disk(self));
            id
        }

        /// A click on the `×` of the tab at `index`.
        fn closes(&mut self, index: usize) {
            self.send(Message::Core(core::Message::TabClosed(
                self.shell.core.docs[index].id,
            )));
        }

        /// Close the tab `id` and save it. This is done when the write is.
        fn closes_and_saves(&mut self, id: TabId) {
            self.send(Message::Core(core::Message::TabClosed(id)));
            let choice = CloseChoice::Save;
            self.send(Message::CloseChoiceMade { id, choice });
        }

        /// What a click at `place` asks the app for, without doing it.
        fn asks_for(&mut self, place: Point) -> String {
            let messages = self.messages(&click_at(place).collect::<Vec<_>>());
            format!("{messages:?}")
        }

        /// Whether a click on `button` does something.
        fn answers(&mut self, button: &str) -> bool {
            let place = self.place_of(button);
            self.asks_for(place) != "[]"
        }
    }

    /// The write of the document `id` is done. It had the text `content`.
    fn saved(app: &App, id: TabId, content: &str) -> Message {
        let doc = app.shell.core.docs.iter().find(|doc| doc.id == id).unwrap();
        Message::Saved {
            id,
            path: doc.path.clone().unwrap(),
            content: content.to_string().into(),
            encoding: doc.encoding,
            result: Ok(DiskMeta {
                modified: None,
                len: 5,
                hash: 5,
            }),
        }
    }

    /// The write of the empty tab at `index` to `name` is done, or it has failed.
    fn ended(app: &App, index: usize, name: &str, is_done: bool) -> Message {
        let there = DiskMeta {
            modified: None,
            len: 0,
            hash: 0,
        };
        let failed = NotSaved::Failed("disk full".into());
        Message::Saved {
            id: app.shell.core.docs[index].id,
            path: path(name).into(),
            content: Default::default(),
            encoding: FileEncoding::default(),
            result: is_done.then_some(there).ok_or(failed),
        }
    }

    /// The write of the document `id` was not done, because its file has changed again.
    fn held_back(app: &App, id: TabId) -> Message {
        let mut done = saved(app, id, "xtext");
        if let Message::Saved { result, .. } = &mut done {
            let there = DiskMeta {
                modified: None,
                len: 6,
                hash: 6,
            };
            *result = Err(NotSaved::Changed(Ok(there)));
        }
        done
    }

    /// The file of the active tab was read again, as after `Reopen as…`.
    fn read_again(app: &App, text: String) -> Message {
        let doc = app.shell.core.active_doc();
        let decode = Decode::Strict(FileEncoding::default());
        file_read_again(doc.id, doc.path.clone().unwrap(), decode, read_as(text))
    }

    fn overwrite(app: &App, id: TabId) -> Message {
        overwrite_click(&app.shell, id, OverwriteChoice::Overwrite)
    }

    fn large(name: &str) -> Message {
        opened(&path(name), &long_line("a"))
    }

    /// The file of the active tab is gone.
    fn deleted(app: &App) -> Message {
        let mut gone = changed_on_disk(app);
        if let Message::DiskChangeObserved { meta, .. } = &mut gone {
            *meta = Err(crate::test_support::GONE);
        }
        gone
    }

    /// A window with a question that was on the screen for long enough.
    fn with_question(ask: impl FnOnce(&mut App)) -> App {
        let mut app = App::start();
        ask(&mut app);
        app.pauses();
        app
    }

    /// Each question and message, with its buttons and what they send.
    #[test]
    fn no_button_does_anything_before_the_pause_is_over() {
        type Ask = fn(&mut App);
        let close: Ask = |app| {
            app.opens("a.txt");
            app.closes(0);
        };
        let quit: Ask = |app| {
            app.opens("a.txt");
            app.send(Message::Core(core::Message::QuitRequested));
        };
        let large: Ask = |app| app.send(large("large.txt"));
        let overwrite: Ask = |app| {
            app.opens_changed("a.txt");
            app.send(Message::Core(core::Message::SaveRequested));
        };
        let changed: Ask = |app| {
            app.opens_changed("a.txt");
        };
        let deleted: Ask = |app| {
            app.send(opened(&path("a.txt"), "text"));
            app.send(deleted(app));
        };
        let error: Ask = |app| {
            app.send(Message::FileRead {
                file: FileToRead::opening(path("a.txt")),
                result: Err("it is gone".into()),
            });
        };
        for (ask, button, message) in [
            (close, "Save", "CloseChoiceMade"),
            (close, "Don’t Save", "CloseChoiceMade"),
            (close, "Cancel", "CloseChoiceMade"),
            (quit, "Save all", "QuitChoiceMade"),
            (quit, "Discard all", "QuitChoiceMade"),
            (quit, "Cancel", "QuitChoiceMade"),
            (large, "Open anyway", "LoadConfirmed"),
            (large, "Cancel", "LoadCancelled"),
            (overwrite, "Overwrite", "OverwriteChoiceMade"),
            (overwrite, "Save As…", "OverwriteChoiceMade"),
            (overwrite, "Cancel", "OverwriteChoiceMade"),
            (changed, "Reload", "ReloadFromDisk"),
            (changed, "Keep mine", "KeepMyChanges"),
            (changed, "Save As…", "SaveTabAs"),
            (deleted, "Save As…", "SaveTabAs"),
            (deleted, "Keep in editor", "KeepMyChanges"),
            (error, "×", "DismissError"),
        ] {
            let mut app = App::start();
            ask(&mut app);
            // The toolbar has a `Save` too, and the tab a `×`.
            let place = match button {
                "Save" => app.place_of("Don’t Save") - Vector::new(80.0, 0.0),
                "×" => Point::new(1253.0, app.place_of("Error: it is gone").y),
                _ => app.place_of(button),
            };
            app.event(moved(place));
            let mut answers = || {
                let by_click = app.messages(&click().collect::<Vec<_>>());
                let by_finger = app.messages(&tap(place));
                app.waits(DOUBLE_CLICK);
                format!("{by_click:?}{by_finger:?}")
            };
            for _ in 0..4 {
                assert_eq!(answers(), "[][]", "{button}");
            }
            answers();
            let answers = answers();
            assert_eq!(answers.matches(message).count(), 2, "{button}: {answers}");
        }
    }

    /// The ways in from #305. In each, something takes the place of a question, and the second
    /// click of a double click, or one that was meant for the old question, comes 0.12 s later.
    #[test]
    fn what_takes_the_place_of_a_question_has_a_pause_of_its_own() {
        // The app looks whether a file that was gone is really there again.
        let there = tempfile::NamedTempFile::new().expect("a file");
        type Way<'a> = (&'a str, App, &'a dyn Fn(&mut App), &'a [&'a str]);
        let ways: [Way; 14] = [
            (
                "Overwrite for the first of two files while quitting",
                with_question(|app| {
                    app.opens_changed("first.txt");
                    app.opens_changed("second.txt");
                    app.send(Message::Core(core::Message::QuitRequested));
                    app.send(Message::QuitChoiceMade(QuitChoice::SaveAll));
                }),
                &|app| {
                    let first = app.shell.core.docs[0].id;
                    app.send(overwrite(app, first));
                    app.send(saved(app, first, "xtext"));
                },
                &["Overwrite", "Save As…", "Cancel"],
            ),
            (
                "A question about another file that the tab is saved to",
                with_question(|app| {
                    app.saves_behind_another_tab("b.txt");
                }),
                &|app| app.saves_behind_another_tab("d.txt"),
                &["Overwrite", "Save As…", "Cancel"],
            ),
            (
                "Overwrite for a file that has changed again",
                with_question(asks_to_overwrite),
                &|app| {
                    let id = app.shell.core.active_doc().id;
                    app.send(overwrite(app, id));
                    app.send(held_back(app, id));
                },
                &["Overwrite", "Save As…", "Cancel"],
            ),
            (
                "Overwrite for a file whose tab is being closed",
                with_question(|app| {
                    let notes = app.opens_changed("notes.txt");
                    app.opens_changed("shopping.txt");
                    app.closes_and_saves(notes);
                }),
                &|app| {
                    let notes = app.shell.core.docs[0].id;
                    app.send(overwrite(app, notes));
                    app.send(saved(app, notes, "xtext"));
                },
                &["Reload", "Keep mine", "Save As…"],
            ),
            (
                "Don’t Save for the file that quitting asks about",
                with_question(|app| {
                    app.opens_changed("first.txt");
                    app.opens_changed("second.txt");
                    app.send(Message::Core(core::Message::QuitRequested));
                    app.send(Message::QuitChoiceMade(QuitChoice::SaveAll));
                    app.closes(0);
                }),
                &|app| {
                    let id = app.shell.core.docs[0].id;
                    let choice = CloseChoice::Discard;
                    app.send(Message::CloseChoiceMade { id, choice });
                },
                &["Overwrite", "Save As…", "Cancel"],
            ),
            (
                "a question about another tab, which has waited",
                with_question(|app| {
                    let slow = app.opens("slow.txt");
                    app.closes_and_saves(slow);
                    app.types("y");
                    app.opens("b.txt");
                    app.closes(1);
                    app.send(saved(app, slow, "xtext"));
                }),
                &|app| {
                    let id = app.shell.core.docs[1].id;
                    let choice = CloseChoice::Discard;
                    app.send(Message::CloseChoiceMade { id, choice });
                },
                &["Don’t Save", "Cancel"],
            ),
            (
                "Discard all when a letter makes another document unsaved",
                with_question(|app| {
                    app.opens("a.txt");
                    app.send(opened(&path("b.txt"), "text"));
                    app.send(Message::Core(core::Message::QuitRequested));
                }),
                &|app| app.types("x"),
                &["Save all", "Discard all"],
            ),
            (
                "Don’t Save when the save ends and the question goes away",
                with_question(|app| {
                    app.opens("a.txt");
                    app.send(Message::Core(core::Message::SaveRequested));
                    app.closes(0);
                    app.opens("b.txt");
                    app.send(Message::Core(core::Message::QuitRequested));
                }),
                &|app| app.send(saved(app, app.shell.core.docs[0].id, "xtext")),
                &["Discard all", "Cancel"],
            ),
            (
                "Cancel when the same happens above a changed file",
                with_question(|app| {
                    app.opens("shopping.txt");
                    app.send(Message::Core(core::Message::SaveRequested));
                    app.closes(0);
                    app.opens_changed("b.txt");
                }),
                &|app| app.send(saved(app, app.shell.core.docs[0].id, "xtext")),
                &["Reload", "Keep mine"],
            ),
            (
                "Load anyway for the first of two files",
                with_question(|app| {
                    for name in ["one.txt", "two.txt"] {
                        app.opens(name);
                        app.send(read_again(app, long_line("a")));
                    }
                }),
                &|app| app.send(Message::LoadConfirmed(0)),
                &["Load anyway", "Cancel"],
            ),
            (
                "an entry of Reopen as…, with a large file that waits",
                with_question(|app| {
                    app.opens("slow.txt");
                    app.send(large("large.txt"));
                }),
                &|app| app.send(read_again(app, "text".into())),
                &["Load anyway", "Cancel"],
            ),
            (
                "Keep in editor when there is a new file",
                with_question(|app| {
                    app.send(opened(there.path().to_str().unwrap(), "text"));
                    app.send(deleted(app));
                }),
                &|app| app.send(changed_on_disk(app)),
                &["Reload", "Keep mine"],
            ),
            (
                "Keep mine when the file is deleted",
                with_question(|app| {
                    app.opens_changed("a.txt");
                }),
                &|app| app.send(deleted(app)),
                &["Save As…", "Keep in editor"],
            ),
            (
                "Reload when a letter is typed",
                with_question(|app| {
                    app.send(opened(&path("a.txt"), "text"));
                    app.send(changed_on_disk(app));
                }),
                &|app| app.types("x"),
                &["Reload", "Keep mine"],
            ),
        ];
        for (way, mut app, happens, buttons) in ways {
            happens(&mut app);
            app.waits(DOUBLE_CLICK);
            for button in buttons {
                assert!(!app.answers(button), "{way}: {button} at once");
            }
            app.pauses();
            for button in buttons {
                assert!(app.answers(button), "{way}: {button} later");
            }
        }
    }

    /// A changed file, with the question whether to overwrite it.
    fn asks_to_overwrite(app: &mut App) {
        app.opens_changed("a.txt");
        app.send(Message::Core(core::Message::SaveRequested));
    }

    /// A click can wait while the app is busy, and nothing says when it was made.
    #[test]
    fn a_click_that_waited_while_the_app_was_busy_does_nothing() {
        let long = PAUSE * 4;
        let mut app = App::start();
        app.opens_changed("a.txt");
        app.carry_out(vec![Message::Core(core::Message::SaveRequested)]);
        app.hangs(long);
        assert!(!app.answers("Overwrite"), "it is not on the screen yet");
        // iced can announce a frame several times.
        let first = app.frame();
        app.events(&vec![first; 3]);
        app.hangs(long);
        assert!(!app.answers("Overwrite"), "it took long to draw");
        app.draws();
        app.hangs(long);
        let late = app.frame();
        app.events(&vec![late; 3]);
        assert!(
            !app.answers("Overwrite"),
            "the click is older than the frame"
        );
        app.waits(DOUBLE_CLICK);
        assert!(app.answers("Overwrite"));
    }

    #[test]
    fn a_button_that_is_held_down_since_before_the_question_does_nothing() {
        // Pressed for the question about `b.txt`, and let go in the one about `slow.txt`.
        let by_mouse = |_| click().collect();
        let by_finger = |place| tap(place).to_vec();
        for presses in [by_mouse as fn(Point) -> Vec<Event>, by_finger] {
            let mut app = with_question(|app| {
                app.opens("slow.txt");
                app.closes(0);
                app.opens("b.txt");
                app.send(Message::Core(core::Message::SaveRequested));
                app.closes(1);
            });
            let b = app.shell.core.docs[1].id;
            let place = app.place_of("Don’t Save");
            app.events(&[moved(place), presses(place)[0].clone()]);
            app.send(saved(&app, b, "xtext"));
            let place = app.place_of("Don’t Save");
            app.event(moved(place));
            app.pauses();
            assert!(app.messages(&presses(place)[1..]).is_empty());
            assert!(app.answers("Don’t Save"));
        }

        let [press, release] = click().collect::<Vec<_>>().try_into().unwrap();
        // Pressed during the pause.
        let mut app = App::start();
        asks_to_overwrite(&mut app);
        app.events(&[moved(app.place_of("Overwrite")), press.clone()]);
        app.pauses();
        assert!(app.messages(std::slice::from_ref(&release)).is_empty());

        // An ordinary click may be slow.
        app.event(press);
        app.pauses();
        assert_eq!(app.messages(&[release]).len(), 1);
    }

    #[test]
    fn a_question_with_the_same_words_can_be_another_one() {
        // Two files with the same name.
        let mut app = with_question(|app| {
            app.opens("here/notes.txt");
            app.opens("there/notes.txt");
            app.closes(0);
        });
        app.closes(1);
        assert!(!app.answers("Don’t Save"));

        // Two files with the same name have changed.
        let mut app = with_question(|app| {
            app.opens_changed("here/notes.txt");
            app.opens_changed("there/notes.txt");
        });
        app.send(select_tab(&app.shell, 0));
        assert!(!app.answers("Reload"));
        app.send(Message::Core(core::Message::SaveRequested));
        app.pauses();
        app.carry_out(vec![
            select_tab(&app.shell, 1),
            Message::Core(core::Message::SaveRequested),
        ]);
        app.draws();
        assert!(!app.answers("Overwrite"));

        // The same tab, and a file with the same name in another folder.
        let mut app = with_question(|app| app.saves_behind_another_tab("here/a.txt"));
        app.saves_behind_another_tab("there/a.txt");
        assert!(!app.answers("Overwrite"));

        // The same file, and the other tab that saves to it.
        let mut app = with_question(|app| app.saves_behind_another_tab("a.txt"));
        let [first, second] = [0, 1].map(|index| app.shell.core.docs[index].id);
        app.carry_out(vec![ended(&app, 0, "a.txt", true)]);
        app.carry_out(vec![
            overwrite(&app, first),
            select_tab(&app.shell, 1),
            Message::Core(core::Message::SaveRequested),
        ]);
        app.draws();
        assert_eq!(overwrite_question(&app.shell), Some(second));
        assert!(!app.answers("Overwrite"));

        // The first of two large files is answered, and another one comes at the same moment.
        let mut app = with_question(|app| {
            app.send(large("one.txt"));
            app.send(large("two.txt"));
        });
        app.carry_out(vec![Message::LoadCancelled(0), large("six.txt")]);
        app.draws();
        assert!(!app.answers("Open anyway"));

        // One document is unsaved as before, but another one.
        let mut app = with_question(|app| {
            app.send(opened(&path("a.txt"), "text"));
            app.opens("b.txt");
            app.send(Message::Core(core::Message::QuitRequested));
        });
        let asked = app.shell.asks_to_quit();
        let changes_a = [
            select_tab(&app.shell, 0),
            Message::Core(core::Message::SetEncoding(enc("UTF-16 LE"))),
        ];
        let undoes_b = [
            select_tab(&app.shell, 1),
            Message::Core(core::Message::Undo),
        ];
        app.carry_out([changes_a, undoes_b].concat());
        app.draws();
        let asks = app.shell.asks_to_quit();
        assert_eq!(asks.as_ref().map(Vec::len), Some(1));
        assert_ne!(asks, asked);
        assert!(!app.answers("Discard all"));

        // It goes away and comes back before the window is drawn.
        let mut app = with_question(asks_to_overwrite);
        let id = app.shell.core.active_doc().id;
        let choice = OverwriteChoice::Cancel;
        app.carry_out(vec![overwrite_click(&app.shell, id, choice)]);
        app.carry_out(vec![Message::Core(core::Message::SaveRequested)]);
        app.draws();
        assert!(!app.answers("Overwrite"));

        // It has waited, and the one before it is answered.
        let mut app = with_question(|app| {
            app.opens("a.txt");
            app.send(Message::Core(core::Message::QuitRequested));
            app.closes(0);
        });
        let id = app.shell.core.active_doc().id;
        let choice = CloseChoice::Cancel;
        app.send(Message::CloseChoiceMade { id, choice });
        assert!(!app.answers("Discard all"));
    }

    /// The new name is as long as the old one, so no button moves.
    #[test]
    fn a_question_about_a_tab_that_gets_another_name_has_a_new_pause() {
        let mut app = with_question(|app| {
            app.opens("a.txt");
            app.closes(0);
        });
        let id = app.shell.core.active_doc().id;
        let new = PathBuf::from(path("b.txt"));
        let picked = Some(new.clone());
        app.send(Message::SavePicked { id, path: picked });
        app.types("y");
        assert!(app.answers("Don’t Save"), "it still has the old name");
        let mut done = saved(&app, id, "xtext");
        if let Message::Saved { path, .. } = &mut done {
            *path = new;
        }
        app.send(done);
        assert!(!app.answers("Don’t Save"));
        app.pauses();
        assert!(app.answers("Don’t Save"));
    }

    /// A question is as wide as its words, so other words mostly give it another place too.
    /// Here the window is not drawn with them, and only the words tell.
    #[test]
    fn a_question_that_said_something_else_in_between_has_a_new_pause() {
        let there = tempfile::NamedTempFile::new().expect("a file");
        let mut app = with_question(|app| {
            app.send(opened(there.path().to_str().unwrap(), "text"));
            app.send(deleted(app));
        });
        app.carry_out(vec![changed_on_disk(&app)]);
        app.carry_out(vec![deleted(&app)]);
        app.draws();
        assert!(!app.answers("Keep in editor"));

        // With unsaved changes, and without them again.
        let changed: fn(&mut App) = |app| app.send(changed_on_disk(app));
        let large: fn(&mut App) = |app| app.send(read_again(app, long_line("a")));
        for (ask, button) in [(changed, "Keep mine"), (large, "Load anyway")] {
            let mut app = with_question(|app| {
                app.send(opened(&path("a.txt"), "text"));
                ask(app);
            });
            for encoding in ["UTF-16 LE", "UTF-8"] {
                app.carry_out(vec![Message::Core(core::Message::SetEncoding(enc(
                    encoding,
                )))]);
            }
            app.draws();
            assert!(!app.shell.core.active_doc().dirty());
            assert!(!app.answers(button), "{button}");
        }

        // Parts of the file could not be read. It is deleted, and that is answered.
        let mut app = with_question(|app| {
            app.send(file_read(path("a.txt"), read_as(b"\xef\xbb\xbfte\xffxt")));
            app.send(Message::Core(core::Message::SaveRequested));
        });
        app.carry_out(vec![deleted(&app)]);
        app.carry_out(vec![keep(&app.shell)]);
        app.draws();
        assert!(!app.answers("Overwrite"));

        // Another tab was saving to the file for a moment.
        let mut app = with_question(|app| {
            app.saves_behind_another_tab("a.txt");
            for index in [0, 1] {
                app.send(ended(app, index, "a.txt", false));
            }
        });
        assert!(app.answers("Overwrite"));
        let id = app.shell.core.docs[1].id;
        let path = Some(path("a.txt").into());
        app.carry_out(vec![Message::SavePicked { id, path }]);
        app.carry_out(vec![ended(&app, 1, "a.txt", false)]);
        app.draws();
        assert!(!app.answers("Overwrite"));
    }

    #[test]
    fn a_question_that_says_the_same_as_before_has_no_new_pause() {
        // The first tab's own save ends. The other tab is still saving to the file.
        let mut app = with_question(|app| app.saves_behind_another_tab("a.txt"));
        app.carry_out(vec![ended(&app, 0, "a.txt", true)]);
        app.draws();
        assert!(app.answers("Overwrite"));
    }

    #[test]
    fn an_error_in_the_place_of_another_one_has_a_new_pause() {
        let fails = |name: &str| Message::FileRead {
            file: FileToRead::opening(path("a.txt")),
            result: Err(name.into()),
        };
        let mut app = with_question(|app| app.send(fails("one")));
        let close = Point::new(1253.0, app.place_of("Error: one").y);
        assert_eq!(app.asks_for(close), "[DismissError]");
        app.send(fails("two"));
        assert_eq!(app.asks_for(close), "[]");
    }

    #[test]
    fn a_message_that_is_pushed_down_has_a_new_pause() {
        let mut app = with_question(|app| {
            app.opens_changed("a.txt");
            app.send(large("short.txt"));
            app.send(large(&"a long name ".repeat(20)));
        });
        let place = app.place_of("Reload");
        // The next question needs more lines, and this message is below it.
        app.send(Message::LoadCancelled(0));
        assert!(app.place_of("Reload").y > place.y);
        assert!(!app.answers("Reload"));
        app.pauses();
        assert!(app.answers("Reload"));
    }

    #[test]
    fn what_leaves_the_question_as_it_is_does_not_begin_the_pause_again() {
        let same = |what: &str, happens: &dyn Fn(&mut App)| {
            let mut app = with_question(|app| {
                app.opens("other.txt");
                asks_to_overwrite(app);
            });
            happens(&mut app);
            assert!(app.answers("Overwrite"), "{what}");
        };
        same("a letter", &|app| app.types("y"));
        same("another theme", &|app| {
            app.send(Message::Core(core::Message::ToggleTheme))
        });
        same("another tab", &|app| app.send(select_tab(&app.shell, 0)));
        same("the file changes again", &|app| {
            let mut again = changed_on_disk(app);
            if let Message::DiskChangeObserved { meta: Ok(meta), .. } = &mut again {
                meta.hash += 1;
            }
            app.send(again);
        });
        same("a panel, with the pointer beside the question", &|app| {
            app.event(moved(Point::new(640.0, 700.0)));
            app.send(Message::ToggleAbout);
            app.send(Message::ToggleAbout);
        });
        same("a question that waits", &|app| {
            let id = app.shell.core.docs[0].id;
            let choice = CloseChoice::Save;
            app.send(Message::CloseChoiceMade { id, choice });
            app.send(select_tab(&app.shell, 0));
            app.types("y");
            app.send(saved(app, id, "xtext"));
            assert_eq!(app.shell.questions.len(), 2);
        });
        same("a message below it", &|app| {
            app.send(Message::FileRead {
                file: FileToRead::opening(path("b.txt")),
                result: Err("it is gone".into()),
            });
        });
    }

    /// Nobody can read a question while another window is above it. The click that brings the
    /// window to the front comes together with the focus.
    #[test]
    fn a_question_has_a_pause_when_the_window_comes_to_the_front() {
        let mut app = with_question(|app| {
            app.event(Event::Window(window::Event::Unfocused));
            app.opens_changed("a.txt");
        });
        let focus = Event::Window(window::Event::Focused);
        let reload = app.place_of("Reload");
        let at_once = [focus.clone()].into_iter().chain(click_at(reload));
        assert!(app.messages(&at_once.collect::<Vec<_>>()).is_empty());
        app.waits(DOUBLE_CLICK);
        assert!(!app.answers("Reload"));
        app.pauses();
        assert!(app.answers("Reload"));

        // The button went down before the window had the focus.
        let [press, release] = click().collect::<Vec<_>>().try_into().unwrap();
        assert!(app.messages(&[press, focus.clone(), release]).is_empty());

        // The pause ends by itself.
        app.pauses();
        assert_eq!(app.redraw_after(&[focus]), window::RedrawRequest::NextFrame);
        app.pauses();
        assert!(app.answers("Reload"));
    }

    /// The pause ends by itself, also in a window that is not in front, and then nothing is
    /// drawn any more.
    #[test]
    fn the_button_looks_the_same_during_the_pause() {
        let mut app = App::start();
        app.event(Event::Window(window::Event::Unfocused));
        app.opens_changed("a.txt");
        app.carry_out(vec![Message::Core(core::Message::SaveRequested)]);
        let first = app.frame();
        // Nothing else asks for the second one.
        let next = app.redraw_after(&[first]);
        assert_eq!(next, window::RedrawRequest::NextFrame);
        let button = app.place_of("Overwrite") - Vector::new(50.0, 14.0);
        let beside = app.pixels_at(button);
        app.event(moved(app.place_of("Overwrite")));
        let during = app.pixels_at(button);
        assert_ne!(during, beside, "it lights up under the pointer");
        // In the middle of the pause, it lights up as soon as the pointer comes.
        app.waits(DOUBLE_CLICK);
        assert!(matches!(app.next_redraw(), window::RedrawRequest::At(_)));
        let pointer = moved(app.place_of("Overwrite"));
        let comes = [moved(Point::ORIGIN), app.frame(), pointer];
        assert_eq!(app.redraw_after(&comes), window::RedrawRequest::NextFrame);
        app.pauses();
        assert_eq!(app.next_redraw(), window::RedrawRequest::Wait);
        assert!(app.answers("Overwrite"));
        assert_eq!(app.pixels_at(button), during);
    }

    #[test]
    fn a_button_goes_down_during_the_pause_too() {
        let mut app = App::start();
        asks_to_overwrite(&mut app);
        let button = app.place_of("Overwrite") - Vector::new(50.0, 14.0);
        app.event(moved(app.place_of("Overwrite")));
        let up = app.pixels_at(button);
        let [press, release] = click().collect::<Vec<_>>().try_into().unwrap();
        app.event(press.clone());
        let down = app.pixels_at(button);
        assert_ne!(down, up);
        assert!(app.messages(&[release]).is_empty());
        assert_eq!(app.pixels_at(button), up);
        app.pauses();
        app.event(press);
        assert_eq!(app.pixels_at(button), down);
    }

    /// Something covers the question when it appears. The first click of a double click closes
    /// that, and the second one lands on what was behind it.
    #[test]
    fn a_question_that_was_covered_has_a_pause_when_it_can_be_seen() {
        let list: fn(&mut App) = |app| {
            let list = app.place_of("Language:") + Vector::new(80.0, 0.0);
            app.events(&click_at(list).collect::<Vec<_>>());
        };
        let about: fn(&mut App) = |app| app.send(Message::ToggleAbout);
        let by_mouse: fn(Point) -> Vec<Event> = |place| click_at(place).collect();
        let by_finger: fn(Point) -> Vec<Event> = |place| tap(place).to_vec();
        // A question that appears closes an open list (#419), so the list is opened over it.
        for (opens, closes, is_first) in
            [(list, "SetLanguage", false), (about, "AboutClosed", true)]
        {
            for clicks in [by_mouse, by_finger] {
                let mut app = App::start();
                app.opens("minutes of the meeting.txt");
                if is_first {
                    opens(&mut app);
                }
                app.send(changed_on_disk(&app));
                app.pauses();
                if !is_first {
                    opens(&mut app);
                }
                let reload = app.place_of("Reload");
                let first = app.messages(&clicks(reload));
                assert!(format!("{first:?}").contains(closes), "{first:?}");
                app.carry_out(first);
                app.draws();
                app.waits(DOUBLE_CLICK);
                assert!(app.messages(&clicks(reload)).is_empty(), "{closes}");
                app.pauses();
                assert!(app.answers("Reload"));
            }
        }

        // Behind it, the question waits without a new frame all the time.
        let mut app = App::start();
        app.opens("a.txt");
        list(&mut app);
        app.send(changed_on_disk(&app));
        app.event(moved(app.place_of("Reload")));
        app.pauses();
        assert!(matches!(app.next_redraw(), window::RedrawRequest::At(_)));
    }
}
