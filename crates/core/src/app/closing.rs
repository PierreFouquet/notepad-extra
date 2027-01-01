//! Closing tabs and quitting in the core (#31, #69). [`apply`](super::apply) hands each of their
//! messages to one function here.
//!
//! A tab with unsaved changes closes only after the user has answered, and the app quits without a
//! question only if no tab has any. A tab waits for its own save, but not after "Don't Save". The
//! app waits for every save (ADR-0249). The writing itself, and the question about overwriting a
//! file, are in [`saving`](super::saving).

#[cfg(doc)]
use super::Message;
use super::saving::{confirm_overwrite, file_of, needs_an_answer, save};
use super::{Document, Effect, State, TabId, about, remove_doc, resync_find_after_doc_change};
use std::collections::HashSet;
use std::path::Path;

/// What is waited for before something closes (#452).
#[derive(Debug, PartialEq, Eq)]
pub enum Waiting<'a> {
    /// The app closes once these files are written, each named once. Without a file, it
    /// waits for the settings (#603).
    App(Vec<&'a Path>),
    /// This tab closes once its file is written.
    Tab(TabId, &'a Path),
}

impl State {
    /// What the app, or else a tab, waits for before it closes. `None` if nothing does, or
    /// what closes waits for the user.
    pub fn waiting(&self) -> Option<Waiting<'_>> {
        match self.who_waits()? {
            None => {
                let mut seen = HashSet::new();
                let paths = self.saves.iter().map(|save| save.path.as_path());
                Some(Waiting::App(
                    paths.filter(|&path| seen.insert(path)).collect(),
                ))
            }
            Some(id) => Some(Waiting::Tab(id, self.saving_to(id)?)),
        }
    }

    /// Who [waits](State::waiting): `Some(None)` is the app. Unlike the list of the files,
    /// this is cheap enough to ask for with every message.
    pub fn who_waits(&self) -> Option<Option<TabId>> {
        // With a file in `pending_quit` and nothing being written, the app waits for the user.
        let settings = self.writing_settings && self.pending_quit == Some(vec![]);
        if self.pending_quit.is_some() && (!self.saves.is_empty() || settings) {
            return Some(None);
        }
        let mut closing = self.pending_close.iter().copied();
        closing.find(|&id| self.is_being_saved(id)).map(Some)
    }

    /// Whether a tab or the app is about to close and waits for a save, or the app for the
    /// settings (#603).
    pub fn closing_waits_for_save(&self) -> bool {
        self.pending_quit.is_some() || !self.pending_close.is_empty()
    }
}

/// [`Message::TabClosed`].
pub(super) fn tab_closed(state: &mut State, id: TabId) -> Vec<Effect> {
    let Some(index) = state.docs.iter().position(|d| d.id == id) else {
        return vec![]; // closed already
    };
    Vec::from_iter(close_or_ask(state, index))
}

/// [`Message::TabCloseDiscard`].
pub(super) fn tab_close_discard(state: &mut State, id: TabId) -> Vec<Effect> {
    if let Some(index) = state.docs.iter().position(|d| d.id == id) {
        close_doc_at(state, index);
    }
    resync_find_after_doc_change(state);
    vec![]
}

/// [`Message::TabCloseSave`].
pub(super) fn tab_close_save(state: &mut State, id: TabId) -> Vec<Effect> {
    // Save this document, which may not be the active one. `pending_close`
    // makes [`Message::FileSaved`] close its tab.
    if state.doc_mut(id).is_none() {
        return vec![]; // unknown id: nothing to save or close
    }
    state.pending_close.push(id);
    Vec::from_iter(save(state, id))
}

/// [`Message::QuitRequested`].
pub(super) fn quit_requested(state: &mut State) -> Vec<Effect> {
    // The question would be behind the About panel (#460).
    about::close(state);
    state.discarded.clear(); // an earlier answer no longer counts
    quit_or_ask(state)
}

/// [`Message::QuitDiscardAll`].
pub(super) fn quit_discard_all(state: &mut State, counted: Vec<TabId>) -> Vec<Effect> {
    state.discarded.clear(); // an earlier answer no longer counts
    if state.unsaved().iter().all(|id| counted.contains(id)) {
        state.pending_close.clear();
        state.discarded = state.docs.iter().map(|d| (d.id, d.revision)).collect();
    }
    quit_or_ask(state)
}

/// [`Message::QuitSaveAll`].
pub(super) fn quit_save_all(state: &mut State) -> Vec<Effect> {
    // Save every unsaved document at once, except those with a question
    // about overwriting. They wait, so that the user gets one at a time. If
    // nothing is unsaved any more when the answer comes, just quit.
    let (mut effects, mut pending) = (Vec::new(), Vec::new());
    for index in 0..state.docs.len() {
        // Of two tabs with one file, the second one waits too, because the file is
        // being saved by then. There is a question about it once that is done.
        let doc = &state.docs[index];
        if doc.dirty() && !needs_an_answer(state, doc) {
            let id = doc.id;
            pending.push(id);
            effects.extend(save(state, id));
        }
    }
    state.pending_quit = Some(pending);
    state.saves_all = true;
    effects
}

/// [`Message::QuitAnyway`].
pub(super) fn quit_anyway(state: &mut State) -> Vec<Effect> {
    // A click can come when quitting has been called off meanwhile (ADR-0007).
    match state.pending_quit.take() {
        Some(_) => vec![Effect::Quit],
        None => vec![],
    }
}

/// The tab of document `id` does not close any more when a save of it is done.
pub(super) fn keep_tab_open(state: &mut State, id: TabId) {
    state.pending_close.retain(|&pending| pending != id);
}

/// The app does not quit any more when the saves are done.
pub(super) fn keep_app_open(state: &mut State) {
    state.pending_quit = None;
}

/// If the app is quitting, it waits for document `id` too.
pub(super) fn wait_for(state: &mut State, id: TabId) {
    if let Some(pending) = &mut state.pending_quit {
        pending.push(id);
    }
}

/// If the app is quitting, it does not wait for document `id` any more.
pub(super) fn stop_waiting_for(state: &mut State, id: TabId) {
    if let Some(pending) = &mut state.pending_quit {
        pending.retain(|&pending| pending != id);
    }
}

/// An earlier [`Message::QuitDiscardAll`] no longer counts.
pub(super) fn take_back_discard_all(state: &mut State) {
    state.discarded.clear();
}

/// Close the tab at `index`. If it has unsaved changes, it stays, and this returns the
/// question for the shell to ask (#31). An earlier "Save" no longer counts then, so
/// that a later save does not close the tab after the user cancels. If it has none but is
/// being saved, it closes when that is done, because the save can still fail (#353).
pub(super) fn close_or_ask(state: &mut State, index: usize) -> Option<Effect> {
    let doc = &state.docs[index];
    state.pending_close.retain(|&pending| pending != doc.id);
    if doc.dirty() {
        state.discarded.clear();
        return Some(Effect::ConfirmClose { id: doc.id });
    }
    if state.is_being_saved(doc.id) {
        state.pending_close.push(doc.id);
        return None;
    }
    close_doc_at(state, index);
    resync_find_after_doc_change(state);
    None
}

/// Close the document at `index`. If it was the only one, a blank one takes its
/// place. `active` stays inside the list, and if an earlier tab is removed, the
/// same document stays active. The caller updates find.
fn close_doc_at(state: &mut State, index: usize) {
    remove_doc(state, index);
    if state.docs.is_empty() {
        let id = state.alloc_id();
        state.docs.push(Document::blank(id));
    }
    if state.active >= state.docs.len() {
        state.active = state.docs.len() - 1;
    } else if index < state.active {
        state.active -= 1;
    }
}

/// The next step of quitting (#69), once nothing in `pending_quit` is being saved any
/// more: with "Save all", ask about the next unsaved document that cannot be saved without
/// an answer. Otherwise, or if there is none, quit. A save is never cut off, whatever it is
/// for (ADR-0249).
pub(super) fn go_on_quitting(state: &mut State) -> Vec<Effect> {
    if state.pending_quit != Some(vec![]) || !state.saves.is_empty() {
        return vec![]; // not quitting, or a save has not ended
    }
    let is_left = |d: &&Document| d.dirty() && needs_an_answer(state, d);
    if state.saves_all
        && let Some(doc) = state.docs.iter().find(is_left)
        && let Some(path) = file_of(state, doc).cloned()
    {
        let id = doc.id;
        state.pending_quit = Some(vec![id]);
        return Vec::from_iter(confirm_overwrite(state, id, path));
    }
    // The user can go on typing while the settings are written, and is asked then.
    if state.writing_settings {
        return vec![];
    }
    // The user can go on typing while a question is open, so ask again if something
    // is unsaved now.
    quit_or_ask(state)
}

/// Quit if nothing is unsaved but what the user has given up, and only when every save has
/// ended and the settings are written. Otherwise let the shell ask. An earlier answer no
/// longer counts then, so that a save does not quit the app after the user cancels.
fn quit_or_ask(state: &mut State) -> Vec<Effect> {
    state.pending_quit = None;
    state.saves_all = false;
    let is_given_up = |d: &Document| state.discarded.contains(&(d.id, d.revision));
    if state.docs.iter().any(|d| d.dirty() && !is_given_up(d)) {
        return vec![Effect::ConfirmQuit];
    }
    if state.saves.is_empty() && !state.writing_settings {
        return vec![Effect::Quit];
    }
    state.pending_quit = Some(vec![]); // see `go_on_quitting`
    vec![]
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use super::super::*;
    use super::*;
    use proptest::prelude::*;
    use std::collections::{HashMap, HashSet};

    #[test]
    fn quitting_waits_for_the_settings_to_be_written() {
        let mut s = State::default();
        assert!(!update(&mut s, Message::ZoomIn).is_empty());
        assert_eq!(s.waiting(), None);
        assert_eq!(update(&mut s, Message::QuitRequested), []);
        assert_eq!(s.waiting(), Some(Waiting::App(vec![])));
        assert_eq!(update(&mut s, Message::SettingsWritten), [Effect::Quit]);

        update(&mut s, Message::ZoomIn);
        update(&mut s, Message::QuitRequested);
        assert_eq!(update(&mut s, Message::QuitAnyway), [Effect::Quit]);
    }

    #[test]
    fn what_is_typed_while_the_settings_are_written_is_asked_about() {
        let mut s = State::default();
        update(&mut s, Message::ZoomIn);
        update(&mut s, Message::QuitRequested);
        assert_eq!(update(&mut s, Message::Edited("new".into())), []);
        assert_eq!(
            update(&mut s, Message::SettingsWritten),
            [Effect::ConfirmQuit]
        );
    }

    #[test]
    fn save_all_asks_its_question_while_the_settings_are_written() {
        let mut s = State::default();
        let id = edited_and_changed_on_disk(&mut s, "/t/a.txt");
        update(&mut s, Message::ZoomIn);
        update(&mut s, Message::QuitRequested);
        assert_eq!(asked(&update(&mut s, Message::QuitSaveAll)), [id]);
        assert_eq!(s.waiting(), None, "the app waits for the answer");
    }

    #[test]
    fn the_app_says_which_files_it_waits_for_before_it_quits() {
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "a");
        load(&mut s, "/t/b.txt", "b");
        assert_eq!(s.waiting(), None);
        // Two saves of one file, and one of another.
        update(&mut s, Message::SaveRequested);
        update(&mut s, Message::SaveRequested);
        update(&mut s, Message::TabSelected(0));
        update(&mut s, Message::SaveRequested);
        assert_eq!(s.waiting(), None, "nothing closes");
        assert_eq!(update(&mut s, Message::QuitRequested), []);
        let files = vec![Path::new("/t/b.txt"), Path::new("/t/a.txt")];
        assert_eq!(s.waiting(), Some(Waiting::App(files)));
    }

    #[test]
    fn a_tab_says_which_file_it_waits_for_before_it_closes() {
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "a");
        let id = s.active_doc().id;
        update(&mut s, Message::SaveRequested);
        update(&mut s, Message::TabClosed(id));
        assert_eq!(s.waiting(), Some(Waiting::Tab(id, Path::new("/t/a.txt"))));
    }

    #[test]
    fn quit_anyway_quits_at_once_and_only_while_the_app_waits() {
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "a");
        update(&mut s, Message::SaveRequested);
        assert_eq!(update(&mut s, Message::QuitAnyway), [], "nothing was asked");
        update(&mut s, Message::QuitRequested);
        assert_eq!(update(&mut s, Message::QuitAnyway), [Effect::Quit]);
        assert_eq!(update(&mut s, Message::QuitAnyway), [], "once");
    }

    #[test]
    fn closing_asks_again_about_what_was_typed_during_its_save() {
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "old");
        update(&mut s, Message::Edited("new".into()));
        let id = s.active_doc().id;
        let save = update(&mut s, Message::TabCloseSave(id));
        update(&mut s, Message::Edited("newer".into()));
        let fx = update(&mut s, write_done(&save));
        assert_eq!(s.active_doc().id, id, "the new text would be lost");
        assert_eq!(confirm_close(&fx), Some(id));
        // The user presses "Cancel". A later save then does not close the tab.
        let save = update(&mut s, Message::SaveRequested);
        update(&mut s, write_done(&save));
        assert_eq!(s.active_doc().id, id);
    }

    #[test]
    fn quitting_asks_again_about_what_was_typed_during_the_last_save() {
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "old");
        update(&mut s, Message::Edited("new".into()));
        let save = update(&mut s, Message::QuitSaveAll);
        update(&mut s, Message::Edited("newer".into()));
        let fx = update(&mut s, write_done(&save));
        assert!(!has_quit(&fx), "the new text would be lost");
        assert_eq!(confirm_quit(&s, &fx), Some(1));
    }

    #[test]
    fn closing_the_last_tab_leaves_a_new_blank_one() {
        let mut s = State::default();
        load(&mut s, "/tmp/a.txt", "a");
        let closed = s.active_doc().id;
        close_tab(&mut s, 0);
        assert_eq!(s.docs.len(), 1);
        assert_ne!(s.active_doc().id, closed, "the tab is still open");
        assert!(s.active_doc().is_pristine_blank());
    }

    #[test]
    fn closing_a_tab_left_of_the_active_one_keeps_the_same_tab_active() {
        // The active tab must not be the last one. For that one the limit for
        // `active >= len` already gives the right index, so the test would pass
        // without the `active -= 1` below it.
        let mut s = State::default();
        load(&mut s, "/tmp/a.txt", "a"); // reuses blank -> 1 doc
        update(&mut s, Message::NewTab); // 2 docs
        update(&mut s, Message::NewTab); // 3 docs
        update(&mut s, Message::NewTab); // 4 docs, active = 3
        update(&mut s, Message::TabSelected(2)); // active = 2, with a tab either side
        assert_eq!(s.active, 2);
        let focused = s.active_doc().id;

        close_tab(&mut s, 0); // remove one before active
        assert_eq!(s.docs.len(), 3);
        assert_eq!(s.active, 1, "the active tab is one place further left now");
        assert_eq!(
            s.active_doc().id,
            focused,
            "the same document stays active, not the one next to it"
        );
    }

    #[test]
    fn a_second_close_of_the_same_tab_closes_nothing() {
        // Regression (#529): it closed the tab that had taken the place.
        let mut s = State::default();
        for path in ["/t/a.txt", "/t/b.txt", "/t/c.txt"] {
            load(&mut s, path, path);
        }
        let ids: Vec<TabId> = s.docs.iter().map(|d| d.id).collect();
        update(&mut s, Message::TabClosed(ids[0]));
        assert!(update(&mut s, Message::TabClosed(ids[0])).is_empty());
        assert!(s.docs.iter().map(|d| d.id).eq(ids[1..].iter().copied()));
    }

    // ---- Closing a tab with unsaved changes (#31) ----

    #[test]
    fn closing_a_clean_tab_needs_no_confirmation() {
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "hello"); // reuses the blank → one clean doc
        update(&mut s, Message::NewTab); // a second, pristine blank tab
        let fx = close_tab(&mut s, 0); // close the clean loaded tab
        assert!(confirm_close(&fx).is_none(), "a clean tab closes at once");
        assert_eq!(s.docs.len(), 1);
    }

    #[test]
    fn closing_a_dirty_tab_asks_before_discarding() {
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "a");
        update(&mut s, Message::Edited("unsaved".into()));
        let id = s.active_doc().id;
        update(&mut s, Message::NewTab); // another tab is active
        let fx = close_tab(&mut s, 0);
        // The tab stays, and the shell is asked to show the question about it.
        assert_eq!(s.docs.len(), 2);
        assert!(s.docs[0].dirty());
        assert_eq!(confirm_close(&fx), Some(id));
    }

    #[test]
    fn cancelling_the_close_prompt_leaves_everything_untouched() {
        // For "Cancel" the shell sends nothing. The core has not changed anything
        // yet, so the tab is still open and still unsaved.
        let mut s = State::default();
        update(&mut s, Message::Edited("keep me".into()));
        let fx = close_tab(&mut s, 0);
        assert!(confirm_close(&fx).is_some());
        assert!(s.pending_close.is_empty(), "the next save closes the tab");
        assert_eq!(s.docs.len(), 1);
        assert!(s.active_doc().dirty());
        assert_eq!(s.active_doc().content(), "keep me");
    }

    #[test]
    fn discarding_a_dirty_tab_closes_it() {
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "a"); // clean doc 0
        update(&mut s, Message::NewTab); // doc 1
        update(&mut s, Message::Edited("dirty".into())); // doc 1 dirty
        let id = s.active_doc().id;
        close_tab(&mut s, 1); // asks (dirty)
        update(&mut s, Message::TabCloseDiscard(id)); // user chose "Don't Save"
        assert_eq!(s.docs.len(), 1);
        assert_eq!(s.active_doc().content(), "a"); // doc 0 is active now
    }

    #[test]
    fn discard_targets_the_document_by_id_not_index() {
        // Close an unsaved tab that is *not* the active one. The same document must
        // stay active, although its index changes.
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "aaa"); // doc 0
        update(&mut s, Message::NewTab); // doc 1
        update(&mut s, Message::Edited("bbb".into())); // doc 1 dirty
        let dirty_id = s.active_doc().id;
        update(&mut s, Message::NewTab); // doc 2, now active
        update(&mut s, Message::Edited("ccc".into()));
        let active_id = s.active_doc().id;
        assert_eq!(s.docs.len(), 3);
        close_tab(&mut s, 1); // ask about doc 1
        update(&mut s, Message::TabCloseDiscard(dirty_id));
        assert_eq!(s.docs.len(), 2);
        assert_eq!(s.active_doc().id, active_id, "focus stays on the same doc");
        assert_eq!(s.active_doc().content(), "ccc");
    }

    #[test]
    fn saving_a_titled_dirty_tab_before_close_writes_then_closes() {
        let mut s = State::default();
        load(&mut s, "/t/close.txt", "orig\r\n"); // doc 0: titled, clean (reused blank)
        update(&mut s, Message::Edited("edited\n".into())); // doc 0 dirty, has a path
        update(&mut s, Message::SetEncoding("Windows-1252".into()));
        let id = s.active_doc().id;
        load(&mut s, "/t/other.txt", "other"); // doc 1: active
        close_tab(&mut s, 0); // asks
        let fx = update(&mut s, Message::TabCloseSave(id));
        // The document has a path, so it is written there, with its own line endings and
        // encoding. Its tab stays open until that is done.
        assert_eq!(
            fx,
            vec![Effect::WriteFile {
                id,
                path: PathBuf::from("/t/close.txt"),
                content: Arc::new("edited\n".into()),
                eol: EndOfLine::Crlf,
                encoding: enc("Windows-1252"),
                expected: None,
            }]
        );
        // Saving another tab meanwhile closes neither of them.
        let other = s.docs[1].id;
        saved(&mut s, other, "/t/other.txt");
        assert_eq!(s.docs.len(), 2);
        assert_eq!(s.pending_close, [id]);
        saved(&mut s, id, "/t/close.txt");
        assert_eq!(s.docs.len(), 1, "the file is written, so the tab closed");
        assert!(s.pending_close.is_empty());
        assert_eq!(s.active_doc().content(), "other"); // doc 1 remains
    }

    #[test]
    fn saving_an_untitled_dirty_tab_before_close_picks_a_path_then_closes() {
        let mut s = State::default();
        update(&mut s, Message::Edited("scratch\n".into())); // doc 0: untitled, dirty
        update(&mut s, Message::SetEncoding("Windows-1252".into()));
        let id = s.active_doc().id;
        load(&mut s, "/t/other.txt", "other\r\n"); // doc 1: active
        close_tab(&mut s, 0); // asks
        let fx = update(&mut s, Message::TabCloseSave(id));
        assert_eq!(fx, vec![Effect::PickSavePath { id }]); // needs a destination
        assert_eq!(s.docs.len(), 2);
        // With the chosen path the file is written. When that is done, the tab closes.
        let wfx = update(
            &mut s,
            Message::SavePathChosen {
                id,
                path: PathBuf::from("/t/s.txt"),
            },
        );
        assert_eq!(
            wfx,
            vec![Effect::WriteFile {
                id,
                path: PathBuf::from("/t/s.txt"),
                content: Arc::new("scratch\n".into()),
                eol: EndOfLine::Lf,
                encoding: enc("Windows-1252"),
                expected: None,
            }]
        );
        saved(&mut s, id, "/t/s.txt");
        assert_eq!(s.docs.len(), 1);
        // The other tab keeps its own file.
        assert_eq!(s.active_doc().title(), "other.txt");
        assert_eq!(s.active_doc().disk_meta(), None);

        // That one is active, and it is the last. It closes after its save too, and a new
        // blank one opens.
        let id = s.active_doc().id;
        update(&mut s, Message::Edited("more".into()));
        update(&mut s, Message::TabCloseSave(id));
        saved(&mut s, id, "/t/other.txt");
        assert!(s.active_doc().is_pristine_blank(), "the last tab stayed");
    }

    #[test]
    fn abandoning_the_save_during_close_keeps_the_tab() {
        // After a save that was cancelled, the next ordinary save must not close the
        // tab.
        let mut s = State::default();
        update(&mut s, Message::Edited("scratch".into()));
        let id = s.active_doc().id;
        close_tab(&mut s, 0);
        update(&mut s, Message::TabCloseSave(id)); // sets pending_close
        // A cancelled save of another tab does not matter.
        abandon(&mut s, id + 1);
        assert_eq!(s.pending_close, [id]);
        abandon(&mut s, id); // dialog cancelled
        assert!(s.pending_close.is_empty());
        assert_eq!(s.active_doc().id, id, "the tab stays open");
        assert!(s.active_doc().dirty(), "nothing was saved");
        // An ordinary save later must not close it.
        saved(&mut s, id, "/t/later.txt");
        assert_eq!(s.active_doc().id, id);
        assert!(!s.active_doc().dirty());
    }

    #[test]
    fn discard_for_unknown_id_does_no_harm() {
        let mut s = State::default();
        update(&mut s, Message::Edited("x".into()));
        let fx = update(&mut s, Message::TabCloseDiscard(9999));
        assert_eq!(s.docs.len(), 1); // nothing closed
        assert!(s.active_doc().dirty());
        assert_eq!(fx, []);
    }

    #[test]
    fn save_before_close_for_unknown_id_does_nothing() {
        let mut s = State::default();
        update(&mut s, Message::Edited("x".into()));
        let fx = update(&mut s, Message::TabCloseSave(9999));
        assert!(fx.is_empty());
        assert!(s.active_doc().dirty());
        assert!(s.pending_close.is_empty());
    }

    // ---- Quitting with unsaved changes (#69) ----

    #[test]
    fn quitting_with_no_unsaved_changes_exits_at_once() {
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "clean"); // one clean, titled doc
        let fx = update(&mut s, Message::QuitRequested);
        assert_eq!(
            fx,
            vec![Effect::Quit],
            "nothing is unsaved, so the app quits at once"
        );
        assert_eq!(s.pending_quit, None);
    }

    #[test]
    fn quitting_with_a_dirty_doc_asks_first() {
        let mut s = State::default();
        update(&mut s, Message::Edited("unsaved".into()));
        let fx = update(&mut s, Message::QuitRequested);
        // The shell is asked to show the question, and nothing else happens. As
        // when closing one unsaved tab, no document goes away before the user has
        // answered.
        assert_eq!(confirm_quit(&s, &fx), Some(1));
        assert!(!has_quit(&fx));
        assert_eq!(s.docs.len(), 1);
        assert!(s.active_doc().dirty());
        assert_eq!(s.pending_quit, None);
    }

    /// The panel covers the question (#460).
    #[test]
    fn quitting_closes_the_about_panel() {
        let mut s = State::default();
        update(&mut s, Message::Edited("unsaved".into()));
        update(&mut s, Message::AboutOpened);
        let fx = update(&mut s, Message::QuitRequested);
        assert_eq!(confirm_quit(&s, &fx), Some(1));
        assert!(!s.about_open());
    }

    #[test]
    fn quit_confirm_counts_only_the_dirty_documents() {
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "a"); // doc 0: clean
        update(&mut s, Message::NewTab);
        update(&mut s, Message::Edited("x".into())); // doc 1: dirty
        update(&mut s, Message::NewTab);
        update(&mut s, Message::Edited("y".into())); // doc 2: dirty
        let fx = update(&mut s, Message::QuitRequested);
        assert_eq!(confirm_quit(&s, &fx), Some(2), "two of the three are dirty");
        let unsaved: Vec<bool> = s.docs.iter().map(|d| s.is_unsaved(d.id)).collect();
        assert_eq!(unsaved, [false, true, true]);
        assert!(!s.is_unsaved(s.next_id), "there is no such tab");
    }

    #[test]
    fn discard_all_on_quit_exits() {
        let mut s = State::default();
        update(&mut s, Message::Edited("throwaway".into()));
        let fx = discard_all(&mut s);
        assert_eq!(fx, vec![Effect::Quit]);
    }

    #[test]
    fn discard_all_asks_again_about_a_document_that_the_question_had_not_counted() {
        // Regression (#448): the text that the question had not counted was gone.
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "a");
        let a = s.active_doc().id;
        update(&mut s, Message::Edited("counted".into()));
        let save = update(&mut s, Message::TabCloseSave(a));
        load(&mut s, "/t/b.txt", "b");
        update(&mut s, Message::Edited("not counted".into()));
        let b = s.active_doc().id;
        let discard = |s: &mut State, counted: &[TabId]| {
            let counted = counted.to_vec();
            update(s, Message::QuitDiscardAll { counted })
        };
        let fx = discard(&mut s, &[a]);
        assert_eq!(fx, [Effect::ConfirmQuit]);
        assert_eq!(s.unsaved().len(), 2);
        // Nothing else has changed: the first tab still closes when it is saved.
        let mut cancelled = s.clone();
        update(&mut cancelled, write_done(&save));
        assert_eq!(cancelled.docs.len(), 1);
        // For both, the app waits for the save. An answer about fewer after that asks again too.
        assert_eq!(discard(&mut s, &[a, b]), []);
        let fx = discard(&mut s, &[a]);
        assert_eq!(fx, [Effect::ConfirmQuit]);
        assert_eq!(s.unsaved().len(), 2);
        assert!(!has_quit(&update(&mut s, write_done(&save))));
        // As many are unsaved as the question said, but another one.
        let fx = discard(&mut s, &[a]);
        assert_eq!(fx, [Effect::ConfirmQuit]);
        assert_eq!(s.unsaved().len(), 1);
        // If fewer are unsaved than the question said, nothing more is lost.
        assert!(has_quit(&discard(&mut s, &[a, b])));
    }

    #[test]
    fn save_all_on_quit_writes_every_titled_doc_then_exits() {
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "a\r\n"); // doc 0: titled (reused blank)
        update(&mut s, Message::Edited("aa\n".into())); // doc 0 dirty
        update(&mut s, Message::SetEncoding("Windows-1252".into()));
        let id0 = s.active_doc().id;
        load(&mut s, "/t/b.txt", "b"); // doc 1: titled, now active (doc 0 is dirty, not reused)
        update(&mut s, Message::Edited("bb".into())); // doc 1 dirty
        let id1 = s.active_doc().id;
        assert_eq!(s.docs.len(), 2);

        // "Save all" writes every unsaved document, in the order of the tabs and each
        // with its own line endings and encoding, and `pending_quit` lists them. The app
        // has not quit yet.
        let fx = update(&mut s, Message::QuitSaveAll);
        assert_eq!(
            fx,
            vec![
                Effect::WriteFile {
                    id: id0,
                    path: PathBuf::from("/t/a.txt"),
                    content: Arc::new("aa\n".into()),
                    eol: EndOfLine::Crlf,
                    encoding: enc("Windows-1252"),
                    expected: None,
                },
                Effect::WriteFile {
                    id: id1,
                    path: PathBuf::from("/t/b.txt"),
                    content: Arc::new("bb".into()),
                    eol: EndOfLine::Lf,
                    encoding: FileEncoding::default(),
                    expected: None,
                },
            ]
        );
        assert_eq!(s.pending_quit, Some(vec![id0, id1]));
        assert!(!has_quit(&fx));

        // One write is done, but the other document is not saved yet, so the app
        // stays open.
        let fx0 = saved(&mut s, id0, "/t/a.txt");
        assert!(!has_quit(&fx0), "one save has not ended yet");
        assert_eq!(s.pending_quit, Some(vec![id1]));

        // After the last write the list is empty and the app quits.
        let fx1 = saved(&mut s, id1, "/t/b.txt");
        assert!(has_quit(&fx1), "every save is done, so the app quits");
        assert_eq!(s.pending_quit, None);
    }

    #[test]
    fn save_all_on_quit_picks_a_path_for_an_untitled_doc_then_exits() {
        let mut s = State::default();
        update(&mut s, Message::Edited("scratch".into())); // doc 0: untitled, dirty
        let id = s.active_doc().id;
        update(&mut s, Message::NewTab); // doc 1: blank, active
        let fx = update(&mut s, Message::QuitSaveAll);
        assert_eq!(fx, vec![Effect::PickSavePath { id }]); // needs a destination
        assert_eq!(s.pending_quit, Some(vec![id]));

        // With the chosen path the file is written. When that is done, the app
        // quits.
        update(
            &mut s,
            Message::SavePathChosen {
                id,
                path: PathBuf::from("/t/s.txt"),
            },
        );
        assert_eq!(
            s.pending_quit,
            Some(vec![id]),
            "it waits until the file is written"
        );
        let done = saved(&mut s, id, "/t/s.txt");
        assert!(has_quit(&done));
        assert_eq!(s.pending_quit, None);
    }

    #[test]
    fn save_all_fires_only_for_dirty_docs() {
        let mut s = State::default();
        load(&mut s, "/t/clean.txt", "keep"); // doc 0: clean
        update(&mut s, Message::NewTab);
        update(&mut s, Message::Edited("dirty".into())); // doc 1: untitled dirty
        let dirty_id = s.active_doc().id;
        let fx = update(&mut s, Message::QuitSaveAll);
        assert_eq!(
            fx,
            vec![Effect::PickSavePath { id: dirty_id }],
            "the clean doc needs no save"
        );
        assert_eq!(s.pending_quit, Some(vec![dirty_id]));
    }

    #[test]
    fn save_all_with_nothing_dirty_just_quits() {
        // If nothing is unsaved any more when the answer comes, there is nothing to
        // write and the app quits. An empty list in `pending_quit` would keep it
        // waiting forever.
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "clean");
        let fx = update(&mut s, Message::QuitSaveAll);
        assert_eq!(fx, vec![Effect::Quit]);
        assert_eq!(s.pending_quit, None);
    }

    #[test]
    fn abandoning_a_save_during_quit_aborts_the_whole_quit() {
        // While all documents are saved for quitting, one Save As is cancelled. The app
        // must stay open with every tab.
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "a"); // doc 0: titled
        update(&mut s, Message::Edited("aa".into())); // doc 0 dirty
        let id0 = s.active_doc().id;
        update(&mut s, Message::NewTab);
        update(&mut s, Message::Edited("scratch".into())); // doc 1: untitled dirty
        let id1 = s.active_doc().id;
        update(&mut s, Message::QuitSaveAll); // writes doc 0, picks for doc 1
        // A cancelled save of another tab does not matter.
        abandon(&mut s, id1 + 1);
        assert_eq!(s.pending_quit, Some(vec![id0, id1]));

        // The user cancels the Save As dialog of doc 1, and that calls off
        // quitting.
        let fx = abandon(&mut s, id1);
        assert!(fx.is_empty());
        assert_eq!(s.pending_quit, None, "the quit is aborted");
        assert_eq!(s.docs.len(), 2, "both tabs stay open");

        // When the write of doc 0 finishes after that, the app must not quit after
        // all.
        let after = saved(&mut s, id0, "/t/a.txt");
        assert!(
            !has_quit(&after),
            "an aborted quit never exits on a later save"
        );
    }

    proptest! {
        /// The app quits at once if nothing is unsaved. Otherwise it asks, with the
        /// right number of unsaved documents, whichever tabs they are.
        #[test]
        fn quitting_asks_exactly_when_something_is_unsaved(dirty_flags in prop::collection::vec(any::<bool>(), 1..8)) {
            let mut s = State::default();
            for (i, &is_dirty) in dirty_flags.iter().enumerate() {
                if i > 0 {
                    update(&mut s, Message::NewTab); // a fresh, clean blank tab
                }
                if is_dirty {
                    update(&mut s, Message::Edited(format!("dirty-{i}")));
                }
            }
            let expected = dirty_flags.iter().filter(|&&d| d).count();
            let fx = update(&mut s, Message::QuitRequested);
            if expected == 0 {
                prop_assert!(has_quit(&fx));
                prop_assert!(confirm_quit(&s, &fx).is_none());
            } else {
                prop_assert_eq!(confirm_quit(&s, &fx), Some(expected));
                prop_assert!(!has_quit(&fx));
            }
        }
    }

    #[test]
    fn closing_and_quitting_wait_for_the_question_of_a_save_that_was_held_back() {
        let theirs = Ok(meta(2, 9));
        let mut opened = State::default();
        load_with_meta(&mut opened, "/t/a.txt", "old", meta(1, 3));
        let id = opened.active_doc().id;
        let overwrite = Message::OverwriteConfirmed {
            id,
            path: PathBuf::from("/t/a.txt"),
            look: None,
        };

        // The tab closes with "Save".
        let mut s = opened.clone();
        update(&mut s, Message::Edited("mine".into()));
        let save = update(&mut s, Message::TabCloseSave(id));
        assert_eq!(asked(&update(&mut s, held_back(&save, theirs))), [id]);
        let mut cancelled = s.clone();
        let save = update(&mut s, overwrite.clone());
        assert_eq!(s.active_doc().id, id, "still open while it is written");
        update(&mut s, write_done(&save));
        assert!(s.docs.iter().all(|d| d.id != id), "the tab has closed");
        abandon(&mut cancelled, id);
        saved(&mut cancelled, id, "/t/a.txt");
        assert_eq!(cancelled.active_doc().id, id, "the user has cancelled that");

        // The app quits while a file is being saved, with and without unsaved text in it.
        for (text, quit) in [
            ("old", Message::QuitRequested),
            ("mine", Message::QuitDiscardAll { counted: vec![id] }),
        ] {
            let mut s = opened.clone();
            let save = type_and_save(&mut s, text);
            assert_eq!(update(&mut s, quit), []);
            let fx = update(&mut s, held_back(&save, theirs));
            assert_eq!((asked(&fx), has_quit(&fx)), (vec![id], false));
            let mut cancelled = s.clone();
            let save = update(&mut s, overwrite.clone());
            assert_eq!(writes(&save), [("/t/a.txt", text)]);
            assert!(has_quit(&update(&mut s, write_done(&save))));
            abandon(&mut cancelled, id);
            let fx = saved(&mut cancelled, id, "/t/a.txt");
            assert!(!has_quit(&fx), "the user has cancelled that");
        }
    }

    #[test]
    fn save_all_asks_one_after_the_other_about_the_saves_that_were_held_back() {
        let mut s = State::default();
        for path in ["/t/a.txt", "/t/b.txt", "/t/c.txt"] {
            load_with_meta(&mut s, path, "old", meta(1, 3));
            update(&mut s, Message::Edited("mine".into()));
        }
        // Nothing is unsaved in this tab, but the user has pressed Ctrl+S. So the app asks
        // about it at once, or it would quit without a word.
        load_with_meta(&mut s, "/t/clean.txt", "old", meta(1, 3));
        let of_clean = update(&mut s, Message::SaveRequested);
        let [a, b, _, clean] = [0, 1, 2, 3].map(|index| s.docs[index].id);
        let saves = update(&mut s, Message::QuitSaveAll);
        assert_eq!(saves.len(), 3);
        let theirs = Ok(meta(2, 9));
        // The user closes one of the tabs. That goes on if quitting is called off, so the
        // question cannot wait.
        let mut closing = s.clone();
        update(&mut closing, Message::TabCloseSave(a));
        let fx = update(&mut closing, held_back(&saves[..1], theirs));
        assert_eq!(asked(&fx), [a]);

        let fx = update(&mut s, held_back(&of_clean, theirs));
        assert_eq!(asked(&fx), [clean]);
        for save in [&saves[..1], &saves[1..2]] {
            let fx = update(&mut s, held_back(save, theirs));
            assert!(asked(&fx).is_empty(), "one question at a time");
        }
        assert!(asked(&update(&mut s, write_done(&saves[2..]))).is_empty());
        for (id, next) in [(clean, vec![a]), (a, vec![b]), (b, vec![])] {
            let save = overwrite(&mut s, id, None);
            let fx = update(&mut s, write_done(&save));
            assert_eq!((asked(&fx), has_quit(&fx)), (next, id == b));
        }
    }

    #[test]
    fn a_save_that_was_held_back_does_not_end_the_wait_for_another_tab() {
        let mut s = State::default();
        load_with_meta(&mut s, "/t/clean.txt", "old", meta(1, 3));
        let clean = s.active_doc().id;
        let of_clean = update(&mut s, Message::SaveRequested);
        update(&mut s, Message::NewTab);
        update(&mut s, Message::Edited("scratch".into()));
        let untitled = s.active_doc().id;
        let fx = update(&mut s, Message::QuitSaveAll);
        assert_eq!(fx, [Effect::PickSavePath { id: untitled }]);
        let fx = update(&mut s, held_back(&of_clean, Ok(meta(2, 9))));
        assert_eq!(asked(&fx), [clean]);
        // The file picker is still open, so the app does not ask about its tab again.
        let save = overwrite(&mut s, clean, None);
        assert_eq!(update(&mut s, write_done(&save)), []);
        assert!(has_quit(&saved(&mut s, untitled, "/t/new.txt")));
    }

    #[test]
    fn saving_before_close_asks_before_overwriting_a_changed_file() {
        let mut s = State::default();
        let id = edited_and_changed_on_disk(&mut s, "/t/a.txt");
        close_tab(&mut s, 0);
        let fx = update(&mut s, Message::TabCloseSave(id));
        assert_eq!(fx, vec![ask_to_overwrite(id, "a.txt")]);
        // "Overwrite" writes the file, and then the tab closes.
        let fx = overwrite(&mut s, id, None);
        assert_eq!(written(&fx), [id]);
        assert_eq!(s.active_doc().id, id, "still open while it is written");
        saved(&mut s, id, "/t/a.txt");
        assert!(s.docs.iter().all(|d| d.id != id), "the tab has closed");
    }

    #[test]
    fn cancelling_the_overwrite_during_close_keeps_the_tab() {
        let mut s = State::default();
        let id = edited_and_changed_on_disk(&mut s, "/t/a.txt");
        update(&mut s, Message::TabCloseSave(id));
        assert!(abandon(&mut s, id).is_empty());
        assert_eq!(s.active_doc().id, id);
        assert!(s.active_doc().dirty());
        // The change is still announced, and a later save does not close the tab.
        assert_eq!(s.active_doc().disk_status, DiskStatus::Modified(meta(2, 9)));
        saved(&mut s, id, "/t/a.txt");
        assert_eq!(s.active_doc().id, id);
    }

    #[test]
    fn saving_a_changed_file_elsewhere_during_close_closes_the_tab_once_it_is_written() {
        let mut s = State::default();
        let id = edited_and_changed_on_disk(&mut s, "/t/a.txt");
        load(&mut s, "/t/active.txt", "another tab is the active one");
        assert_eq!(asked(&update(&mut s, Message::TabCloseSave(id))), [id]);
        // The question is about the first tab, so "Save As" is too.
        let fx = update(&mut s, Message::SaveAsRequested { id });
        assert_eq!(fx, vec![Effect::PickSavePath { id }]);
        let path = PathBuf::from("/t/elsewhere.txt");
        let fx = update(&mut s, Message::SavePathChosen { id, path });
        assert_eq!(written(&fx), [id]);
        assert_eq!(s.docs.len(), 2, "still open while it is written");
        saved(&mut s, id, "/t/elsewhere.txt");
        assert_eq!(s.docs.len(), 1);
        assert_ne!(s.active_doc().id, id);
    }

    #[test]
    fn save_all_on_quit_asks_about_one_changed_file_after_the_other() {
        let mut s = State::default();
        let a = edited_and_changed_on_disk(&mut s, "/t/a.txt");
        load(&mut s, "/t/plain.txt", "old");
        update(&mut s, Message::Edited("mine".into()));
        let plain = s.active_doc().id;
        let b = edited_and_changed_on_disk(&mut s, "/t/b.txt");
        // A file that was only read is left alone, although it has changed on disk.
        load_with_meta(&mut s, "/t/log.txt", "old", meta(1, 3));
        let (id, meta) = (s.active_doc().id, Ok(meta(2, 9)));
        update(&mut s, disk_changed(id, meta));

        // The file that nobody else has changed is written at once.
        let fx = update(&mut s, Message::QuitSaveAll);
        assert_eq!(written(&fx), [plain]);
        assert_eq!(fx.len(), 1);
        let fx = saved(&mut s, plain, "/t/plain.txt");
        assert_eq!((written(&fx), asked(&fx)), (vec![], vec![a]));

        // The next question comes when the file before it is written.
        let fx = overwrite(&mut s, a, None);
        assert_eq!((written(&fx), asked(&fx)), (vec![a], vec![]));
        let fx = saved(&mut s, a, "/t/a.txt");
        assert_eq!((written(&fx), asked(&fx)), (vec![], vec![b]));

        // The second one is saved under another name, and that was the last save.
        update(&mut s, Message::SaveAsRequested { id: b });
        let path = PathBuf::from("/t/b2.txt");
        let fx = update(&mut s, Message::SavePathChosen { id: b, path });
        assert_eq!(written(&fx), [b]);
        assert!(!has_quit(&fx));
        assert!(has_quit(&saved(&mut s, b, "/t/b2.txt")));
    }

    #[test]
    fn save_all_on_quit_asks_before_one_tab_overwrites_what_another_has_saved() {
        // Regression (#209): both texts were written at once, and one of them was lost.
        let mut s = State::default();
        let [first, second] = two_tabs_with_one_file(&mut s);
        let fx = update(&mut s, Message::QuitSaveAll);
        assert_eq!(written(&fx), [first], "the second tab has to wait");
        assert!(asked(&fx).is_empty(), "no question yet: {fx:?}");
        let fx = update(&mut s, write_done_as(&fx, meta(4, 4)));
        assert!(written(&fx).is_empty(), "written without an answer: {fx:?}");
        assert_eq!(asked(&fx), [second], "it would overwrite the first text");
        let fx = overwrite(&mut s, second, None);
        assert_eq!(written(&fx), [second]);
        assert!(has_quit(&update(&mut s, write_done(&fx))), "all is saved");

        // A tab waits only for one that is being written. Tabs without a file have
        // nothing in common.
        let mut s = State::default();
        let [_, second] = two_tabs_with_one_file(&mut s);
        update(&mut s, Message::TabSelected(0));
        update(&mut s, Message::Undo);
        for _ in 0..2 {
            update(&mut s, Message::NewTab);
            update(&mut s, Message::Edited("new".into()));
        }
        let fx = update(&mut s, Message::QuitSaveAll);
        assert_eq!(written(&fx), [second], "nothing else writes this file");
        assert_eq!(fx.len(), 3, "the two new tabs ask for a path: {fx:?}");
    }

    #[test]
    fn cancelling_an_overwrite_on_quit_keeps_the_app_open() {
        let mut s = State::default();
        let a = edited_and_changed_on_disk(&mut s, "/t/a.txt");
        let b = edited_and_changed_on_disk(&mut s, "/t/b.txt");
        assert_eq!(asked(&update(&mut s, Message::QuitSaveAll)), [a]);
        assert!(abandon(&mut s, a).is_empty());
        assert_eq!(s.docs.len(), 2);
        // Quitting is off. A later save quits nothing and asks about no other file.
        let fx = saved(&mut s, a, "/t/a.txt");
        assert!(!has_quit(&fx));
        assert!(asked(&fx).is_empty());
        assert!(s.docs.iter().any(|d| d.id == b && d.dirty()));
    }

    #[test]
    fn quitting_leaves_out_a_waiting_file_that_was_closed_or_saved_in_the_meantime() {
        // While the user is asked about `a`, the tab of `b` is closed and `c` is
        // saved. Neither needs a question any more, but `d` does.
        let mut s = State::default();
        let ids = ["/t/a.txt", "/t/b.txt", "/t/c.txt", "/t/d.txt"]
            .map(|path| edited_and_changed_on_disk(&mut s, path));
        let [a, b, c, d] = ids;
        assert_eq!(asked(&update(&mut s, Message::QuitSaveAll)), [a]);
        update(&mut s, Message::TabCloseDiscard(b));
        assert!(asked(&saved(&mut s, c, "/t/c.txt")).is_empty());
        assert_eq!(asked(&saved(&mut s, a, "/t/a.txt")), [d]);
    }

    #[test]
    fn closing_the_tab_that_quitting_waits_for_goes_on_with_the_next_file() {
        // Regression (#313): the app asked about nothing more and stayed open.
        let mut s = State::default();
        let [a, b] = ["/t/a.txt", "/t/b.txt"].map(|path| edited_and_changed_on_disk(&mut s, path));
        assert_eq!(asked(&update(&mut s, Message::QuitSaveAll)), [a]);
        let fx = update(&mut s, Message::TabCloseDiscard(a));
        assert_eq!((asked(&fx), has_quit(&fx)), (vec![b], false));
        // An answer about the closed tab can still arrive, and does not matter.
        abandon(&mut s, a);
        let answer = Message::OverwriteConfirmed {
            id: a,
            path: PathBuf::from("/t/a.txt"),
            look: None,
        };
        assert_eq!(update(&mut s, answer), []);
        // Without a next file, the app closes.
        let mut last = s.clone();
        assert!(has_quit(&update(&mut last, Message::TabCloseDiscard(b))));
        assert!(has_quit(&saved(&mut s, b, "/t/b.txt")));

        // The file picker is open for an `Untitled` tab. Without its text, the tab closes
        // without a question. The answer from the picker comes later.
        for text in ["scratch", ""] {
            let mut s = State::default();
            let c = edited_and_changed_on_disk(&mut s, "/t/c.txt");
            update(&mut s, Message::NewTab);
            let untitled = s.active_doc().id;
            update(&mut s, Message::Edited("scratch".into()));
            let fx = update(&mut s, Message::QuitSaveAll);
            assert_eq!(fx, [Effect::PickSavePath { id: untitled }]);
            update(&mut s, Message::Edited(text.into()));
            let close = match text {
                "" => Message::TabClosed(untitled),
                _ => Message::TabCloseDiscard(untitled),
            };
            assert_eq!(asked(&update(&mut s, close)), [c]);
            abandon(&mut s, untitled);
            assert!(has_quit(&saved(&mut s, c, "/t/c.txt")));
        }

        // A file takes the place of the tab. That keeps the app open (#516).
        let mut s = State::default();
        update(&mut s, Message::Edited("a".into()));
        update(&mut s, Message::QuitSaveAll);
        update(&mut s, Message::Edited("".into()));
        assert!(!has_quit(&load(&mut s, "/t/d.txt", "d")));
        assert_eq!(s.docs.len(), 1);
        assert!(!s.closing_waits_for_save());
    }

    #[test]
    fn closing_a_tab_does_not_quit_before_the_other_tabs_are_done() {
        let mut s = State::default();
        let changed = edited_and_changed_on_disk(&mut s, "/t/a.txt");
        load(&mut s, "/t/b.txt", "b");
        let slow = s.active_doc().id;
        update(&mut s, Message::Edited("slow".into()));
        let [first, second] = ["first", "second"].map(|text| {
            update(&mut s, Message::NewTab);
            update(&mut s, Message::Edited(text.into()));
            s.active_doc().id
        });
        let writes_slow = update(&mut s, Message::QuitSaveAll);
        assert_eq!(writes(&writes_slow), [("/t/b.txt", "slow")]);
        let nothing_more = |s: &mut State, message| {
            let fx = update(s, message);
            assert_eq!(fx, []);
            assert!(s.closing_waits_for_save());
        };
        // A file picker is still open for the second tab.
        let mut other = s.clone();
        nothing_more(&mut other, write_done(&writes_slow));
        nothing_more(&mut other, Message::TabCloseDiscard(first));
        let fx = update(&mut other, Message::TabCloseDiscard(second));
        assert_eq!(asked(&fx), [changed]);
        // The write of a closed tab is not cut off (ADR-0249).
        for id in [first, slow, second] {
            nothing_more(&mut s, Message::TabCloseDiscard(id));
        }
        assert_eq!(asked(&update(&mut s, write_done(&writes_slow))), [changed]);
        // A tab that was changed since then is asked about.
        update(&mut s, Message::NewTab);
        update(&mut s, Message::Edited("typed later".into()));
        let fx = update(&mut s, Message::TabCloseDiscard(changed));
        assert_eq!((has_quit(&fx), confirm_quit(&s, &fx)), (false, Some(1)));
        assert!(!s.closing_waits_for_save());
    }

    #[test]
    fn quitting_asks_again_about_what_was_typed_while_a_question_was_open() {
        let mut s = State::default();
        let a = edited_and_changed_on_disk(&mut s, "/t/a.txt");
        assert_eq!(asked(&update(&mut s, Message::QuitSaveAll)), [a]);
        update(&mut s, Message::NewTab);
        update(&mut s, Message::Edited("typed later".into()));
        let fx = saved(&mut s, a, "/t/a.txt");
        assert!(!has_quit(&fx), "the new text would be lost");
        assert_eq!(confirm_quit(&s, &fx), Some(1));
    }

    #[test]
    fn asking_again_to_close_or_quit_starts_over() {
        // The user has chosen to save and is asked about overwriting, but then wants
        // to close or quit once more and cancels that. "Overwrite" now only saves.
        let mut s = State::default();
        let id = edited_and_changed_on_disk(&mut s, "/t/a.txt");
        update(&mut s, Message::TabCloseSave(id));
        assert!(confirm_close(&close_tab(&mut s, 0)).is_some());
        saved(&mut s, id, "/t/a.txt");
        assert_eq!(s.active_doc().id, id, "the tab stays open");

        let id = edited_and_changed_on_disk(&mut s, "/t/b.txt");
        update(&mut s, Message::QuitSaveAll);
        let fx = update(&mut s, Message::QuitRequested);
        assert_eq!(confirm_quit(&s, &fx), Some(1));
        assert!(!has_quit(&saved(&mut s, id, "/t/b.txt")));
    }

    #[test]
    fn closing_another_unsaved_tab_does_not_call_off_the_first_close() {
        let mut s = State::default();
        let a = edited_and_changed_on_disk(&mut s, "/t/a.txt");
        edited_and_changed_on_disk(&mut s, "/t/b.txt");
        update(&mut s, Message::TabCloseSave(a));
        assert!(confirm_close(&close_tab(&mut s, 1)).is_some());
        saved(&mut s, a, "/t/a.txt");
        assert!(s.docs.iter().all(|d| d.id != a), "the first tab is closed");
    }

    #[test]
    fn each_tab_closed_with_save_waits_for_its_own_file() {
        // The user closes three tabs with "Save", and the last file is written first.
        let mut s = State::default();
        let ids = ["/t/a.txt", "/t/b.txt", "/t/c.txt"].map(|path| {
            load(&mut s, path, "old");
            update(&mut s, Message::Edited("new".into()));
            s.active_doc().id
        });
        let [a_saved, b_saved, c_saved] = ids.map(|id| update(&mut s, Message::TabCloseSave(id)));
        let [a, b, _] = ids;
        let open = |s: &State| s.docs.iter().map(|d| d.id).collect::<Vec<_>>();

        update(&mut s, write_done(&c_saved));
        assert_eq!(open(&s), [a, b]);
        // The second file cannot be written. Its tab stays, and only that one.
        update(&mut s, write_failed(&b_saved));
        update(&mut s, write_done(&a_saved));
        assert_eq!(open(&s), [b]);
        saved(&mut s, b, "/t/b.txt");
        assert_eq!(open(&s), [b], "a later save closes nothing");
    }

    #[test]
    fn closing_waits_for_a_save_until_it_is_done_or_called_off() {
        let mut s = State::default();
        let a = edited_and_changed_on_disk(&mut s, "/t/a.txt");
        edited_and_changed_on_disk(&mut s, "/t/b.txt");
        assert!(!s.closing_waits_for_save());
        for start in [Message::TabCloseSave(a), Message::QuitSaveAll] {
            update(&mut s, start);
            assert!(s.closing_waits_for_save());
            abandon(&mut s, a);
            assert!(!s.closing_waits_for_save());
        }
        // Without the tab there is no save left to wait for.
        update(&mut s, Message::TabCloseSave(a));
        update(&mut s, Message::TabCloseDiscard(a));
        assert!(!s.closing_waits_for_save());
    }

    #[test]
    fn closing_and_quitting_ask_before_they_save_over_unreadable_bytes() {
        let mut s = State::default();
        load(&mut s, "/t/fine.txt", "");
        update(&mut s, Message::Edited("edited".into()));
        let fine = s.active_doc().id;
        let [a, b] = ["/t/a.txt", "/t/b.txt"].map(|path| {
            load_lossy(&mut s, path);
            update(&mut s, Message::Edited("edited".into()));
            s.active_doc().id
        });
        assert_eq!(asked(&update(&mut s, Message::TabCloseSave(a))), [a]);
        abandon(&mut s, a);
        // Quitting writes the others and then asks about one after the other.
        let fx = update(&mut s, Message::QuitSaveAll);
        assert_eq!((written(&fx), asked(&fx)), (vec![fine], vec![]));
        assert_eq!(asked(&saved(&mut s, fine, "/t/fine.txt")), [a]);
        assert_eq!(asked(&saved(&mut s, a, "/t/a.txt")), [b]);
        assert!(has_quit(&saved(&mut s, b, "/t/b.txt")));
    }

    #[test]
    fn cancelling_a_question_from_before_save_all_keeps_the_app_open_too() {
        // The question about `b` was open before the user quit. The one about `a` comes first,
        // and "Save all" would ask about `b` after that.
        let mut s = State::default();
        let a = edited_and_changed_on_disk(&mut s, "/t/a.txt");
        let b = edited_and_changed_on_disk(&mut s, "/t/b.txt");
        assert_eq!(asked(&update(&mut s, Message::SaveRequested)), [b]);
        assert_eq!(asked(&update(&mut s, Message::QuitSaveAll)), [a]);
        abandon(&mut s, b);
        let fx = saved(&mut s, a, "/t/a.txt");
        assert_eq!(fx, [], "nothing asks again");

        // After "Discard all", the changes in `b` do not matter.
        let first = type_and_save(&mut s, "one");
        assert_eq!(asked(&first), [b]);
        update(&mut s, Message::TabSelected(0));
        let write = type_and_save(&mut s, "two");
        let counted = s.unsaved();
        assert_eq!(update(&mut s, Message::QuitDiscardAll { counted }), []);
        abandon(&mut s, b);
        assert!(update(&mut s, write_done(&write)).contains(&Effect::Quit));
    }

    #[test]
    fn quitting_waits_for_the_answer_about_overwriting() {
        let mut s = State::default();
        let id = asked_about_the_loaded_text(&mut s);
        assert_eq!(
            update(&mut s, Message::QuitRequested),
            [Effect::ConfirmQuit]
        );
        assert_eq!(s.unsaved(), [id]);
    }

    #[test]
    fn closing_the_tab_waits_for_the_answer_about_overwriting() {
        let mut s = State::default();
        let id = asked_about_the_loaded_text(&mut s);
        let fx = update(&mut s, Message::TabClosed(id));
        assert_eq!(fx, [Effect::ConfirmClose { id }]);
        assert_eq!(s.active_doc().id, id);
    }

    #[test]
    fn save_all_waits_for_the_answer_about_overwriting() {
        let mut s = State::default();
        let id = asked_about_the_loaded_text(&mut s);
        load(&mut s, "/t/b.txt", "old");
        update(&mut s, Message::Edited("new".into()));
        assert_eq!(
            update(&mut s, Message::QuitRequested),
            [Effect::ConfirmQuit]
        );
        let fx = update(&mut s, Message::QuitSaveAll);
        let fx = update(&mut s, write_done(&fx));
        assert_eq!(asked(&fx), [id]);
        assert!(!has_quit(&fx));
    }

    #[test]
    fn save_all_writes_a_file_that_was_asked_about_if_it_needs_no_answer() {
        // The file has the old content again, so "Save all" writes without asking. The
        // question that is still open does not stop it, and the app quits when that is done.
        let mut s = State::default();
        let id = asked_about_the_loaded_text(&mut s);
        let meta = Ok(meta(1, 4));
        update(&mut s, disk_changed(id, meta));
        update(&mut s, Message::QuitRequested);
        let fx = update(&mut s, Message::QuitSaveAll);
        assert_eq!(written(&fx), [id]);
        assert!(has_quit(&update(&mut s, write_done(&fx))));
    }

    #[test]
    fn discard_all_gives_up_a_text_that_waits_for_an_answer() {
        let mut s = State::default();
        asked_about_the_loaded_text(&mut s);
        update(&mut s, Message::QuitRequested);
        let counted = s.unsaved();
        let fx = update(&mut s, Message::QuitDiscardAll { counted });
        assert_eq!(fx, [Effect::Quit]);
    }

    #[test]
    fn cancelling_the_overwrite_after_save_all_keeps_the_app_open() {
        let mut s = State::default();
        let id = asked_about_the_loaded_text(&mut s);
        update(&mut s, Message::QuitRequested);
        assert_eq!(asked(&update(&mut s, Message::QuitSaveAll)), [id]);
        assert!(!has_quit(&abandon(&mut s, id)));
        assert!(!s.closing_waits_for_save());
    }

    #[test]
    fn cancelling_an_older_question_about_the_loaded_text_keeps_the_app_open() {
        // "Save all" has asked about the other file first.
        let mut s = State::default();
        let first = edited_and_changed_on_disk(&mut s, "/t/first.txt");
        let id = asked_about_the_loaded_text(&mut s);
        assert_eq!(asked(&update(&mut s, Message::QuitSaveAll)), [first]);
        abandon(&mut s, id);
        assert!(!s.closing_waits_for_save());
    }

    #[test]
    fn quitting_waits_for_a_save_that_is_running() {
        // Nothing is unsaved, but the file is just being written once more.
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "old");
        let save = update(&mut s, Message::SaveRequested);
        assert_eq!(update(&mut s, Message::QuitRequested), []);
        assert!(has_quit(&update(&mut s, write_done(&save))));

        // The tab of the running save is closed.
        let save = type_and_save(&mut s, "new");
        let id = s.active_doc().id;
        update(&mut s, Message::TabCloseDiscard(id));
        assert_eq!(update(&mut s, Message::QuitRequested), []);
        assert!(has_quit(&update(&mut s, write_done(&save))));

        // "Save all" while an older text is being written.
        load(&mut s, "/t/a.txt", "old");
        let save = type_and_save(&mut s, "one");
        update(&mut s, Message::Edited("one two".into()));
        assert_eq!(update(&mut s, Message::QuitSaveAll), []);
        let fx = update(&mut s, write_done(&save));
        assert_eq!((writes(&fx).len(), has_quit(&fx)), (1, false));
        assert!(s.closing_waits_for_save());
        assert!(has_quit(&update(&mut s, write_done(&fx))));

        // "Discard all" is about what was typed since the last save. That one is still
        // done, and nothing more is asked.
        load(&mut s, "/t/a.txt", "old");
        let save = type_and_save(&mut s, "new");
        type_and_save(&mut s, "newer");
        let id = s.active_doc().id;
        update(&mut s, Message::TabCloseSave(id));
        update(&mut s, Message::Edited("newest".into()));
        load_with_meta(&mut s, "/t/b.txt", "b", meta(1, 1));
        update(&mut s, Message::Edited("given up".into()));
        let (id, meta) = (s.active_doc().id, Ok(meta(9, 9)));
        update(&mut s, disk_changed(id, meta));
        assert_eq!(discard_all(&mut s), []);
        assert!(s.closing_waits_for_save());
        let fx = update(&mut s, write_done(&save));
        assert_eq!(writes(&fx), [("/t/a.txt", "newer")]);
        assert!(!has_quit(&fx));
        // Quitting once more starts over.
        let asks = update(&mut s, Message::QuitRequested);
        assert_eq!(confirm_quit(&s, &asks), Some(2));
        assert_eq!(discard_all(&mut s), []);
        let fx = update(&mut s, write_done(&fx));
        assert!(has_quit(&fx) && asked(&fx).is_empty() && confirm_close(&fx).is_none());
    }

    #[test]
    fn save_all_waits_for_a_save_that_the_user_adds() {
        let mut s = State::default();
        load(&mut s, "/t/b.txt", "b");
        load(&mut s, "/t/a.txt", "a");
        update(&mut s, Message::Edited("one".into()));
        let of_a = update(&mut s, Message::QuitSaveAll);
        update(&mut s, Message::TabSelected(0));
        let of_b = type_and_save(&mut s, "two");
        let fx = update(&mut s, write_done(&of_a));
        assert_eq!(fx, [], "it does not ask about \"two\"");
        assert!(has_quit(&update(&mut s, write_done(&of_b))));
    }

    #[test]
    fn what_is_typed_after_discard_all_is_asked_about() {
        // The window stays open until the file is written, and nothing says why (#452).
        let mut s = State::default();
        load(&mut s, "/t/b.txt", "b");
        update(&mut s, Message::Edited("given up".into()));
        load(&mut s, "/t/a.txt", "old");
        let save = type_and_save(&mut s, "new");
        update(&mut s, Message::QuitRequested);
        assert_eq!(discard_all(&mut s), []);
        update(&mut s, Message::Edited("new sentence".into()));
        let fx = update(&mut s, write_done(&save));
        assert!(!has_quit(&fx));
        assert_eq!(confirm_quit(&s, &fx), Some(2), "it asks about both again");
        // "Save all" saves both, with a question about the file that has changed.
        let mut other = s.clone();
        let id = other.docs[0].id;
        update(&mut other, disk_changed(id, GONE));
        let mut both_changed = other.clone();
        let fx = update(&mut other, Message::QuitSaveAll);
        assert_eq!(asked(&update(&mut other, write_done(&fx))), [id]);
        // If both have changed, the first question is about the one given up before.
        let second = both_changed.docs[1].id;
        let gone = disk_changed(second, GONE);
        update(&mut both_changed, gone);
        let fx = update(&mut both_changed, Message::QuitSaveAll);
        assert_eq!(asked(&fx), [id]);
        // The next answer counts for the sentence too.
        assert!(has_quit(&discard_all(&mut s)));

        // Another encoding is a change as well.
        let save = update(&mut s, Message::SaveRequested);
        discard_all(&mut s);
        update(&mut s, Message::SetEncoding("Windows-1252".into()));
        let fx = update(&mut s, write_done(&save));
        assert_eq!((has_quit(&fx), confirm_quit(&s, &fx)), (false, Some(2)));
    }

    #[test]
    fn whoever_goes_on_saving_after_discard_all_is_asked_again() {
        // The app closed with the first save that ended, although a file picker or a
        // question about another tab was open. Its text was gone.
        let mut s = State::default();
        load_with_meta(&mut s, "/t/b.txt", "b", meta(1, 1));
        update(&mut s, Message::Edited("precious".into()));
        let b = s.active_doc().id;
        load(&mut s, "/t/a.txt", "old");
        let save = type_and_save(&mut s, "new");
        update(&mut s, Message::TabSelected(0));
        for (message, is_changed) in [
            (Message::SaveAsRequested { id: b }, false),
            (Message::SaveRequested, true),
            (Message::TabClosed(s.docs[0].id), false),
        ] {
            let mut s = s.clone();
            discard_all(&mut s);
            if is_changed {
                let meta = Ok(meta(2, 2));
                update(&mut s, disk_changed(b, meta));
            }
            let fx = update(&mut s, message);
            assert_eq!((fx.len(), writes(&fx).len()), (1, 0), "a question: {fx:?}");
            let fx = update(&mut s, write_done(&save));
            assert_eq!((has_quit(&fx), confirm_quit(&s, &fx)), (false, Some(1)));
        }
    }

    #[test]
    fn answering_an_older_question_takes_discard_all_back_too() {
        // The question about overwriting, or the file picker, was open before.
        let mut s = State::default();
        load(&mut s, "/t/c.txt", "c");
        update(&mut s, Message::Edited("precious".into()));
        load(&mut s, "/t/b.txt", "b");
        let id = s.active_doc().id;
        update(&mut s, Message::Edited("saved after all".into()));
        load(&mut s, "/t/a.txt", "old");
        let save = type_and_save(&mut s, "new");
        discard_all(&mut s);
        let path = PathBuf::from("/t/new.txt");
        let asked = PathBuf::from("/t/asked.txt");
        for answer in [
            Message::OverwriteConfirmed {
                id,
                path: asked,
                look: Some(GONE_LOOK),
            },
            Message::SavePathChosen { id, path },
        ] {
            let mut s = s.clone();
            let second = update(&mut s, answer);
            assert!(!has_quit(&update(&mut s, write_done(&save))));
            let fx = update(&mut s, write_done(&second));
            assert_eq!((has_quit(&fx), confirm_quit(&s, &fx)), (false, Some(1)));
        }
    }

    #[test]
    fn picking_a_file_with_unreadable_bytes_takes_discard_all_back_too() {
        // The choice in the file picker does not save yet, but asks first (#214).
        let mut s = State::default();
        load_lossy(&mut s, "/t/d.txt");
        update(&mut s, Message::Edited("precious".into()));
        let id = s.active_doc().id;
        load(&mut s, "/t/a.txt", "old");
        let save = type_and_save(&mut s, "new");
        discard_all(&mut s);
        let path = PathBuf::from("/t/d.txt");
        let fx = update(&mut s, Message::SavePathChosen { id, path });
        assert_eq!(asked(&fx), [id]);
        let fx = update(&mut s, write_done(&save));
        assert_eq!((has_quit(&fx), confirm_quit(&s, &fx)), (false, Some(1)));
    }

    #[test]
    fn only_save_all_asks_about_overwriting_before_the_app_quits() {
        // What is typed while the app waits for a save brings the same question back
        // (ADR-0171), also if that file has changed on disk.
        let mut s = State::default();
        load_with_meta(&mut s, "/t/b.txt", "b", meta(1, 1));
        let id = s.active_doc().id;
        let meta = Ok(meta(2, 2));
        load(&mut s, "/t/a.txt", "a");
        let save = update(&mut s, Message::SaveRequested);
        update(&mut s, disk_changed(id, meta));
        update(&mut s, Message::TabSelected(0));
        update(&mut s, Message::QuitSaveAll); // the next answer takes its place
        let discard_all = Message::QuitDiscardAll { counted: vec![] };
        for message in [Message::QuitRequested, discard_all] {
            let mut s = s.clone();
            assert_eq!(update(&mut s, message), []);
            update(&mut s, Message::Edited("typed".into()));
            let fx = update(&mut s, write_done(&save));
            assert_eq!((asked(&fx), confirm_quit(&s, &fx)), (vec![], Some(1)));
        }
    }

    #[test]
    fn save_all_asks_one_question_at_a_time_when_pairs_of_tabs_have_one_file() {
        let mut s = State::default();
        let mut second_of = |path| {
            load_with_meta(&mut s, path, "one", meta(1, 3));
            load_with_meta(&mut s, "/t/other.txt", "two", meta(2, 3));
            let id = s.active_doc().id;
            saved(&mut s, id, path);
            id
        };
        let [b, d] = [second_of("/t/a.txt"), second_of("/t/c.txt")];
        for index in 0..4 {
            update(&mut s, Message::TabSelected(index));
            update(&mut s, Message::Edited(format!("text {index}")));
            // Each tab knows its file as it is now.
            let (id, meta) = (
                s.active_doc().id,
                s.active_doc().disk.ok_or(Err(ErrorKind::NotFound)),
            );
            update(&mut s, disk_changed(id, meta));
        }
        let fx = update(&mut s, Message::QuitSaveAll);
        assert_eq!(
            writes(&fx),
            [("/t/a.txt", "text 0"), ("/t/c.txt", "text 2")]
        );
        assert!(asked(&fx).is_empty());
        let done = write_done_as(&fx, meta(5, 5));
        assert!(asked(&update(&mut s, done)).is_empty());
        let fx = update(&mut s, write_done_as(&fx[1..], meta(6, 6)));
        assert_eq!(asked(&fx), [b]);
        let fx = overwrite(&mut s, b, None);
        assert_eq!(asked(&update(&mut s, write_done(&fx))), [d]);
    }

    #[test]
    fn closing_with_save_during_a_save_asks_nothing_more() {
        for typed in [true, false] {
            let mut s = State::default();
            load(&mut s, "/t/a.txt", "");
            let id = s.active_doc().id;
            let mut save = type_and_save(&mut s, "one");
            if typed {
                update(&mut s, Message::Edited("one two".into()));
            }
            assert_eq!(update(&mut s, Message::TabCloseSave(id)), []);
            if typed {
                let fx = update(&mut s, write_done(&save));
                assert_eq!(confirm_close(&fx), None);
                assert_eq!(s.active_doc().id, id, "the new text is being written");
                save = fx;
            }
            let fx = update(&mut s, write_done(&save));
            assert_eq!((confirm_close(&fx), writes(&fx)), (None, vec![]));
            assert_ne!(s.active_doc().id, id, "the tab has closed");
        }
    }

    #[test]
    fn a_save_that_fails_keeps_the_app_open_even_if_nothing_is_unsaved() {
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "old");
        let id = s.active_doc().id;
        let save = update(&mut s, Message::SaveRequested);
        update(&mut s, Message::QuitRequested);
        assert_eq!(close_tab(&mut s, 0), []);
        assert_eq!(s.active_doc().id, id, "the tab waits too");
        assert!(!has_quit(&update(&mut s, write_failed(&save))));
        // A later save closes neither the tab nor the app.
        let save = update(&mut s, Message::SaveRequested);
        assert!(!has_quit(&update(&mut s, write_done(&save))));
        assert_eq!(s.active_doc().id, id);

        // The tab of the save is closed already, so only the error can tell. A second save
        // that has waited is still done.
        let save = type_and_save(&mut s, "new");
        type_and_save(&mut s, "newer");
        update(&mut s, Message::TabCloseDiscard(id));
        update(&mut s, Message::QuitRequested);
        let save = update(&mut s, write_failed(&save));
        assert_eq!(writes(&save), [("/t/a.txt", "newer")]);
        assert!(!has_quit(&update(&mut s, write_failed(&save))));
        load(&mut s, "/t/b.txt", "b");
        let save = update(&mut s, Message::SaveRequested);
        assert!(!has_quit(&update(&mut s, write_done(&save))));
    }

    #[test]
    fn after_discard_all_was_called_off_by_a_failed_save_the_app_asks_as_before() {
        // Regression (#353): the app closed by itself with a much later save, and dropped
        // what was unsaved then.
        for closes in [true, false] {
            let mut s = State::default();
            load_with_meta(&mut s, "/t/a.txt", "a", meta(1, 1));
            let id = s.active_doc().id;
            load(&mut s, "/t/other.txt", "other");
            let other = s.active_doc().id;
            update(&mut s, Message::TabSelected(0));
            let first = type_and_save(&mut s, "first");
            update(&mut s, Message::TabCloseSave(id));
            discard_all(&mut s);
            type_and_save(&mut s, "first and more");
            let half = Ok(meta(9, 1));
            update(&mut s, disk_changed(id, half));
            let second = update(&mut s, write_failed(&first));
            update(&mut s, write_failed(&second));
            // The user cancels the question about this save, and goes on working.
            assert_eq!(asked(&update(&mut s, Message::SaveRequested)), [id]);
            abandon(&mut s, id);
            update(&mut s, Message::TabSelected(1));
            update(&mut s, Message::Edited("other text".into()));
            assert_eq!(saved(&mut s, other, "/t/other.txt"), []);
            assert_eq!(s.docs.len(), 2);
            // The old answer does not count for a new question.
            let later = if closes {
                Message::TabClosed(id)
            } else {
                Message::QuitRequested
            };
            let fx = update(&mut s, later);
            assert!(confirm_close(&fx).is_some() || confirm_quit(&s, &fx) == Some(1));
        }
    }

    #[test]
    fn a_save_that_has_waited_and_fails_calls_save_all_off() {
        // Regression (#353): the app closed or asked out of nowhere with a later save.
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "a");
        let a = s.active_doc().id;
        load(&mut s, "/t/b.txt", "b");
        let b = s.active_doc().id;
        let first = type_and_save(&mut s, "one");
        type_and_save(&mut s, "one two");
        update(&mut s, Message::TabSelected(0));
        update(&mut s, Message::Edited("a text".into()));
        let of_a = update(&mut s, Message::QuitSaveAll);
        assert_eq!(writes(&of_a), [("/t/a.txt", "a text")]);
        update(&mut s, write_done(&of_a));
        let half = Ok(meta(9, 1));
        update(&mut s, disk_changed(b, half));
        let second = update(&mut s, write_failed(&first));
        assert_eq!((writes(&second).len(), asked(&second)), (1, vec![]));
        update(&mut s, write_failed(&second));
        assert_eq!(saved(&mut s, a, "/t/a.txt"), []);
    }

    /// What is outside of the core in the random test below: the user, the files, the drives
    /// and the watch, with what the user wants and what the files must hold in the end.
    #[derive(Default)]
    struct World {
        files: HashMap<PathBuf, String>,
        /// The files that another program has changed since the watch looked at them.
        unreported: HashSet<PathBuf>,
        /// What the user knows to be in the file of a tab ([`World::learn`]). `None` if the file
        /// is gone. After the dialog of "Save As", which asks about any file, there is no entry.
        known: HashMap<(TabId, PathBuf), Vec<Option<String>>>,
        /// The saves that "Save As" has asked for, by tab, path and revision. They do not look.
        by_dialog: HashSet<(TabId, PathBuf, u64)>,
        /// The files that hold or have held something that no save has put there.
        strange: HashSet<PathBuf>,
        running: Vec<Running>,
        /// The questions about overwriting, each with its file and what was in it when the
        /// question came up. The window shows the first one, and the others wait (ADR-0275).
        overwrite: Vec<(TabId, PathBuf, Option<String>)>,
        /// The open file pickers.
        picking: Vec<TabId>,
        /// The file that a tab was sent to last.
        place: HashMap<TabId, PathBuf>,
        /// What was saved to a file last, and in which tab. Another program has no tab.
        newest: HashMap<PathBuf, (Option<TabId>, String)>,
        /// The tabs that should close and whether the app should quit. `false` means that
        /// something has happened that can call it off.
        closing: HashMap<TabId, bool>,
        quitting: Option<bool>,
        /// Whether that is for "Save all".
        save_all: bool,
        /// The texts that "Discard all" was about. Whoever saves after that, or is asked about
        /// closing a tab or quitting, has taken the answer back.
        given_up: HashMap<TabId, String>,
        has_quit: bool,
        /// The texts that the user has saved, each with its tab. Nothing else may be written
        /// (ADR-0249).
        texts: HashSet<(TabId, String)>,
        /// Those of them that are not in that tab any more, because it was loaded again.
        replaced: HashSet<(TabId, String)>,
        /// The newest [`Document::revision`] of each tab that a save has put into a file.
        saved: HashMap<TabId, u64>,
    }

    /// A write that has not ended.
    #[derive(Clone)]
    struct Running {
        id: TabId,
        path: PathBuf,
        text: String,
        expected: Option<Expected>,
        /// What was in the file, once the write has looked at it and has emptied it.
        old: Option<Option<String>>,
    }

    /// What a file with `text` looks like on the disk. Another text has another time.
    fn file_with(text: &str) -> DiskMeta {
        let mut hash = std::hash::DefaultHasher::new();
        std::hash::Hash::hash(text, &mut hash);
        meta(std::hash::Hasher::finish(&hash) >> 32, text.len() as u64)
    }

    /// The same for one that can be gone.
    fn file_or_gone(text: Option<&String>) -> Result<DiskMeta, Look> {
        text.map(|text| file_with(text)).ok_or(GONE_LOOK)
    }

    /// Whether document `id` is open.
    fn is_in(s: &State, id: TabId) -> bool {
        s.docs.iter().any(|d| d.id == id)
    }

    impl World {
        /// Send `message` and carry out its effects as the shell does. No text may be lost
        /// on the way.
        fn send(&mut self, s: &mut State, message: Message) -> Result<(), TestCaseError> {
            // The tab that the user saves with this.
            let saves = match &message {
                Message::SaveRequested => Some(s.active_doc().id),
                Message::TabCloseSave(id) => Some(*id),
                Message::OverwriteConfirmed { id, path, .. } => {
                    // Without a file there is nothing to overwrite: its "Save As" has failed.
                    let doc = s.docs.iter().find(|d| d.id == *id);
                    let file = doc.and_then(|doc| file_of(s, doc));
                    file.map(|_| {
                        self.place.insert(*id, path.clone());
                        *id
                    })
                }
                Message::SavePathChosen { id, path } => {
                    self.known.remove(&(*id, path.clone()));
                    self.place.insert(*id, path.clone());
                    Some(*id)
                }
                _ => None,
            };
            let is_held_back = matches!(message, Message::SaveHeldBack { .. });
            let by_itself = matches!(message, Message::FileSaved { .. });
            // The save that "Save As" asks for with this, unless the newest one of the file or
            // of the tab is that one already.
            let chosen = match &message {
                Message::SavePathChosen { id, path } => {
                    let doc = s.docs.iter().find(|d| d.id == *id);
                    let newest =
                        (s.saves.iter()).rfind(|save| save.path == *path || save.id == Some(*id));
                    doc.map(|d| (*id, path.clone(), d.revision))
                        .filter(|(id, path, revision)| {
                            !newest.is_some_and(|save| {
                                (save.id, &save.path, save.revision) == (Some(*id), path, *revision)
                            })
                        })
                }
                _ => None,
            };
            for doc in &s.docs {
                if saves == Some(doc.id) || matches!(message, Message::QuitSaveAll) {
                    let text = (doc.id, doc.content().to_string());
                    self.replaced.remove(&text);
                    self.texts.insert(text);
                }
            }
            let saves_all = matches!(message, Message::QuitSaveAll);
            if let Message::QuitSaveAll | Message::QuitRequested | Message::QuitDiscardAll { .. } =
                message
            {
                self.save_all = saves_all;
            }
            // An answer can still come after its tab is closed, for example from the file picker.
            if saves.is_some_and(|id| is_in(s, id))
                || matches!(
                    message,
                    Message::SaveAsRequested { .. } | Message::OverwriteConfirmed { .. }
                )
            {
                self.given_up.clear();
            }
            let discards = matches!(message, Message::TabCloseDiscard(_));
            let (before, files) = (s.docs.clone(), self.files.clone());
            let written = match &message {
                Message::FileSaved { id, .. } => Some(*id),
                _ => None,
            };
            let effects = update(s, message);
            self.by_dialog.extend(chosen);
            // A later save of the same text, after that one has ended, looks again.
            self.by_dialog.retain(|(_, path, revision)| {
                (s.saves.iter()).any(|save| (&save.path, save.revision) == (path, *revision))
            });
            // The shell drops the question if the core does not wait for it any more.
            if let Some(id) = written
                && !s.docs.iter().any(|d| d.id == id && d.asks_to_overwrite())
            {
                self.overwrite.retain(|asked| asked.0 != id);
            }
            let asks = effects
                .iter()
                .any(|e| matches!(e, Effect::ConfirmOverwrite { .. }));
            // The question about a file goes away with its tab (#313).
            self.overwrite.retain(|asked| is_in(s, asked.0));
            for doc in &before {
                let Some(path) = self.place.get(&doc.id).cloned() else {
                    continue;
                };
                let newest = s.saves.iter().rfind(|save| save.path == path);
                let is_saved = match saves {
                    Some(id) => {
                        let id = Some(id);
                        id == Some(doc.id) && asked(&effects).is_empty()
                    }
                    None => saves_all && newest.is_some_and(|save| save.id == Some(doc.id)),
                };
                if is_saved {
                    let version = (Some(doc.id), doc.content().to_string());
                    self.newest.insert(path, version);
                }
            }
            for effect in effects {
                match effect {
                    Effect::WriteFile {
                        id,
                        path,
                        content,
                        expected,
                        ..
                    } => {
                        let text = Arc::unwrap_or_clone(content);
                        let is_saved = self.texts.contains(&(id, text.clone()));
                        prop_assert!(is_saved, "nobody has saved {:?}", text);
                        let twice = self.running.iter().any(|write| write.path == path);
                        prop_assert!(!twice, "two writes of {:?} at once", path);
                        self.running.push(Running {
                            id,
                            path,
                            text,
                            expected,
                            old: None,
                        });
                    }
                    Effect::PickSavePath { id } => self.picking.push(id),
                    Effect::ConfirmClose { id } => {
                        self.given_up.clear();
                        prop_assert!(self.closing.remove(&id).is_some(), "nobody has closed it");
                    }
                    Effect::ConfirmQuit => {
                        self.given_up.clear();
                        prop_assert!(self.quitting.take().is_some(), "nobody has quit");
                    }
                    Effect::ConfirmOverwrite { id, path, .. } => {
                        let is_users = saves.is_some() || is_held_back;
                        prop_assert!(is_users || self.save_all, "nobody has saved it");
                        let there = self.files.get(&path).cloned();
                        // One about another file makes way for this one.
                        self.overwrite
                            .retain(|asked| asked.0 != id || asked.1 == path);
                        // One that is there already is about the file as it was then.
                        let old = self.overwrite.iter().position(|asked| asked.0 == id);
                        if !by_itself {
                            let old = old.map(|old| self.overwrite.remove(old));
                            self.overwrite.insert(0, old.unwrap_or((id, path, there)));
                        } else if old.is_none() {
                            self.overwrite.push((id, path, there));
                        }
                    }
                    Effect::Quit => {
                        prop_assert!(self.quitting.is_some(), "nobody has quit");
                        prop_assert!(self.running.is_empty(), "a write is cut off");
                        prop_assert!(!asks, "the app does not wait for the answer");
                        for doc in &s.docs {
                            let given_up = self.given_up.get(&doc.id).map(String::as_str);
                            let is_lost = doc.dirty() && given_up != Some(doc.content());
                            prop_assert!(!is_lost, "a text is lost");
                        }
                        self.has_quit = true;
                    }
                    _ => {}
                }
            }
            for doc in before {
                if is_in(s, doc.id) {
                    continue;
                }
                prop_assert!(
                    self.closing.remove(&doc.id).is_some(),
                    "nobody has closed it"
                );
                // Where a tab has no dot, its file can have changed since. The user was told.
                let told = !doc.dirty() && doc.disk_status != DiskStatus::InSync;
                let place = self.place.get(&doc.id);
                let text = place.and_then(|path| files.get(path));
                let in_file = doc.content() == text.map_or("", String::as_str);
                let other_tab = place.and_then(|path| self.newest.get(path));
                let replaced = !doc.dirty() && other_tab.is_some_and(|(id, _)| *id != Some(doc.id));
                prop_assert!(discards || told || in_file || replaced, "a text is lost");
                let waits = doc.asks_to_overwrite() && !by_itself;
                prop_assert!(discards || !waits, "closed before the answer");
            }
            // Whatever waits can still go on: its save is on its way, or the user is asked.
            for id in s.pending_quit.iter().flatten().chain(&s.pending_close) {
                let is_asked = self.overwrite.iter().any(|asked| asked.0 == *id);
                let is_asked = is_asked || self.picking.contains(id);
                let goes_on = is_in(s, *id) && (is_asked || s.is_being_saved(*id));
                prop_assert!(goes_on, "{} waits for nothing", id);
            }
            let is_done = s.pending_quit == Some(vec![]) && s.saves.is_empty();
            prop_assert!(!is_done, "quitting waits for nothing");
            for doc in &s.docs {
                let is_asked = self.overwrite.iter().any(|asked| asked.0 == doc.id);
                let waits = is_asked || self.picking.contains(&doc.id);
                prop_assert!(waits || !doc.asks_to_overwrite(), "a mark stays behind");
                let is_covered = doc.dirty() || s.is_being_saved(doc.id);
                prop_assert!(
                    !is_asked || is_covered,
                    "asked about a tab that is not unsaved"
                );
                let Some(path) = &doc.path else { continue };
                let unreported = self.unreported.contains(path);
                if doc.dirty() || doc.disk_status != DiskStatus::InSync || unreported {
                    continue;
                }
                // While a file is being written, the tab needs a dot only if the file gets
                // another text than its own.
                let write = self.running.iter().find(|write| write.path == *path);
                let text = match write {
                    Some(own) if own.id == doc.id => &own.text,
                    Some(_) => continue, // it is told when that is done
                    None => &self.files[path],
                };
                prop_assert_eq!(doc.content(), text, "a tab without a dot");
            }
            Ok(())
        }

        /// Something has happened that can call off closing and quitting.
        fn may_stay_open(&mut self, id: TabId) {
            self.closing.entry(id).and_modify(|sure| *sure = false);
            self.quitting = self.quitting.map(|_| false);
        }

        /// The question about overwriting is cancelled, or the file picker is closed.
        fn abandon(&mut self, s: &mut State, id: TabId) -> Result<(), TestCaseError> {
            self.may_stay_open(id);
            if self.save_all && s.is_unsaved(id) {
                // "Save all" cannot save everything any more, so nothing more comes of it.
                (self.quitting, self.save_all) = (None, false);
            }
            let asks_still = self.overwrite.iter().any(|asked| asked.0 == id);
            self.send(s, Message::SaveAbandoned { id, asks_still })
        }

        /// The user picks `path` for document `id`.
        fn pick(&mut self, s: &mut State, id: TabId, path: &str) -> Result<(), TestCaseError> {
            let path = PathBuf::from(path);
            self.picking.retain(|&picking| picking != id);
            self.send(s, Message::SavePathChosen { id, path })
        }

        /// The user opens the file at `path`. It takes the place of an empty tab that is alone.
        fn open(&mut self, s: &mut State, path: PathBuf) -> Result<(), TestCaseError> {
            // Neither the app nor the tab with the file closes any more (#409, #516).
            self.quitting = None;
            if let Some(index) = s.tab_of(&path) {
                self.closing.remove(&s.docs[index].id);
            }
            self.send(s, Message::OpenPathChosen(path.clone()))?;
            // While it is being written, the app would read a part of it.
            let is_written = |write: &Running| write.path == path && write.old.is_some();
            let is_written = self.running.iter().any(is_written);
            let content = self.files.get(&path).cloned();
            let Some(content) = content.filter(|_| !is_written) else {
                return Ok(());
            };
            if s.tab_of(&path).is_none() {
                self.place.insert(s.next_id, path.clone());
                let known = vec![Some(content.clone())];
                self.known.insert((s.next_id, path.clone()), known);
                if let [doc] = &s.docs[..]
                    && doc.is_pristine_blank()
                    && !s.is_being_saved(doc.id)
                {
                    self.closing.insert(doc.id, true);
                }
            }
            let disk = Some(file_with(&content));
            let loaded = file_loaded(path, content, disk);
            self.send(s, loaded)
        }

        /// The user knows from now on that the file of tab `id` has the text `there`. A save
        /// that is on its way may still write over what was known before.
        fn learn(&mut self, s: &State, id: TabId, path: &Path, there: Option<String>) {
            let key = (id, path.to_path_buf());
            if s.saves.iter().all(|save| save.path != path) {
                self.known.insert(key, vec![there]);
            } else if let Some(known) = self.known.get_mut(&key) {
                known.push(there);
            }
        }

        /// The user agrees to overwrite the file at `path`, which had the text `there` when
        /// the question about tab `id` came up.
        fn overwrite(
            &mut self,
            s: &mut State,
            (id, path, there): (TabId, PathBuf, Option<String>),
        ) -> Result<(), TestCaseError> {
            let look = file_or_gone(there.as_ref()).map_or_else(|look| look, |file| file.look());
            let known = self.known.entry((id, path.clone()));
            known.and_modify(|known| known.push(there));
            let look = Some(look);
            self.send(s, Message::OverwriteConfirmed { id, path, look })
        }

        /// The watch looks at the file at `path` and tells every tab that has it.
        fn look(&mut self, s: &mut State, path: &Path) {
            self.unreported.remove(path);
            let meta = file_or_gone(self.files.get(path));
            let same_file = s.docs.iter().filter(|d| d.path.as_deref() == Some(path));
            for id in same_file.map(|d| d.id).collect::<Vec<_>>() {
                update(s, disk_changed(id, meta));
            }
        }

        /// One of the running writes looks at its file (ADR-0271). It empties the file, or
        /// reports that this is not the expected one. Then this returns `false`.
        fn begin(&mut self, s: &mut State, index: usize) -> Result<bool, TestCaseError> {
            let write = self.running[index].clone();
            if write.old.is_some() {
                return Ok(true);
            }
            let (id, path) = (write.id, write.path);
            let there = self.files.get(&path).cloned();
            let found = file_or_gone(there.as_ref());
            let look = found.map_or_else(|look| look, |file| file.look());
            let is_expected = write.expected.is_none_or(|expected| {
                look == expected.look || found.is_ok_and(|file| Some(file.hash) == expected.hash)
            });
            let known = self.known.get(&(id, path.clone()));
            let is_known = known.map(|known| known.contains(&there));
            // "Save As" writes over whatever is there, also if the tab has come to know the file
            // from a save before it.
            let oldest = s.saves.iter().find(|save| save.path == path);
            let revision = oldest.expect("the save of this write").revision;
            let by_dialog = self.by_dialog.contains(&(id, path.clone(), revision));
            prop_assert!(
                by_dialog || is_known != Some(false) || !is_expected,
                "nobody was asked"
            );
            let is_strange = self.strange.contains(&path);
            prop_assert!(is_expected || is_strange, "asked because of its own save");
            if is_expected {
                self.files.insert(path, String::new());
                self.running[index].old = Some(there);
                return Ok(true);
            }
            self.running.remove(index);
            self.newest.insert(path.clone(), (None, String::new()));
            let has_file = |d: &Document| d.id == id && d.path.as_ref() == Some(&path);
            let is_its_save = |save: &Save| save.id == Some(id) && save.path == path;
            let goes_elsewhere = |save: &Save| save.id == Some(id) && save.path != path;
            let held_back = s.saves.iter().find(|save| save.path == path);
            let revision = held_back.map(|save| save.revision);
            let was_loaded = |d: &Document| Some(d.loaded) > revision;
            if !s.docs.iter().any(has_file)
                || s.docs.iter().any(|d| d.id == id && was_loaded(d))
                || !s.saves.iter().any(is_its_save)
                || s.saves.iter().any(goes_elsewhere)
            {
                // The tab has another file, is on its way to one, or was loaded again: nobody
                // is asked.
                self.may_stay_open(id);
            }
            let content = write.text;
            let (save, text) = (held_back.cloned(), content.clone());
            let held_back = Message::SaveHeldBack {
                id,
                path,
                found,
                content: content.into(),
            };
            self.send(s, held_back)?;
            self.stays(s, id, save, &text)?;
            Ok(false)
        }

        /// One of the running writes ends. If it fails, it leaves the file as it was, or
        /// cut off after `rest` bytes.
        fn end(
            &mut self,
            s: &mut State,
            index: usize,
            fails: Option<Option<usize>>,
        ) -> Result<(), TestCaseError> {
            if !self.begin(s, index)? {
                return Ok(());
            }
            let write = self.running[index].clone();
            let (id, path, content) = (write.id, write.path, write.text);
            let Some(rest) = fails else {
                self.running.remove(index);
                self.files.insert(path.clone(), content.clone());
                // What has waited may write over that, and so may an answer that comes later.
                let there = Some(content.clone());
                for (_, asked_path, asked_about) in &mut self.overwrite {
                    if *asked_path == path {
                        asked_about.clone_from(&there);
                    }
                }
                // All that have waited but those of "Save As" look, so what they may write over
                // is known, also where the tab knew nothing (#608).
                for save in s.saves.iter().filter(|save| save.path == path) {
                    if let Some(Effect::WriteFile { id, .. }) = save.waiting {
                        let key = (id, path.clone(), save.revision);
                        if !self.by_dialog.contains(&key) {
                            self.known.entry((id, path.clone())).or_default();
                        }
                        self.learn(s, id, &path, there.clone());
                    }
                }
                let done = s.saves.iter().find(|save| save.path == path);
                let revision = done.expect("the save of this write").revision;
                let newest = self.saved.entry(id).or_default();
                *newest = revision.max(*newest);
                let (disk, file) = (Some(file_with(&content)), path.clone());
                let done = file_saved(id, path, content, disk);
                self.send(s, done)?;
                let has_file = |d: &Document| d.id == id && d.path.as_ref() == Some(&file);
                if s.docs.iter().any(has_file) {
                    self.learn(s, id, &file, there);
                }
                return Ok(());
            };
            let left = match rest {
                Some(rest) => content[..rest].to_string(),
                None => write.old.flatten().unwrap_or_default(),
            };
            self.files.insert(path.clone(), left);
            self.strange.insert(path.clone());
            // The other tabs with the file learn it from the watch.
            if s.docs
                .iter()
                .any(|d| d.id != id && d.path.as_ref() == Some(&path))
            {
                self.look(s, &path);
            }
            self.running.remove(index);
            // A newer save of the tab can have the same text and still go on.
            let is_next = |save: &Save| save.id == Some(id) && save.waiting.is_some();
            let goes_on = s
                .saves
                .iter()
                .any(|save| save.path == path && is_next(save));
            if !goes_on && self.newest.get(&path) == Some(&(Some(id), content.clone())) {
                self.newest.remove(&path);
            }
            let save = s.saves.iter().find(|save| save.path == path).cloned();
            let text = content.clone();
            self.may_stay_open(id);
            let content = content.into();
            let failed = Message::SaveFailed {
                id,
                path,
                content,
                partly: None,
            };
            self.send(s, failed)?;
            self.stays(s, id, save, &text)
        }

        /// The `save` of `text` from tab `id` was not done, so the tab stays where it was,
        /// unless a newer save goes on. If no newer one has worked either, the text must still be
        /// in some tab.
        fn stays(
            &mut self,
            s: &State,
            id: TabId,
            save: Option<Save>,
            text: &str,
        ) -> Result<(), TestCaseError> {
            let save = save.expect("the save of this write");
            let path = &save.path;
            let is_replaced = self.replaced.contains(&(id, text.to_string()));
            let has_it = |d: &Document| {
                d.id == id && !is_replaced || d.path.is_none() && d.dirty() && d.content() == text
            };
            let is_saved = self.saved.get(&id) >= Some(&save.revision);
            let is_newer = |other: &Save| other.id == Some(id) && other.revision >= save.revision;
            let has_it = is_saved || s.docs.iter().any(has_it) || s.saves.iter().any(is_newer);
            prop_assert!(has_it || text.is_empty(), "a saved text is lost");
            if self.place.get(&id) == Some(path)
                && s.saving_to(id) != Some(path)
                && let Some(doc) = s.docs.iter().find(|d| d.id == id)
            {
                match file_of(s, doc).cloned() {
                    Some(path) => self.place.insert(id, path),
                    None => self.place.remove(&id),
                };
            }
            Ok(())
        }

        /// The user goes on until nothing is left to answer, and every write works.
        fn finish(&mut self, s: &mut State) -> Result<(), TestCaseError> {
            while !self.has_quit {
                if !self.overwrite.is_empty() {
                    let asked = self.overwrite.remove(0);
                    self.overwrite(s, asked)?;
                } else if let Some(id) = self.picking.pop() {
                    self.pick(s, id, &format!("/t/{id}.txt"))?;
                } else if !self.running.is_empty() {
                    self.end(s, 0, None)?;
                } else {
                    break;
                }
            }
            Ok(())
        }
    }

    /// What the user, the drives and other programs do, one after the other, for [`play`]. In
    /// half of the cases the app waits for a file picker and two questions from the start:
    /// something is typed in each tab, the two files change, and the user quits with
    /// "Save all".
    fn steps() -> impl Strategy<Value = Vec<(u8, usize)>> {
        let quit = [
            (4, 0),
            (0, 0),
            (20, 0),
            (4, 1),
            (0, 0),
            (20, 1),
            (4, 2),
            (0, 0),
            (15, 0),
        ];
        let steps = prop::collection::vec((0u8..35, 0usize..4), 0..60);
        (any::<bool>(), steps).prop_map(move |(quits, steps)| {
            let start = if quits { &quit[..] } else { &[] };
            [start, &steps].concat()
        })
    }

    /// Play these steps with three tabs, and let every write end after that.
    fn play(steps: &[(u8, usize)]) -> Result<(), TestCaseError> {
        let mut s = State::default();
        let mut w = World::default();
        const PATHS: [&str; 4] = ["/t/a.txt", "/t/b.txt", "/t/c.txt", "/t/d.txt"];
        for path in &PATHS[..2] {
            load_with_meta(&mut s, path, path, file_with(path));
            let (id, text, path) = (s.active_doc().id, path.to_string(), PathBuf::from(path));
            w.files.insert(path.clone(), text.clone());
            w.known.insert((id, path.clone()), vec![Some(text)]);
            w.place.insert(id, path);
        }
        update(&mut s, Message::NewTab);
        for (serial, &(kind, tab)) in steps.iter().enumerate() {
            let index = tab.min(s.docs.len() - 1);
            let id = s.docs[index].id;
            let active = s.active_doc();
            let path = PathBuf::from(PATHS[tab]);
            match kind {
                0 | 1 => {
                    let text = format!("{}{serial}", active.content());
                    w.send(&mut s, Message::Edited(text))?;
                }
                2 => w.send(&mut s, Message::Undo)?,
                3 => w.send(&mut s, Message::Redo)?,
                4 => w.send(&mut s, Message::TabSelected(index))?,
                5..=7 => w.send(&mut s, Message::SaveRequested)?,
                8 | 9 => w.pick(&mut s, id, PATHS[tab])?,
                27 => w.send(&mut s, Message::SaveAsRequested { id })?,
                10 => {
                    w.closing.insert(id, true);
                    w.send(&mut s, Message::TabCloseSave(id))?;
                }
                11 => {
                    w.closing.insert(id, true);
                    w.send(&mut s, Message::TabClosed(id))?;
                }
                12 => {
                    w.closing.insert(id, true);
                    w.send(&mut s, Message::TabCloseDiscard(id))?;
                }
                // "Reopen as…", or "Reload" where it is offered.
                13 => {
                    if let Some(path) = active.path.clone()
                        && let Some(content) = w.files.get(&path).cloned()
                    {
                        let (id, disk) = (active.id, Some(file_with(&content)));
                        w.learn(&s, id, &path, Some(content.clone()));
                        let saved = w.texts.iter().filter(|(tab, _)| *tab == id);
                        w.replaced.extend(saved.cloned());
                        if w.overwrite.iter().any(|asked| asked.0 == id) {
                            w.overwrite.retain(|asked| asked.0 != id);
                            w.abandon(&mut s, id)?;
                        }
                        let read = file_reloaded(id, content, disk);
                        w.send(&mut s, read)?;
                    }
                }
                14 => {
                    w.quitting = Some(true);
                    w.send(&mut s, Message::QuitRequested)?;
                }
                15 => {
                    w.quitting = Some(true);
                    w.send(&mut s, Message::QuitSaveAll)?;
                }
                16 if tab < 2 => {
                    w.quitting = Some(true);
                    let mut counted = s.unsaved();
                    // The question may not have counted one (#448). That answer does not count.
                    if tab == 0 || counted.pop().is_none() {
                        w.closing.clear();
                        let texts = s.docs.iter().map(|d| (d.id, d.content().to_string()));
                        w.given_up = texts.collect();
                    }
                    w.send(&mut s, Message::QuitDiscardAll { counted })?;
                }
                16 | 17 => {
                    if !w.overwrite.is_empty() {
                        let asked = w.overwrite.remove(0);
                        if kind == 16 {
                            w.abandon(&mut s, asked.0)?;
                        } else {
                            w.overwrite(&mut s, asked)?;
                        }
                    }
                }
                18 | 19 => w.look(&mut s, &path),
                // Another program writes the file or deletes it, and the watch reports that or
                // does not. After a save has looked at its file, nothing can notice it.
                20 | 28 | 29 if !w.running.iter().any(|r| r.path == path && r.old.is_some()) => {
                    match serial % 4 {
                        0 => w.files.remove(&path),
                        _ => w.files.insert(path.clone(), format!("other {serial}")),
                    };
                    w.newest.insert(path.clone(), (None, String::new()));
                    w.strange.insert(path.clone());
                    w.unreported.insert(path.clone());
                    if kind == 20 {
                        w.look(&mut s, &path);
                    }
                }
                30 => {
                    let id = active.id;
                    // "Keep in editor" says that a save may also make the file again.
                    if let DiskStatus::Gone { .. } = active.disk_status
                        && let Some(path) = active.path.clone()
                    {
                        let known = w.known.entry((id, path));
                        known.and_modify(|known| known.push(None));
                    }
                    w.send(&mut s, Message::KeepMine { id })?;
                }
                31 if tab < w.running.len() => {
                    w.begin(&mut s, tab)?;
                }
                21 if tab < w.running.len() => {
                    let rest = serial % w.running[tab].text.len().max(1);
                    let fails = (serial % 3 > 0).then_some(rest);
                    w.end(&mut s, tab, Some(fails))?;
                }
                22..=26 if tab < w.running.len() => w.end(&mut s, tab, None)?,
                // A file picker is closed without a choice.
                32 if tab < w.picking.len() => {
                    let id = w.picking.remove(tab);
                    w.abandon(&mut s, id)?;
                }
                33 if s.docs.len() < 6 => w.send(&mut s, Message::NewTab)?,
                34 if s.docs.len() < 6 => w.open(&mut s, path)?,
                _ => {}
            }
            if w.has_quit {
                return Ok(());
            }
        }
        w.finish(&mut s)?;
        if w.has_quit {
            return Ok(());
        }
        prop_assert_ne!(w.quitting, Some(true), "quitting is forgotten");
        prop_assert!(
            !w.closing.values().any(|sure| *sure),
            "closing is forgotten"
        );
        prop_assert!(s.saves.is_empty() && !s.closing_waits_for_save());
        for (path, (id, text)) in &w.newest {
            let there = w.files.get(path);
            prop_assert!(id.is_none() || there == Some(text), "a save is missing");
        }
        for doc in &s.docs {
            prop_assert_eq!(doc.path.as_ref(), w.place.get(&doc.id));
        }
        // A much later save closes nothing.
        w.quitting = None;
        w.closing.clear();
        update(&mut s, Message::NewTab);
        w.send(&mut s, Message::Edited("later".into()))?;
        let id = s.active_doc().id;
        w.pick(&mut s, id, "/t/later.txt")?;
        w.finish(&mut s)
    }

    proptest! {
        /// Whatever the user does while files are being written, whatever other programs do
        /// then, and in whatever order the writes end or fail: a file is never written twice
        /// at a time, no text is lost without a question, a text that was saved but not written is
        /// still in a tab, a tab without a dot has its text in its file, a tab or the app closes
        /// only if that is still wanted, and the app never quits during a write (#163, #211, #234,
        /// #353). In the end every save is done, nothing waits any more, each file has the text
        /// that was saved to it last, and each tab is where it was sent last.
        #[test]
        fn a_tab_closes_and_the_app_quits_only_while_the_files_hold_the_text(steps in steps()) {
            play(&steps)?;
        }
    }

    #[test]
    fn no_mark_stays_behind_when_the_save_as_fails_while_the_app_asks_about_overwriting() {
        // The shortest order that the random test above has found (#558). A new tab is saved as
        // `c.txt`, and so is a second one. The first is closed with `Save`, and then its save
        // fails.
        let steps = [(33, 0), (8, 2), (11, 0), (8, 2), (11, 0), (10, 0), (21, 0)];
        play(&steps).unwrap();
    }

    #[test]
    fn no_text_is_lost_when_overwrite_takes_back_discard_all_after_the_save_as_has_failed() {
        // The same with Ctrl+S, `Discard all`, `Overwrite`, and then the end of the second save.
        // The random test reaches this about once in 150,000 cases (#558).
        let steps = [
            (33, 0),
            (4, 2),
            (0, 0),
            (8, 2),
            (11, 0),
            (8, 2),
            (4, 1),
            (5, 0),
            (21, 0),
            (16, 0),
            (17, 0),
            (22, 0),
        ];
        play(&steps).unwrap();
    }

    #[test]
    fn no_text_is_lost_in_the_same_random_saves_as_every_time() {
        check_the_same_rows(2000, steps(), |steps| play(&steps));
    }
}
