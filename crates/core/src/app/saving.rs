//! Saving in the core: `Save`, `Save As`, what the shell reports about a write, and the question
//! about overwriting. [`apply`](super::apply) hands each of their messages to one function here.
//!
//! Only this module changes `State::saves`, the list of the saves that have not ended. So a file is
//! written by one save at a time (ADR-0249). "Save", closing a tab and quitting all start with
//! [`save`].
//!
//! Closing tabs and quitting are in [`closing`]. What happens when another program changes a file
//! is in [`outside_changes`].

#[cfg(doc)]
use super::Message;
use super::closing::{self, close_or_ask};
use super::outside_changes;
use super::{DiskMeta, DiskStatus, Document, Effect, Expected, Look, State, TabId, go_to_tab};
use crate::encoding::FileEncoding;
use crate::text::{self, EndOfLine};
use std::path::{Path, PathBuf};
use std::sync::Arc;

impl State {
    /// Whether a save of document `id` has not ended yet. Until then, a change of its file
    /// can be that save itself (#334).
    pub fn is_being_saved(&self, id: TabId) -> bool {
        self.saving_to(id).is_some()
    }

    /// The file that "Save" would write for document `id`, and whether the user may want to
    /// keep what is in it (ADR-0293): "Save" would ask first, as far as the app knows, and the
    /// file is not missing. While "Save As" is on its way, that is the new file.
    pub fn save_target(&self, id: TabId) -> Option<(&Path, bool)> {
        let doc = self.docs.iter().find(|doc| doc.id == id)?;
        let file = file_of(self, doc)?;
        let is_written = self.saves.iter().any(|save| save.path == *file);
        let is_missing = doc.disk_status.is_missing() && !is_written;
        Some((file, needs_an_answer(self, doc) && !is_missing))
    }

    /// Whether the last save on its way to `path` is not one of document `id`. Then `path` gets
    /// the text of another tab (ADR-0221).
    pub fn another_tab_saves(&self, id: TabId, path: &Path) -> bool {
        let newest = self.saves.iter().rfind(|save| save.path == path);
        newest.is_some_and(|newest| newest.id != Some(id))
    }

    /// The index of another tab than `id` that has the file at `path`, or is being saved to
    /// it. "Save As" does not write over such a file ([`Message::SavePathTaken`]).
    pub fn other_tab_with(&self, id: TabId, path: &Path) -> Option<usize> {
        let is_being_saved = |d: &Document| {
            let to_it = |save: &Save| save.id == Some(d.id) && save.path == path;
            self.saves.iter().any(to_it)
        };
        let has =
            |d: &Document| file_of(self, d).is_some_and(|file| file == path) || is_being_saved(d);
        self.docs.iter().position(|d| d.id != id && has(d))
    }

    /// Where the newest save of document `id` goes, if it has not ended.
    pub(super) fn saving_to(&self, id: TabId) -> Option<&PathBuf> {
        let newest = self.saves.iter().rfind(|save| save.id == Some(id))?;
        Some(&newest.path)
    }
}

/// A save on its way to its file (#353). Of those to one file, only the first is being
/// written, so that they never mix.
#[derive(Debug, Clone)]
pub(super) struct Save {
    /// The document, whose tab may be closed by now. `None` if its tab has gone to another
    /// file since, with "Save As", and does not come back to this one.
    pub(super) id: Option<TabId>,
    pub(super) path: PathBuf,
    /// The [`Document::revision`] that it has.
    pub(super) revision: u64,
    /// The line ending and the encoding that it has. The text comes back from the shell.
    eol: EndOfLine,
    encoding: FileEncoding,
    /// Whether it looks at the file before it writes, if something is known about it. "Save As"
    /// does not, because its dialog has asked (ADR-0271). Nor does a save that waited for a
    /// "Save As" which failed, because nothing is known about the file.
    looks: bool,
    /// Whether the user has answered `Overwrite` for it. If its file has changed once more,
    /// the app asks again, also if that is not the tab's file (#628).
    answers_overwrite: bool,
    /// What it expects to find. The shell gets it with the write.
    expected: Option<Expected>,
    /// The [`Effect::WriteFile`] for the shell, with the text of the moment when the user
    /// saved. `None` once the shell has it.
    pub(super) waiting: Option<Effect>,
}

/// [`Message::SaveRequested`].
pub(super) fn save_requested(state: &mut State) -> Vec<Effect> {
    Vec::from_iter(save(state, state.active_doc().id))
}

/// [`Message::SaveAsRequested`].
pub(super) fn save_as_requested(state: &mut State, id: TabId) -> Vec<Effect> {
    match state.doc_mut(id) {
        Some(_) => {
            closing::take_back_discard_all(state);
            vec![Effect::PickSavePath { id }]
        }
        None => vec![],
    }
}

/// [`Message::SavePathChosen`].
pub(super) fn save_path_chosen(state: &mut State, id: TabId, path: PathBuf) -> Vec<Effect> {
    // No question about a changed file here: `disk_status` is about the *old*
    // file, and not about the path that was just chosen (ADR-0271). But if that is
    // the same file, bytes that could not be read are lost as with "Save"
    // (ADR-0224), unless a save has replaced them already or is just doing so.
    closing::take_back_discard_all(state); // also if it only asks
    let is_lost = |doc: &&Document| doc.lossy() && doc.path.as_ref() == Some(&path);
    let is_saved = |save: &Save| save.id == Some(id) && save.path == path;
    let asks =
        state.docs.iter().any(|d| d.id == id && is_lost(&d)) && !state.saves.iter().any(is_saved);
    Vec::from_iter(if asks {
        confirm_overwrite(state, id, path)
    } else {
        write(state, id, path, false, None)
    })
}

/// [`Message::FileSaved`].
pub(super) fn save_done(
    state: &mut State,
    id: TabId,
    path: PathBuf,
    disk: Option<DiskMeta>,
    content: Arc<String>,
    encoding: FileEncoding,
) -> Vec<Effect> {
    let Some(index) = state.saves.iter().position(|save| save.path == path) else {
        return vec![]; // nothing has asked for this write
    };
    // For another tab with this file, the save is a change from outside (ADR-0221).
    if let Some(disk) = disk {
        let same_file = |d: &&Document| d.id != id && d.path.as_ref() == Some(&path);
        let others = state.docs.iter().filter(same_file).map(|d| d.id);
        for id in others.collect::<Vec<_>>() {
            outside_changes::note(state, id, Ok(disk));
        }
    }
    let mut question = None;
    let saved = state.saves.remove(index).id;
    // What has waited for this save may write over it.
    let waiting = state.saves.iter_mut().filter(|save| save.path == path);
    for save in waiting.filter(|save| save.looks) {
        save.expected = disk.map(Expected::from);
    }
    if saved == Some(id) {
        // The older saves went to a file that the tab leaves now.
        for older in &mut state.saves[..index] {
            older.id.take_if(|doc| *doc == id);
        }
        let is_saving = state.is_being_saved(id);
        if let Some(doc) = state.doc_mut(id) {
            // After Save As the file may have another name or folder, so detect the
            // language again. One that the user picked stays (ADR-0065).
            doc.detected_lang = notepad_syntax::detect(&text::for_detection(&path));
            doc.path = Some(path.clone());
            doc.mark_saved(content, encoding);
            doc.outdated = is_saving; // a newer save has another text or file
            // The file on disk is now what we wrote. Remember its fingerprint
            // and clear a reported change, so that nothing happens when the
            // watch reports this write (#51).
            doc.disk_status = DiskStatus::InSync;
            doc.disk = disk;
        }
        // A question about another file than the written one stays (#629), and so does one
        // about this file while another tab is about to write over it. Otherwise nobody has
        // to answer a question about this tab any more (#575).
        let stays =
            |d: &Document| d.asks_to_overwrite.as_ref() != Some(&path) || needs_an_answer(state, d);
        let is_asked = (state.docs.iter()).any(|d| d.id == id && d.asks_to_overwrite() && stays(d));
        if !is_asked && let Some(doc) = state.doc_mut(id) {
            doc.asks_to_overwrite = None;
        }
        if !is_saving && !is_asked {
            // If the tab was waiting for this save to close (#31), close it now, or
            // ask again if something was typed while the file was being written.
            if state.pending_close.contains(&id)
                && let Some(index) = state.docs.iter().position(|d| d.id == id)
            {
                question = close_or_ask(state, index);
            }
            // If quitting was waiting for it (#69), take it off the list.
            closing::stop_waiting_for(state, id);
        }
    }
    let mut fx = Vec::from_iter(next_write(state, &path));
    fx.extend(question);
    fx
}

/// [`Message::SaveFailed`].
pub(super) fn save_failed(
    state: &mut State,
    id: TabId,
    path: PathBuf,
    content: Arc<String>,
    partly: Option<String>,
) -> Vec<Effect> {
    let Some(index) = state.saves.iter().position(|save| save.path == path) else {
        return vec![]; // nothing has asked for this write
    };
    let mut failed = state.saves.remove(index);
    let mut content = content;
    drop_unasked(state, id, &path, &mut failed, &mut content);
    if failed.id.is_some()
        && let Some(doc) = state.doc_mut(id)
    {
        doc.outdated = true; // the file can be empty or cut off now
        // Only the tab's own file, as it was loaded, is one that it must not be read from.
        if partly.is_some() && doc.path.as_ref() == Some(&path) && doc.loaded <= failed.revision {
            doc.partly = partly;
        }
    }
    // Neither the tab nor the app closes (ADR-0042). If the next save to this file
    // is a newer one of the same document, that one decides.
    let next = state.saves.iter().find(|save| save.path == path);
    if next.is_none_or(|next| next.id != failed.id) {
        closing::keep_tab_open(state, id);
        closing::keep_app_open(state);
    }
    bring_back(state, id, &failed, content);
    Vec::from_iter(next_write(state, &path))
}

/// `save` of tab `id` to `path` did not write the file. If that is still the tab's file and
/// has bytes that could not be read, a newer save of the tab has not asked about them
/// (ADR-0224). So that one is dropped too, and it and its text take the place of `save` and
/// `content`.
fn drop_unasked(
    state: &mut State,
    id: TabId,
    path: &PathBuf,
    save: &mut Save,
    content: &mut Arc<String>,
) {
    let is_lossy = |d: &Document| d.id == id && d.path.as_ref() == Some(path) && d.lossy();
    let is_newer = |other: &Save| other.id == Some(id) && other.path == *path;
    if state.docs.iter().any(is_lossy)
        && let Some(newer) = state.saves.iter().position(is_newer)
    {
        *save = state.saves.remove(newer);
        if let Some(Effect::WriteFile { content: newer, .. }) = save.waiting.take() {
            *content = newer;
        }
    }
}

/// [`Message::SaveHeldBack`].
pub(super) fn save_held_back(
    state: &mut State,
    id: TabId,
    path: PathBuf,
    found: Result<DiskMeta, Look>,
    mut content: Arc<String>,
) -> Vec<Effect> {
    let Some(index) = state.saves.iter().position(|save| save.path == path) else {
        return vec![]; // nothing has asked for this write
    };
    let mut held_back = state.saves.remove(index);
    // The tab can be closed by now or have gone to another file.
    let is_its_file = |d: &&Document| d.id == id && d.path.as_ref() == Some(&path);
    let mut fx = vec![];
    if state.docs.iter().any(|d| is_its_file(&d)) {
        fx = outside_changes::note(state, id, found);
    }
    drop_unasked(state, id, &path, &mut held_back, &mut content);
    let is_newer = |save: &Save| save.id == Some(id) && save.path == path;
    let has_newer = state.saves.iter().any(is_newer);
    fx.extend(next_write(state, &path));
    if has_newer {
        return fx; // that one asks if it has to
    }
    // After "Overwrite" the question can be about another file than the tab's.
    let answered = held_back.answers_overwrite;
    let asks_about = |d: &&Document| d.id == id && (answered || d.path.as_ref() == Some(&path));
    let doc = state.docs.iter().find(asks_about);
    let can_ask = |d: &&Document| d.loaded <= held_back.revision && !state.is_being_saved(id);
    let Some(doc) = doc.filter(can_ask) else {
        // There is no tab to ask about, or the text that was saved is not in it any more,
        // because the file was loaded again. The file stays as the other program has left
        // it, and nothing closes, as after a save that failed.
        closing::keep_tab_open(state, id);
        closing::keep_app_open(state);
        if held_back.id.is_some()
            && let Some(doc) = state.doc_mut(id)
            && doc.loaded <= held_back.revision
        {
            doc.outdated = true; // the file does not have the text
        }
        bring_back(state, id, &held_back, content);
        let message = format!(
            "Failed to save file: another program has changed {}",
            text::isolated(path.display().to_string().into())
        );
        fx.push(Effect::ShowError {
            file: path,
            message,
        });
        return fx;
    };
    let can_wait = state.saves_all && doc.dirty() && !state.pending_close.contains(&id);
    if state.pending_quit.is_some() {
        if can_wait {
            // "Save all" asks about one file after the other.
            closing::stop_waiting_for(state, id);
            return fx;
        }
        closing::wait_for(state, id);
    }
    fx.extend(confirm_overwrite(state, id, path));
    fx
}

/// [`Message::SaveAbandoned`].
pub(super) fn save_abandoned(state: &mut State, id: TabId, asks_still: bool) -> Vec<Effect> {
    closing::keep_tab_open(state, id);
    // If a save is cancelled while all documents are saved for quitting (#69), the app
    // does not quit, and every tab stays open (ADR-0042). That goes for one that "Save
    // all" has not come to yet, too: its question can be older (ADR-0275).
    let is_left = state.saves_all && state.is_unsaved(id);
    if is_left
        || state
            .pending_quit
            .as_ref()
            .is_some_and(|pending| pending.contains(&id))
    {
        closing::keep_app_open(state);
    }
    if !asks_still && let Some(doc) = state.doc_mut(id) {
        doc.asks_to_overwrite = None;
    }
    vec![]
}

/// [`Message::SavePathTaken`].
pub(super) fn save_path_taken(
    state: &mut State,
    id: TabId,
    path: PathBuf,
    asks_still: bool,
) -> Vec<Effect> {
    let Some(index) = state.other_tab_with(id, &path) else {
        return vec![]; // that tab is closed
    };
    let mut fx = save_abandoned(state, id, asks_still);
    fx.extend(go_to_tab(state, index));
    let message = format!(
        "\u{201c}{}\u{201d} is already open in another tab, so nothing was saved.",
        text::isolated(text::basename(&path))
    );
    fx.push(Effect::ShowError {
        file: path,
        message,
    });
    fx
}

/// [`Message::OverwriteConfirmed`].
pub(super) fn overwrite_confirmed(
    state: &mut State,
    id: TabId,
    path: PathBuf,
    look: Option<Look>,
) -> Vec<Effect> {
    // The user agreed to overwrite the file (#51, #214), so write it now.
    // `FileSaved` then remembers the new fingerprint and clears the status.
    let Some(doc) = state.docs.iter().find(|d| d.id == id) else {
        return vec![];
    };
    if file_of(state, doc).is_none() {
        // Its "Save As" has failed since the question came up, and it has no other
        // file. The user still wants the text saved (#558).
        return Vec::from_iter(save(state, id));
    }
    // Of a file that is not the tab's, only the look of the question is known.
    let expected = if doc.path.as_ref() == Some(&path) {
        let known = doc.expected(&path).zip(look.or(doc.last_look()));
        known.map(|(known, look)| Expected { look, ..known })
    } else if look.is_none() {
        // Nobody has seen that file, so the save would not know what to look for, not
        // even behind another save to it, which can fail (#538). Ask again.
        closing::take_back_discard_all(state);
        return Vec::from_iter(confirm_overwrite(state, id, path));
    } else {
        look.map(|look| Expected { look, hash: None })
    };
    let fx = write(state, id, path.clone(), true, expected);
    let is_it = |save: &&mut Save| save.id == Some(id) && save.path == path;
    if let Some(save) = state.saves.iter_mut().rfind(is_it) {
        save.answers_overwrite = true;
    }
    Vec::from_iter(fx)
}

/// What has to happen to save document `id`: [`write`] it, ask for a path if it has
/// none, or ask first if the save would lose something that is in the file. "Save",
/// closing a tab and quitting all start here, so none of them does that without a
/// question. The shell names each message that leads here in `Shell::check_texts_before`.
pub(super) fn save(state: &mut State, id: TabId) -> Option<Effect> {
    closing::take_back_discard_all(state);
    let doc = state.docs.iter().find(|d| d.id == id)?;
    match file_of(state, doc).cloned() {
        Some(path) if needs_an_answer(state, doc) => confirm_overwrite(state, id, path),
        Some(path) => {
            let expected = doc.expected(&path);
            write(state, id, path, true, expected)
        }
        None => Some(Effect::PickSavePath { id }),
    }
}

/// The file of `doc`. While "Save As" is on its way, that is the new one.
pub(super) fn file_of<'a>(state: &'a State, doc: &'a Document) -> Option<&'a PathBuf> {
    state.saving_to(doc.id).or(doc.path.as_ref())
}

/// Whether a save has to ask before it overwrites the file of `doc`: another program has
/// changed it ([`DiskStatus::save_asks`]), it has bytes that could not be read (ADR-0224), or
/// another tab is saving to it (ADR-0221). While `doc` itself is being saved, a reported
/// change can be that save, which replaces the bytes too. [`Message::SaveHeldBack`] says what
/// happens if it does not.
pub(super) fn needs_an_answer(state: &State, doc: &Document) -> bool {
    let Some(path) = file_of(state, doc) else {
        return false;
    };
    match state.saves.iter().rfind(|save| save.path == *path) {
        Some(newest) => newest.id != Some(doc.id),
        None => doc.disk_status.save_asks() || doc.lossy(),
    }
}

/// Put the text of `save`, which did not get into its file, into a new unsaved tab, if tab `id`
/// was closed or loaded again since. That is not needed if the tab has gone to another file with
/// this text or a newer one, or is just saving one. The new tab has no file and is not selected
/// (ADR-0274).
fn bring_back(state: &mut State, id: TabId, save: &Save, content: Arc<String>) {
    let is_open = |doc: &Document| doc.id == id && doc.loaded <= save.revision;
    let has_it = |other: &Save| other.id == Some(id) && other.revision >= save.revision;
    let is_safe = state.docs.iter().any(is_open) || state.saves.iter().any(has_it);
    if is_safe || save.id.is_none() || content.is_empty() {
        return;
    }
    let mut doc = Document::blank(state.alloc_id());
    let text = Arc::unwrap_or_clone(content);
    doc.load(text, save.eol, save.encoding, false, None);
    doc.outdated = true; // no file has this text
    state.docs.push(doc);
}

/// Ask whether to overwrite the file of document `id`. Until the answer, the document
/// counts as unsaved, so that neither its tab nor the app closes without a question
/// (#575). Every answer ends that ([`write`] and [`Message::SaveAbandoned`]), and so does a
/// save after which there is nothing to ask any more ([`Message::FileSaved`]).
pub(super) fn confirm_overwrite(state: &mut State, id: TabId, path: PathBuf) -> Option<Effect> {
    let doc = state.doc_mut(id)?;
    doc.asks_to_overwrite = Some(path.clone());
    Some(Effect::ConfirmOverwrite { id, path })
}

/// Save document `id` to `path`, with the text, the line endings and the encoding that it
/// has now. One that `looks` writes only if the file there is the `expected` one
/// ([`Effect::WriteFile`]). If the file is being written already, there is no effect yet, and
/// the save waits for [`next_write`]. An older one of this document that still waits is
/// dropped (#353). Why it keeps the text of this moment: ADR-0249.
fn write(
    state: &mut State,
    id: TabId,
    path: PathBuf,
    looks: bool,
    expected: Option<Expected>,
) -> Option<Effect> {
    closing::take_back_discard_all(state);
    let doc = state.docs.iter_mut().find(|d| d.id == id)?;
    doc.asks_to_overwrite = None;
    // The newest one of the document counts too: after "Save As" it can have to come back
    // to `path`, although that file is just getting this very text.
    let of_file_or_doc = |save: &&Save| save.path == path || save.id == Some(id);
    if let Some(newest) = state.saves.iter().rfind(of_file_or_doc)
        && (&newest.path, newest.id, newest.revision) == (&path, Some(id), doc.revision)
    {
        return None; // it has this very text already
    }
    state
        .saves
        .retain(|save| save.waiting.is_none() || save.path != path || save.id != Some(id));
    // One that looks, but knows of no file, looks for the same one as the save that is
    // running. That one can have waited for a new file, and then not get its text there (#608).
    let running = state.saves.iter().find(|save| save.path == path);
    let expected = expected.or_else(|| running.filter(|_| looks)?.expected);
    state.saves.push(Save {
        id: Some(id),
        path: path.clone(),
        revision: doc.revision,
        eol: doc.eol,
        encoding: doc.encoding,
        looks,
        answers_overwrite: false,
        expected,
        waiting: Some(Effect::WriteFile {
            id,
            path: path.clone(),
            content: doc.text_to_save(),
            eol: doc.eol,
            encoding: doc.encoding,
            expected: None, // set by `next_write`
        }),
    });
    next_write(state, &path)
}

/// Start the oldest save to `path`. There is nothing to do if it is running already, or
/// if there is none (#353).
fn next_write(state: &mut State, path: &Path) -> Option<Effect> {
    let oldest = state.saves.iter_mut().find(|save| save.path == path)?;
    let mut write = oldest.waiting.take();
    if let Some(Effect::WriteFile { expected, .. }) = &mut write {
        *expected = oldest.expected;
    }
    write
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use super::super::*;
    use super::*;
    use proptest::prelude::*;
    use proptest::test_runner::TestCaseError;
    use std::collections::HashSet;

    fn show_error(file: &str, message: &str) -> Effect {
        Effect::ShowError {
            file: file.into(),
            message: message.into(),
        }
    }

    #[test]
    fn save_without_path_asks_for_one_then_writes() {
        let mut s = State::default();
        update(&mut s, Message::Edited("hi".into()));
        let id = s.active_doc().id;
        assert_eq!(
            update(&mut s, Message::SaveRequested),
            vec![Effect::PickSavePath { id }]
        );
        let fx = update(
            &mut s,
            Message::SavePathChosen {
                id,
                path: PathBuf::from("/tmp/out.txt"),
            },
        );
        // The file may turn out not to be writable. Until it is written, it is not the
        // tab's file.
        assert_eq!(s.active_doc().path, None);
        assert_eq!(
            fx,
            vec![Effect::WriteFile {
                id,
                path: PathBuf::from("/tmp/out.txt"),
                content: Arc::new("hi".into()),
                eol: EndOfLine::Lf,
                encoding: FileEncoding::default(),
                expected: None,
            }]
        );
    }

    #[test]
    fn a_save_shares_the_text_with_the_document() {
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "one");
        let save = type_and_save(&mut s, "one two");
        let text = s.active_doc().content().as_ptr();
        assert_eq!(writes(&save)[0].1.as_ptr(), text, "the text was copied");
        // The same for a save that has waited for this one.
        update(&mut s, Message::Edited("one two three".into()));
        assert_eq!(update(&mut s, Message::SaveRequested), []);
        let text = s.active_doc().content().as_ptr();
        let next = update(&mut s, write_done(&save));
        assert_eq!(writes(&next)[0].1.as_ptr(), text, "the text was copied");
    }

    #[test]
    fn what_is_typed_during_a_save_does_not_reach_the_file() {
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "one");
        // There is room for more letters, so nothing but the save keeps the text as it is.
        let save = type_and_save(&mut s, "one two");
        for (range, text) in [(0..3, "six"), (7..7, " and more")] {
            let text = text.to_string();
            update(&mut s, Message::PartEdited { range, text });
        }
        assert_eq!(s.active_doc().content(), "six two and more");
        // Nor what is undone, or typed while another save waits.
        assert_eq!(update(&mut s, Message::SaveRequested), []);
        update(&mut s, Message::Undo);
        update(&mut s, Message::Edited("nine".into()));
        assert_eq!(writes(&save), [("/t/a.txt", "one two")]);
        let next = update(&mut s, write_done(&save));
        assert_eq!(writes(&next), [("/t/a.txt", "six two and more")]);
        assert_eq!(s.active_doc().content(), "nine");
    }

    #[test]
    fn crlf_document_is_written_back_with_crlf() {
        let mut s = State::default();
        load(&mut s, "/tmp/win.txt", "a\r\nb\r\n");
        assert_eq!(s.active_doc().eol, EndOfLine::Crlf);
        assert_eq!(s.active_doc().content(), "a\nb\n"); // kept with LF
        let fx = update(&mut s, Message::SaveRequested);
        assert_eq!(
            fx,
            vec![Effect::WriteFile {
                id: s.active_doc().id,
                path: PathBuf::from("/tmp/win.txt"),
                content: Arc::new("a\nb\n".into()),
                eol: EndOfLine::Crlf, // restored on save
                encoding: FileEncoding::default(),
                expected: None,
            }]
        );
    }

    #[test]
    fn file_saved_clears_dirty_and_updates_language() {
        let mut s = State::default();
        update(&mut s, Message::Edited("code".into()));
        let id = s.active_doc().id;
        saved(&mut s, id, "/tmp/new.py");
        assert!(!s.active_doc().dirty());
        assert_eq!(s.active_doc().language(), "Python");
        assert_eq!(s.active_doc().title(), "new.py");
    }

    #[test]
    fn opening_and_saving_look_at_the_folder_for_the_language() {
        let mut s = State::default();
        load(&mut s, "/home/me/.ssh/config", "Host a");
        assert_eq!(s.active_doc().language(), "SSH Config");
        let id = s.active_doc().id;
        saved(&mut s, id, "/etc/ssh/sshd_config.d/a.conf");
        assert_eq!(s.active_doc().language(), "SSHD Config");
        saved(&mut s, id, "/home/me/config");
        assert_eq!(s.active_doc().language(), notepad_syntax::PLAIN_TEXT);
    }

    /// The file of document `id` was read again and holds `text`.
    fn load_again(state: &mut State, id: TabId, text: &str) {
        let disk = Some(meta(9, text.len() as u64));
        update(state, file_reloaded(id, text, disk));
    }

    #[test]
    fn an_edit_during_a_save_stays_unsaved_until_it_is_undone() {
        // The user goes on typing the same word while the file is being written.
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "");
        update(&mut s, Message::Edited("a".into()));
        update(&mut s, Message::Edited("ab".into()));
        let save = update(&mut s, Message::SaveRequested);
        update(&mut s, Message::Edited("abc".into()));
        let fx = update(&mut s, write_done(&save));
        assert!(s.active_doc().dirty(), "the file holds \"ab\"");
        assert_eq!(fx, []);
        update(&mut s, Message::Undo);
        assert_eq!(s.active_doc().content(), "ab");
        assert!(!s.active_doc().dirty());
    }

    #[test]
    fn an_encoding_chosen_during_a_save_stays_unsaved() {
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "old");
        update(&mut s, Message::Edited("new".into()));
        let save = update(&mut s, Message::SaveRequested);
        update(&mut s, Message::SetEncoding("Windows-1252".into()));
        update(&mut s, write_done(&save));
        assert!(s.active_doc().dirty(), "the file is still in UTF-8");
        update(&mut s, Message::SetEncoding("UTF-8".into()));
        assert!(!s.active_doc().dirty());
    }

    #[test]
    fn after_a_save_an_undo_during_it_is_compared_with_the_written_text() {
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "old");
        update(&mut s, Message::Edited("new".into()));
        // An edit that is taken back before the save is done leaves nothing unsaved.
        let save = update(&mut s, Message::SaveRequested);
        update(&mut s, Message::Edited("newer".into()));
        update(&mut s, Message::Undo);
        update(&mut s, write_done(&save));
        assert!(!s.active_doc().dirty());
        // Undo further back than the written text does, until redo brings it back.
        let save = update(&mut s, Message::SaveRequested);
        update(&mut s, Message::Undo);
        assert_eq!(s.active_doc().content(), "old");
        update(&mut s, write_done(&save));
        assert!(s.active_doc().dirty(), "the file holds \"new\"");
        update(&mut s, Message::Redo);
        assert!(!s.active_doc().dirty());
    }

    #[test]
    fn after_a_save_that_failed_no_text_counts_as_saved() {
        // The write had emptied the file. Undo then took the dot away, and the tab closed
        // without a question, although its text was nowhere else.
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "old");
        let id = s.active_doc().id;
        let save = type_and_save(&mut s, "new");
        update(&mut s, write_failed(&save));
        update(&mut s, Message::Undo);
        assert_eq!(s.active_doc().content(), "old");
        assert!(s.active_doc().dirty(), "the file can be empty");
        assert!(confirm_close(&close_tab(&mut s, 0)).is_some());
        // The next save that works ends that.
        saved(&mut s, id, "/t/a.txt");
        assert!(!s.active_doc().dirty());

        // Without any change the dot comes with the failure.
        let save = update(&mut s, Message::SaveRequested);
        assert!(!s.active_doc().dirty());
        let fx = update(&mut s, write_failed(&save));
        assert_eq!(fx, []);
        assert!(s.active_doc().dirty());
        // Or the file is read again.
        load_again(&mut s, id, "ol");
        assert!(!s.active_doc().dirty());
    }

    #[test]
    fn a_reload_during_a_save_is_compared_with_the_written_text() {
        // The file was read before the write changed it, so the tab shows the older
        // text and the file holds the newer one.
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "old");
        update(&mut s, Message::Edited("new".into()));
        let save = update(&mut s, Message::SaveRequested);
        let id = s.active_doc().id;
        update(&mut s, file_reloaded(id, "old", None));
        update(&mut s, write_done(&save));
        assert_eq!(s.active_doc().content(), "old");
        assert!(s.active_doc().dirty());
    }

    #[test]
    fn save_path_chosen_for_unknown_id_does_nothing() {
        let mut s = State::default();
        let fx = update(
            &mut s,
            Message::SavePathChosen {
                id: 9999,
                path: PathBuf::from("/tmp/x"),
            },
        );
        assert!(fx.is_empty());
    }

    #[test]
    fn a_write_that_nothing_has_asked_for_does_nothing() {
        let mut s = State::default();
        update(&mut s, Message::Edited("unsaved".into()));
        let fx = update(&mut s, file_saved(9999, "/tmp/x.rs", "", None));
        assert!(fx.is_empty());
        assert!(s.active_doc().dirty());
        assert_eq!(s.active_doc().language(), "Plain Text"); // untouched
    }

    #[test]
    fn a_failed_save_that_nothing_has_asked_for_changes_nothing() {
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "text");
        let id = s.active_doc().id;
        let save = update(&mut s, Message::SaveRequested);
        // The tab and the app wait for that save. The tab has no unsaved changes, and a
        // failed save would give it some.
        update(&mut s, Message::TabClosed(id));
        update(&mut s, Message::QuitRequested);
        assert_eq!(s.pending_close, [id]);
        assert!(!s.active_doc().dirty());
        let failed = Message::SaveFailed {
            partly: None,
            id,
            path: "/u/a.txt".into(),
            content: Arc::new("other".into()),
        };
        let before = format!("{s:?}");
        assert_eq!(update(&mut s, failed), []);
        assert_eq!(format!("{s:?}"), before);
        // The app still waits for the save of `a.txt`, and quits after it.
        assert!(has_quit(&update(&mut s, write_done(&save))));
    }

    #[test]
    fn a_save_asks_before_it_overwrites_a_changed_file() {
        let mut s = State::default();
        load_with_meta(&mut s, "/t/a.txt", "abc", meta(1, 3));
        update(&mut s, Message::Edited("mine\n".into()));
        update(&mut s, Message::SetEncoding("Windows-1252".into()));
        let id = s.active_doc().id;
        update(&mut s, disk_changed(id, Ok(meta(2, 9))));

        let fx = update(&mut s, Message::SaveRequested);
        assert_eq!(
            fx,
            vec![Effect::ConfirmOverwrite {
                id,
                path: "/t/a.txt".into(),
            }],
            "the file has changed, so the save asks and does not write over it"
        );

        // After the user has agreed, the file is written, also when another tab is active.
        let written = [Effect::WriteFile {
            id,
            path: PathBuf::from("/t/a.txt"),
            content: Arc::new("mine\n".into()),
            eol: EndOfLine::Lf,
            encoding: enc("Windows-1252"),
            expected: Some(Expected {
                look: meta(2, 9).look(),
                hash: Some(1),
            }),
        }];
        let fx = overwrite(&mut s, id, None);
        assert_eq!(fx, written);
        update(&mut s, write_failed(&fx));
        load(&mut s, "/t/other.txt", "other\r\n");
        assert_eq!(overwrite(&mut s, id, None), written);
    }

    /// What the first write in `fx` expects to find.
    fn expected(fx: &[Effect]) -> Option<Expected> {
        match write_file(fx) {
            Some(Effect::WriteFile { expected, .. }) => *expected,
            other => panic!("expected WriteFile, got {other:?}"),
        }
    }

    #[test]
    fn a_save_expects_the_file_that_the_user_knows() {
        let (loaded, theirs) = (meta(1, 3), meta(2, 9));
        let mut s = State::default();
        load_with_meta(&mut s, "/t/a.txt", "old", loaded);
        let id = s.active_doc().id;
        let save = |s: &mut State| expected(&update(s, Message::SaveRequested));
        assert_eq!(save(&mut s.clone()), Some(loaded.into()));
        // The file was deleted, and the user keeps the text in the editor.
        let mut gone = s.clone();
        update(&mut gone, disk_changed(id, GONE));
        update(&mut gone, Message::KeepMine { id });
        let nothing = Expected {
            look: Err(ErrorKind::NotFound),
            hash: Some(loaded.hash),
        };
        assert_eq!(save(&mut gone), Some(nothing));
        // The user agrees to overwrite the version that the question was about, whatever was
        // reported since. The one that was loaded may be there as well.
        let later = Ok(theirs);
        update(&mut s, disk_changed(id, later));
        for (look, asked_about) in [(None, theirs.look()), (Some(GONE_LOOK), GONE_LOOK)] {
            let fx = overwrite(&mut s.clone(), id, look);
            let known = Expected {
                look: asked_about,
                hash: Some(loaded.hash),
            };
            assert_eq!(expected(&fx), Some(known));
        }
        // The file was deleted, and the answer comes before the shell has looked at it.
        let mut gone = s.clone();
        update(&mut gone, disk_changed(id, GONE));
        let fx = overwrite(&mut gone, id, None);
        assert_eq!(expected(&fx), Some(nothing));
        // The system's dialog has asked already, also about the tab's own file. The next save
        // expects what this one has written.
        for path in ["/t/new.txt", "/t/a.txt"] {
            let mut s = s.clone();
            let fx = save_as(&mut s, id, path);
            assert_eq!(expected(&fx), None);
            update(&mut s, write_done_as(&fx, meta(4, 4)));
            assert_eq!(save(&mut s), Some(meta(4, 4).into()));
        }
    }

    #[test]
    fn a_save_over_a_file_that_nobody_has_reported_asks_first() {
        // Regression (#211): the text of the other program was gone.
        let theirs = meta(2, 9);
        for (found, status) in [
            (Ok(theirs), DiskStatus::Modified(theirs)),
            (
                GONE,
                DiskStatus::Gone {
                    answered: false,
                    look: GONE_LOOK,
                },
            ),
        ] {
            let mut s = State::default();
            load_with_meta(&mut s, "/t/a.txt", "old", meta(1, 3));
            let id = s.active_doc().id;
            let save = type_and_save(&mut s, "mine");
            load(&mut s, "/t/other.txt", "another tab is the active one");
            let fx = update(&mut s, held_back(&save, found));
            assert_eq!(fx, [ask_to_overwrite(id, "a.txt")]);
            let doc = &s.docs[0];
            assert_eq!((doc.disk_status, doc.dirty()), (status, true));
            assert!(!s.is_being_saved(id));
            // It is one question, and the answer writes the text.
            let look = Some(GONE_LOOK);
            let fx = overwrite(&mut s, id, look);
            assert_eq!(writes(&fx), [("/t/a.txt", "mine")]);
            // The file has changed again since the question.
            let again = held_back(&fx, Ok(meta(5, 5)));
            assert_eq!(
                update(&mut s.clone(), again),
                [ask_to_overwrite(id, "a.txt")]
            );
            update(&mut s, write_done(&fx));
            assert!(!s.docs[0].dirty());
        }

        // The user already knows that the file is gone, but has learned it after the save.
        let mut s = State::default();
        load_with_meta(&mut s, "/t/a.txt", "old", meta(1, 3));
        let id = s.active_doc().id;
        let save = type_and_save(&mut s, "mine");
        update(&mut s, disk_changed(id, GONE));
        update(&mut s, Message::KeepMine { id });
        let fx = update(&mut s, held_back(&save, GONE));
        assert_eq!(fx, [ask_to_overwrite(id, "a.txt")]);
    }

    #[test]
    fn a_save_that_was_held_back_writes_nothing_that_was_never_saved() {
        // The user has loaded the file again during the save, and types. The text that was saved
        // is in no tab any more (ADR-0274). A question would be about the wrong text, also if
        // parts of the file could not be read (ADR-0224), or if it has changed after it was loaded.
        for (lossy, found) in [(false, 2), (true, 2), (false, 3)] {
            let mut s = State::default();
            load_with_meta(&mut s, "/t/a.txt", "old", meta(1, 3));
            let id = s.active_doc().id;
            update(&mut s, Message::Edited("mine".into()));
            let save = update(&mut s, Message::TabCloseSave(id));
            let reloaded = Message::FileReloaded {
                id,
                content: "theirs".into(),
                encoding: FileEncoding::default(),
                lossy,
                disk: Some(meta(2, 6)),
            };
            update(&mut s, reloaded);
            update(&mut s, Message::Edited("half a sen".into()));
            let fx = update(&mut s, held_back(&save, Ok(meta(found, 6))));
            let error = "Failed to save file: another program has changed /t/a.txt";
            assert_eq!(fx, [show_error("/t/a.txt", error)]);
            assert!(s.active_doc().dirty() && !s.closing_waits_for_save());
            // Nobody has asked for that write any more.
            assert_eq!(update(&mut s, held_back(&save, GONE)), []);
        }

        // Another tab with the file waits, and after that this tab once more.
        let mut s = State::default();
        let [first, second] = two_tabs_with_one_file(&mut s);
        update(&mut s, Message::TabSelected(0));
        let look = None;
        let running = update(&mut s, Message::SaveRequested);
        overwrite(&mut s, second, look);
        update(&mut s, Message::Edited("mine again".into()));
        overwrite(&mut s, first, look);
        update(&mut s, Message::Edited("mine again and half a sen".into()));
        let fx = update(&mut s, held_back(&running, Ok(meta(9, 6))));
        assert_eq!(writes(&fx), [("/t/a.txt", "yours")]);
        let tells_the_user = |e: &Effect| {
            matches!(
                e,
                Effect::ShowError { .. } | Effect::ConfirmOverwrite { .. }
            )
        };
        assert!(!fx.iter().any(tells_the_user), "the newer save decides");
        let fx = update(&mut s, write_done(&fx));
        assert_eq!(writes(&fx), [("/t/a.txt", "mine again")]);
    }

    #[test]
    fn a_saved_text_that_no_tab_has_any_more_comes_back_as_an_unsaved_tab() {
        // The user had saved it (#211), and then it was in no file and in no tab.
        type Way = fn(&mut State, TabId) -> Vec<Effect>;
        let ways: [Way; 2] = [
            |s, id| update(s, Message::TabCloseDiscard(id)),
            |s, id| loaded_again(s, id, false),
        ];
        let ends: [fn(&[Effect]) -> Message; 2] =
            [write_failed, |save| held_back(save, Ok(meta(2, 9)))];
        for (way, end) in ways.into_iter().flat_map(|way| ends.map(|end| (way, end))) {
            let mut s = State::default();
            load(&mut s, "/t/a.txt", "old\r\n");
            load(&mut s, "/t/b.txt", "b");
            let id = s.docs[0].id;
            update(&mut s, Message::TabSelected(0));
            update(&mut s, Message::SetEncoding("UTF-16 LE".into()));
            let encoding = s.docs[0].encoding;
            assert_ne!(encoding, FileEncoding::default());
            let save = type_and_save(&mut s, "mine\n");
            way(&mut s, id);
            let selected = s.active_doc().id;
            let counted = s.unsaved();
            discard_all(&mut s);
            let fx = update(&mut s, end(&save));
            assert!(!fx.contains(&Effect::Quit) && !s.closing_waits_for_save());
            // "Discard all" for the question from before is not about this text.
            let fx = update(&mut s, Message::QuitDiscardAll { counted });
            assert_eq!(fx, [Effect::ConfirmQuit]);

            let doc = s.docs.last().expect("a tab");
            let new_tab = doc.id;
            assert_eq!((doc.content(), doc.eol), ("mine\n", EndOfLine::Crlf));
            assert_eq!((doc.encoding, doc.lossy()), (encoding, false));
            assert!(doc.dirty());
            assert_eq!(s.active_doc().id, selected, "the user may be typing there");
            // The app asks about it, and a save asks for a name. So the file of the other
            // program is never overwritten without a question.
            let fx = update(&mut s, Message::QuitRequested);
            assert_eq!(fx, [Effect::ConfirmQuit]);
            let fx = update(&mut s, Message::TabCloseSave(new_tab));
            assert_eq!(fx, [Effect::PickSavePath { id: new_tab }]);
        }
    }

    #[test]
    fn a_saved_text_comes_back_only_if_it_would_be_lost() {
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "old");
        let id = s.active_doc().id;
        // The tab still has it, whether something was typed or not.
        let save = update(&mut s, Message::SaveRequested);
        update(&mut s, write_failed(&save));
        assert_eq!(s.docs.len(), 1);
        let save = type_and_save(&mut s, "mine");
        update(&mut s, write_failed(&save));
        assert_eq!(s.docs.len(), 1);
        // So does one that has gone to another file.
        let save = type_and_save(&mut s, "mine, again");
        let moved = save_as(&mut s, id, "/t/b.txt");
        update(&mut s, write_done(&moved));
        update(&mut s, held_back(&save, GONE));
        assert_eq!(s.docs.len(), 1);
        // There is nothing in it.
        let save = type_and_save(&mut s, "");
        update(&mut s, Message::TabCloseDiscard(id));
        update(&mut s, write_failed(&save));
        assert_eq!(s.docs.len(), 1);

        // A newer save of the tab goes on. If that does not work either, its text comes back.
        load(&mut s, "/t/c.txt", "old");
        let id = s.active_doc().id;
        let save = type_and_save(&mut s, "first");
        type_and_save(&mut s, "second");
        update(&mut s, Message::TabCloseDiscard(id));
        let tabs = s.docs.len();
        let save = update(&mut s, write_failed(&save));
        assert_eq!(writes(&save), [("/t/c.txt", "second")]);
        assert_eq!(s.docs.len(), tabs);
        update(&mut s, held_back(&save, GONE));
        assert_eq!(s.docs.len(), tabs + 1);
        assert_eq!(s.docs[tabs].content(), "second");

        // An older one that goes on does not have the text.
        load(&mut s, "/t/d.txt", "old");
        let id = s.active_doc().id;
        type_and_save(&mut s, "first");
        update(&mut s, Message::Edited("third".into()));
        let moved = save_as(&mut s, id, "/t/e.txt");
        update(&mut s, Message::TabCloseDiscard(id));
        update(&mut s, write_failed(&moved));
        assert_eq!(s.docs.last().map(Document::content), Some("third"));
    }

    #[test]
    fn a_saved_text_does_not_come_back_if_the_tab_has_gone_to_another_file_with_it() {
        // The drive hangs, so the user saves the text somewhere else and closes the tab.
        for is_done in [false, true] {
            let mut s = State::default();
            load(&mut s, "/t/a.txt", "old");
            let id = s.active_doc().id;
            let first = type_and_save(&mut s, "first");
            type_and_save(&mut s, "second");
            let moved = save_as(&mut s, id, "/t/b.txt");
            if is_done {
                update(&mut s, write_done(&moved));
            }
            update(&mut s, Message::TabCloseDiscard(id));
            let second = update(&mut s, write_failed(&first));
            update(&mut s, write_failed(&second));
            assert_eq!(s.docs.len(), 1, "is_done = {is_done}");
            if !is_done {
                // That does not work either.
                update(&mut s, write_failed(&moved));
                let last = s.docs.last().expect("a tab");
                assert_eq!((s.docs.len(), last.content()), (2, "second"));
            }
        }
    }

    #[test]
    fn a_saved_text_comes_back_if_the_file_that_had_it_can_be_cut_off() {
        // The user goes to another file and back to the first one, which has the text by then. The
        // last save writes it once more and breaks off in the middle.
        for back_ends_first in [true, false] {
            let mut s = State::default();
            load(&mut s, "/t/a.txt", "old");
            let id = s.active_doc().id;
            let first = type_and_save(&mut s, "mine");
            let moved = save_as(&mut s, id, "/t/b.txt");
            save_as(&mut s, id, "/t/a.txt");
            let back = update(&mut s, write_done(&first));
            update(&mut s, Message::TabCloseDiscard(id));
            let mut ends = [write_failed(&back), write_failed(&moved)];
            if !back_ends_first {
                ends.reverse();
            }
            for end in ends {
                assert_eq!(s.docs.len(), 1, "the other save goes on");
                update(&mut s, end);
            }
            let last = s.docs.last().expect("a tab");
            assert_eq!((s.docs.len(), last.content()), (2, "mine"));
        }
    }

    #[test]
    fn of_two_saves_that_are_given_up_the_newer_text_comes_back() {
        // The second one has not asked about bytes that could not be read.
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "old");
        let id = s.active_doc().id;
        let save = type_and_save(&mut s, "first");
        type_and_save(&mut s, "second");
        loaded_again(&mut s, id, true);
        update(&mut s, held_back(&save, Ok(meta(2, 9))));
        let texts: Vec<_> = s.docs.iter().map(Document::content).collect();
        assert_eq!(texts, ["read again", "second"]);
        assert!(s.saves.is_empty());
    }

    #[test]
    fn a_save_that_has_waited_asks_before_bytes_that_could_not_be_read_are_lost() {
        // They were loaded while the save before it was running, and that one was held back.
        let mut s = State::default();
        load_with_meta(&mut s, "/t/a.txt", "old", meta(1, 3));
        let id = s.active_doc().id;
        let save = type_and_save(&mut s, "mine");
        let reloaded = Message::FileReloaded {
            id,
            content: "theirs \u{FFFD}".into(),
            encoding: FileEncoding::default(),
            lossy: true,
            disk: Some(meta(2, 8)),
        };
        update(&mut s, reloaded);
        type_and_save(&mut s, "theirs \u{FFFD} and mine");
        let with_another_tab = s.clone();
        let fx = update(&mut s, held_back(&save, Ok(meta(2, 8))));
        assert_eq!((writes(&fx), asked(&fx)), (vec![], vec![id]));
        assert!(s.active_doc().dirty());
        assert_eq!(asked(&update(&mut s, Message::SaveRequested)), [id]);

        // The save of another tab to this file still has its turn. Its user has agreed to that.
        let mut s = with_another_tab;
        load(&mut s, "/t/b.txt", "b");
        let other = s.active_doc().id;
        save_as(&mut s, other, "/t/a.txt");
        let fx = update(&mut s, held_back(&save, Ok(meta(2, 8))));
        assert_eq!(writes(&fx), [("/t/a.txt", "b")]);
    }

    #[test]
    fn save_as_onto_the_file_of_another_tab_writes_nothing() {
        // Regression (#422): both tabs then had the file, and both could write into it.
        for (being_saved, quits) in [(false, false), (false, true), (true, false), (true, true)] {
            let mut s = State::default();
            let first = if being_saved {
                update(&mut s, Message::Edited("abc".into()));
                let first = s.active_doc().id;
                save_as(&mut s, first, "/t/a.txt");
                first
            } else {
                load(&mut s, "/t/a.txt", "abc");
                s.active_doc().id
            };
            update(&mut s, Message::NewTab);
            update(&mut s, Message::Edited("mine".into()));
            let id = s.active_doc().id;
            let fx = match quits {
                true => {
                    update(&mut s, Message::QuitRequested);
                    update(&mut s, Message::QuitSaveAll)
                }
                false => {
                    update(&mut s, Message::TabClosed(id));
                    update(&mut s, Message::TabCloseSave(id))
                }
            };
            assert!(fx.contains(&Effect::PickSavePath { id }), "{fx:?}");
            let taken = Message::SavePathTaken {
                id,
                path: PathBuf::from("/t/a.txt"),
                asks_still: false,
            };
            assert!(s.other_tab_with(id, Path::new("/t/a.txt")).is_some());
            let fx = update(&mut s, taken);
            assert_eq!(writes(&fx), []);
            let says =
                "\u{201c}a.txt\u{201d} is already open in another tab, so nothing was saved.";
            assert!(fx.contains(&show_error("/t/a.txt", says)), "{fx:?}");
            assert_eq!(s.active_doc().id, first);
            assert!(s.pending_close.is_empty() && s.pending_quit.is_none());
            assert!(s.is_unsaved(id) && s.docs.len() == 2);
        }
    }

    #[test]
    fn a_message_keeps_the_direction_of_a_file_name_to_itself() {
        // #319: a Hebrew name between the two marks does not turn the sentence around.
        let path = "/t/שלום.txt";
        let shown = |fx: &[Effect]| -> String {
            fx.iter()
                .find_map(|e| match e {
                    Effect::ShowError { message, .. } => Some(message.clone()),
                    _ => None,
                })
                .expect("an error")
        };
        let mut texts = Vec::new();
        // The file has parts that could not be read.
        let mut s = State::default();
        texts.push((
            "unreadable parts",
            shown(&load_lossy(&mut s, path)),
            "שלום.txt",
        ));
        // Another program changed the file while the tab was loaded again.
        let mut s = State::default();
        load_with_meta(&mut s, path, "old", meta(1, 3));
        let id = s.active_doc().id;
        update(&mut s, Message::Edited("mine".into()));
        let save = update(&mut s, Message::TabCloseSave(id));
        let reloaded = Message::FileReloaded {
            id,
            content: "theirs".into(),
            encoding: FileEncoding::default(),
            lossy: false,
            disk: Some(meta(2, 6)),
        };
        update(&mut s, reloaded);
        update(&mut s, Message::Edited("half a sen".into()));
        let fx = update(&mut s, held_back(&save, Ok(meta(3, 6))));
        texts.push(("held back", shown(&fx), "/t/שלום.txt"));
        // The file is open in another tab.
        let mut s = State::default();
        load(&mut s, path, "abc");
        update(&mut s, Message::NewTab);
        update(&mut s, Message::Edited("mine".into()));
        let id = s.active_doc().id;
        let taken = Message::SavePathTaken {
            id,
            path: PathBuf::from(path),
            asks_still: false,
        };
        texts.push((
            "open in another tab",
            shown(&update(&mut s, taken)),
            "שלום.txt",
        ));
        for (what, text, name) in texts {
            let marked = format!("\u{2068}{name}\u{2069}");
            assert!(text.contains(&marked), "{what}: {text:?}");
        }
    }

    #[test]
    fn a_tab_says_that_its_file_holds_a_part_of_the_text_until_it_is_saved() {
        // Regression (#503): "Reload" was offered for the cut-off file.
        let partly = |fx: &[Effect]| match write_failed(fx) {
            Message::SaveFailed {
                id, path, content, ..
            } => Message::SaveFailed {
                id,
                path,
                content,
                partly: Some("The disk is full".into()),
            },
            other => other,
        };
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "old");
        let id = s.active_doc().id;
        let save = type_and_save(&mut s, "much longer");
        update(&mut s, partly(&save));
        assert_eq!(s.active_doc().partly_saved(), Some("The disk is full"));
        let elsewhere = save_as(&mut s, id, "/t/b.txt");
        update(&mut s, write_done(&elsewhere));
        assert_eq!(s.active_doc().partly_saved(), None);
        // A "Save As" that fails says nothing about the tab's own file.
        let other = save_as(&mut s, id, "/t/c.txt");
        update(&mut s, partly(&other));
        assert_eq!(s.active_doc().partly_saved(), None);
    }

    #[test]
    fn overwrite_of_another_file_that_has_changed_again_asks_again() {
        // Regression (#628): the app only said that the save had failed.
        let mut s = State::default();
        load_lossy(&mut s, "/t/own.txt");
        let id = s.active_doc().id;
        let elsewhere = save_as(&mut s, id, "/t/elsewhere.txt");
        save_as(&mut s, id, "/t/own.txt");
        update(&mut s, write_done(&elsewhere));
        let answered = Message::OverwriteConfirmed {
            id,
            path: PathBuf::from("/t/own.txt"),
            look: Some(meta(1, 6).look()),
        };
        let save = update(&mut s, answered);
        let fx = update(&mut s, held_back(&save, Ok(meta(9, 9))));
        assert_eq!((writes(&fx), asked(&fx)), (vec![], vec![id]));
        let fails = |e: &Effect| matches!(e, Effect::ShowError { .. });
        assert!(!fx.iter().any(fails), "{fx:?}");
    }

    #[test]
    fn a_save_that_fails_drops_the_one_that_waits_for_unreadable_bytes() {
        // Regression (#537): the second save wrote over the bytes, although nobody was asked.
        let mut s = State::default();
        load_with_meta(&mut s, "/t/a.txt", "old", meta(1, 3));
        let id = s.active_doc().id;
        let save = type_and_save(&mut s, "mine");
        let reloaded = Message::FileReloaded {
            id,
            content: "theirs \u{FFFD}".into(),
            encoding: FileEncoding::default(),
            lossy: true,
            disk: Some(meta(2, 8)),
        };
        update(&mut s, reloaded);
        assert_eq!(type_and_save(&mut s, "theirs \u{FFFD} and mine"), []);
        let fx = update(&mut s, write_failed(&save));
        assert_eq!(writes(&fx), []);
        assert!(s.saves.is_empty() && s.active_doc().dirty());
        assert_eq!(asked(&update(&mut s, Message::SaveRequested)), [id]);
    }

    #[test]
    fn a_save_that_has_waited_expects_what_the_one_before_has_written() {
        let mut s = State::default();
        load_with_meta(&mut s, "/t/a.txt", "old", meta(1, 3));
        let first = type_and_save(&mut s, "one");
        type_and_save(&mut s, "one two");
        // What the app writes to another file says nothing about this one.
        load_with_meta(&mut s, "/t/b.txt", "b", meta(2, 1));
        let other = type_and_save(&mut s, "bb");
        update(&mut s, write_done_as(&other, meta(8, 2)));
        update(&mut s, Message::TabSelected(0));
        // The app's own text is no reason to ask.
        let mut fails = s.clone();
        let second = update(&mut s, write_done_as(&first, meta(4, 3)));
        assert_eq!(expected(&second), Some(meta(4, 3).into()));
        // If the first one failed, nobody knows whose text is in the file.
        let second = update(&mut fails, write_failed(&first));
        assert_eq!(expected(&second), Some(meta(1, 3).into()));
        // The dialog of "Save As" has asked about any file.
        let id = s.active_doc().id;
        update(&mut s, Message::Edited("one two three".into()));
        assert_eq!(save_as(&mut s, id, "/t/a.txt"), []);
        let third = update(&mut s, write_done(&second));
        assert_eq!(expected(&third), None);
        update(&mut s, write_done(&third));
        // While "Save As" is on its way, "Save" goes to the new file too. What the tab knows is
        // about the old one.
        let moved = save_as(&mut s, id, "/t/new.txt");
        update(&mut s, Message::Edited("one two three four".into()));
        assert_eq!(update(&mut s, Message::SaveRequested), []);
        let fourth = update(&mut s, write_failed(&moved));
        assert_eq!(writes(&fourth), [("/t/new.txt", "one two three four")]);
        assert_eq!(expected(&fourth), None);
        update(&mut s, write_done(&fourth));
        // The tab does not know a new file yet, but "Save" looks there too (#608).
        let moved = save_as(&mut s, id, "/t/fresh.txt");
        assert_eq!(type_and_save(&mut s, "five"), []);
        let fifth = update(&mut s, write_done_as(&moved, meta(5, 18)));
        assert_eq!(expected(&fifth), Some(meta(5, 18).into()));
        update(&mut s, write_done(&fifth));
        // So does "Overwrite", here for a second tab that saves to that new file.
        let first = save_as(&mut s, id, "/t/both.txt");
        update(&mut s, Message::TabSelected(1));
        let other = s.active_doc().id;
        save_as(&mut s, other, "/t/both.txt");
        update(&mut s, Message::TabSelected(0));
        assert_eq!(asked(&update(&mut s, Message::SaveRequested)), [id]);
        let fx = overwrite(&mut s, id, Some(GONE_LOOK));
        assert_eq!(writes(&fx), []);
        let second = update(&mut s, write_done(&first));
        assert_eq!(expected(&second), None, "\"Save As\" does not look");
        let third = update(&mut s, write_done_as(&second, meta(6, 1)));
        assert_eq!(expected(&third), Some(meta(6, 1).into()));
        update(&mut s, write_done(&third));
        // What is saved while a save is running that has waited for a new file knows of no file
        // either. If that one finds another text, this one looks for the same.
        let first = save_as(&mut s, id, "/t/late.txt");
        update(&mut s, Message::TabSelected(1));
        save_as(&mut s, other, "/t/late.txt");
        type_and_save(&mut s, "six");
        let second = update(&mut s, write_done_as(&first, meta(7, 1)));
        type_and_save(&mut s, "seven");
        let third = update(&mut s, held_back(&second, Ok(meta(8, 8))));
        assert_eq!(writes(&third), [("/t/late.txt", "seven")]);
        assert_eq!(expected(&third), Some(meta(7, 1).into()));
    }

    #[test]
    fn two_saves_that_find_another_file_ask_once() {
        let mut s = State::default();
        load_with_meta(&mut s, "/t/a.txt", "old", meta(1, 3));
        let id = s.active_doc().id;
        let first = type_and_save(&mut s, "one");
        let theirs = Ok(meta(2, 9));
        update(&mut s, disk_changed(id, theirs));
        type_and_save(&mut s, "one two");
        update(&mut s, Message::Edited("one two three".into()));
        let second = update(&mut s, held_back(&first, theirs));
        assert_eq!((writes(&second).len(), asked(&second)), (1, vec![]));
        let fx = update(&mut s.clone(), write_done(&second));
        assert_eq!(writes(&fx), [], "nobody has saved what was typed last");
        // Nobody was asked about the other text, and it does not matter when it was reported.
        assert_eq!(expected(&second), Some(meta(1, 3).into()));
        let fx = update(&mut s, held_back(&second, theirs));
        assert_eq!(asked(&fx), [id]);
        let fx = overwrite(&mut s, id, None);
        assert_eq!(writes(&fx), [("/t/a.txt", "one two three")]);
        // The tab goes to another file and comes back to this one, where the dialog asks.
        let moved = save_as(&mut s, id, "/t/new.txt");
        update(&mut s, write_done(&moved));
        assert_eq!(save_as(&mut s, id, "/t/a.txt"), []);
        let back = update(&mut s, held_back(&fx, theirs));
        assert_eq!((back.len(), expected(&back)), (1, None));
    }

    #[test]
    fn a_save_that_no_tab_can_ask_about_leaves_the_file_and_says_so() {
        // The save was slow, and by now the tab is closed or has gone to another file.
        type Act = fn(&mut State, TabId, Vec<Effect>) -> Vec<Effect>;
        let acts: [Act; 4] = [
            |s, id, save| {
                update(s, Message::TabCloseDiscard(id));
                save
            },
            |s, id, save| {
                let moved = save_as(s, id, "/t/new.txt");
                update(s, write_done(&moved));
                save
            },
            // That "Save As" is not done yet.
            |s, id, save| {
                save_as(s, id, "/t/new.txt");
                save
            },
            // The tab goes to another file, but it was saved to the old one once more.
            |s, id, save| {
                let moved = save_as(s, id, "/t/new.txt");
                save_as(s, id, "/t/a.txt");
                update(s, Message::Edited("mine!".into()));
                update(s, Message::SaveRequested);
                let again = update(s, write_done(&save));
                update(s, write_done(&moved));
                again
            },
        ];
        for act in acts {
            let mut s = State::default();
            load_with_meta(&mut s, "/t/a.txt", "old", meta(1, 3));
            let id = s.active_doc().id;
            let save = type_and_save(&mut s, "mine");
            let last = act(&mut s, id, save);
            update(&mut s, Message::TabCloseSave(id));
            update(&mut s, Message::QuitSaveAll);
            let fx = update(&mut s, held_back(&last, Ok(meta(2, 9))));
            let error = "Failed to save file: another program has changed /t/a.txt";
            assert_eq!(fx, [show_error("/t/a.txt", error)]);
            assert!(!s.closing_waits_for_save(), "the app stays open");
            for doc in &s.docs {
                let status = match &doc.path {
                    Some(path) if path.ends_with("a.txt") => DiskStatus::Modified(meta(2, 9)),
                    _ => DiskStatus::InSync,
                };
                assert_eq!(doc.disk_status, status);
            }
        }
    }

    #[test]
    fn what_one_tab_saves_has_changed_on_disk_for_another_with_the_same_file() {
        // Regression (#209): the other tab wrote its older text over it without asking.
        let mut s = State::default();
        let [first, second] = two_tabs_with_one_file(&mut s);
        load_with_meta(&mut s, "/t/c.txt", "old", meta(1, 3));
        let status = |s: &State| s.docs.iter().map(|d| d.disk_status).collect::<Vec<_>>();
        assert_eq!(status(&s), [DiskStatus::InSync; 3], "nothing has changed");
        let save = |s: &mut State, id, disk| {
            save_as(s, id, "/t/a.txt");
            let done = file_saved(id, "/t/a.txt", "mine", disk);
            update(s, done);
        };

        save(&mut s, first, None);
        let unknown = "without a fingerprint, nobody knows if the file changed";
        assert_eq!(status(&s), [DiskStatus::InSync; 3], "{unknown}");
        save(&mut s, first, Some(meta(4, 4)));
        let changed = DiskStatus::Modified(meta(4, 4));
        let in_sync = DiskStatus::InSync;
        let told = [in_sync, changed, in_sync];
        assert_eq!(status(&s), told, "only the second tab has to be told");
        update(&mut s, Message::TabSelected(1));
        let fx = update(&mut s, Message::SaveRequested);
        let question = vec![ask_to_overwrite(second, "a.txt")];
        assert_eq!(
            fx, question,
            "it would overwrite what the first tab has saved"
        );

        // It works in both directions, and also if the tab is closed before its file is
        // written.
        save_as(&mut s, second, "/t/a.txt");
        update(&mut s, Message::TabCloseDiscard(second));
        save(&mut s, second, Some(meta(5, 4)));
        let told = [DiskStatus::Modified(meta(5, 4)), in_sync];
        assert_eq!(status(&s), told, "now the first tab has to be told");
    }

    #[test]
    fn saving_over_unreadable_bytes_asks_first_and_only_once() {
        // Regression (#214): the save wrote U+FFFD in their place, even if nothing had
        // been edited.
        let mut s = State::default();
        load_lossy(&mut s, "/t/old.txt");
        let id = s.active_doc().id;
        let question = [ask_to_overwrite(id, "old.txt")];
        assert_eq!(update(&mut s, Message::SaveRequested), question);
        // Cancelled, so the next save asks again.
        abandon(&mut s, id);
        assert_eq!(update(&mut s, Message::SaveRequested), question);
        let fx = overwrite(&mut s, id, None);
        assert_eq!(written(&fx), [id]);
        // The write failed, so the bytes are still there.
        update(&mut s, write_failed(&fx));
        assert_eq!(update(&mut s, Message::SaveRequested), question);
        overwrite(&mut s, id, None);
        let same = save_as(&mut s, id, "/t/old.txt");
        assert_eq!(same, [], "it is being written, so nothing is asked");
        saved(&mut s, id, "/t/old.txt");
        // Now the file holds what the tab holds.
        assert_eq!(written(&update(&mut s, Message::SaveRequested)), [id]);
    }

    #[test]
    fn only_a_save_or_reading_the_file_again_ends_the_asking() {
        // The bytes are in the file, so nothing that happens to the text saves them.
        let mut s = State::default();
        load_lossy(&mut s, "/t/old.txt");
        let id = s.active_doc().id;
        let messages = [
            Message::Edited("no such character left".into()),
            Message::Undo,
            Message::SetEncoding("UTF-8".into()),
            disk_changed(id, Ok(meta(2, 9))),
            Message::KeepMine { id },
        ];
        for message in messages {
            let step = format!("{message:?}");
            update(&mut s, message);
            assert_eq!(
                asked(&update(&mut s, Message::SaveRequested)),
                [id],
                "{step}"
            );
        }
        loaded_again(&mut s, id, true);
        assert_eq!(asked(&update(&mut s, Message::SaveRequested)), [id]);
        loaded_again(&mut s, id, false);
        assert_eq!(written(&update(&mut s, Message::SaveRequested)), [id]);
    }

    #[test]
    fn the_question_names_the_path_of_the_file_that_was_picked() {
        // The tab is on its way to another file, and goes back to its own, whose bytes could
        // not be read. The question is about that one (#609).
        let mut s = State::default();
        load_lossy(&mut s, "/t/old.txt");
        let id = s.active_doc().id;
        save_as(&mut s, id, "/t/new.txt");
        let fx = save_as(&mut s, id, "/t/old.txt");
        assert_eq!(fx.first(), Some(&ask_to_overwrite(id, "old.txt")));
    }

    #[test]
    fn save_as_asks_about_unreadable_bytes_only_for_the_same_file() {
        // Under another name they stay in the old file, and the tab belongs to the new
        // one.
        let mut s = State::default();
        load_lossy(&mut s, "/t/old.txt");
        let id = s.active_doc().id;
        let path = PathBuf::from("/t/new.txt");
        let fx = update(&mut s, Message::SavePathChosen { id, path });
        assert_eq!(written(&fx), [id]);
        saved(&mut s, id, "/t/new.txt");
        assert_eq!(written(&update(&mut s, Message::SaveRequested)), [id]);
        // The same file is a save over it. The tab that was to close waits for the
        // answer.
        load_lossy(&mut s, "/t/old.txt");
        update(&mut s, Message::Edited("edited".into()));
        let id = s.active_doc().id;
        assert_eq!(asked(&update(&mut s, Message::TabCloseSave(id))), [id]);
        let path = PathBuf::from("/t/old.txt");
        let fx = update(&mut s, Message::SavePathChosen { id, path });
        assert_eq!(fx, [ask_to_overwrite(id, "old.txt")]);
        saved(&mut s, id, "/t/old.txt");
        assert!(s.docs.iter().all(|d| d.id != id), "the tab has closed");
        // A file that could be read is written, also if another program has changed it
        // (ADR-0271).
        let id = edited_and_changed_on_disk(&mut s, "/t/fine.txt");
        let path = PathBuf::from("/t/fine.txt");
        let fx = update(&mut s, Message::SavePathChosen { id, path });
        assert_eq!(written(&fx), [id]);
    }

    // ---- A file is unsaved while the app asks about overwriting it (#575) ----

    #[test]
    fn the_tab_has_a_dot_while_the_app_asks_about_overwriting_its_file() {
        let mut s = State::default();
        load_with_meta(&mut s, "/t/a.txt", "mine", meta(1, 4));
        let (id, meta) = (s.active_doc().id, Ok(meta(2, 9)));
        update(&mut s, disk_changed(id, meta));
        let fx = update(&mut s, Message::SaveRequested);
        assert!(s.active_doc().dirty(), "{fx:?}");
        assert_eq!(abandon(&mut s, id), []);
        assert!(!s.active_doc().dirty());
    }

    #[test]
    fn after_cancel_the_loaded_text_is_saved_again() {
        // Also if the question has come up twice.
        let mut s = State::default();
        let id = asked_about_the_loaded_text(&mut s);
        assert_eq!(asked(&update(&mut s, Message::SaveRequested)), [id]);
        abandon(&mut s, id);
        assert!(!s.is_unsaved(id));
        assert_eq!(update(&mut s, Message::QuitRequested), [Effect::Quit]);
    }

    #[test]
    fn an_answer_that_writes_ends_the_wait_and_a_failed_write_is_unsaved() {
        let mut s = State::default();
        let id = asked_about_the_loaded_text(&mut s);
        let fx = overwrite(&mut s, id, None);
        assert!(!s.is_unsaved(id), "it is being written");
        update(&mut s, write_done(&fx));
        assert!(!s.is_unsaved(id));

        let mut s = State::default();
        let id = asked_about_the_loaded_text(&mut s);
        let fx = overwrite(&mut s, id, None);
        update(&mut s, write_failed(&fx));
        assert!(s.is_unsaved(id), "the file does not have the text");
    }

    #[test]
    fn save_as_waits_until_a_file_is_picked_or_not() {
        for picks in [false, true] {
            let mut s = State::default();
            let id = asked_about_the_loaded_text(&mut s);
            update(&mut s, Message::SaveAsRequested { id });
            assert!(s.is_unsaved(id), "the file picker is open");
            if picks {
                let fx = save_as(&mut s, id, "/t/new.txt");
                assert!(!s.is_unsaved(id), "it is being written");
                update(&mut s, write_done(&fx));
            } else {
                abandon(&mut s, id);
            }
            assert!(!s.is_unsaved(id));
        }
    }

    #[test]
    fn a_question_about_another_file_stays_when_a_save_is_done() {
        // Regression (#629): "Save As" is on its way when the user picks the own file again,
        // which has unreadable bytes. The question went away when the first write was done.
        let mut s = State::default();
        load_lossy(&mut s, "/t/a.txt");
        let id = s.active_doc().id;
        let elsewhere = save_as(&mut s, id, "/t/elsewhere.txt");
        assert_eq!(asked(&save_as(&mut s, id, "/t/a.txt")), [id]);
        update(&mut s, write_done(&elsewhere));
        assert!(s.is_unsaved(id));
    }

    #[test]
    fn reading_again_loses_nothing_while_the_file_has_what_was_read() {
        let mut s = State::default();
        load_lossy(&mut s, "/t/old.txt");
        update(&mut s, Message::SaveRequested);
        assert!(s.active_doc().dirty());
        assert!(!s.active_doc().loses_changes_if_read_again());

        let mut s = State::default();
        asked_about_the_loaded_text(&mut s);
        assert!(s.active_doc().loses_changes_if_read_again());
    }

    #[test]
    fn a_closed_file_picker_leaves_the_tab_unsaved_while_the_question_stays() {
        let mut s = State::default();
        let id = edited_and_changed_on_disk(&mut s, "/t/first.txt");
        let loaded = asked_about_the_loaded_text(&mut s);
        update(&mut s, Message::TabCloseSave(loaded));
        let asks_still = true;
        update(
            &mut s,
            Message::SaveAbandoned {
                id: loaded,
                asks_still,
            },
        );
        assert!(!s.closing_waits_for_save());
        assert_eq!(s.unsaved(), [id, loaded]);
    }

    #[test]
    fn a_save_of_another_file_leaves_the_question_about_overwriting() {
        // The write to `a.txt` hangs while the tab goes to `b.txt`, which another program
        // then changes.
        let mut s = State::default();
        load_with_meta(&mut s, "/t/a.txt", "old", meta(1, 3));
        let id = s.active_doc().id;
        let slow = type_and_save(&mut s, "one");
        update(&mut s, Message::Edited("two".into()));
        let elsewhere = save_as(&mut s, id, "/t/b.txt");
        update(&mut s, write_done(&elsewhere));
        let meta = Ok(meta(2, 9));
        update(&mut s, disk_changed(id, meta));
        assert_eq!(asked(&update(&mut s, Message::SaveRequested)), [id]);
        update(&mut s, write_done(&slow));
        assert!(s.is_unsaved(id));
        assert_eq!(
            update(&mut s, Message::QuitRequested),
            [Effect::ConfirmQuit]
        );
    }

    /// A new tab is being saved as `c.txt`, and a second one waits to save there after it. The
    /// first one is saved again, so the app asks about overwriting. Returns the first tab and
    /// its write.
    fn asked_while_its_save_as_runs(state: &mut State) -> (TabId, Vec<Effect>) {
        update(state, Message::Edited("first".into()));
        let id = state.active_doc().id;
        let first = save_as(state, id, "/t/c.txt");
        update(state, Message::NewTab);
        update(state, Message::Edited("second".into()));
        let other = state.active_doc().id;
        save_as(state, other, "/t/c.txt");
        update(state, Message::TabSelected(0));
        assert_eq!(asked(&update(state, Message::SaveRequested)), [id]);
        (id, first)
    }

    /// The tabs of the tests below: two new ones with a text, of which the first one can
    /// have the file `a.txt`. Both are saved as `c.txt`, which takes a while, and the first one
    /// is saved once more. Returns that one, the write of its text and what the app asks.
    fn saved_again_behind_another_tab(
        state: &mut State,
        has_file: bool,
    ) -> (TabId, Vec<Effect>, Vec<Effect>) {
        let id = if has_file {
            load_with_meta(state, "/t/a.txt", "old", meta(1, 3));
            state.active_doc().id
        } else {
            state.active_doc().id
        };
        update(state, Message::Edited("first".into()));
        update(state, Message::NewTab);
        let other = state.active_doc().id;
        update(state, Message::Edited("second".into()));
        let first = save_as(state, id, "/t/c.txt");
        assert_eq!(save_as(state, other, "/t/c.txt"), []);
        update(state, Message::TabSelected(0));
        let question = update(state, Message::SaveRequested);
        (id, first, question)
    }

    #[test]
    fn the_question_has_the_name_of_its_file_and_overwrite_writes_there() {
        // The tab has no file yet, or another one than the question is about (#538).
        for has_file in [false, true] {
            for first_fails in [false, true] {
                let step = format!("has_file={has_file} first_fails={first_fails}");
                let mut s = State::default();
                let (id, first, question) = saved_again_behind_another_tab(&mut s, has_file);
                assert_eq!(
                    question.first(),
                    Some(&ask_to_overwrite(id, "c.txt")),
                    "{step}"
                );
                let ended = if first_fails {
                    write_failed(&first)
                } else {
                    write_done(&first)
                };
                let second = update(&mut s, ended);
                let path = PathBuf::from("/t/c.txt");
                let answer = Message::OverwriteConfirmed {
                    id,
                    path,
                    look: Some(meta(3, 3).look()),
                };
                let fx = update(&mut s, answer);
                assert_eq!(writes(&fx), [], "{step}: the second one is on");
                if first_fails && !has_file {
                    assert_eq!(fx, [Effect::PickSavePath { id }], "{step}: no file (#558)");
                    continue;
                }
                let fx = update(&mut s, write_done(&second));
                assert_eq!(writes(&fx), [("/t/c.txt", "first")], "{step}");
            }
        }
    }

    #[test]
    fn overwrite_writes_the_file_of_the_question_while_a_save_as_elsewhere_runs() {
        // The tab is on its way to `a.txt` when the user picks its own file again, whose
        // bytes could not be read, and says `Overwrite` (#538).
        for first_fails in [false, true] {
            let mut s = State::default();
            load_lossy(&mut s, "/t/b.txt");
            let id = s.active_doc().id;
            let first = save_as(&mut s, id, "/t/a.txt");
            let question = save_as(&mut s, id, "/t/b.txt");
            assert_eq!(question.first(), Some(&ask_to_overwrite(id, "b.txt")));
            let path = PathBuf::from("/t/b.txt");
            let look = Some(meta(1, 6).look());
            let fx = update(&mut s, Message::OverwriteConfirmed { id, path, look });
            assert_eq!(writes(&fx), [("/t/b.txt", "a\u{FFFD}b")]);
            let ended = if first_fails {
                write_failed(&first)
            } else {
                write_done(&first)
            };
            update(&mut s, ended);
            update(&mut s, write_done(&fx));
            assert_eq!(s.active_doc().path, Some(PathBuf::from("/t/b.txt")));
        }
    }

    #[test]
    fn the_target_of_a_save_is_the_file_it_writes_and_says_if_the_user_may_want_to_keep_it() {
        let a_txt = Path::new("/t/a.txt");
        let mut s = State::default();
        let untitled = s.active_doc().id;
        assert_eq!(s.save_target(untitled), None);
        assert_eq!(s.save_target(99), None, "no such tab");
        update(&mut s, Message::Edited("text".into()));
        let id = edited_and_changed_on_disk(&mut s, "/t/a.txt");
        assert_eq!(s.save_target(id), Some((a_txt, true)), "changed");
        let fx = overwrite(&mut s, id, None);
        assert_eq!(s.save_target(id), Some((a_txt, false)), "being written");
        update(&mut s, write_done(&fx));
        assert_eq!(s.save_target(id), Some((a_txt, false)));
        // Another tab gets the same file.
        save_as(&mut s, untitled, "/t/a.txt");
        assert_eq!(s.save_target(untitled), Some((a_txt, false)));
        assert_eq!(s.save_target(id), Some((a_txt, true)), "another tab saves");
        update(&mut s, disk_changed(id, Err(GONE_LOOK)));
        assert_eq!(s.save_target(id), Some((a_txt, true)), "it still does");
        // "Save As" is on its way to a new file.
        save_as(&mut s, id, "/t/b.txt");
        assert_eq!(s.save_target(id), Some((Path::new("/t/b.txt"), false)));

        load_lossy(&mut s, "/t/lossy.txt");
        let lossy = s.active_doc().id;
        let expected = Some((Path::new("/t/lossy.txt"), true));
        assert_eq!(s.save_target(lossy), expected);
    }

    #[test]
    fn a_file_that_is_missing_is_not_there_to_be_kept() {
        let mut s = State::default();
        let changed = edited_and_changed_on_disk(&mut s, "/t/a.txt");
        load_lossy(&mut s, "/t/b.txt");
        let lossy = s.active_doc().id;
        for (id, name) in [(changed, "a.txt"), (lossy, "b.txt")] {
            let is_kept = |s: &State| s.save_target(id).map(|(_, is_kept)| is_kept);
            update(
                &mut s,
                disk_changed(id, Err(Err(ErrorKind::PermissionDenied))),
            );
            assert_eq!(is_kept(&s), Some(true), "{name} may still be there");
            update(&mut s, disk_changed(id, Err(GONE_LOOK)));
            assert_eq!(is_kept(&s), Some(false), "{name}");
            assert_eq!(save(&mut s, id), Some(ask_to_overwrite(id, name)));
        }
    }

    #[test]
    fn another_tab_saves_a_file_until_its_save_has_ended() {
        for fails in [false, true] {
            let mut s = State::default();
            let [first, second] = two_tabs_with_one_file(&mut s);
            let saves = |s: &State, name| {
                [first, second].map(|id| s.another_tab_saves(id, Path::new(name)))
            };
            assert_eq!(saves(&s, "/t/a.txt"), [false, false]);
            update(&mut s, Message::TabSelected(1));
            let fx = update(&mut s, Message::SaveRequested);
            assert_eq!(saves(&s, "/t/a.txt"), [true, false]);
            assert_eq!(saves(&s, "/t/b.txt"), [false, false], "another file");
            // The last save to the file counts, also while it waits for the first one.
            overwrite(&mut s, first, None);
            assert_eq!(saves(&s, "/t/a.txt"), [false, true]);
            let fx = update(&mut s, write_done(&fx));
            assert_eq!(saves(&s, "/t/a.txt"), [false, true]);
            let ended = if fails {
                write_failed(&fx)
            } else {
                write_done(&fx)
            };
            update(&mut s, ended);
            assert_eq!(saves(&s, "/t/a.txt"), [false, false]);
        }
    }

    #[test]
    fn overwrite_of_another_file_is_about_the_look_of_its_question() {
        // The "Save As" to `c.txt` has failed, so the tab is at `a.txt` when the user says
        // `Overwrite`. All that it knows of `c.txt` is what the question saw (#538).
        let mut s = State::default();
        let (id, first, _) = saved_again_behind_another_tab(&mut s, true);
        let second = update(&mut s, write_failed(&first));
        update(&mut s, write_done(&second));
        let (path, look) = (PathBuf::from("/t/c.txt"), meta(4, 9).look());
        let answer = Message::OverwriteConfirmed {
            id,
            path,
            look: Some(look),
        };
        let fx = update(&mut s, answer);
        let Some(Effect::WriteFile { expected, .. }) = fx.first() else {
            panic!("nothing is written: {fx:?}");
        };
        assert_eq!(*expected, Some(Expected { look, hash: None }));
    }

    #[test]
    fn overwrite_without_a_look_at_another_file_asks_again() {
        // A write of `c.txt` with nothing expected would not look at it (#538). The save of the
        // other tab can still fail while it runs, and then it does not say what is there.
        for is_running in [false, true] {
            let mut s = State::default();
            let (id, first, _) = saved_again_behind_another_tab(&mut s, true);
            let second = update(&mut s, write_failed(&first));
            if !is_running {
                update(&mut s, write_done(&second));
            }
            let path = PathBuf::from("/t/c.txt");
            let answer = Message::OverwriteConfirmed {
                id,
                path,
                look: None,
            };
            let fx = update(&mut s, answer);
            assert_eq!(fx, [ask_to_overwrite(id, "c.txt")], "{is_running}");
        }
    }

    #[test]
    fn one_overwrite_is_enough_while_the_first_save_as_of_a_tab_runs() {
        let mut s = State::default();
        let (id, first, _) = saved_again_behind_another_tab(&mut s, false);
        let (path, look) = (PathBuf::from("/t/c.txt"), Some(GONE_LOOK));
        let fx = update(&mut s, Message::OverwriteConfirmed { id, path, look });
        assert!(asked(&fx).is_empty(), "{fx:?}");
        let second = update(&mut s, write_done(&first));
        let third = update(&mut s, write_done(&second));
        assert_eq!(writes(&third), [("/t/c.txt", "first")]);
    }

    #[test]
    fn overwrite_that_asks_again_takes_back_discard_all() {
        // Otherwise the app quits without the text, although the user has said `Overwrite`.
        let mut s = State::default();
        let (id, first, _) = saved_again_behind_another_tab(&mut s, true);
        let second = update(&mut s, write_failed(&first));
        discard_all(&mut s);
        let (path, look) = (PathBuf::from("/t/c.txt"), None);
        let fx = update(&mut s, Message::OverwriteConfirmed { id, path, look });
        assert_eq!(asked(&fx), [id]);
        let fx = update(&mut s, write_done(&second));
        assert!(fx.contains(&Effect::ConfirmQuit), "{fx:?}");
    }

    #[test]
    fn overwrite_of_another_file_that_was_held_back_leaves_the_tab_unsaved() {
        // The tab has saved its text to `new.txt`, and another tab has written over that. The
        // question is about `old.txt`, which another program changes before the answer (#538).
        let mut s = State::default();
        load_lossy(&mut s, "/t/old.txt");
        let id = s.active_doc().id;
        let first = save_as(&mut s, id, "/t/new.txt");
        assert_eq!(asked(&save_as(&mut s, id, "/t/old.txt")), [id]);
        update(&mut s, Message::NewTab);
        let other = s.active_doc().id;
        update(&mut s, Message::Edited("theirs".into()));
        save_as(&mut s, other, "/t/new.txt");
        let second = update(&mut s, write_done(&first));
        update(&mut s, write_done(&second));
        let (path, look) = (PathBuf::from("/t/old.txt"), Some(meta(1, 6).look()));
        let fx = update(&mut s, Message::OverwriteConfirmed { id, path, look });
        update(&mut s, held_back(&fx, Ok(meta(9, 9))));
        assert!(s.is_unsaved(id), "its text is in no file");
    }

    #[test]
    fn overwrite_counts_only_once_against_another_tab() {
        let mut s = State::default();
        let id = edited_and_changed_on_disk(&mut s, "/t/a.txt");
        update(&mut s, Message::SaveRequested);
        let fx = overwrite(&mut s, id, None);
        update(&mut s, write_done(&fx));

        update(&mut s, Message::NewTab);
        let other = s.active_doc().id;
        update(&mut s, Message::Edited("theirs".into()));
        save_as(&mut s, other, "/t/a.txt");
        update(&mut s, Message::TabSelected(0));
        update(&mut s, Message::Edited("mine again".into()));
        assert_eq!(asked(&update(&mut s, Message::SaveRequested)), [id]);
    }

    #[test]
    fn overwrite_after_the_save_as_has_failed_asks_for_a_place() {
        let mut s = State::default();
        let (id, first) = asked_while_its_save_as_runs(&mut s);
        let second = update(&mut s, write_failed(&first));
        update(&mut s, write_done(&second));
        // The answer is about the tab in the question, also while another one is active.
        update(&mut s, Message::TabSelected(1));
        let fx = overwrite(&mut s, id, None);
        assert_eq!(fx, [Effect::PickSavePath { id }]);
        let third = save_as(&mut s, id, "/t/d.txt");
        assert_eq!(writes(&third), [("/t/d.txt", "first")]);
        update(&mut s, write_done(&third));
        assert!(s.unsaved().is_empty());
    }

    #[test]
    fn overwrite_after_discard_all_and_a_failed_save_as_does_not_quit_without_the_text() {
        let mut s = State::default();
        let (id, first) = asked_while_its_save_as_runs(&mut s);
        let second = update(&mut s, write_failed(&first));
        let counted = s.unsaved();
        let fx = update(&mut s, Message::QuitDiscardAll { counted });
        assert_eq!(fx, [], "the other write has not ended");
        let fx = overwrite(&mut s, id, None);
        assert_eq!(fx, [Effect::PickSavePath { id }]);
        let fx = update(&mut s, write_done(&second));
        assert!(fx.contains(&Effect::ConfirmQuit));
        assert!(!fx.contains(&Effect::Quit));
        let third = save_as(&mut s, id, "/t/d.txt");
        assert_eq!(writes(&third), [("/t/d.txt", "first")]);
    }

    #[test]
    fn overwrite_after_save_all_and_a_failed_save_as_saves_and_keeps_the_app_open() {
        // The failed save calls quitting off.
        let mut s = State::default();
        let (id, first) = asked_while_its_save_as_runs(&mut s);
        update(&mut s, Message::QuitSaveAll);
        let second = update(&mut s, write_failed(&first));
        let fx = overwrite(&mut s, id, None);
        assert_eq!(fx, [Effect::PickSavePath { id }]);
        let fx = update(&mut s, write_done(&second));
        assert!(!fx.contains(&Effect::Quit));
        assert!(!fx.contains(&Effect::ConfirmQuit));
        let third = save_as(&mut s, id, "/t/d.txt");
        let fx = update(&mut s, write_done(&third));
        assert!(!fx.contains(&Effect::Quit));
        assert!(s.unsaved().is_empty());
    }

    #[test]
    fn an_older_save_leaves_the_question_while_another_tab_waits_to_write_the_file() {
        // Both tabs have `a.txt`, and the first one saves it before and after the second.
        for closes in [false, true] {
            let mut s = State::default();
            load_with_meta(&mut s, "/t/a.txt", "old", meta(1, 3));
            let id = s.active_doc().id;
            let slow = type_and_save(&mut s, "mine");
            update(&mut s, Message::NewTab);
            let other = s.active_doc().id;
            update(&mut s, Message::Edited("theirs".into()));
            assert_eq!(save_as(&mut s, other, "/t/a.txt"), [], "it waits");
            update(&mut s, Message::TabSelected(0));
            let save = if closes {
                Message::TabCloseSave(id)
            } else {
                Message::SaveRequested
            };
            assert_eq!(asked(&update(&mut s, save)), [id]);
            let theirs = update(&mut s, write_done(&slow));
            assert_eq!(writes(&theirs), [("/t/a.txt", "theirs")]);
            update(&mut s, write_done(&theirs));
            assert!(s.is_unsaved(id), "the file has the text of the other tab");
            let last = overwrite(&mut s, id, None);
            assert_eq!(writes(&last), [("/t/a.txt", "mine")]);
            update(&mut s, write_done(&last));
            assert_eq!(s.docs.iter().all(|d| d.id != id), closes);
        }
    }

    #[test]
    fn a_save_that_finds_a_changed_file_makes_the_loaded_text_unsaved() {
        for save_all in [false, true] {
            let mut s = State::default();
            load_with_meta(&mut s, "/t/a.txt", "mine", meta(1, 4));
            let id = s.active_doc().id;
            let write = update(&mut s, Message::SaveRequested);
            if save_all {
                update(&mut s, Message::QuitRequested);
                update(&mut s, Message::QuitSaveAll);
            }
            let fx = update(&mut s, held_back(&write, Ok(meta(2, 9))));
            assert_eq!(asked(&fx), [id]);
            assert!(s.is_unsaved(id));
        }
    }

    /// What [`a_changed_file_is_never_overwritten_without_an_answer`] checks for one row of steps.
    fn check_what_is_overwritten(steps: Vec<(u8, usize)>) -> Result<(), TestCaseError> {
        let mut s = State::default();
        let mut unreadable = HashSet::new();
        edited_and_changed_on_disk(&mut s, "/t/a.txt");
        for path in ["/t/b.txt", "/t/c.txt"] {
            load_lossy(&mut s, path);
            update(&mut s, Message::Edited("edited".into()));
            unreadable.insert(s.active_doc().id);
        }
        update(&mut s, Message::NewTab);
        let mut running = Vec::new();
        for (serial, (kind, tab)) in steps.into_iter().enumerate() {
            let index = tab.min(s.docs.len() - 1);
            let id = s.docs[index].id;
            let own = s.docs[index].path.clone();
            let answered = matches!(kind, 0 | 1) || (kind == 14 && own.is_none());
            let message = match kind {
                0 => Message::OverwriteConfirmed {
                    id,
                    path: own.clone().unwrap_or_else(|| "/t/asked.txt".into()),
                    look: None,
                },
                1 => Message::SavePathChosen {
                    id,
                    path: PathBuf::from("/t/new.txt"),
                },
                2 => Message::Edited(format!("typed {serial}")),
                3 => Message::TabSelected(index),
                4 => Message::SaveRequested,
                5 => Message::TabCloseSave(id),
                6 => Message::QuitSaveAll,
                7 => Message::SaveAbandoned {
                    id,
                    asks_still: false,
                },
                8 => Message::TabCloseDiscard(id),
                9 if serial % 2 == 0 => disk_changed(id, GONE),
                9 => disk_changed(id, Err(Ok((None, 5)))), // unreadable
                10 => disk_changed(id, Ok(meta(serial as u64, 5))),
                11 => Message::KeepMine { id },
                12 | 13 => Message::FileReloaded {
                    id,
                    content: format!("read {serial}"),
                    encoding: FileEncoding::default(),
                    lossy: kind == 12,
                    disk: Some(meta(serial as u64, 5)),
                },
                14 => Message::SavePathChosen {
                    id,
                    path: own.unwrap_or("/t/new.txt".into()),
                },
                _ if tab >= running.len() => continue,
                15 => write_done(&[running.remove(tab)]),
                _ => held_back(&[running.remove(tab)], Ok(meta(1_000 + serial as u64, 9))),
            };
            let mut has_to_ask = unreadable.clone();
            if kind != 14 {
                let nothing_to_lose = |d: &&Document| match d.disk_status {
                    DiskStatus::InSync => true,
                    DiskStatus::Gone { answered, look } => {
                        answered && look == Err(ErrorKind::NotFound)
                    }
                    DiskStatus::Modified(_) | DiskStatus::Kept(_) => false,
                };
                let changed = s.docs.iter().filter(|d| !nothing_to_lose(d));
                has_to_ask.extend(changed.map(|d| d.id));
            }
            // A save that waits for a running one has had its answer already. After
            // "Save As" it still goes to the old file, so only the tab's own file counts,
            // and only while no save of the tab goes there.
            let has_to_ask: Vec<_> = (s.docs.iter())
                .filter(|d| {
                    let to_own_file =
                        |save: &Save| save.id == Some(d.id) && d.path.as_ref() == Some(&save.path);
                    has_to_ask.contains(&d.id) && !s.saves.iter().any(to_own_file)
                })
                .map(|d| (d.id, d.path.clone()))
                .collect();
            if let Message::FileReloaded { id, .. } | Message::FileSaved { id, .. } = &message {
                unreadable.remove(id);
            }
            if let Message::FileReloaded {
                id, lossy: true, ..
            } = &message
            {
                unreadable.insert(*id);
            }
            let found = match &message {
                Message::SaveHeldBack { found, .. } => found.ok().map(|file| file.look()),
                _ => None,
            };
            let fx = update(&mut s, message);
            let unasked = |e: &Effect| {
                matches!(e, Effect::WriteFile { id, path, expected, .. }
                    if has_to_ask.contains(&(*id, Some(path.clone())))
                        || expected.is_some_and(|file| Some(file.look) == found))
            };
            prop_assert!(answered || !fx.iter().any(unasked));
            prop_assert!(asked(&fx).len() <= 1);
            prop_assert!(!has_quit(&fx) || s.docs.iter().all(|d| !d.dirty()));
            running.extend(
                fx.into_iter()
                    .filter(|e| matches!(e, Effect::WriteFile { .. })),
            );
        }
        Ok(())
    }

    /// The random test below can miss some of the code by luck, and then the coverage
    /// falls (ADR-0105).
    #[test]
    fn a_changed_file_is_not_overwritten_after_the_same_random_steps_as_every_time() {
        check_the_same_rows(
            60,
            prop::collection::vec((0u8..17, 0usize..4), 0..60),
            check_what_is_overwritten,
        );
    }

    proptest! {
        /// Whatever the order of messages, a file that another program has changed, or
        /// that has bytes that could not be read (#214), is written only after
        /// "Overwrite" or to a path that the user has just picked. If that is the file
        /// with the unreadable bytes itself, the app asks all the same. No message brings
        /// up more than one question about overwriting, and the app quits only
        /// when nothing is unsaved. The test keeps a list of the unreadable files itself
        /// and does not ask `lossy()`. Some saves find a version that nobody has reported
        /// (#211).
        #[test]
        fn a_changed_file_is_never_overwritten_without_an_answer(
            steps in prop::collection::vec((0u8..17, 0usize..4), 0..60),
        ) {
            check_what_is_overwritten(steps)?;
        }
    }

    // ---- One save of a file at a time (#353) ----

    #[test]
    fn a_second_save_waits_and_then_only_the_newest_text_is_written() {
        let mut s = State::default();
        load_with_meta(&mut s, "/t/a.txt", "", meta(1, 0));
        let id = s.active_doc().id;
        let first = type_and_save(&mut s, "one");
        assert_eq!(writes(&first), [("/t/a.txt", "one")]);
        // The watch can report this write before the shell does. That is no reason to ask.
        let meta = Ok(meta(3, 3));
        update(&mut s, disk_changed(id, meta));
        assert_eq!(type_and_save(&mut s, "one two"), []);
        assert_eq!(type_and_save(&mut s, "one two three"), []);
        // What is typed after that is not saved.
        update(&mut s, Message::Edited("one two three four".into()));
        let second = update(&mut s, write_done(&first));
        assert_eq!(writes(&second), [("/t/a.txt", "one two three")]);
        assert!(s.active_doc().dirty(), "the file holds \"one\"");
        // The text of the third one is in the file already when its turn comes.
        update(&mut s, Message::Undo);
        assert_eq!(type_and_save(&mut s, "one two three"), []);
        let third = update(&mut s, write_done(&second));
        assert!(s.active_doc().dirty(), "it is being written once more");
        assert_eq!(writes(&third), [("/t/a.txt", "one two three")]);
        // Nothing is left to write after that, although Ctrl+S comes once more.
        update(&mut s, Message::SaveRequested);
        let fx = update(&mut s, write_done(&third));
        assert_eq!(writes(&fx), []);
        assert!(!s.active_doc().dirty());
    }

    #[test]
    fn after_save_as_the_tab_belongs_to_the_new_file_whichever_save_ends_last() {
        for old_is_last in [true, false] {
            let mut s = State::default();
            load(&mut s, "/t/a.txt", "");
            let id = s.active_doc().id;
            let old = type_and_save(&mut s, "one");
            // It does not wait for the old file, which may be on a drive that hangs.
            let new = save_as(&mut s, id, "/t/b.rs");
            assert_eq!(writes(&new), [("/t/b.rs", "one")]);
            let (first, second) = if old_is_last { (new, old) } else { (old, new) };
            update(&mut s, write_done(&first));
            // A save that comes now is for the new file already.
            let mut fx = type_and_save(&mut s, "one two");
            fx.extend(update(&mut s, write_done(&second)));
            assert_eq!(writes(&fx), [("/t/b.rs", "one two")]);
            assert_eq!(s.active_doc().title(), "b.rs");
            assert_eq!(s.active_doc().language(), "Rust");
            assert!(s.active_doc().dirty());
            update(&mut s, write_done(&fx));
            assert!(!s.active_doc().dirty());
        }
        // The old file no longer matters to the tab, even if the save to it fails.
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "");
        let id = s.active_doc().id;
        let old = type_and_save(&mut s, "one");
        let new = save_as(&mut s, id, "/t/b.rs");
        update(&mut s, write_done(&new));
        update(&mut s, write_failed(&old));
        assert!(!s.active_doc().dirty());
    }

    #[test]
    fn what_was_saved_to_the_old_file_gets_there_after_save_as() {
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "");
        let id = s.active_doc().id;
        let first = type_and_save(&mut s, "one");
        type_and_save(&mut s, "one two");
        let new = save_as(&mut s, id, "/t/b.txt");
        update(&mut s, Message::Edited("only for b".into()));
        update(&mut s, write_done(&new));
        let second = update(&mut s, write_done(&first));
        assert_eq!(writes(&second), [("/t/a.txt", "one two")]);
        assert_eq!(writes(&update(&mut s, write_done(&second))), []);
        assert_eq!(s.active_doc().title(), "b.txt");
        assert!(s.active_doc().dirty(), "its file holds \"one two\"");

        // The user picks a third file and then this one again, so the tab has to come
        // back to it, although the text is just being written there.
        let save = update(&mut s, Message::SaveRequested);
        let third = save_as(&mut s, id, "/t/c.txt");
        assert_eq!(save_as(&mut s, id, "/t/b.txt"), []);
        let last = update(&mut s, write_done(&save));
        update(&mut s, write_done(&third));
        assert_eq!(s.active_doc().title(), "c.txt");
        update(&mut s, write_done(&last));
        assert_eq!(s.active_doc().title(), "b.txt");
        assert!(!s.active_doc().dirty());
    }

    #[test]
    fn a_save_is_not_taken_for_an_older_one_with_another_text() {
        // The text went to another file, which failed. The older save has another text.
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "");
        let id = s.active_doc().id;
        let first = type_and_save(&mut s, "one");
        update(&mut s, Message::Edited("one two".into()));
        let other = save_as(&mut s, id, "/t/b.txt");
        update(&mut s, write_failed(&other));
        assert_eq!(update(&mut s, Message::SaveRequested), []);
        let second = update(&mut s, write_done(&first));
        assert_eq!(writes(&second), [("/t/a.txt", "one two")]);
        // Another encoding is a change too.
        update(&mut s, Message::SetEncoding("Windows-1252".into()));
        assert_eq!(update(&mut s, Message::SaveRequested), []);
        assert_eq!(writes(&update(&mut s, write_done(&second))).len(), 1);
    }

    #[test]
    fn a_tab_that_was_changed_during_its_save_is_unsaved_whatever_its_text_is() {
        // Regression (#353): Undo brought back the text of the save before, so the tab
        // closed without a question, and then the file got the other text.
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "old");
        let save = type_and_save(&mut s, "new");
        update(&mut s, Message::Undo);
        assert_eq!(s.active_doc().content(), "old");
        assert!(s.active_doc().dirty(), "the file will hold \"new\"");
        assert!(confirm_close(&close_tab(&mut s, 0)).is_some());
        let fx = update(&mut s, Message::QuitRequested);
        assert_eq!(confirm_quit(&s, &fx), Some(1));
        update(&mut s, write_done(&save));
        assert!(s.active_doc().dirty());

        // Another save of the same text fails, and this one is still running.
        load(&mut s, "/t/b.txt", "old");
        let id = s.active_doc().id;
        type_and_save(&mut s, "new");
        let other = save_as(&mut s, id, "/t/c.txt");
        update(&mut s, write_failed(&other));
        update(&mut s, Message::Undo);
        assert!(s.active_doc().dirty(), "the file will hold \"new\"");

        // The same with an encoding that is chosen and taken back.
        load(&mut s, "/t/d.txt", "old");
        update(&mut s, Message::SetEncoding("Windows-1252".into()));
        update(&mut s, Message::SaveRequested);
        update(&mut s, Message::SetEncoding("UTF-8".into()));
        assert!(s.active_doc().dirty(), "the file will be in Windows-1252");
    }

    #[test]
    fn two_tabs_with_one_file_never_write_it_at_once() {
        let mut s = State::default();
        let [first, second] = two_tabs_with_one_file(&mut s);
        update(&mut s, Message::TabSelected(0));
        let save = update(&mut s, Message::SaveRequested);
        assert_eq!(written(&save), [first]);
        // The second tab asks at once before it overwrites what the first one is saving.
        assert_eq!(
            asked(&update(&mut s, Message::TabCloseSave(second))),
            [second]
        );
        assert_eq!(overwrite(&mut s, second, None), []);
        // A third one gets the file with "Save As" and asks nothing, because its user has
        // already agreed to replace the file.
        load(&mut s, "/t/c.txt", "third");
        let third = s.active_doc().id;
        assert_eq!(save_as(&mut s, third, "/t/a.txt"), []);
        // Now the first one would overwrite both.
        update(&mut s, Message::TabSelected(0));
        assert_eq!(asked(&update(&mut s, Message::SaveRequested)), [first]);
        assert_eq!(overwrite(&mut s, first, None), []);
        let fx = update(&mut s, write_done_as(&save, meta(4, 4)));
        assert_eq!((asked(&fx), written(&fx)), (vec![], vec![second]));
        let fx = update(&mut s, write_done_as(&fx, meta(5, 5)));
        assert_eq!((asked(&fx), written(&fx)), (vec![], vec![third]));
        assert!(s.docs.iter().all(|d| d.id != second), "the tab has closed");
        // The answer of the first one still counts, although its own text was in the file
        // before the others came.
        let fx = update(&mut s, write_done_as(&fx, meta(6, 6)));
        assert_eq!((asked(&fx), written(&fx)), (vec![], vec![first]));
    }

    #[test]
    fn overwrite_is_for_the_new_file_while_save_as_is_on_its_way() {
        let mut s = State::default();
        let [first, second] = ["/t/a.txt", "/t/b.txt"].map(|path| {
            load(&mut s, path, path);
            let id = s.active_doc().id;
            save_as(&mut s, id, "/t/new.txt");
            id
        });
        update(&mut s, Message::TabSelected(0));
        assert_eq!(asked(&update(&mut s, Message::SaveRequested)), [first]);
        // It waits for the save of the second tab, and does not go to `a.txt`.
        let fx = overwrite(&mut s, first, Some(GONE_LOOK));
        assert_eq!((fx, s.saves.len()), (vec![], 3));
        assert!(
            s.saves
                .iter()
                .all(|save| save.path == Path::new("/t/new.txt"))
        );
        assert_eq!(s.saves[1].id, Some(second));
    }

    #[test]
    fn the_save_of_another_tab_does_not_decide_for_one_that_failed() {
        let mut s = State::default();
        let [first, second] = two_tabs_with_one_file(&mut s);
        let save = update(&mut s, Message::TabCloseSave(first));
        overwrite(&mut s, second, None);
        let fx = update(&mut s, write_failed(&save));
        assert_eq!(written(&fx), [second]);
        update(&mut s, write_done(&fx));
        // The tab that was to close stays, now and after a later save.
        overwrite(&mut s, first, None);
        saved(&mut s, first, "/t/a.txt");
        assert_eq!(s.docs[0].id, first);
    }

    #[test]
    fn a_save_that_has_waited_is_tried_even_if_the_one_before_fails() {
        // It decides then whether the tab closes or the app quits.
        for quit in [false, true] {
            let mut s = State::default();
            load_with_meta(&mut s, "/t/a.txt", "", meta(1, 0));
            let id = s.active_doc().id;
            let first = type_and_save(&mut s, "one");
            update(&mut s, Message::Edited("one two".into()));
            let close = if quit {
                Message::QuitSaveAll
            } else {
                Message::TabCloseSave(id)
            };
            assert_eq!(update(&mut s, close.clone()), []);
            // The watch can have seen the file while it was half written. That is still
            // the app's own doing and no reason to ask.
            let half = Ok(meta(9, 1));
            update(&mut s, disk_changed(id, half));
            let second = update(&mut s, write_failed(&first));
            assert_eq!(writes(&second), [("/t/a.txt", "one two")]);
            assert!(asked(&second).is_empty());
            // This one fails too, so neither closes, not even after a later save.
            let fx = update(&mut s, write_failed(&second));
            assert_eq!(writes(&fx), []);
            assert!(s.active_doc().dirty());
            assert_eq!(asked(&update(&mut s, Message::SaveRequested)), [id]);
            let third = overwrite(&mut s, id, None);
            let fx = update(&mut s, write_done(&third));
            assert!(!has_quit(&fx));
            assert_eq!(s.active_doc().id, id);

            // The same again, and this time the second save works.
            let first = type_and_save(&mut s, "two");
            update(&mut s, Message::Edited("three".into()));
            update(&mut s, close);
            let second = update(&mut s, write_failed(&first));
            let fx = update(&mut s, write_done(&second));
            assert_eq!((has_quit(&fx), s.active_doc().id != id), (quit, !quit));
        }
    }

    #[test]
    fn what_was_saved_gets_to_the_file_even_if_the_tab_is_loaded_again() {
        // "Reopen as…" can read the file while it is being written.
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "");
        let id = s.active_doc().id;
        let first = type_and_save(&mut s, "one");
        update(&mut s, Message::Edited("one two".into()));
        update(&mut s, Message::TabCloseSave(id));
        load_again(&mut s, id, "on");
        assert!(s.active_doc().dirty(), "the file will hold \"one two\"");
        let second = update(&mut s, write_done(&first));
        assert_eq!(writes(&second), [("/t/a.txt", "one two")]);
        let fx = update(&mut s, write_done(&second));
        assert!(confirm_close(&fx).is_some(), "the tab has another text");
        // A save after that has the text of the tab.
        let third = update(&mut s, Message::SaveRequested);
        assert_eq!(writes(&third), [("/t/a.txt", "on")]);
        load_again(&mut s, id, "o");
        assert_eq!(update(&mut s, Message::SaveRequested), []);
        assert_eq!(
            writes(&update(&mut s, write_done(&third))),
            [("/t/a.txt", "o")]
        );
    }

    #[test]
    fn a_save_of_an_unchanged_file_writes_without_asking() {
        // The ordinary case: the file has not changed, so the save asks nothing.
        let mut s = State::default();
        load_with_meta(&mut s, "/t/a.txt", "abc", meta(1, 3));
        update(&mut s, Message::Edited("mine".into()));
        let fx = update(&mut s, Message::SaveRequested);
        assert!(
            matches!(fx.as_slice(), [Effect::WriteFile { .. }]),
            "the file has not changed, so the save must not ask: {fx:?}"
        );
    }

    #[test]
    fn save_as_to_a_new_path_ignores_what_is_known_about_the_old_file() {
        // The system's dialog has already asked about overwriting the chosen file.
        // The status of the tab is about the *old* file, so the core asks nothing.
        let mut s = State::default();
        load_with_meta(&mut s, "/t/a.txt", "abc", meta(1, 3));
        let id = s.active_doc().id;
        update(&mut s, disk_changed(id, Ok(meta(2, 9))));
        let fx = update(
            &mut s,
            Message::SavePathChosen {
                id,
                path: PathBuf::from("/t/elsewhere.txt"),
            },
        );
        assert!(
            matches!(fx.as_slice(), [Effect::WriteFile { .. }]),
            "Save As writes the new file without asking about the old one: {fx:?}"
        );
    }

    #[test]
    fn save_as_asks_for_a_path_for_the_named_tab_even_when_titled() {
        // Save As always asks for a path, even if the tab has one, and for the tab
        // that the message names, which need not be the active one.
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "abc");
        load(&mut s, "/t/b.txt", "def");
        load(&mut s, "/t/c.txt", "ghi");
        let id = s.docs[1].id;
        assert_ne!(id, s.active_doc().id);
        assert_eq!(
            update(&mut s, Message::SaveAsRequested { id }),
            vec![Effect::PickSavePath { id }]
        );
        // For a tab that has been closed there is nothing to save.
        close_tab(&mut s, 1);
        assert!(update(&mut s, Message::SaveAsRequested { id }).is_empty());
    }

    #[test]
    fn an_overwrite_confirmed_for_an_untitled_tab_asks_for_a_place() {
        // There is no file to write over, so it is a "Save" of that tab (#558).
        let mut s = State::default();
        update(&mut s, Message::Edited("scratch".into()));
        let id = s.active_doc().id;
        let fx = overwrite(&mut s, id, None);
        assert_eq!(fx, [Effect::PickSavePath { id }]);
    }

    #[test]
    #[should_panic(expected = "expected WriteFile")]
    fn a_write_that_was_not_asked_for_cannot_be_reported_as_done() {
        // Otherwise a test whose save asks a question would go on as if the file was written.
        write_done(&[]);
    }
}
