//! What the tests of `app` and of its modules share: messages that the shell would send,
//! what the user does, tabs that are in a certain state, and what the effects say.

use super::saving::file_of;
use super::*;
use proptest::strategy::{Strategy, ValueTree};
use proptest::test_runner::{TestCaseError, TestRunner};

/// The file at `path` was read and holds `content`, as UTF-8 and without a byte that
/// could not be read. `disk` is its fingerprint.
pub(super) fn file_loaded(
    path: impl Into<PathBuf>,
    content: impl Into<String>,
    disk: Option<DiskMeta>,
) -> Message {
    Message::FileLoaded {
        path: path.into(),
        content: content.into(),
        encoding: FileEncoding::default(),
        lossy: false,
        disk,
    }
}

/// [`file_loaded`] without a fingerprint, given to the state.
pub(super) fn load(state: &mut State, path: &str, content: &str) -> Vec<Effect> {
    update(state, file_loaded(path, content, None))
}

/// A made-up fingerprint for the tests about changed files (#51). `hash` stands
/// for the hash of the bytes and also gives the time.
pub(super) fn meta(hash: u64, len: u64) -> DiskMeta {
    DiskMeta {
        modified: Some(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(hash)),
        len,
        hash,
    }
}

/// Document `id` is saved to `path`, or a save that is running there ends. Nothing is
/// edited in the meantime.
pub(super) fn saved(state: &mut State, id: TabId, path: &str) -> Vec<Effect> {
    if asked(&save_as(state, id, path)) == [id] {
        overwrite(state, id, None);
    }
    let doc = state.doc_mut(id).unwrap();
    let done = Message::FileSaved {
        id,
        path: PathBuf::from(path),
        disk: Some(meta(3, 3)),
        content: Arc::new(doc.content().into()),
        encoding: doc.encoding,
    };
    update(state, done)
}

/// The user presses `Overwrite` in the question about document `id`.
pub(super) fn overwrite(state: &mut State, id: TabId, look: Option<Look>) -> Vec<Effect> {
    let doc = state.docs.iter().find(|d| d.id == id);
    let asked = doc.and_then(|d| file_of(state, d));
    let path = asked.cloned().unwrap_or_default();
    update(state, Message::OverwriteConfirmed { id, path, look })
}

/// The user picks `path` for document `id` in the save dialog.
pub(super) fn save_as(state: &mut State, id: TabId, path: &str) -> Vec<Effect> {
    let path = PathBuf::from(path);
    update(state, Message::SavePathChosen { id, path })
}

/// What the editor has selected after a search: the match, or else nothing, with the
/// caret at the top.
pub(super) fn selected(s: &State) -> (usize, usize) {
    s.find.current.map_or((0, 0), |m| (m.start, m.end))
}

pub(super) fn replace_next(s: &mut State) -> Vec<Effect> {
    let selection = selected(s);
    update(s, Message::ReplaceNext { selection })
}

/// The first `RevealRange` among the effects, as a `(start, end)` pair.
pub(super) fn reveal(fx: &[Effect]) -> Option<(usize, usize)> {
    fx.iter().find_map(|e| match e {
        Effect::RevealRange { start, end } => Some((*start, *end)),
        _ => None,
    })
}

/// The ids of the documents that the effects ask to overwrite, in order.
pub(super) fn asked(fx: &[Effect]) -> Vec<TabId> {
    fx.iter()
        .filter_map(|e| match e {
            Effect::ConfirmOverwrite { id, .. } => Some(*id),
            _ => None,
        })
        .collect()
}

/// The `FileEncoding` with this label in the list.
pub(super) fn enc(label: &str) -> FileEncoding {
    FileEncoding::from_label(label).expect("known encoding label")
}

/// The first `WriteFile` among the effects, if there is one.
pub(super) fn write_file(fx: &[Effect]) -> Option<&Effect> {
    fx.iter().find(|e| matches!(e, Effect::WriteFile { .. }))
}

/// Load `content` at `path` with this fingerprint, so that the tests about
/// changed files know which one the tab remembers.
pub(super) fn load_with_meta(state: &mut State, path: &str, content: &str, disk: DiskMeta) {
    update(state, file_loaded(path, content, Some(disk)));
}

/// The file of document `id` was read again and holds `content`, as UTF-8 and without
/// a byte that could not be read. `disk` is its fingerprint.
pub(super) fn file_reloaded(
    id: TabId,
    content: impl Into<String>,
    disk: Option<DiskMeta>,
) -> Message {
    Message::FileReloaded {
        id,
        content: content.into(),
        encoding: FileEncoding::default(),
        lossy: false,
        disk,
    }
}

/// The write of `content` to `path` for document `id` is done, as UTF-8. `disk` is
/// the fingerprint of the file after that.
pub(super) fn file_saved(
    id: TabId,
    path: impl Into<PathBuf>,
    content: impl Into<String>,
    disk: Option<DiskMeta>,
) -> Message {
    Message::FileSaved {
        id,
        path: path.into(),
        disk,
        content: Arc::new(content.into()),
        encoding: FileEncoding::default(),
    }
}

/// The file of document `id` was looked at, and this is what was found.
pub(super) fn disk_changed(id: TabId, meta: Result<DiskMeta, Look>) -> Message {
    Message::DiskChanged { id, meta }
}

/// The file is not there.
pub(super) const GONE: Result<DiskMeta, Look> = Err(GONE_LOOK);

pub(super) const GONE_LOOK: Look = Err(ErrorKind::NotFound);

/// The document, the file, the text and the encoding of the first write in `fx`.
fn first_write(fx: &[Effect]) -> (TabId, PathBuf, Arc<String>, FileEncoding) {
    match write_file(fx).cloned() {
        Some(Effect::WriteFile {
            id,
            path,
            content,
            encoding,
            ..
        }) => (id, path, content, encoding),
        other => panic!("expected WriteFile, got {other:?}"),
    }
}

/// The shell has carried out the first write in `fx`: the file holds just what it
/// was given there.
pub(super) fn write_done(fx: &[Effect]) -> Message {
    write_done_as(fx, meta(3, 3))
}

/// Like [`write_done`], and `disk` is what the file looks like now.
pub(super) fn write_done_as(fx: &[Effect], disk: DiskMeta) -> Message {
    let (id, path, content, encoding) = first_write(fx);
    Message::FileSaved {
        id,
        path,
        disk: Some(disk),
        content,
        encoding,
    }
}

/// The save of document `id` is cancelled, and no question about it stays.
pub(super) fn abandon(state: &mut State, id: TabId) -> Vec<Effect> {
    let asks_still = false;
    update(state, Message::SaveAbandoned { id, asks_still })
}

/// The shell could not carry out the first write in `fx`.
pub(super) fn write_failed(fx: &[Effect]) -> Message {
    let (id, path, content, _) = first_write(fx);
    Message::SaveFailed {
        id,
        path,
        content,
        partly: None,
    }
}

/// The file was not the expected one, but `found`, so the shell has left out the first
/// write in `fx`.
pub(super) fn held_back(fx: &[Effect], found: Result<DiskMeta, Look>) -> Message {
    let (id, path, content, _) = first_write(fx);
    Message::SaveHeldBack {
        id,
        path,
        found,
        content,
    }
}

/// What a click on the `×` of the tab at `index` does.
pub(super) fn close_tab(s: &mut State, index: usize) -> Vec<Effect> {
    let id = s.docs[index].id;
    update(s, Message::TabClosed(id))
}

/// The tab of the `ConfirmClose` among the effects, if there is one.
pub(super) fn confirm_close(fx: &[Effect]) -> Option<TabId> {
    fx.iter().find_map(|e| match e {
        Effect::ConfirmClose { id } => Some(*id),
        _ => None,
    })
}

/// Whether the effects ask the shell to exit.
pub(super) fn has_quit(fx: &[Effect]) -> bool {
    fx.iter().any(|e| matches!(e, Effect::Quit))
}

/// The number of unsaved documents that the question about quitting is about, if the
/// effects ask it.
pub(super) fn confirm_quit(s: &State, fx: &[Effect]) -> Option<usize> {
    fx.contains(&Effect::ConfirmQuit).then(|| s.unsaved().len())
}

/// The user answers "Discard all", and the question has counted all that is unsaved.
pub(super) fn discard_all(s: &mut State) -> Vec<Effect> {
    let counted = s.unsaved();
    update(s, Message::QuitDiscardAll { counted })
}

/// Open `path`, edit it, and let another program change the file, so that a save
/// would overwrite that program's version. Returns the id of the document.
pub(super) fn edited_and_changed_on_disk(state: &mut State, path: &str) -> TabId {
    load_with_meta(state, path, "old", meta(1, 3));
    update(state, Message::Edited(format!("mine in {path}")));
    let id = state.active_doc().id;
    update(state, disk_changed(id, Ok(meta(2, 9))));
    id
}

/// The `ConfirmOverwrite` for document `id`, whose file is `name`.
pub(super) fn ask_to_overwrite(id: TabId, name: &str) -> Effect {
    Effect::ConfirmOverwrite {
        id,
        path: Path::new("/t").join(name),
    }
}

/// The ids of the documents that the effects write, in order.
pub(super) fn written(fx: &[Effect]) -> Vec<TabId> {
    fx.iter()
        .filter_map(|e| match e {
            Effect::WriteFile { id, .. } => Some(*id),
            _ => None,
        })
        .collect()
}

/// Two tabs with the file `/t/a.txt`, and `mine` and `yours` in them as unsaved text.
/// The second one got the file with "Save As".
pub(super) fn two_tabs_with_one_file(state: &mut State) -> [TabId; 2] {
    load_with_meta(state, "/t/a.txt", "old", meta(3, 3));
    let first = state.active_doc().id;
    load(state, "/t/b.txt", "old");
    let second = state.active_doc().id;
    saved(state, second, "/t/a.txt");
    for (index, text) in ["mine", "yours"].into_iter().enumerate() {
        update(state, Message::TabSelected(index));
        update(state, Message::Edited(text.into()));
    }
    [first, second]
}

/// Open `path`, a file with a byte that could not be read. Returns the effects.
pub(super) fn load_lossy(state: &mut State, path: &str) -> Vec<Effect> {
    update(
        state,
        Message::FileLoaded {
            path: PathBuf::from(path),
            content: "a\u{FFFD}b".into(),
            encoding: enc("UTF-8 BOM"),
            lossy: true,
            disk: Some(meta(1, 6)),
        },
    )
}

/// The file of document `id` was read again.
pub(super) fn loaded_again(state: &mut State, id: TabId, lossy: bool) -> Vec<Effect> {
    update(
        state,
        Message::FileReloaded {
            id,
            content: "read again".into(),
            encoding: enc("Shift_JIS"),
            lossy,
            disk: Some(meta(1, 6)),
        },
    )
}

/// A tab with the loaded text, whose file another program has changed. Ctrl+S has asked
/// whether to overwrite it.
pub(super) fn asked_about_the_loaded_text(state: &mut State) -> TabId {
    load_with_meta(state, "/t/a.txt", "mine", meta(1, 4));
    let id = state.active_doc().id;
    let meta = Ok(meta(2, 9));
    update(state, disk_changed(id, meta));
    assert!(!state.is_unsaved(id), "nothing to lose yet");
    assert_eq!(asked(&update(state, Message::SaveRequested)), [id]);
    id
}

/// The texts that the effects write, each with the name of its file.
pub(super) fn writes(fx: &[Effect]) -> Vec<(&str, &str)> {
    fx.iter()
        .filter_map(|e| match e {
            Effect::WriteFile { path, content, .. } => {
                Some((path.to_str().unwrap(), content.as_str()))
            }
            _ => None,
        })
        .collect()
}

/// The user types `text` in the active tab and presses Ctrl+S.
pub(super) fn type_and_save(state: &mut State, text: &str) -> Vec<Effect> {
    update(state, Message::Edited(text.into()));
    update(state, Message::SaveRequested)
}

/// Runs the `check` of a random test on `count` random rows, which are the same every time. The
/// coverage check runs the random tests with one case only (ADR-0105).
pub(super) fn check_the_same_rows<Row: Clone + std::fmt::Debug>(
    count: usize,
    rows: impl Strategy<Value = Row>,
    check: impl Fn(Row) -> Result<(), TestCaseError>,
) {
    let mut runner = TestRunner::deterministic();
    for _ in 0..count {
        let row = rows.new_tree(&mut runner).unwrap().current();
        check(row.clone()).unwrap_or_else(|e| panic!("{e} after {row:?}"));
    }
}
