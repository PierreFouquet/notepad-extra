//! What the tests of `app` and of its modules share: messages that the shell would send
//! and what the effects say.

use super::*;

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
        content: doc.content().into(),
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
