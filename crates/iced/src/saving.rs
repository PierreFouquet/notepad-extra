//! Saving: the save dialog, what an answer to it does, writing a file and what comes after
//! that.
//!
//! Not here: the arms of `SaveAs` and `SaveTabAs` are short and stay in `dispatch`. The
//! question about overwriting a file is in `questions.rs`, and so are closing and quitting,
//! which wait for a save.

#[cfg(doc)]
use super::{Effect, pick_open};
use super::{Message, Question, Shell, core, look_at_file, on_own_thread};
use iced::Task;
use notepad_core::io::NotSaved;
use notepad_core::{DiskMeta, TabId};
use rfd::AsyncFileDialog;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::Duration;

impl Shell {
    /// Whatever `message` makes the core save or close is the text that the editor shows. The
    /// two are always the same. If they ever were not, the core takes the editor's, because
    /// that is what the user sees (ADR-0299).
    ///
    /// Each message that makes the core save has to be named here, and each one that closes a
    /// tab or the app if it finds nothing to ask about.
    pub(super) fn check_texts_before(&mut self, message: &core::Message) {
        let checked = match message {
            // The app or a tab may have waited only for this, and closes now.
            core::Message::FileSaved { .. }
            | core::Message::SettingsWritten
            | core::Message::TabClosed(_)
            | core::Message::TabCloseDiscard(_)
                if self.core.closing_waits_for_save() =>
            {
                None
            }
            // What is opened takes the place of a new tab that is still empty.
            core::Message::SaveRequested
            | core::Message::FileLoaded { .. }
            | core::Message::LicencesOpened(_) => Some(self.core.active_doc().id),
            core::Message::SavePathChosen { id, .. }
            | core::Message::OverwriteConfirmed { id, .. }
            | core::Message::TabCloseSave(id)
            | core::Message::TabClosed(id) => Some(*id),
            core::Message::QuitSaveAll
            | core::Message::QuitRequested
            | core::Message::QuitDiscardAll { .. } => None, // all of them
            _ => return,
        };
        let differs = |doc: &core::Document| {
            checked.is_none_or(|id| id == doc.id) && !self.buffers.get(doc.id).holds(doc.content())
        };
        let docs = self.core.docs.iter().enumerate();
        let wrong: Vec<usize> = docs.filter(|(_, d)| differs(d)).map(|(i, _)| i).collect();
        if wrong.is_empty() {
            return;
        }
        // The core changes only the text of the active tab.
        let active = self.core.active;
        for index in wrong {
            let _ = self.apply_core(core::Message::TabSelected(index));
            self.take_shown_text();
        }
        let _ = self.apply_core(core::Message::TabSelected(active));
    }

    /// [`Effect::PickSavePath`]: show the save dialog for document `id`, and report what was
    /// picked with [`Message::SavePicked`].
    pub(super) fn pick_save_path(&self, id: TabId) -> Task<Message> {
        let picked = pick_save(self.save_dialog(id));
        Task::perform(picked, move |path| Message::SavePicked { id, path })
    }

    /// The save dialog for document `id`, see [`dialog_for`].
    fn save_dialog(&self, id: TabId) -> impl Future<Output = AsyncFileDialog> + use<> {
        let (folder, name) = match self.core.save_target(id) {
            // Enter must not pick a file that the user may want to keep (ADR-0293).
            Some((file, is_kept)) => (file.parent(), file.file_name().filter(|_| !is_kept)),
            None => (None, None),
        };
        // Without a portal, rfd starts zenity in this folder. If that is not possible, no
        // dialog appears at all. Hence the `.`: in a folder that the user may not open,
        // nothing can be looked at, not even that.
        let can_open = |folder: &Path| folder.join(".").is_dir();
        dialog_for(folder.map(Into::into), name.map(Into::into), can_open)
    }

    /// [`Message::SavePicked`] with a file that was picked.
    pub(super) fn save_picked(&mut self, id: TabId, path: PathBuf) -> Task<Message> {
        // Another tab can have the picked file by another path, for example through a
        // link, and so can the tab itself. Then give the core that one, so that it
        // refuses another tab's file, and asks before bytes that could not be read are
        // lost (#214). The picked path comes first: for a new file, the app then does not
        // wait for an old one, which can be on a drive that no longer answers.
        let path = self.open_file_at(id, &path).unwrap_or(path);
        if self.core.other_tab_with(id, &path).is_some() {
            let asks_still = self.asks_to_overwrite_for(id);
            return self.apply_core(core::Message::SavePathTaken {
                id,
                path,
                asks_still,
            });
        }
        self.apply_core(core::Message::SavePathChosen { id, path })
    }

    /// The path by which a tab has the file at `path`, if that is another path: another tab
    /// than `id`, or the tab `id` if parts of its file could not be read. As for opening a
    /// file, the disk is asked for the real path only of a tab whose file can be that one
    /// (ADR-0221).
    fn open_file_at(&self, id: TabId, path: &Path) -> Option<PathBuf> {
        if self.core.other_tab_with(id, path).is_some() {
            return None;
        }
        let real = path.canonicalize().ok()?;
        let now = core::io::look_of(std::fs::metadata(path));
        let file_of = |d: &core::Document| {
            let (file, _) = self.core.save_target(d.id)?;
            let can_be_it = if d.id == id {
                d.lossy()
            } else {
                // While a tab is being saved elsewhere, it knows nothing about that file.
                d.path.as_deref() != Some(file) || d.nothing_new(now)
            };
            can_be_it.then(|| file.to_path_buf())
        };
        let mut files = self.core.docs.iter().filter_map(file_of);
        files.find(|file| file.canonicalize().is_ok_and(|file| file == real))
    }

    /// The save dialog was cancelled. The core has to know, so that it forgets a
    /// "save before closing". Otherwise a later, unrelated save would close the
    /// tab (#31).
    /// A question about overwriting can have come up meanwhile. The tab stays
    /// unsaved until that is answered too (#575).
    pub(super) fn save_cancelled(&mut self, id: TabId) -> Task<Message> {
        let asks_still = self.asks_to_overwrite_for(id);
        let closed = core::Message::SaveAbandoned { id, asks_still };
        self.apply_core(closed)
    }

    /// Whether the window asks about overwriting a file for tab `id`.
    fn asks_to_overwrite_for(&self, id: TabId) -> bool {
        let asks = |q: &Question| matches!(q, Question::Overwrite(save) if save.id == id);
        self.questions.iter().any(asks)
    }

    /// [`Message::Saved`].
    pub(super) fn save_done(
        &mut self,
        id: TabId,
        path: PathBuf,
        content: Arc<String>,
        encoding: core::FileEncoding,
        result: Result<DiskMeta, NotSaved>,
    ) -> Task<Message> {
        let ended = match result {
            // The write has taken the fingerprint of the bytes it wrote (#51). The
            // tab remembers it, so our own save is never taken for a change by
            // another program (ADR-0044).
            Ok(disk) => {
                self.drop_errors_about(&path);
                // If this is still the file of the tab, it now has its text, so nobody has
                // to be asked any more whether to load it again (#214). The core ends
                // what waited for the save itself.
                if (self.core.save_target(id)).is_some_and(|(file, _)| file == path) {
                    let loads = |q: &Question| matches!(q, Question::Load(load) if load.file.tab == Some(id));
                    self.questions.retain(|q| !loads(q));
                }
                // If another tab asks about this file, the answer covers this save too.
                for question in &mut self.questions {
                    if let Question::Overwrite(other) = question
                        && other.path == path
                    {
                        other.look = Some(disk.look());
                    }
                }
                core::Message::FileSaved {
                    id,
                    path,
                    disk: Some(disk),
                    content,
                    encoding,
                }
            }
            Err(NotSaved::Changed(found)) => core::Message::SaveHeldBack {
                id,
                path,
                found,
                content,
            },
            Err(NotSaved::Failed(e)) => {
                self.show_error(path.clone(), e);
                let partly = None;
                core::Message::SaveFailed {
                    id,
                    path,
                    content,
                    partly,
                }
            }
            Err(NotSaved::Partly { message, what }) => {
                self.show_error(path.clone(), message);
                let partly = Some(what);
                core::Message::SaveFailed {
                    id,
                    path,
                    content,
                    partly,
                }
            }
        };
        let next = self.apply_core(ended);
        // A question about overwriting goes when the core does not wait for it any
        // more (#575).
        let asks = |d: &core::Document| d.id == id && d.asks_to_overwrite();
        if !self.core.docs.iter().any(asks) {
            self.take_overwrite(id);
        }
        // The watch was not listened to during the save, so look at the file now
        // (#334). Closing the app does not wait for that.
        let doc = self.core.docs.iter().find(|d| d.id == id);
        let path = doc.and_then(|doc| doc.path.clone());
        next.chain(look_at_file(path))
    }

    /// [`Effect::WriteFile`]: write the file on a thread of its own, and report how that went
    /// with [`Message::Saved`].
    pub(super) fn write_file(
        id: TabId,
        path: PathBuf,
        content: Arc<String>,
        eol: core::EndOfLine,
        encoding: core::FileEncoding,
        expected: Option<core::Expected>,
    ) -> Task<Message> {
        // Without an answer, the core would wait for ever.
        let error = "Failed to save file: the save could not be started or broke off. \
                     Try again.";
        let failed = Message::Saved {
            id,
            path: path.clone(),
            content: Arc::clone(&content),
            encoding,
            result: Err(NotSaved::Failed(error.into())),
        };
        let write =
            on_own_thread(move || write_document(id, path, content, eol, encoding, expected));
        Task::future(async move { write.await.unwrap_or(failed) })
    }
}

/// In a test it picks nothing, like [`pick_open`], and only notes what the dialog would show.
async fn pick_save(dialog: impl Future<Output = AsyncFileDialog>) -> Option<PathBuf> {
    let dialog = dialog.await;
    #[cfg(test)]
    tests::SHOWN.set(format!("{dialog:?}"));
    if cfg!(test) {
        return None;
    }
    let picked = dialog.save_file().await;
    picked.map(|h| h.path().to_path_buf())
}

/// How long the save dialog waits for the drive of the file. When that no longer answers, the
/// dialog is the way to save the text elsewhere, so it has to come soon.
const FOLDER_LIMIT: Duration = Duration::from_secs(1);

/// The save dialog, starting in this `folder` and with this `name` filled in (#295). The folder
/// is left out if `can_open` says no or takes longer than [`FOLDER_LIMIT`]. What is not valid
/// UTF-8 is left out too: rfd takes no such name, and without a portal it loses the file that is
/// picked in such a folder (ADR-0293).
async fn dialog_for(
    folder: Option<PathBuf>,
    name: Option<OsString>,
    can_open: impl FnOnce(&Path) -> bool + Send + 'static,
) -> AsyncFileDialog {
    let mut dialog = AsyncFileDialog::new();
    if let Some(name) = name.as_deref().and_then(OsStr::to_str) {
        dialog = dialog.set_file_name(name);
    }
    let Some(folder) = folder.filter(|folder| folder.to_str().is_some()) else {
        return dialog;
    };
    let looked_at = folder.clone();
    let opens = on_own_thread(move || {
        let (answer, opens) = mpsc::channel();
        let look = move || answer.send(can_open(&looked_at));
        std::thread::Builder::new().spawn(look).ok()?;
        opens.recv_timeout(FOLDER_LIMIT).ok()
    });
    match opens.await.flatten() {
        Some(true) => dialog.set_directory(folder),
        _ => dialog,
    }
}

/// Write the text of document `id` to `path`, with the line ending `eol` and in `encoding`
/// (#50). Returns the [`Message::Saved`] for it, with the text and the encoding as they
/// came in, and with the fingerprint of the file that was written (#51, #500). The watcher will
/// also report our own write, and with this the app sees that nothing new is there
/// (ADR-0044).
///
/// If the encoding does not have one of the characters, nothing is written, and the file
/// stays as it is (#103, ADR-0036). Nor if the file there is not `expected` (ADR-0271).
fn write_document(
    id: TabId,
    path: PathBuf,
    content: Arc<String>,
    eol: core::EndOfLine,
    encoding: core::FileEncoding,
    expected: Option<core::Expected>,
) -> Message {
    let write = || {
        let bytes = core::encoding::encode_for_save(&eol.join(&content), encoding)?;
        core::io::write_file_bytes(&path, &bytes, expected)
    };
    Message::Saved {
        result: write(),
        id,
        path,
        content,
        encoding,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;
    use crate::{CloseChoice, OverwriteChoice, QuitChoice};
    use std::cell::RefCell;
    use std::collections::{HashMap, HashSet};

    thread_local! {
        /// What rfd says about the last save dialog.
        pub(super) static SHOWN: RefCell<String> = const { RefCell::new(String::new()) };
    }

    /// What it says about the dialog that `Save As` shows for document `id`.
    fn save_as(shell: &mut Shell, id: TabId) -> String {
        update_and_finish(shell, Message::SaveTabAs(id));
        SHOWN.take()
    }

    /// What rfd says about a dialog that has only this folder and this name.
    fn starts_in(folder: Option<&Path>, name: Option<&str>) -> String {
        let mut dialog = AsyncFileDialog::new();
        if let Some(folder) = folder {
            dialog = dialog.set_directory(folder);
        }
        if let Some(name) = name {
            dialog = dialog.set_file_name(name);
        }
        format!("{dialog:?}")
    }

    /// What it says about `dialog`.
    fn shown(dialog: impl Future<Output = AsyncFileDialog>) -> String {
        use iced_test::futures::futures::executor::block_on;
        format!("{:?}", block_on(dialog))
    }

    #[test]
    fn the_save_dialog_starts_at_the_file_of_the_tab_it_is_for() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (mut shell, _) = Shell::new();
        let [first, second] = ["first", "second"].map(|name| {
            let folder = dir.path().join(name);
            std::fs::create_dir(&folder).expect("a folder");
            let name = format!("{name}.txt");
            let path = folder.join(&name);
            let id = open_file(&mut shell, path.to_str().expect("a UTF-8 path"), "text");
            (id, starts_in(Some(&folder), Some(&name)))
        });
        assert_eq!(shell.core.active_doc().id, second.0);
        for (id, expected) in [second, first] {
            assert_eq!(save_as(&mut shell, id), expected);
        }
        // An `Untitled` tab has neither, also while a file is open beside it.
        let _ = shell.update(Message::Core(core::Message::NewTab));
        let untitled = shell.core.active_doc().id;
        assert_eq!(save_as(&mut shell, untitled), starts_in(None, None));
    }

    #[test]
    fn the_save_dialog_does_not_name_a_file_that_the_user_may_want_to_keep() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = |name| dir.path().join(name).to_str().expect("UTF-8").to_owned();
        let only_folder = starts_in(Some(dir.path()), None);
        let (mut shell, _) = Shell::new();
        let changed = open_edited_and_changed(&mut shell, &path("changed.txt"));
        assert_eq!(save_as(&mut shell, changed), only_folder);
        let _ = shell.update(keep(&shell));
        assert_eq!(save_as(&mut shell, changed), only_folder, "Keep mine");
        let unreadable = open_unreadable(&mut shell, &path("unreadable.txt"));
        assert_eq!(save_as(&mut shell, unreadable), only_folder);
        // Once it is saved, there is nothing to ask any more.
        saved(&mut shell, changed, &path("changed.txt"), changed_meta());
        let with_name = starts_in(Some(dir.path()), Some("changed.txt"));
        assert_eq!(save_as(&mut shell, changed), with_name);
    }

    #[test]
    fn the_save_dialog_names_a_file_that_is_gone_but_not_its_folder_if_that_is_gone_too() {
        let dir = tempfile::tempdir().expect("tempdir");
        let folder = dir.path().join("folder");
        std::fs::create_dir(&folder).expect("a folder");
        let path = folder.join("a.txt");
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, path.to_str().expect("a UTF-8 path"), "text");
        let with_folder = starts_in(Some(&folder), Some("a.txt"));
        assert_eq!(save_as(&mut shell, id), with_folder);
        update_and_finish(&mut shell, watched(&path));
        assert!(shell.announces_disk_change(), "the file is gone");
        assert_eq!(save_as(&mut shell, id), with_folder);
        std::fs::remove_dir(&folder).expect("an empty folder");
        assert_eq!(save_as(&mut shell, id), starts_in(None, Some("a.txt")));
    }

    #[cfg(unix)]
    #[test]
    fn the_save_dialog_does_not_start_in_a_folder_that_may_not_be_opened() {
        // zenity starts in the folder, so without the right to do that there is no dialog.
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("a.txt");
        std::fs::write(&path, "text").expect("a file");
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, path.to_str().expect("a UTF-8 path"), "text");
        let allow = |mode| {
            let mode = std::fs::Permissions::from_mode(mode);
            std::fs::set_permissions(dir.path(), mode).expect("chmod");
        };
        allow(0o600);
        let is_root = path.exists();
        let before = save_as(&mut shell, id);
        update_and_finish(&mut shell, watched(&path));
        let after = save_as(&mut shell, id);
        allow(0o700); // or the folder could not be removed
        let folder = is_root.then_some(dir.path());
        assert_eq!(before, starts_in(folder, Some("a.txt")));
        // The file can still be there, and `Save` would ask before it overwrites that.
        assert_eq!(after, starts_in(folder, is_root.then_some("a.txt")));
    }

    #[test]
    fn a_drive_that_does_not_answer_does_not_hold_up_the_save_dialog() {
        // This drive answers after 20 seconds. Whoever waits for that gets the folder too.
        use iced_test::futures::futures::FutureExt;
        let (_answer, late) = std::sync::mpsc::channel::<()>();
        let start = std::time::Instant::now();
        let mut dialog = Box::pin(dialog_for(
            Some("/drive".into()),
            Some("a.txt".into()),
            move |_| {
                let _ = late.recv_timeout(Duration::from_secs(20));
                true
            },
        ));
        // iced polls a task on the window's thread first.
        let polled = (&mut dialog).now_or_never();
        assert!(polled.is_none(), "the window waits for the drive");
        assert_eq!(shown(dialog), starts_in(None, Some("a.txt")));
        // The limit is one second. The rest is for a slow computer.
        assert!(start.elapsed() < Duration::from_secs(10));
    }

    #[cfg(unix)]
    #[test]
    fn a_name_that_is_not_unicode_stays_out_of_the_save_dialog() {
        use std::os::unix::ffi::OsStrExt;
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join(OsStr::from_bytes(b"\xff.txt"));
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read(path, read_as("text")));
        let id = shell.core.active_doc().id;
        assert_eq!(save_as(&mut shell, id), starts_in(Some(dir.path()), None));
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_that_is_not_unicode_stays_out_of_the_save_dialog() {
        // Without a portal, what is picked there would be lost, or saved as `(null)`.
        use std::os::unix::ffi::OsStrExt;
        let folder = OsStr::from_bytes(b"/lat\xefn").into();
        let dialog = dialog_for(Some(folder), Some("a.txt".into()), |_| true);
        assert_eq!(shown(dialog), starts_in(None, Some("a.txt")));
    }

    #[test]
    fn file_saved_clears_dirty_and_relabels() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("code")));
        let id = shell.core.active_doc().id;
        saved(&mut shell, id, "/tmp/new.py", changed_meta());
        assert!(!shell.core.active_doc().dirty());
        assert_eq!(shell.core.active_doc().language(), "Python");
    }

    /// A pipe stands for a file that the save has not closed yet. The text is far longer than a
    /// pipe holds, so the save is still writing when another file takes the name of the pipe.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_save_remembers_the_time_of_what_it_wrote_and_not_of_the_file_now_at_its_path() {
        // Regression (#500): the time was asked for by the path, after the save.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("a.txt");
        let theirs = dir.path().join("theirs");
        let their_time = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1);
        std::fs::File::create(&theirs)
            .and_then(|file| file.set_modified(their_time))
            .expect("their file");
        let made = std::process::Command::new("mkfifo").arg(&path).status();
        assert!(made.expect("run mkfifo").success());
        let reader = std::thread::spawn({
            let path = path.clone();
            move || {
                use std::io::Read;
                let mut pipe = std::fs::File::open(&path).expect("open the pipe");
                pipe.read_exact(&mut [0]).expect("the first byte");
                std::fs::rename(theirs, &path).expect("put their file there");
                std::io::copy(&mut pipe, &mut std::io::sink()).expect("the rest");
            }
        });
        let text = Arc::new("x".repeat(1 << 20));
        let utf8 = core::FileEncoding::from_label("UTF-8").expect("UTF-8");
        let done = write_document(7, path, text, core::EndOfLine::Lf, utf8, None);
        let Message::Saved { result, .. } = done else {
            panic!("expected Saved, got {done:?}");
        };
        let disk = result.expect("saved");
        reader.join().expect("the reader");
        assert!(disk.modified.is_some_and(|time| time != their_time));
        assert_eq!(disk.len, 1 << 20);
    }

    #[test]
    fn a_document_is_written_with_its_line_ending_and_encoding() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("a.txt");
        let latin = core::FileEncoding::from_label("Windows-1252").unwrap();
        let done = write_document(
            7,
            path.clone(),
            Arc::new("é\nb".into()),
            core::EndOfLine::Crlf,
            latin,
            None,
        );
        let Message::Saved {
            id,
            content,
            encoding,
            result,
            ..
        } = done
        else {
            panic!("expected Saved, got {done:?}");
        };
        assert_eq!(std::fs::read(&path).unwrap(), b"\xe9\r\nb");
        let (disk, found) = (result.expect("saved"), fingerprint(&path, b"\xe9\r\nb"));
        assert_eq!((disk.len, disk.hash), (found.len, found.hash));
        // Windows can change the time when the file is closed.
        assert!(cfg!(windows) || disk.modified == found.modified);
        // The document compares itself with this, so it has to be what was given (#163).
        assert_eq!((id, content.as_str(), encoding), (7, "é\nb", latin));
        // A character that the encoding does not have: the file stays as it was.
        let done = write_document(
            7,
            path.clone(),
            Arc::new("你".into()),
            core::EndOfLine::Lf,
            latin,
            None,
        );
        assert!(matches!(done, Message::Saved { result: Err(_), .. }));
        assert_eq!(std::fs::read(&path).unwrap(), b"\xe9\r\nb");
    }

    #[test]
    fn an_edit_during_a_write_keeps_the_dot_and_the_tab() {
        // The user closes the tab with "Save" and types before the file is written.
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, "/tmp/note.txt", "one");
        let _ = shell.update(Message::Edit(paste("two ")));
        let content = shell.core.active_doc().content().to_string();
        let _ = shell.update(close_tab(&shell, 0));
        let _ = shell.update(Message::CloseChoiceMade {
            id,
            choice: CloseChoice::Save,
        });
        let _ = shell.update(Message::Edit(paste("three ")));
        let _ = shell.update(file_saved(
            id,
            PathBuf::from("/tmp/note.txt"),
            content,
            Ok(changed_meta()),
        ));
        assert_eq!(shell.active_editor().text().trim_end(), "two three one");
        assert_eq!(shell.title(), "\u{2022} note.txt — Notepad Extra");
        assert_eq!(shell.asks_to_close(), Some(id));
    }

    #[test]
    fn a_save_that_waits_for_another_is_written_even_if_that_one_fails() {
        let (mut shell, path, _dir) = open_a_real_file();
        let id = shell.core.active_doc().id;
        let _ = shell.update(Message::Edit(paste("two ")));
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        let _ = shell.update(Message::Edit(paste("three ")));
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        // The first write fails, and the second one really runs.
        let failed = file_saved(
            id,
            path.clone(),
            "two hello",
            Err(NotSaved::Failed("disk full".into())),
        );
        update_and_finish(&mut shell, failed);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "two three hello");
        assert!(!shell.core.active_doc().dirty());
        assert_eq!(shell.error(), None);
    }

    #[test]
    fn a_write_that_panics_has_failed() {
        // Without a message, the file could never be saved again and the app never close.
        use iced_test::futures::futures::executor::block_on;
        assert_eq!(
            block_on(on_own_thread(|| panic!("as intended"))),
            None::<()>
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_drive_that_hangs_holds_up_neither_the_window_nor_other_files() {
        // iced polls a task on the window's thread first and then on a few others, which
        // everything in the background shares. A pipe that nobody reads hangs just like
        // such a drive.
        use iced_test::futures::futures::{FutureExt, StreamExt};
        use iced_test::runtime::task::into_stream;
        let dir = tempfile::tempdir().expect("tempdir");
        let pipe = dir.path().join("pipe");
        let made = std::process::Command::new("mkfifo").arg(&pipe).status();
        assert!(made.expect("mkfifo").success());
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, pipe.to_str().unwrap(), "one");
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        let _ = shell.update(Message::Edit(paste("two ")));
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        let first = file_saved(id, pipe.clone(), "one", Ok(changed_meta()));
        // This starts the second write, together with other work.
        let mut work = into_stream(shell.update(first)).expect("a file to write");
        let limit = std::time::Duration::from_secs(10);
        let (done, polled) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for _ in 0..100 {
                let _ = work.next().now_or_never();
            }
            let _ = done.send(());
        });
        let polled = polled.recv_timeout(limit);
        assert!(polled.is_ok(), "the write runs on the thread that polls it");
        // Reading a pipe that nobody writes to would never end.
        let (done, written) = std::sync::mpsc::channel();
        std::thread::spawn(move || done.send(std::fs::read(&pipe)));
        let written = written.recv_timeout(limit).expect("a write");
        assert_eq!(written.unwrap(), b"two one");
    }

    /// Save the active tab, which belongs to the file `path`, and return what is in that
    /// file afterwards.
    fn save(shell: &mut Shell, path: &Path) -> String {
        use iced_test::futures::futures::{StreamExt, executor::block_on};
        let writing = iced_test::runtime::task::into_stream(
            shell.update(Message::Core(core::Message::SaveRequested)),
        );
        block_on(writing.expect("a save has work to do").count());
        std::fs::read_to_string(path).expect("the saved file")
    }

    #[test]
    fn text_pasted_with_windows_line_endings_is_saved_with_the_files_own() {
        // Regression (#215): the `\r` of a pasted `\r\n` stayed in the text. A file with
        // `\r\n` was then saved with `\r\r\n`, and one with `\n` had both endings. A lone
        // `\r` is no line ending of Windows and stays.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("notes.txt");
        let pasted = "x\r\n\r\ny\rz\r\n";
        for (file, saved) in [
            ("one\r\ntwo\r\n", "x\r\n\r\ny\rz\r\none\r\ntwo\r\n"),
            ("one\ntwo\n", "x\n\ny\rz\none\ntwo\n"),
        ] {
            for message in [
                Message::Edit(paste(pasted)), // Ctrl+V
                Message::ContextPaste(Some(pasted.to_string())),
            ] {
                std::fs::write(&path, file).expect("seed the file");
                let (mut shell, _) = Shell::new();
                let _ = shell.update(file_read(path.clone(), read_as(file)));
                let _ = shell.update(message.clone());
                assert_eq!(save(&mut shell, &path), saved, "{message:?} into {file:?}");
            }
        }
    }

    #[test]
    fn save_as_onto_the_same_file_by_another_path_asks_too() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("old.txt");
        let bytes = b"\xEF\xBB\xBFa\xFFb";
        std::fs::write(&path, bytes).expect("seed the file");
        std::fs::create_dir(dir.path().join("sub")).expect("a folder");
        let mut others = vec!["old.txt", "sub/../old.txt"];
        #[cfg(unix)]
        std::os::unix::fs::symlink("old.txt", dir.path().join("link.txt")).expect("a link");
        if cfg!(unix) {
            others.push("link.txt");
        }
        let (mut shell, _) = Shell::new();
        // The picker never gives this path. A start from a terminal, with only the name
        // of the file, has the same effect.
        let own = dir.path().join("sub/../sub/../old.txt");
        let id = open_unreadable(&mut shell, own.to_str().expect("UTF-8"));
        for other in others {
            let picked = Some(dir.path().join(other));
            let task = shell.update(Message::SavePicked { id, path: picked });
            finish(task); // it only looks at the file
            let now = std::fs::read(&path).expect("read the file");
            assert_eq!(now, bytes, "{other}: nothing is written");
            assert_eq!(overwrite_question(&shell), Some(id), "{other}");
            let _ = answer_overwrite(&mut shell, OverwriteChoice::Cancel);
        }
        // Other files are written at once: a new one, and one with the same bytes.
        std::fs::copy(&path, dir.path().join("copy.txt")).expect("a copy");
        for other in ["new.txt", "copy.txt"] {
            let picked = Some(dir.path().join(other));
            let task = shell.update(Message::SavePicked { id, path: picked });
            assert_eq!(task.units(), 1, "{other} is written");
            assert_eq!(overwrite_question(&shell), None, "{other}");
        }
        // Also when the tab's own file is gone and the new one does not exist yet.
        std::fs::remove_file(&path).expect("delete the file");
        let picked = Some(dir.path().join("rescued.txt"));
        let task = shell.update(Message::SavePicked { id, path: picked });
        assert_eq!(task.units(), 1, "the new file is written");
        assert_eq!(overwrite_question(&shell), None);
    }

    #[test]
    fn save_as_compares_only_with_the_file_of_its_own_tab() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir(dir.path().join("sub")).expect("a folder");
        let (mut shell, _) = Shell::new();
        let [a, b] = ["a.txt", "b.txt"].map(|name| {
            let path = dir.path().join(name);
            std::fs::write(&path, b"\xEF\xBB\xBFa\xFFb").expect("seed the file");
            open_unreadable(&mut shell, path.to_str().expect("UTF-8"))
        });
        // Neither of them is active, as when their tab waits to close or the app to quit.
        open_file(&mut shell, "/tmp/active.txt", "another tab");
        for (id, name) in [(a, "a.txt"), (b, "b.txt")] {
            let path = Some(dir.path().join("sub/..").join(name));
            let _ = shell.update(Message::SavePicked { id, path });
            assert_eq!(overwrite_question(&shell), Some(id), "{name}");
            let _ = answer_overwrite(&mut shell, OverwriteChoice::Cancel);
        }
    }

    #[test]
    fn save_as_gives_a_file_that_could_be_read_the_name_that_was_picked() {
        use iced_test::futures::futures::{StreamExt, executor::block_on};
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir(dir.path().join("sub")).expect("a folder");
        let own = dir.path().join("note.txt");
        std::fs::write(&own, "text").expect("seed the file");
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, own.to_str().expect("UTF-8"), "text");
        let picked = dir.path().join("sub/../note.txt");
        let task = shell.update(Message::SavePicked {
            id,
            path: Some(picked.clone()),
        });
        let mut stream = iced_test::runtime::task::into_stream(task).expect("a write");
        let Some(iced_test::runtime::Action::Output(done)) = block_on(stream.next()) else {
            panic!("the write reports back");
        };
        let _ = shell.update(done);
        assert_eq!(shell.core.active_doc().path, Some(picked));
    }

    mod pickers {
        //! New tabs are saved through a file picker that is answered late, in any order with
        //! everything else (#600). The test keeps its own record of what the user has typed and
        //! given up, and of what the user has agreed to overwrite.
        use super::*;
        use proptest::prelude::*;
        use std::collections::BTreeMap;

        /// What the picker can be answered with. `a.txt` is the file of the first tab. `wall` is
        /// a file and no folder, so a save to `wall/c.txt` fails on every system.
        const FILES: [&str; 3] = ["a.txt", "b.txt", "wall/c.txt"];

        /// One thing that the user, the drive or another program does.
        #[derive(Debug, Clone, Copy)]
        enum Step {
            SelectTab(usize),
            Type,
            Undo,
            Save,
            SaveAs,
            NewTab,
            CloseTab,
            Quit,
            /// A button of the question that is shown: yes, no, cancel or "Save As…".
            Answer(usize),
            /// One of the open pickers is answered with a file, or closed.
            Pick(usize, Option<usize>),
            /// The app hears of something that it has done in the background.
            Hear(usize),
            OtherProgramWrites(usize),
            WatchReports(usize),
        }

        /// Each piece that the user types is a character of its own, so that it stays whole
        /// wherever the caret is.
        const FIRST_PIECE: u32 = 0x4E00;

        /// The pieces of typing in `text`.
        fn pieces(text: &str) -> impl Iterator<Item = char> + '_ {
            text.chars().filter(|c| u32::from(*c) >= FIRST_PIECE)
        }

        struct World {
            shell: Shell,
            dir: tempfile::TempDir,
            /// What the app has done, but has not heard of yet.
            results: Vec<Message>,
            /// The tabs for which a file picker is open.
            pickers: Vec<TabId>,
            has_quit: bool,
            /// Every piece that was typed, and those that were in a file at some time.
            typed: HashSet<char>,
            written: HashSet<char>,
            /// The pieces that the user has given up: with Undo, with "Don’t Save", or with
            /// "Discard all", which only counts if nothing is saved after it.
            undone: HashSet<char>,
            discarded: HashSet<char>,
            discarded_all: HashSet<char>,
            /// What was in the files of another program when the question about overwriting a
            /// file for a tab came up. One about another file of the tab may take its place
            /// (#609).
            asked_about: HashMap<(TabId, PathBuf), Vec<String>>,
            /// What another program wrote and the user has agreed to overwrite with "Overwrite".
            agreed: HashSet<String>,
            /// Who may write over a file once, whatever is in it: the tab that has picked it,
            /// because the system's picker asks about that.
            picks: HashSet<(TabId, PathBuf)>,
            /// The tabs that got "Overwrite" for a file, after which they may write over what
            /// other tabs have saved there, once.
            overwrites: HashSet<(TabId, PathBuf)>,
        }

        impl World {
            fn new() -> Self {
                let (shell, _, dir) = open_a_real_file();
                std::fs::write(dir.path().join("wall"), "").expect("a file");
                World {
                    shell,
                    dir,
                    results: vec![],
                    pickers: vec![],
                    has_quit: false,
                    typed: HashSet::new(),
                    written: HashSet::new(),
                    undone: HashSet::new(),
                    discarded: HashSet::new(),
                    discarded_all: HashSet::new(),
                    asked_about: HashMap::new(),
                    agreed: HashSet::new(),
                    picks: HashSet::new(),
                    overwrites: HashSet::new(),
                }
            }

            fn files(&self) -> BTreeMap<PathBuf, String> {
                let entries = std::fs::read_dir(self.dir.path()).expect("the folder");
                let paths = entries.map(|entry| entry.expect("a file").path());
                let read = |path: PathBuf| {
                    let text = std::fs::read_to_string(&path).expect("a text");
                    (path, text)
                };
                paths.map(read).collect()
            }

            fn pieces_of(&self, id: TabId) -> Vec<char> {
                let doc = self.shell.core.docs.iter().find(|doc| doc.id == id);
                doc.into_iter()
                    .flat_map(|doc| pieces(doc.content()))
                    .collect()
            }

            fn asked_to_overwrite(&self) -> impl Iterator<Item = (TabId, PathBuf)> + '_ {
                self.shell
                    .questions
                    .iter()
                    .filter_map(|question| match question {
                        Question::Overwrite(save) => Some((save.id, save.path.clone())),
                        _ => None,
                    })
            }

            /// Write down what the user says with `message`.
            fn record(&mut self, message: &Message) {
                match message {
                    Message::CloseChoiceMade { id, choice } => match choice {
                        CloseChoice::Discard => self.discarded.extend(self.pieces_of(*id)),
                        CloseChoice::Save => self.discarded_all.clear(),
                        CloseChoice::Cancel => {}
                    },
                    Message::QuitChoiceMade(QuitChoice::DiscardAll { counted }) => {
                        let given_up = counted.iter().flat_map(|id| self.pieces_of(*id));
                        self.discarded_all = given_up.collect();
                    }
                    Message::QuitChoiceMade(QuitChoice::SaveAll)
                    | Message::Core(core::Message::QuitRequested)
                    | Message::Core(core::Message::SaveRequested)
                    | Message::SaveAs => self.discarded_all.clear(),
                    Message::OverwriteChoiceMade { id, path, choice } => match choice {
                        OverwriteChoice::Overwrite => {
                            let asked = |question: &Question| match question {
                                Question::Overwrite(save) if save.id == *id => {
                                    Some((*id, save.path.clone()))
                                }
                                _ => None,
                            };
                            self.overwrites
                                .extend(self.shell.questions.iter().find_map(asked));
                            self.discarded_all.clear();
                            let question = (*id, path.clone());
                            let texts = self.asked_about.get(&question).into_iter().flatten();
                            self.agreed.extend(texts.cloned());
                        }
                        OverwriteChoice::SaveAs => self.discarded_all.clear(),
                        OverwriteChoice::Cancel => {}
                    },
                    Message::SavePicked {
                        id,
                        path: Some(path),
                    } if is_open(&self.shell, *id) => {
                        self.discarded_all.clear();
                        self.picks.insert((*id, path.clone()));
                    }
                    // A text that was saved must not be lost with a tab that is closed during
                    // the save (ADR-0274).
                    Message::Saved {
                        id,
                        content,
                        result: Err(_),
                        ..
                    } if !is_open(&self.shell, *id) => {
                        for piece in pieces(content) {
                            self.discarded.remove(&piece);
                        }
                    }
                    _ => {}
                }
            }

            fn send(&mut self, message: Message) -> Result<(), TestCaseError> {
                let sent: String = format!("{message:?}").chars().take(120).collect();
                let too_late = matches!(&message, Message::SavePicked { id, .. }
                    if !is_open(&self.shell, *id));
                let tabs = |shell: &Shell| {
                    let docs = shell.core.docs.iter();
                    Vec::from_iter(docs.map(|doc| (doc.id, doc.content().to_string())))
                };
                let before = (tabs(&self.shell), self.results.len(), self.files());
                self.record(&message);
                let (messages, closes) = outcome(self.shell.update(message));
                self.has_quit |= closes;
                for message in messages {
                    match message {
                        // No picker opens in a test (see `pick_save`), so it is open from
                        // now on, and answered by a step.
                        Message::PickerAnswered { answer, .. } => match *answer {
                            Message::SavePicked { id, .. } => self.pickers.push(id),
                            other => panic!("another picker than for saving: {other:?}"),
                        },
                        message => self.results.push(message),
                    }
                }
                let files = self.files();
                if too_late {
                    let after = (tabs(&self.shell), self.results.len(), files.clone());
                    prop_assert_eq!(&after, &before, "a tab that is closed: {}", sent);
                }
                // What has been written takes nothing out of a file, unless somebody has said so.
                for result in &self.results[before.1..] {
                    let Message::Saved {
                        id,
                        path,
                        result: Ok(_),
                        ..
                    } = result
                    else {
                        continue;
                    };
                    let is_picked = self.picks.remove(&(*id, path.clone()));
                    let is_overwrite = self.overwrites.remove(&(*id, path.clone()));
                    let Some(old) = before.2.get(path) else {
                        continue;
                    };
                    let new = &files[path];
                    let is_gone = |p: &char| !new.contains(*p) && !self.undone.contains(p);
                    let gone = Vec::from_iter(pieces(old).filter(is_gone));
                    let is_agreed = is_picked || gone.is_empty() || is_overwrite;
                    prop_assert!(is_agreed, "{gone:?} is overwritten after {sent}");
                    let is_other = old.starts_with("other ") && old != new;
                    let is_agreed = is_picked || self.agreed.contains(old);
                    prop_assert!(is_agreed || !is_other, "{old:?} is gone after {sent}");
                }
                for text in files.values() {
                    self.written.extend(pieces(text));
                }
                let asked = Vec::from_iter(self.asked_to_overwrite());
                self.asked_about
                    .retain(|question, _| asked.contains(question));
                let others = files.values().filter(|text| text.starts_with("other "));
                for question in &asked {
                    let texts = || others.clone().cloned().collect();
                    self.asked_about
                        .entry(question.clone())
                        .or_insert_with(texts);
                }
                // A tab that waits for an answer has its question or its picker, or else it
                // counts as unsaved for good.
                for doc in &self.shell.core.docs {
                    let is_asked = asked.iter().any(|(id, _)| *id == doc.id);
                    let waits = is_asked || self.pickers.contains(&doc.id);
                    prop_assert!(waits || !doc.asks_to_overwrite(), "stuck after {sent}");
                }
                if self.has_quit {
                    let is_saving = |m: &Message| matches!(m, Message::Saved { .. });
                    let is_cut_off = self.results.iter().any(is_saving);
                    prop_assert!(!is_cut_off, "the app quits during a save, last: {sent}");
                    let kept = [
                        &self.written,
                        &self.undone,
                        &self.discarded,
                        &self.discarded_all,
                    ];
                    let is_lost = |piece: &&char| !kept.iter().any(|set| set.contains(*piece));
                    let lost = Vec::from_iter(self.typed.iter().filter(is_lost));
                    prop_assert!(lost.is_empty(), "{lost:?} is lost, last: {sent}");
                }
                Ok(())
            }

            fn step(&mut self, n: usize, step: Step) -> Result<(), TestCaseError> {
                let core = &self.shell.core;
                let active = core.active_doc().id;
                let message = match step {
                    Step::SelectTab(tab) => Message::TabSelected(tab),
                    Step::Type => {
                        let n = u32::try_from(n).expect("a few steps");
                        let piece = char::from_u32(FIRST_PIECE + n).expect("a character");
                        self.typed.insert(piece);
                        Message::Edit(paste(&piece.to_string()))
                    }
                    Step::Undo => {
                        let before = self.pieces_of(active);
                        self.send(Message::Core(core::Message::Undo))?;
                        let after = self.pieces_of(active);
                        let gone = before.into_iter().filter(|piece| !after.contains(piece));
                        self.undone.extend(gone);
                        return Ok(());
                    }
                    Step::Save => Message::Core(core::Message::SaveRequested),
                    Step::SaveAs => Message::SaveAs,
                    Step::NewTab if core.docs.len() < 4 => Message::Core(core::Message::NewTab),
                    Step::CloseTab => Message::Core(core::Message::TabClosed(active)),
                    Step::Quit => Message::Core(core::Message::QuitRequested),
                    Step::Answer(button) => match self.shell.questions.front() {
                        Some(Question::Overwrite(save)) if button == 3 => {
                            let (id, path) = (save.id, save.path.clone());
                            let choice = OverwriteChoice::SaveAs;
                            Message::OverwriteChoiceMade { id, path, choice }
                        }
                        Some(_) => {
                            let by = match button {
                                0 | 3 => Answer::Yes,
                                1 => Answer::No,
                                _ => Answer::Cancel,
                            };
                            answer(&self.shell, by)
                        }
                        None => return Ok(()),
                    },
                    Step::Pick(which, file) if !self.pickers.is_empty() => {
                        let id = self.pickers.remove(which % self.pickers.len());
                        let path = file.map(|file| self.dir.path().join(FILES[file]));
                        Message::SavePicked { id, path }
                    }
                    Step::Hear(which) if !self.results.is_empty() => {
                        let index = which % self.results.len();
                        take_result(&mut self.results, index)
                    }
                    Step::OtherProgramWrites(file) => {
                        let path = self.dir.path().join(FILES[file]);
                        // A time of its own, however coarse the clock of the drive is.
                        let time = std::time::Duration::from_secs(n as u64);
                        write_with_time(&path, &format!("other {n}"), std::time::UNIX_EPOCH + time);
                        return Ok(());
                    }
                    // The app hears of the report in its turn, like all that the watch has seen.
                    Step::WatchReports(file) => {
                        let report = watched(&self.dir.path().join(FILES[file]));
                        self.results.push(report);
                        return Ok(());
                    }
                    _ => return Ok(()),
                };
                self.send(message)
            }

            /// The user says yes to everything, picks a new file in each picker and closes the
            /// app. That has to work.
            fn finish(&mut self) -> Result<(), TestCaseError> {
                for n in 0..200 {
                    // "Overwrite" about a file that the app has not looked at yet asks again
                    // (#538), so the user waits for what is on its way.
                    let waits = matches!(self.shell.questions.front(),
                        Some(Question::Overwrite(save)) if save.look.is_none())
                        && !self.results.is_empty();
                    let next = if self.has_quit {
                        return Ok(());
                    } else if !waits && !self.shell.questions.is_empty() {
                        answer(&self.shell, Answer::Yes)
                    } else if let Some(id) = self.pickers.pop() {
                        let path = Some(self.dir.path().join(format!("{n}.txt")));
                        Message::SavePicked { id, path }
                    } else if !self.results.is_empty() {
                        self.results.remove(0)
                    } else {
                        Message::Core(core::Message::QuitRequested)
                    };
                    self.send(next)?;
                }
                Err(TestCaseError::fail("the app does not close"))
            }
        }

        fn any_step() -> impl Strategy<Value = Step> {
            let file = 0..FILES.len();
            prop_oneof![
                2 => (0..4usize).prop_map(Step::SelectTab),
                3 => Just(Step::Type),
                1 => Just(Step::Undo),
                3 => Just(Step::Save),
                2 => Just(Step::SaveAs),
                1 => Just(Step::NewTab),
                3 => Just(Step::CloseTab),
                1 => Just(Step::Quit),
                6 => (0..4usize).prop_map(Step::Answer),
                5 => (0..3usize, proptest::option::weighted(0.8, file.clone()))
                    .prop_map(|(which, file)| Step::Pick(which, file)),
                6 => (0..8usize).prop_map(Step::Hear),
                2 => (0..2usize).prop_map(Step::OtherProgramWrites),
                1 => (0..2usize).prop_map(Step::WatchReports),
            ]
        }

        /// Random steps, often after a start that random ones alone would seldom find.
        fn steps() -> impl Strategy<Value = Vec<Step>> {
            use Step::*;
            let new_file = |file| [NewTab, Type, SaveAs, Pick(0, Some(file))];
            // A new tab is being saved, a second one waits to save there after it, and the
            // first one is saved again, so the app asks about overwriting.
            let two_saves = |file| {
                let both = [new_file(file), new_file(file)].concat();
                [both, vec![SelectTab(1), Save]].concat()
            };
            let elsewhere = vec![Type, SaveAs, Pick(0, Some(2))];
            // Another program changes the file of a tab, and the app asks. It hears of the save
            // and of the look at the file that follows it first. Then the file changes again.
            let heard = [Hear(0), Hear(0), OtherProgramWrites(1)];
            let asked = [Type, Save, Hear(0)];
            let changed = [&new_file(1)[..], &heard, &asked, &heard].concat();
            // The user quits, gives everything up and types on before the app has closed.
            let quits = [&new_file(1)[..], &[Type, Quit, Answer(1), Type]].concat();
            let start = prop_oneof![
                Just(vec![]),
                // The first save fails while the app asks.
                Just([two_saves(2), vec![Hear(0)]].concat()),
                Just(two_saves(1)),
                // The same, but the first tab has a file, and keeps it when its save fails.
                Just([elsewhere, new_file(2).to_vec(), vec![SelectTab(0), Save]].concat()),
                Just(changed),
                Just(quits),
            ];
            let steps = proptest::collection::vec(any_step(), 0..40);
            (start, steps).prop_map(|(start, steps)| [start, steps].concat())
        }

        proptest! {
            /// However new tabs are saved, closed and asked about: no text of the user is lost
            /// unless the user says so, no text of another program is overwritten without an
            /// answer, and in the end the app can be closed.
            #[test]
            fn no_text_is_lost_with_new_tabs_and_late_file_pickers(steps in steps()) {
                let mut world = World::new();
                for (n, step) in steps.into_iter().enumerate() {
                    world.step(n, step)?;
                    if world.has_quit {
                        return Ok(());
                    }
                }
                world.finish()?;
            }
        }
    }

    #[test]
    fn a_closed_file_picker_leaves_the_question_that_came_up_meanwhile() {
        // Regression (#575): the tab has the loaded text, so only the question keeps it
        // open.
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, "/tmp/note.txt", "hello");
        checked(&mut shell, id, Some(changed_meta()));
        let _ = shell.update(Message::SaveTabAs(id));
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        let _ = shell.update(Message::SavePicked { id, path: None });
        assert_eq!(overwrite_question(&shell), Some(id));
        assert!(shell.core.is_unsaved(id));
        let _ = answer_overwrite(&mut shell, OverwriteChoice::Cancel);
        assert!(!shell.core.is_unsaved(id));
    }

    #[test]
    fn a_save_as_that_fails_takes_back_the_question_that_it_came_after() {
        let (mut shell, path, _dir) = open_a_real_file();
        let id = shell.core.active_doc().id;
        let _ = shell.update(Message::Edit(paste("mine, ")));
        std::fs::write(&path, "their text").expect("change the file");
        let _ = shell.update(Message::SaveTabAs(id));
        update_and_finish(&mut shell, Message::Core(core::Message::SaveRequested));
        assert_eq!(overwrite_question(&shell), Some(id));
        // A file cannot be a folder.
        let picked = Some(path.join("b.txt"));
        update_and_finish(&mut shell, Message::SavePicked { id, path: picked });
        assert!(shell.error().is_some(), "that save has failed");
        // Nothing waits for that answer any more (#611). The next "Save" asks again.
        assert_eq!(overwrite_question(&shell), None);
        update_and_finish(&mut shell, Message::Core(core::Message::SaveRequested));
        assert_eq!(overwrite_question(&shell), Some(id));
        assert_eq!(text_in(&path).as_deref(), Some("their text"));
    }

    #[test]
    fn a_save_that_is_held_back_takes_back_the_question_that_nobody_waits_for() {
        // Regression (#611): the question about overwriting stayed on a saved tab.
        let (mut shell, _) = Shell::new();
        let other = open_file(&mut shell, "/tmp/b.txt", "b");
        let id = open_file(&mut shell, "/tmp/a.txt", "a");
        let _ = shell.update(Message::Core(core::Message::NewTab));
        let new = shell.core.active_doc().id;
        checked(&mut shell, id, None);
        let _ = shell.update(Message::Core(core::Message::TabSelected(1)));
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        assert_eq!(shell.asks_to_overwrite(), Some(id));
        // No write is done, as on a slow drive.
        for (id, path) in [(other, "/tmp/c.txt"), (new, "/tmp/d.txt")] {
            let path = Some(PathBuf::from(path));
            let _ = shell.update(Message::SavePicked { id, path });
        }
        let _ = shell.update(Message::Core(core::Message::QuitRequested));
        let _ = shell.update(Message::QuitChoiceMade(QuitChoice::SaveAll));
        let _ = shell.update(Message::Core(core::Message::KeepMine { id }));
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        let _ = shell.update(Message::Edit(paste("x")));
        let theirs = fingerprint(Path::new("/tmp/a.txt"), b"theirs");
        let held_back = Err(NotSaved::Changed(Ok(theirs)));
        let _ = shell.update(file_saved(id, "/tmp/a.txt", "a", held_back));
        let _ = shell.update(Message::Core(core::Message::Undo));
        assert_eq!(shell.asks_to_overwrite(), None);
    }

    #[test]
    fn save_as_onto_a_file_of_another_tab_goes_to_that_tab() {
        // Regression (#422), by its own path and through a link.
        for linked in [false, cfg!(unix)] {
            let (mut shell, path, dir) = open_a_real_file();
            let first = shell.core.active_doc().id;
            let picked = if linked {
                let link = dir.path().join("link.txt");
                #[cfg(unix)]
                std::os::unix::fs::symlink(&path, &link).expect("a link");
                link
            } else {
                path.clone()
            };
            let _ = shell.update(Message::Core(core::Message::NewTab));
            let _ = shell.update(Message::Edit(paste("mine")));
            let id = shell.core.active_doc().id;
            let picked = Some(picked);
            update_and_finish(&mut shell, Message::SavePicked { id, path: picked });
            assert_eq!(text_in(&path).as_deref(), Some("hello"), "linked: {linked}");
            assert_eq!(shell.core.active_doc().id, first);
            let error = shell.error().expect("an error");
            assert!(error.contains("is already open in another tab"), "{error}");
        }
    }

    #[test]
    fn a_save_writes_what_the_editor_shows() {
        // Only a mistake of ours can make the two texts differ, so the test does it past the
        // shell. Every save but `Save` can be of a tab in the background.
        type Click = fn(&Shell, TabId) -> Message;
        let saves: [(&str, Click); 5] = [
            ("Save", |_, _| Message::Core(core::Message::SaveRequested)),
            ("Save As", |shell, id| {
                let path = Some(path_of(shell, id));
                Message::SavePicked { id, path }
            }),
            ("Overwrite", |shell, id| {
                overwrite_click(shell, id, OverwriteChoice::Overwrite)
            }),
            ("Save before closing", |_, id| {
                let choice = CloseChoice::Save;
                Message::CloseChoiceMade { id, choice }
            }),
            ("Save all", |_, _| {
                Message::QuitChoiceMade(QuitChoice::SaveAll)
            }),
        ];
        for (name, click) in saves {
            let (mut shell, path, _dir) = open_a_real_file();
            let id = shell.core.active_doc().id;
            let _ = shell.update(Message::Edit(paste("mine, ")));
            if name == "Overwrite" {
                std::fs::write(&path, "their text").expect("change the file");
                update_and_finish(&mut shell, Message::Core(core::Message::SaveRequested));
                assert_eq!(overwrite_question(&shell), Some(id));
            }
            if name != "Save" {
                let _ = shell.update(Message::Core(core::Message::NewTab));
            }
            let active = shell.core.active_doc().id;
            shell.buffers.get_mut(id).perform(paste("shown, "));
            let message = click(&shell, id);
            update_and_finish(&mut shell, message);
            assert_eq!(
                text_in(&path).as_deref(),
                Some("mine, shown, hello"),
                "{name}"
            );
            assert_eq!(shell.core.active_doc().id, active, "{name}");
        }
    }

    #[test]
    fn closing_asks_about_what_only_the_editor_shows() {
        // As above, only a mistake of ours can make the two texts differ.
        let (mut shell, _path, _dir) = open_a_real_file();
        let id = shell.core.active_doc().id;
        let _ = shell.update(Message::Core(core::Message::NewTab));
        shell.buffers.get_mut(id).perform(paste("shown, "));
        let _ = shell.update(Message::Core(core::Message::TabClosed(id)));
        assert_eq!(shell.asks_to_close(), Some(id));

        let (mut shell, _path, _dir) = open_a_real_file();
        let id = shell.core.active_doc().id;
        let _ = shell.update(Message::Core(core::Message::NewTab));
        shell.buffers.get_mut(id).perform(paste("shown, "));
        let quit = Message::Core(core::Message::QuitRequested);
        assert!(!update_and_finish(&mut shell, quit), "the app has ended");
        assert_eq!(shell.asks_to_quit(), Some(vec![id]));
    }

    #[test]
    fn opening_a_file_keeps_a_new_tab_in_which_only_the_editor_shows_text() {
        let (mut shell, _) = Shell::new();
        let new = shell.core.active_doc().id;
        shell.buffers.get_mut(new).perform(paste("shown"));
        let _ = shell.update(file_read("/tmp/a.txt", read_as("file")));
        let texts = shell.core.docs.iter().map(|doc| doc.content());
        assert_eq!(texts.collect::<Vec<_>>(), ["shown", "file"]);
    }

    #[test]
    fn a_save_before_closing_asks_about_text_that_came_during_it() {
        // Typed text goes through the shell. Only a mistake of ours can put text into the
        // editor alone.
        for (quits, only_shown) in [(false, false), (false, true), (true, true)] {
            let (mut shell, _path, _dir) = open_a_real_file();
            let id = shell.core.active_doc().id;
            let _ = shell.update(Message::Edit(paste("mine, ")));
            let close = if quits {
                core::Message::QuitRequested
            } else {
                core::Message::TabClosed(id)
            };
            let _ = shell.update(Message::Core(close));
            let (saved, _) = outcome(shell.update(answer(&shell, Answer::Yes)));
            if only_shown {
                shell.buffers.get_mut(id).perform(paste("shown, "));
            } else {
                let _ = shell.update(Message::Edit(paste("typed, ")));
            }
            for message in saved {
                assert!(!update_and_finish(&mut shell, message), "the app has ended");
            }
            let asks = if quits {
                shell.asks_to_quit() == Some(vec![id])
            } else {
                shell.asks_to_close() == Some(id)
            };
            assert!(asks, "quits: {quits}, only shown: {only_shown}");
        }
    }

    #[test]
    fn opening_the_licences_keeps_a_new_tab_in_which_only_the_editor_shows_text() {
        let (mut shell, _) = Shell::new();
        let new = shell.core.active_doc().id;
        shell.buffers.get_mut(new).perform(paste("shown"));
        let _ = shell.update(Message::Core(core::Message::LicencesOpened("MIT".into())));
        assert_eq!(shell.core.docs[0].content(), "shown");
    }

    #[test]
    fn closing_the_tab_that_quitting_waits_for_asks_about_what_only_the_editor_shows() {
        let (mut shell, _path, _dir) = open_a_real_file();
        let first = shell.core.active_doc().id;
        let _ = shell.update(Message::Core(core::Message::NewTab));
        let second = shell.core.active_doc().id;
        let _ = shell.update(Message::Edit(paste("note")));
        let _ = shell.update(Message::Core(core::Message::QuitRequested));
        let _ = shell.update(answer(&shell, Answer::Yes)); // asks where to save it
        let _ = shell.update(Message::Core(core::Message::Undo));
        shell.buffers.get_mut(first).perform(paste("shown, "));
        let close = Message::Core(core::Message::TabClosed(second));
        assert!(!update_and_finish(&mut shell, close), "the app has ended");
        assert_eq!(shell.asks_to_quit(), Some(vec![first]));
    }

    #[test]
    fn discard_all_asks_about_a_tab_that_only_the_editor_shows_as_changed() {
        let (mut shell, _path, _dir) = open_a_real_file();
        let first = shell.core.active_doc().id;
        let _ = shell.update(Message::Core(core::Message::NewTab));
        let second = shell.core.active_doc().id;
        let _ = shell.update(Message::Edit(paste("note")));
        let _ = shell.update(Message::Core(core::Message::QuitRequested));
        shell.buffers.get_mut(first).perform(paste("shown, "));
        let discard = answer(&shell, Answer::No);
        assert!(!update_and_finish(&mut shell, discard), "the app has ended");
        assert_eq!(shell.asks_to_quit(), Some(vec![first, second]));
    }

    #[test]
    fn giving_up_the_tab_that_quitting_waits_for_asks_about_what_only_the_editor_shows() {
        let (mut shell, _path, _dir) = open_a_real_file();
        let first = shell.core.active_doc().id;
        let _ = shell.update(Message::Core(core::Message::NewTab));
        let second = shell.core.active_doc().id;
        let _ = shell.update(Message::Edit(paste("note")));
        let _ = shell.update(Message::Core(core::Message::QuitRequested));
        let _ = shell.update(answer(&shell, Answer::Yes)); // asks where to save it
        shell.buffers.get_mut(first).perform(paste("shown, "));
        let give_up = Message::Core(core::Message::TabCloseDiscard(second));
        assert!(!update_and_finish(&mut shell, give_up), "the app has ended");
        assert_eq!(shell.asks_to_quit(), Some(vec![first]));
    }

    #[test]
    fn the_text_of_a_closed_tab_comes_back_if_its_save_breaks_off() {
        let (mut shell, path, _dir) = open_a_real_file();
        let id = shell.core.active_doc().id;
        let _ = shell.update(Message::Edit(paste("mine, ")));
        let save = shell.update(Message::Core(core::Message::SaveRequested));
        let _ = shell.update(Message::Core(core::Message::TabClosed(id)));
        let choice = CloseChoice::Discard;
        let _ = shell.update(Message::CloseChoiceMade { id, choice });
        assert!(!is_open(&shell, id));

        NO_THREAD.set(true);
        let (ended, _) = outcome(save);
        NO_THREAD.set(false);
        for message in ended {
            update_and_finish(&mut shell, message);
        }
        assert_eq!(text_in(&path).as_deref(), Some("hello"));
        let back = shell.core.docs.last().expect("a tab");
        assert_eq!((back.content(), back.dirty()), ("mine, hello", true));
        assert!(shell.error().is_some());
    }

    #[test]
    fn a_closed_file_picker_calls_off_closing_and_quitting_although_the_question_stays() {
        // Regression (#575): the tab closed, and the app quit, although the picker had
        // been closed without a choice.
        for quits in [false, true] {
            let (mut shell, _) = Shell::new();
            let id = open_edited_and_changed(&mut shell, "/tmp/note.txt");
            if quits {
                let _ = shell.update(Message::QuitChoiceMade(QuitChoice::SaveAll));
            } else {
                let choice = CloseChoice::Save;
                let _ = shell.update(Message::CloseChoiceMade { id, choice });
            }
            let _ = answer_overwrite(&mut shell, OverwriteChoice::SaveAs);
            let _ = shell.update(Message::Core(core::Message::SaveRequested));
            let _ = shell.update(Message::SavePicked { id, path: None });
            assert!(!shell.core.closing_waits_for_save(), "quits: {quits}");
            assert_eq!(overwrite_question(&shell), Some(id));
        }
    }

    #[test]
    fn a_closed_file_picker_ends_the_wait_of_its_tab_while_another_tab_is_asked_about() {
        let (mut shell, _) = Shell::new();
        let [first, second] = ["/tmp/first.txt", "/tmp/second.txt"].map(|path| {
            let id = open_file(&mut shell, path, "hello");
            checked(&mut shell, id, Some(changed_meta()));
            let _ = shell.update(Message::Core(core::Message::SaveRequested));
            id
        });
        let _ = shell.update(Message::SaveTabAs(second));
        let _ = shell.update(Message::SavePicked {
            id: second,
            path: None,
        });
        assert_eq!(shell.core.unsaved(), [first]);
    }

    #[test]
    fn the_app_closes_before_it_looks_at_the_saved_file() {
        // What was typed during that look was gone, because the core had already decided
        // to close the app.
        use iced_test::futures::futures::{StreamExt, executor::block_on};
        use iced_test::runtime::{Action, task::into_stream};
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("a.txt");
        std::fs::write(&path, "from another program").expect("a file");
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, path.to_str().unwrap(), "one");
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        let _ = shell.update(Message::Core(core::Message::QuitRequested));
        let task = shell.update(file_saved(id, path, "one", Ok(changed_meta())));
        let mut work = into_stream(task).expect("a window to close");
        assert!(matches!(block_on(work.next()), Some(Action::Window(_))));
        let look = block_on(work.next());
        let is_look = |action| matches!(action, Action::Output(Message::DiskEvent { .. }));
        assert!(look.is_some_and(is_look));
    }

    #[test]
    fn a_save_asks_about_a_change_that_the_watch_has_not_reported() {
        // Regression (#211, #385, #521): the save wrote over the text of the other program, or
        // made a second copy of the file where it was before, and nobody was asked.
        type Act = fn(&Path, &Path);
        type Start = fn(TabId) -> Vec<Message>;
        let acts: [(&str, Act); 5] = [
            ("writes it", |path, _| {
                std::fs::write(path, "their text").expect("change the file");
            }),
            ("replaces it", |path, other| {
                std::fs::write(other, "their text").expect("write a new file");
                std::fs::rename(other, path).expect("put it there");
            }),
            ("deletes it", |path, _| {
                std::fs::remove_file(path).expect("delete the file");
            }),
            ("moves its folder", |path, other| {
                std::fs::rename(path.parent().expect("its folder"), other).expect("move it");
            }),
            ("puts another folder there", |path, other| {
                let folder = path.parent().expect("its folder");
                std::fs::rename(folder, other).expect("move it");
                std::fs::create_dir(folder).expect("make another one");
                std::fs::write(path, "their text").expect("with such a file");
            }),
        ];
        let starts: [(&str, Start); 3] = [
            ("Save", |_| {
                vec![Message::Core(core::Message::SaveRequested)]
            }),
            ("closing the tab", |id| {
                let choice = CloseChoice::Save;
                vec![
                    Message::Core(core::Message::TabClosed(id)),
                    Message::CloseChoiceMade { id, choice },
                ]
            }),
            ("Save all", |_| {
                vec![
                    Message::Core(core::Message::QuitRequested),
                    Message::QuitChoiceMade(QuitChoice::SaveAll),
                ]
            }),
        ];
        for ((act, change), (start, messages)) in acts
            .into_iter()
            .flat_map(|act| starts.map(|start| (act, start)))
        {
            let dir = tempfile::tempdir().expect("tempdir");
            let path = dir.path().join("folder").join("a.txt");
            std::fs::create_dir(dir.path().join("folder")).expect("make the folder");
            std::fs::write(&path, "hello").expect("seed the file");
            let (mut shell, _) = Shell::new();
            let id = open_file(&mut shell, path.to_str().expect("a UTF-8 path"), "hello");
            let _ = shell.update(Message::Edit(paste("mine, ")));
            change(&path, &dir.path().join("other"));
            let theirs = text_in(&path);

            for message in messages(id) {
                assert!(!update_and_finish(&mut shell, message), "{act}, {start}");
            }
            assert_eq!(overwrite_question(&shell), Some(id), "{act}, {start}");
            assert_eq!(text_in(&path), theirs, "{act}, {start}");
            let doc = shell.core.active_doc();
            assert!(doc.dirty() && doc.disk_status.is_announced());
            assert_eq!(shell.error(), None);

            let choice = OverwriteChoice::Overwrite;
            let click = overwrite_click(&shell, id, choice);
            let has_ended = update_and_finish(&mut shell, click);
            assert_eq!(text_in(&path).as_deref(), Some("mine, hello"), "{act}");
            assert_eq!(has_ended, start == "Save all", "{act}");
            let is_open = shell.core.docs.iter().any(|doc| doc.id == id);
            assert_eq!(is_open, start != "closing the tab", "{act}, {start}");
        }
    }

    #[test]
    fn a_file_that_the_user_has_kept_in_the_editor_is_written_without_a_question() {
        for is_back in [false, true] {
            let (mut shell, path, _dir) = open_a_real_file();
            let id = shell.core.active_doc().id;
            std::fs::remove_file(&path).expect("delete the file");
            check_file(&mut shell, &path);
            let _ = shell.update(keep(&shell));
            if is_back {
                // Nobody has said that this may be written over.
                std::fs::write(&path, "their text").expect("write a new file");
            }
            update_and_finish(&mut shell, Message::Core(core::Message::SaveRequested));
            let (question, text) = match is_back {
                true => (Some(id), "their text"),
                false => (None, "hello"),
            };
            assert_eq!(overwrite_question(&shell), question);
            assert_eq!(text_in(&path).as_deref(), Some(text));
        }
    }

    #[test]
    fn a_saved_text_whose_tab_is_closed_is_shown_in_a_new_tab() {
        for fails in [false, true] {
            let (mut shell, path, _dir) = open_a_real_file();
            let id = shell.core.active_doc().id;
            let _ = shell.update(Message::Edit(paste("mine, ")));
            let save = shell.update(Message::Core(core::Message::SaveRequested));
            let _ = shell.update(close_tab(&shell, 0));
            let choice = CloseChoice::Discard;
            let _ = shell.update(Message::CloseChoiceMade { id, choice });
            std::fs::write(&path, "their text").expect("change the file");
            for mut message in finish(save) {
                if fails && let Message::Saved { result, .. } = &mut message {
                    *result = Err(NotSaved::Failed("disk full".into()));
                }
                update_and_finish(&mut shell, message);
            }
            assert_eq!(text_in(&path).as_deref(), Some("their text"));
            assert!(shell.error().is_some());
            let tabs = shell.core.docs.iter();
            let tabs: Vec<_> = tabs
                .map(|d| (d.title(), d.dirty(), shell.buffers.get(d.id).text()))
                .collect();
            let shown = |text: &str| text.to_string();
            assert_eq!(
                tabs,
                [
                    ("Untitled".into(), false, shown("")),
                    ("Untitled".into(), true, shown("mine, hello")),
                ]
            );
        }
    }

    /// A save can put a new file in the place of the old one (ADR-0236). The tab has to
    /// remember the new one, also if the file was opened through a link.
    #[cfg(unix)]
    #[test]
    fn a_check_after_our_own_save_finds_nothing_new() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("a.txt");
        let link = dir.path().join("link.txt");
        std::fs::write(&file, "old").expect("seed the file");
        std::os::unix::fs::symlink(&file, &link).expect("link to the file");
        for path in [file, link] {
            let (mut shell, _) = Shell::new();
            let id = open_file(&mut shell, path.to_str().expect("a UTF-8 path"), "old");
            let encoding = shell.core.active_doc().encoding;
            // Not as long as "old". Both writes can get the same time, and then only the length
            // tells them apart (#583).
            let text = Arc::new("newer".into());
            let _ = shell.update(Message::SavePicked {
                id,
                path: Some(path.clone()),
            });
            let saved = write_document(id, path.clone(), text, core::EndOfLine::Lf, encoding, None);
            let _ = shell.update(saved);
            // The watcher reports the save. There is nothing to read or to announce.
            let check = shell.update(watched(&path));
            assert_eq!(check.units(), 0);
            let status = shell.core.active_doc().disk_status;
            assert_eq!(status, core::DiskStatus::InSync);
        }
    }

    #[test]
    fn the_apps_own_saves_are_no_reason_to_ask() {
        let (mut shell, path, _dir) = open_a_real_file();
        // One save after the other, and the second one has waited for the first.
        let _ = shell.update(Message::Edit(paste("1 ")));
        let first = shell.update(Message::Core(core::Message::SaveRequested));
        let _ = shell.update(Message::Edit(paste("2 ")));
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        for message in finish(first) {
            update_and_finish(&mut shell, message);
        }
        assert_eq!(text_in(&path).as_deref(), Some("1 2 hello"));
        // Some drives round the time, or change it when the file is closed.
        let rounded = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
        write_with_time(&path, "1 2 hello", rounded);
        let _ = shell.update(Message::Edit(paste("3 ")));
        update_and_finish(&mut shell, Message::Core(core::Message::SaveRequested));
        assert_eq!(overwrite_question(&shell), None);
        assert_eq!(text_in(&path).as_deref(), Some("1 2 3 hello"));
    }

    #[test]
    fn a_save_through_another_name_of_the_file_is_not_lost() {
        // The app takes these for two files (#465), so the first tab has not heard of it.
        let (mut shell, path, dir) = open_a_real_file();
        let name = dir.path().join("b.txt");
        std::fs::hard_link(&path, &name).expect("give it a second name");
        let first = shell.core.active_doc().id;
        open_file(&mut shell, name.to_str().expect("a UTF-8 path"), "hello");
        let _ = shell.update(Message::Edit(paste("mine, ")));
        update_and_finish(&mut shell, Message::Core(core::Message::SaveRequested));
        assert_eq!(text_in(&path).as_deref(), Some("mine, hello"));
        let _ = shell.update(Message::TabSelected(0));
        update_and_finish(&mut shell, Message::Core(core::Message::SaveRequested));
        assert_eq!(overwrite_question(&shell), Some(first));
        assert_eq!(text_in(&path).as_deref(), Some("mine, hello"));
    }
}

#[cfg(test)]
mod ui_tests {
    use super::*;
    use crate::test_support::{ui::*, *};
    use crate::text_editor;
    use iced_test::simulator;

    #[test]
    fn save_in_the_toolbar_writes_the_file_and_leaves_the_caret() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("note.txt");
        let mut shell = shell_with_an_unsaved_file(&path);

        let mut ui = simulator(shell.view());
        ui.click("Save").expect("the Save toolbar button");
        send_and_finish(ui.into_messages(), &mut shell);

        assert_eq!(std::fs::read_to_string(&path).unwrap(), "xhello");
        assert_eq!(shell.status().column, 2, "the caret is still behind the x");
    }

    #[test]
    fn a_save_that_the_encoding_refuses_says_so_in_the_window() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("note.txt");
        let mut shell = shell_with_an_unsaved_file(&path);
        // Windows-1252 has no way to write a Cyrillic letter.
        let typed = text_editor::Edit::Insert('\u{44b}');
        let _ = shell.update(Message::Edit(text_editor::Action::Edit(typed)));
        let _ = shell.update(Message::Core(core::Message::SetEncoding(
            "Windows-1252".to_string(),
        )));
        update_and_finish(&mut shell, Message::Core(core::Message::SaveRequested));

        let error = shell.error_words();
        assert!(simulator(shell.view()).find(error.as_str()).is_ok());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "hello");
    }
}
