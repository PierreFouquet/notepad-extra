//! What the tests of several parts of the window use: the messages of files and of the
//! file watch, the steps that the tests take with a shell, and, in `ui`, the steps with a
//! window of the simulator. A helper that the tests of only one part use is in the file of
//! that part, and the helpers of the random tests of the editor's buffers are not here
//! either.

use super::*;
use std::io::ErrorKind;
use std::path::Path;

pub(crate) use crate::toolbar::text_op;

/// The rectangles in one layer of a frame, in the order in which they are drawn.
type Rectangles = Vec<(iced::advanced::renderer::Quad, iced::Background)>;

/// The rectangles in each layer of the last frame.
pub(crate) fn rectangles(renderer: &mut iced::Renderer) -> Vec<Rectangles> {
    let layers = renderer.layers().iter();
    layers.map(|layer| layer.quads.clone()).collect()
}

/// The places that iced draws again because the rectangles `before` are now those `after`.
pub(crate) fn drawn_again(before: &[Rectangles], after: &[Rectangles]) -> Vec<iced::Rectangle> {
    assert_eq!(before.len(), after.len(), "the number of layers");
    let layers = before.iter().zip(after);
    let again = layers.flat_map(|(before, after)| {
        let place = |(quad, _): &(iced::advanced::renderer::Quad, _)| vec![quad.bounds];
        iced_graphics::damage::list(before, after, place, PartialEq::eq)
    });
    again.collect()
}

impl Shell {
    /// The tab that the window asks about closing.
    pub(crate) fn asks_to_close(&self) -> Option<TabId> {
        match self.questions.front()? {
            Question::Close(id) => Some(*id),
            _ => None,
        }
    }

    /// The documents that the question about quitting counts, if the window asks it.
    pub(crate) fn asks_to_quit(&self) -> Option<Vec<TabId>> {
        match self.questions.front()? {
            Question::Quit(unsaved) => Some(unsaved.clone()),
            _ => None,
        }
    }

    /// The document whose file the window asks to overwrite.
    pub(crate) fn asks_to_overwrite(&self) -> Option<TabId> {
        match self.questions.front()? {
            Question::Overwrite(save) => Some(save.id),
            _ => None,
        }
    }

    /// The files that wait to be loaded, in their order.
    pub(crate) fn asks_to_load(&self) -> Vec<&PendingLoad> {
        let loads = self.questions.iter().filter_map(|question| match question {
            Question::Load(load) => Some(load),
            _ => None,
        });
        loads.collect()
    }
}

/// What the app gets when the file at `path` has been read to open it.
pub(crate) fn file_read(
    path: impl Into<PathBuf>,
    result: Result<(DiskMeta, Vec<u8>), String>,
) -> Message {
    read_done(FileToRead::opening(path), result)
}

/// What the app gets when `file` has been read.
pub(crate) fn read_done(file: FileToRead, result: Result<(DiskMeta, Vec<u8>), String>) -> Message {
    let result = opening::decode(&file, result);
    Message::FileRead { file, result }
}

/// The same when the file of the open tab `id` has been read again.
pub(crate) fn file_read_again(
    id: TabId,
    path: impl Into<PathBuf>,
    decode: core::Decode,
    result: Result<(DiskMeta, Vec<u8>), String>,
) -> Message {
    let file = FileToRead {
        tab: Some(id),
        decode,
        ..FileToRead::opening(path)
    };
    read_done(file, result)
}

/// What a test takes for the version of the file at `path`: a hash and the length of
/// `bytes`, and the time of the file, or none if there is no file.
pub(crate) fn fingerprint(path: &Path, bytes: &[u8]) -> DiskMeta {
    DiskMeta {
        modified: std::fs::metadata(path).and_then(|m| m.modified()).ok(),
        len: bytes.len() as u64,
        hash: core::io::hash_bytes(bytes),
    }
}

/// Opens a file with this content in a tab, with the `FileRead` that the app would
/// send. The tab then has a fingerprint to compare a change on disk with, with the time
/// of the file at `path`, if there is one.
pub(crate) fn open_file(shell: &mut Shell, path: &str, content: &str) -> TabId {
    let bytes = content.as_bytes().to_vec();
    let disk = fingerprint(Path::new(path), &bytes);
    let _ = shell.update(file_read(path, Ok((disk, bytes))));
    shell.core.active_doc().id
}

/// What the app gets when the write of `content` to `path` for document `id` is done,
/// as UTF-8. `result` is the fingerprint of the file after it, or why it was not
/// written.
pub(crate) fn file_saved(
    id: TabId,
    path: impl Into<PathBuf>,
    content: impl Into<String>,
    result: Result<DiskMeta, NotSaved>,
) -> Message {
    Message::Saved {
        id,
        path: path.into(),
        content: Arc::new(content.into()),
        encoding: core::FileEncoding::default(),
        result,
    }
}

/// Document `id` is saved to `path`, and nothing is edited in the meantime. `disk` is
/// the fingerprint of the file after that.
pub(crate) fn saved(shell: &mut Shell, id: TabId, path: &str, disk: DiskMeta) {
    let path = PathBuf::from(path);
    let _ = shell.update(onto_an_open_file(Message::SavePicked {
        id,
        path: Some(path.clone()),
    }));
    let doc = shell.core.docs.iter().find(|d| d.id == id);
    let doc = doc.expect("an open document");
    let (content, encoding) = (doc.content().to_string(), doc.encoding);
    let _ = shell.update(Message::Saved {
        id,
        path,
        content: content.into(),
        encoding,
        result: Ok(disk),
    });
}

/// The same pick, but the core gets it at once. So a tab gets a file that another tab has,
/// which "Save As" refuses (ADR-0360), as it can with a hard link.
pub(crate) fn onto_an_open_file(picked: Message) -> Message {
    match picked {
        Message::SavePicked {
            id,
            path: Some(path),
        } => Message::Core(core::Message::SavePathChosen { id, path }),
        other => other,
    }
}

/// What a click on the `×` of the tab at `index` sends.
pub(crate) fn close_tab(shell: &Shell, index: usize) -> Message {
    Message::Core(core::Message::TabClosed(shell.core.docs[index].id))
}

/// What a click on the tab at `index` sends.
pub(crate) fn select_tab(shell: &Shell, index: usize) -> Message {
    Message::TabSelected(shell.core.docs[index].id)
}

/// Where the tab `id` is.
pub(crate) fn index_of(shell: &Shell, id: TabId) -> usize {
    let at = shell.core.docs.iter().position(|doc| doc.id == id);
    at.expect("an open tab")
}

/// Do the work that `task` has in the background, such as writing a file, and return
/// the messages about its results.
pub(crate) fn finish<T: Send + 'static>(task: Task<T>) -> Vec<T> {
    results(task).collect()
}

/// The same, but each message comes as soon as it is there.
pub(crate) fn results<T: Send + 'static>(task: Task<T>) -> impl Iterator<Item = T> {
    use iced_test::futures::futures::executor::block_on_stream;
    use iced_test::runtime::{Action, task::into_stream};
    into_stream(task)
        .into_iter()
        .flat_map(block_on_stream)
        .filter_map(|action| match action {
            Action::Output(message) => Some(message),
            _ => None,
        })
}

/// Do what `task` has in the background, as iced would. Returns the messages that it sends
/// back, and whether it closes the window.
pub(crate) fn outcome(task: Task<Message>) -> (Vec<Message>, bool) {
    use iced_test::futures::futures::executor::block_on_stream;
    use iced_test::runtime::{Action, task::into_stream, window};
    let (mut messages, mut closes) = (vec![], false);
    for action in into_stream(task).into_iter().flat_map(block_on_stream) {
        match action {
            Action::Output(message) => messages.push(message),
            Action::Window(window::Action::GetLatest(answer)) => {
                let _ = answer.send(Some(iced::window::Id::unique()));
            }
            Action::Window(window::Action::Close(_)) | Action::Exit => closes = true,
            _ => {}
        }
    }
    (messages, closes)
}

/// Take the result at `index` out of those that the app has not heard of yet. But what the
/// watch has seen comes in order.
pub(crate) fn take_result(results: &mut Vec<Message>, index: usize) -> Message {
    let is_look = |m: &Message| matches!(m, Message::DiskEvent { .. });
    let first = results.iter().position(is_look);
    let first = first.filter(|_| is_look(&results[index]));
    results.remove(first.unwrap_or(index))
}

/// Hands `message` to the shell and does everything that follows from it, as iced
/// would: tasks are run, and what they send back goes to the shell too. Returns
/// whether the app has ended. Like iced, it does nothing more after that.
///
/// The files are really read and written. Do not use this for a message that opens
/// a browser.
pub(crate) fn update_and_finish(shell: &mut Shell, message: Message) -> bool {
    let (messages, closes) = outcome(shell.update(message));
    closes || messages.into_iter().any(|m| update_and_finish(shell, m))
}

/// The encoding with this label in the list.
pub(crate) fn enc(label: &str) -> core::FileEncoding {
    core::FileEncoding::from_label(label).expect("a listed encoding")
}

/// What the app gets when it reads a file with these `bytes`. The time of the file is
/// missing.
pub(crate) fn read_as(bytes: impl Into<Vec<u8>>) -> Result<(DiskMeta, Vec<u8>), String> {
    let bytes = bytes.into();
    Ok((fingerprint(Path::new(""), &bytes), bytes))
}

/// The file is not there.
pub(crate) const GONE: Look = Err(ErrorKind::NotFound);

/// A click on `Keep mine` or `Keep in editor` in the bar for the active tab.
pub(crate) fn keep(shell: &Shell) -> Message {
    let doc = shell.core.active_doc();
    Message::KeepMyChanges(doc.id, doc.disk_status)
}

/// The watcher reports `path`, and has looked at it.
pub(crate) fn watched(path: &Path) -> Message {
    Message::DiskEvent {
        looks: watch::look_at(vec![path.to_path_buf()]),
        may_be_others: false,
    }
}

/// An editor with `text`, for a test that does not start the app.
pub(crate) fn content_of(text: &str) -> text_editor::Content {
    fonts::load_bundled();
    text_editor::Content::with_text(text)
}

/// Run the test `name` again in a process of its own, where the folders of the user are
/// temporary ones, and check that it passes. `true` means: this is that process.
pub(crate) fn alone(name: &str) -> bool {
    use crate::failure::tests::{IN_CHILD, run_in_child};
    if std::env::var_os(IN_CHILD).is_some() {
        return true;
    }
    let home = tempfile::tempdir().unwrap();
    run_in_child(name, |child| {
        child.envs(["HOME", "XDG_CONFIG_HOME", "APPDATA"].map(|v| (v, home.path())));
    });
    false
}

/// A shell with one empty tab, whose language is Rust. A new tab is Plain Text, where brackets
/// have no marks (ADR-0289).
pub(crate) fn shell_with_a_rust_tab() -> Shell {
    let (mut shell, _) = Shell::new();
    let _ = shell.update(Message::SetLanguage(LanguageEntry::of("Rust")));
    shell
}

pub(crate) fn paste(s: &str) -> text_editor::Action {
    text_editor::Action::Edit(text_editor::Edit::Paste(Arc::new(s.to_string())))
}

/// A paste after which the text holds exactly `s`, even if a `\r` stands right before
/// a `\n` in it. Pasted as it is, such a pair would become a single `\n` (#215).
pub(crate) fn paste_exactly(s: &str) -> text_editor::Action {
    paste(&core::EndOfLine::Crlf.join(s))
}

/// The id of the file that the bar shows, which is the one its buttons answer for.
pub(crate) fn front_id(shell: &Shell) -> u64 {
    shell.asks_to_load().first().expect("a file is waiting").id
}

/// The two selections that come from a click (#220): a double-click selects a word, a
/// triple-click a line.
pub(crate) const CLICK_SELECTIONS: [text_editor::Action; 2] = [
    text_editor::Action::SelectWord,
    text_editor::Action::SelectLine,
];

pub(crate) fn caret_of(content: &text_editor::Content) -> ((usize, usize), Option<(usize, usize)>) {
    let c = content.cursor();
    (
        (c.position.line, c.position.column),
        c.selection.map(|p| (p.line, p.column)),
    )
}

/// The result of a reload (if `disk`) or a reopen for tab `id`, whose file is at
/// `path`, as the reading in the background delivers it.
pub(crate) fn reload_result(id: TabId, path: &str, bytes: &str, disk: bool) -> Message {
    let decode = if disk {
        core::Decode::Keep(core::FileEncoding::default())
    } else {
        core::Decode::Strict(core::FileEncoding::default())
    };
    file_read_again(id, path, decode, read_as(bytes))
}

/// For a shell in which only "keep me" was typed. A buffer that was built again has
/// the same text, but its caret is at the top.
pub(crate) fn assert_text_and_caret_kept(shell: &Shell) {
    assert_eq!(shell.active_editor().text(), "keep me");
    let caret = shell.active_editor().cursor().position;
    assert_eq!((caret.line, caret.column), (0, 7), "the caret has moved");
}

/// Drop the file at `path` onto the shell and wait until it is read.
pub(crate) fn drop_file(shell: &mut Shell, path: &Path) {
    update_and_finish(shell, Message::FileDropped(path.to_path_buf()));
}

/// A fingerprint for a file that another program has changed. It is different from
/// any that [`open_file`] leaves.
pub(crate) fn changed_meta() -> DiskMeta {
    DiskMeta {
        modified: None,
        len: 4242,
        hash: 0xDEAD_BEEF,
    }
}

/// The file of document `id` was checked after a report of the watch, and `meta` is
/// its fingerprint.
pub(crate) fn checked(shell: &mut Shell, id: TabId, meta: Option<DiskMeta>) {
    let doc = shell.core.docs.iter().find(|d| d.id == id);
    let _ = shell.update(Message::DiskChangeObserved {
        id,
        path: doc.and_then(|doc| doc.path.clone()).unwrap_or_default(),
        base: doc.and_then(|doc| doc.disk_meta().copied()),
        meta: meta.ok_or(GONE),
    });
}

/// Opens a file with an unsaved edit in it, which another program has then changed.
pub(crate) fn open_edited_and_changed(shell: &mut Shell, path: &str) -> TabId {
    let id = open_file(shell, path, "hello");
    let _ = shell.update(Message::Edit(paste("!")));
    checked(shell, id, Some(changed_meta()));
    id
}

/// The document that the overwrite bar is about, if it is shown.
pub(crate) fn overwrite_question(shell: &Shell) -> Option<TabId> {
    shell.asks_to_overwrite()
}

/// The path of document `id`.
pub(crate) fn path_of(shell: &Shell, id: TabId) -> PathBuf {
    let doc = shell.core.docs.iter().find(|d| d.id == id);
    let path = doc.and_then(|doc| doc.path.clone());
    path.expect("an open document with a file")
}

/// The write of document `id` is done.
pub(crate) fn written(shell: &mut Shell, id: TabId) {
    let path = path_of(shell, id);
    saved(shell, id, path.to_str().unwrap(), changed_meta());
}

pub(crate) fn is_open(shell: &Shell, id: TabId) -> bool {
    shell.core.docs.iter().any(|d| d.id == id)
}

/// Answers the overwrite question that is open now.
pub(crate) fn answer_overwrite(shell: &mut Shell, choice: OverwriteChoice) -> Task<Message> {
    let id = overwrite_question(shell).expect("an open question");
    shell.update(overwrite_click(shell, id, choice))
}

/// What a click on the question about overwriting for tab `id` sends. Without one, it is a
/// click that counts for nothing.
pub(crate) fn overwrite_click(shell: &Shell, id: TabId, choice: OverwriteChoice) -> Message {
    let path = shell.questions.iter().find_map(|question| match question {
        Question::Overwrite(save) if save.id == id => Some(save.path.clone()),
        _ => None,
    });
    let path = path.unwrap_or_default();
    Message::OverwriteChoiceMade { id, path, choice }
}

pub(crate) fn offers_reload(shell: &Shell) -> bool {
    iced_test::simulator(shell.view()).find("Reload").is_ok()
}

/// Opens a file with a BOM and a byte that is not valid UTF-8 (#214).
pub(crate) fn open_unreadable(shell: &mut Shell, path: &str) -> TabId {
    let _ = shell.update(file_read(path, read_as(b"\xEF\xBB\xBFa\xFFb\n")));
    shell.core.active_doc().id
}

/// The watcher reports `path`. If the app reads the file because of that, this returns
/// the message with the result, which the app has not got yet.
pub(crate) fn start_check(shell: &mut Shell, path: &Path) -> Vec<Message> {
    finish(shell.update(watched(path)))
}

/// The app gets `messages`.
pub(crate) fn deliver(shell: &mut Shell, messages: Vec<Message>) {
    for message in messages {
        let _ = shell.update(message);
    }
}

/// The watcher reports `path`, and the app checks the file.
pub(crate) fn check_file(shell: &mut Shell, path: &Path) {
    let result = start_check(shell, path);
    deliver(shell, result);
}

/// Another program writes `content` to `path`, and the file gets the time `modified`.
pub(crate) fn write_with_time(path: &Path, content: &str, modified: std::time::SystemTime) {
    std::fs::write(path, content).expect("write the file");
    std::fs::File::options()
        .write(true)
        .open(path)
        .and_then(|file| file.set_modified(modified))
        .expect("set its time");
}

thread_local! {
    /// While this is set, `on_own_thread` gets no thread, as on a system that has none left.
    pub(crate) static NO_THREAD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The text of the file at `path`, or nothing if it cannot be read.
pub(crate) fn text_in(path: &Path) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

/// A tab with a file that holds `hello`. The file is deleted with the `TempDir`.
pub(crate) fn open_a_real_file() -> (Shell, PathBuf, tempfile::TempDir) {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("a.txt");
    std::fs::write(&path, "hello").expect("seed the file");
    let (mut shell, _) = Shell::new();
    open_file(&mut shell, path.to_str().expect("a UTF-8 path"), "hello");
    (shell, path, dir)
}

/// The user presses this button in the question that the window shows.
pub(crate) enum Answer {
    /// `Save`, `Save all`, `Overwrite`, `Open anyway` or `Load anyway`.
    Yes,
    /// `Don’t Save` or `Discard all`, and `Cancel` where there is no such button.
    No,
    Cancel,
}

pub(crate) fn answer(shell: &Shell, answer: Answer) -> Message {
    match shell.questions.front().expect("a question") {
        Question::Close(id) => Message::CloseChoiceMade {
            id: *id,
            choice: match answer {
                Answer::Yes => CloseChoice::Save,
                Answer::No => CloseChoice::Discard,
                Answer::Cancel => CloseChoice::Cancel,
            },
        },
        Question::Quit(unsaved) => Message::QuitChoiceMade(match answer {
            Answer::Yes => QuitChoice::SaveAll,
            Answer::No => QuitChoice::DiscardAll {
                counted: unsaved.clone(),
            },
            Answer::Cancel => QuitChoice::Cancel,
        }),
        Question::Load(load) => match answer {
            Answer::Yes => Message::LoadConfirmed(load.id),
            Answer::No | Answer::Cancel => Message::LoadCancelled(load.id),
        },
        Question::Overwrite(save) => Message::OverwriteChoiceMade {
            id: save.id,
            path: save.path.clone(),
            choice: match answer {
                Answer::Yes => OverwriteChoice::Overwrite,
                Answer::No | Answer::Cancel => OverwriteChoice::Cancel,
            },
        },
    }
}

/// A shell with a file that holds `text`, in which the find bar has searched for `query`
/// and is to write `replacement` in its place.
pub(crate) fn shell_to_replace(text: &str, query: &str, replacement: &str) -> Shell {
    let (mut shell, _) = Shell::new();
    let _ = shell.update(file_read("/tmp/replace.txt", read_as(text)));
    let _ = shell.update(Message::ToggleFind);
    let _ = shell.update(Message::FindQueryChanged(query.into()));
    let _ = shell.update(Message::ReplaceQueryChanged(replacement.into()));
    shell
}

/// The name and the text of each source file of the shell, for the tests that look for code
/// that belongs in another file.
pub(crate) fn sources() -> Vec<(String, String)> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    for entry in std::fs::read_dir(folder).expect("the sources") {
        let entry = entry.expect("a file");
        let name = entry.file_name().to_string_lossy().into_owned();
        // An editor puts files with a dot in front beside the one that is open in it.
        if !name.starts_with('.') {
            let text = std::fs::read_to_string(entry.path()).expect("a source file");
            files.push((name, text));
        }
    }
    assert!(files.len() > 10, "only {} files", files.len());
    files
}

/// The lines of `source` above its first test module, without those that are only a comment.
pub(crate) fn code_of(source: &str) -> String {
    source
        .lines()
        .take_while(|line| !line.ends_with("tests {"))
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The helpers of the tests that build the window with the simulator. They are apart, because
/// one of them has the name of a helper above.
pub(crate) mod ui {
    use super::super::*;
    use super::{GONE, file_read, read_as, update_and_finish};
    use iced::window;
    use iced_test::Simulator;
    use std::path::Path;
    use std::time::{Duration, Instant};

    /// The same window after its questions were on the screen for long enough to be answered
    /// (#305).
    pub(crate) fn after_the_pause(mut ui: Simulator<'_, Message>) -> Simulator<'_, Message> {
        let start = Instant::now();
        for ms in [0, 10, 510, 520] {
            let frame = window::Event::RedrawRequested(start + Duration::from_millis(ms));
            let _ = ui.simulate([iced::Event::Window(frame)]);
        }
        ui
    }

    /// The file of the active tab was checked after a report of the watch, and `meta` is
    /// its fingerprint.
    pub(crate) fn checked(shell: &Shell, meta: Option<DiskMeta>) -> Message {
        let doc = shell.core.active_doc();
        Message::DiskChangeObserved {
            id: doc.id,
            path: doc.path.clone().expect("a file"),
            base: doc.disk_meta().copied(),
            meta: meta.ok_or(GONE),
        }
    }

    // `send` and `send_and_finish` take the messages and not the simulator: `ui` borrows
    // `shell` through `shell.view()`, so one call could not take both.
    // `ui.into_messages()` uses up the simulator. That ends the borrow, and then `shell`
    // can be changed. So the messages have to be the first argument.

    /// Gives each of `messages` to the shell.
    pub(crate) fn send(messages: impl IntoIterator<Item = Message>, shell: &mut Shell) {
        for message in messages {
            let _ = shell.update(message);
        }
    }

    /// The same with [`update_and_finish`]. Returns whether the app has ended.
    pub(crate) fn send_and_finish(
        messages: impl IntoIterator<Item = Message>,
        shell: &mut Shell,
    ) -> bool {
        messages.into_iter().fold(false, |ended, message| {
            ended | update_and_finish(shell, message)
        })
    }

    pub(crate) fn wheel(y: f32) -> iced::Event {
        iced::Event::Mouse(iced::mouse::Event::WheelScrolled {
            delta: iced::mouse::ScrollDelta::Lines { x: 0.0, y },
        })
    }

    /// The window follows the pointer itself, so [`Simulator::point_at`] is not enough.
    pub(crate) fn move_to(ui: &mut Simulator<'_, Message>, at: Point) {
        ui.point_at(at);
        let moved = iced::mouse::Event::CursorMoved { position: at };
        let _ = ui.simulate([iced::Event::Mouse(moved)]);
    }

    /// Move the pointer to `at` and click. A list picks what was last moved over.
    pub(crate) fn click_at(ui: &mut Simulator<'_, Message>, at: Point) {
        click_with(ui, at, iced::mouse::Button::Left);
    }

    pub(crate) fn click_with(
        ui: &mut Simulator<'_, Message>,
        at: Point,
        button: iced::mouse::Button,
    ) {
        use iced::mouse::Event::{ButtonPressed, ButtonReleased};

        move_to(ui, at);
        let _ =
            ui.simulate([ButtonPressed(button), ButtonReleased(button)].map(iced::Event::Mouse));
    }

    /// Ten files, so that some are only in the list of tabs, and the find bar.
    pub(crate) fn shell_with_ten_files() -> Shell {
        let (mut shell, _) = Shell::new();
        for i in 0..10 {
            let _ = shell.update(file_read(format!("/tmp/file-{i}.txt"), read_as(b"text")));
        }
        let _ = shell.update(Message::OpenFind(FindField::Find));
        shell
    }

    /// What was sent.
    pub(crate) fn sent(ui: Simulator<'_, Message>) -> Vec<Message> {
        ui.into_messages().collect()
    }

    /// These `answers` of a question in the order in which the window shows them, from left
    /// to right. They have to be beside each other.
    pub(crate) fn from_the_left<'a>(shell: &Shell, answers: &[&'a str]) -> Vec<&'a str> {
        let mut ui = iced_test::simulator(shell.view());
        let mut places: Vec<_> = answers
            .iter()
            .map(|answer| (ui.find(*answer).expect(answer).bounds(), *answer))
            .collect();
        let row = places[0].0.y;
        assert!(places.iter().all(|(place, _)| place.y == row), "{places:?}");
        places.sort_by(|(a, _), (b, _)| a.x.total_cmp(&b.x));
        places.into_iter().map(|(_, answer)| answer).collect()
    }

    /// A shell with an unsaved edit in the file at `path`, which holds `hello`.
    pub(crate) fn shell_with_an_unsaved_file(path: &Path) -> Shell {
        std::fs::write(path, "hello").expect("seed file");
        let (mut shell, _) = Shell::new();
        update_and_finish(&mut shell, Message::FileDropped(path.to_path_buf()));
        let typed = text_editor::Edit::Insert('x');
        let _ = shell.update(Message::Edit(text_editor::Action::Edit(typed)));
        shell
    }

    /// A shell with a tab whose file, the one at `path`, has changed on disk, so that
    /// `view` shows the disk-changed bar with real buttons.
    pub(crate) fn shell_with_disk_change(path: &str) -> (Shell, TabId) {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read(path, read_as(b"hello")));
        let changed = DiskMeta {
            modified: None,
            len: 9,
            hash: 9,
        };
        let _ = shell.update(checked(&shell, Some(changed)));
        let id = shell.core.active_doc().id;
        (shell, id)
    }
}

/// What chooses the theme that the window is not drawn in.
pub(crate) fn other_theme(shell: &Shell) -> Message {
    let other = match shell.mode() {
        core::ThemeMode::Light => core::ThemeChoice::Dark,
        core::ThemeMode::Dark => core::ThemeChoice::Light,
    };
    Message::Core(core::Message::SetTheme(other))
}
