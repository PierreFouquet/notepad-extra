//! What another program does to the open files (#51): the watch over them, what it reports,
//! the check of a changed file, and the bar about it with what its buttons do.
//!
//! Not here: how the watching itself is done is in `watch.rs`. The look at one file, which
//! opening and saving ask for too (`look_at_file`), is in `main.rs`, and the question before
//! a save writes over a changed file is in `questions.rs`.

use super::{Message, Question, Shell, core, look_at_file, on_own_thread, theme, watch};
use crate::pause::pause;
use iced::widget::{container, row};
use iced::{Element, Subscription, Task};
use notepad_core::{DiskMeta, DiskStatus, Look, TabId};
use std::collections::HashMap;
use std::io::ErrorKind;
use std::mem::{Discriminant, discriminant};
use std::path::{Path, PathBuf};
use std::sync::Arc;

impl Shell {
    /// Whether the window says that the file of the active tab has changed on disk (#51).
    /// It does not while it asks whether to load that file again (#236) or whether to
    /// overwrite a file, which can be that of another tab (#218), while the tab is being
    /// saved (#334), or while a tab or the app waits for a save to close (#207).
    pub(super) fn announces_disk_change(&self) -> bool {
        let doc = self.core.active_doc();
        let is_asked = match self.questions.front() {
            Some(Question::Load(load)) => load.file.tab == Some(doc.id),
            Some(Question::Overwrite(_)) => true,
            _ => false,
        };
        (doc.disk_status.is_announced() || doc.partly_saved().is_some())
            && !is_asked
            && !self.core.is_being_saved(doc.id)
            && !self.core.closing_waits_for_save()
    }

    /// Read the file of document `id` in the background, to see whether its content has
    /// changed. `base` is what the tab knows of it now. Ends in a
    /// [`Message::DiskChangeObserved`].
    ///
    /// If it is being read for that already, it is only looked at once more afterwards.
    /// Otherwise the reads of a file on a slow drive would overlap (#309).
    fn compare_file(&mut self, id: TabId, base: Option<DiskMeta>, path: PathBuf) -> Task<Message> {
        if let Some(reported_again) = self.checks.get_mut(&(id, path.clone())) {
            *reported_again = true;
            return Task::none();
        }
        self.checks.insert((id, path.clone()), false);
        let file = path.clone();
        let read = on_own_thread(move || core::io::read_fingerprint(&file));
        Task::perform(read, move |meta| Message::DiskChangeObserved {
            id,
            path: path.clone(),
            base,
            meta: meta.unwrap_or(Err(Err(ErrorKind::Other))),
        })
    }

    /// The watch has looked at these open files. Those that are not as their tab
    /// remembers them are read. So is one that looked gone, because a save may have made it
    /// again since (#328).
    pub(super) fn disk_event(
        &mut self,
        looks: HashMap<PathBuf, Look>,
        may_be_others: bool,
    ) -> Task<Message> {
        // A question about overwriting is about the file as it is seen first.
        for question in &mut self.questions {
            if let Question::Overwrite(save) = question
                && let Some(look) = looks.get(&save.path)
            {
                save.look.get_or_insert(*look);
            }
        }
        // Copy what is needed from the tabs. `self.core` must not be borrowed any
        // more when `compare_file` is called below.
        let docs = self.core.docs.iter();
        let changed: Vec<(TabId, Option<DiskMeta>, PathBuf)> = docs
            // During its save, a tab would see its own half-written file. It looks
            // when the save has ended (#334).
            .filter(|doc| !self.core.is_being_saved(doc.id))
            .filter_map(|doc| {
                let (path, look) = looks.get_key_value(doc.path.as_ref()?)?;
                let base = doc.disk_meta().copied();
                let changed = (doc.id, base, path.clone());
                // A check that is still running may have read another version (#232).
                let is_read = self.checks.contains_key(&(doc.id, path.clone()));
                (may_be_others || is_read || !doc.nothing_new(*look)).then_some(changed)
            })
            .collect();
        let checks = changed
            .into_iter()
            .map(|(id, base, path)| self.compare_file(id, base, path));
        Task::batch(checks)
    }

    /// [`Message::DiskChangeObserved`]: the file has been read, and `meta` is what was found.
    pub(super) fn disk_change_observed(
        &mut self,
        id: TabId,
        path: PathBuf,
        base: Option<DiskMeta>,
        meta: Result<DiskMeta, Look>,
    ) -> Task<Message> {
        let reported_again = self.checks.remove(&(id, path.clone())) == Some(true);
        let docs = &self.core.docs;
        // The tab was closed or saved under another name in the meantime.
        let Some(doc) = docs
            .iter()
            .find(|d| d.id == id && d.path.as_ref() == Some(&path))
        else {
            return Task::none();
        };
        // If the tab was saved or loaded during the check, that may have read our own
        // half-written file (#334). So the file is read once more. A look at its time
        // and size is not enough: if it changed during a `Reload`, the tab can know
        // them already, but not the new text (#232).
        if doc.disk_meta() != base.as_ref() {
            let base = doc.disk_meta().copied();
            return self.compare_file(id, base, path);
        }
        // The file can have changed again since the check began. That newer change has
        // a check of its own, which may already be done. So this result is dropped if
        // it says that the file is as the tab knows it when it no longer is, or if the
        // tab knows that the file is gone and that is so again (ADR-0044). Only one look
        // at the file, because on a drive that no longer answers it can take a minute
        // (#424).
        let now = || core::io::look_of(std::fs::metadata(&path));
        let is_out_of_date = meta.is_ok_and(|read| match doc.disk_status {
            _ if doc.file_is_unchanged(&read) => now() != read.look(),
            DiskStatus::Gone { look, .. } => look.is_err() && now() == look,
            _ => false,
        });
        let told = if is_out_of_date {
            Task::none()
        } else {
            self.apply_core(core::Message::DiskChanged { id, meta })
        };
        if reported_again {
            told.chain(look_at_file(Some(path)))
        } else {
            told
        }
    }

    /// "Keep mine" or "Keep in editor" on the disk-changed bar: keep the text and
    /// close the bar. If the bar says something else by now, nobody has read that,
    /// and it stays.
    pub(super) fn keep_my_changes(&mut self, id: TabId, said: DiskStatus) -> Task<Message> {
        let said = (id, words_of(said));
        let mut docs = self.core.docs.iter();
        if docs.any(|doc| (doc.id, words_of(doc.disk_status)) == said) {
            self.apply_core(core::Message::KeepMine { id })
        } else {
            Task::none()
        }
    }

    /// The watch over the files of all tabs that have one (#51). iced tells
    /// subscriptions apart by their data, which is the sorted list of files here. When
    /// a tab is opened, closed or saved under another name, the list is another one.
    /// Then iced ends the old watcher and starts a new one, so no old watches are left
    /// behind. If no tab has a file, nothing runs. The list is the stored
    /// [`Shell::watched`], so asking for the subscription costs one `Arc` clone
    /// (ADR-0162).
    pub(super) fn watch_subscription(&self) -> Subscription<Message> {
        if self.watched.is_empty() {
            Subscription::none()
        } else {
            Subscription::run_with(Arc::clone(&self.watched), watch_worker)
        }
    }

    /// Bring [`Shell::watched`] in line with the files of the tabs (#51, #126). The
    /// paths are collected *by reference* and compared with the list. Only if they
    /// differ is a new list made. So a message that opens, closes or renames no tab
    /// costs a few comparisons, and the subscription keeps the very same `Arc`.
    pub(super) fn refresh_watched(&mut self) {
        let mut paths: Vec<&Path> = self
            .core
            .docs
            .iter()
            .filter_map(|d| d.path.as_deref())
            .collect();
        paths.sort_unstable();
        paths.dedup();
        if !self
            .watched
            .iter()
            .map(PathBuf::as_path)
            .eq(paths.iter().copied())
        {
            self.watched = paths.into_iter().map(Path::to_path_buf).collect();
        }
    }

    /// The bar for a file that changed on disk (#51, ADR-0043), from the [`DiskStatus`]
    /// of the *active* tab. There are three cases. Without unsaved edits, it offers
    /// Reload and Keep mine. With unsaved edits, Reload would lose them, so it is the
    /// red button, and there is Save As too. If the file was deleted or moved, the text
    /// stays in the editor, and the bar offers Save As and Keep in editor. A change on
    /// disk never throws away edits without asking. After a save that has left only a
    /// part of the text in the file, it says so and offers only Save As (#503).
    pub(super) fn disk_change_bar(&self) -> Element<'_, Message> {
        let doc = self.core.active_doc();
        let chrome = self.chrome();
        let t = chrome.tokens;
        let id = doc.id;
        let name = doc.title();
        let inner = match doc.disk_status {
            // The file holds a part of the text, so "Reload" must not be offered (#503).
            _ if let Some(what) = doc.partly_saved() => row![
                chrome.text(format!(
                    "{what}, so \u{201c}{name}\u{201d} was only partly saved. Save it somewhere \
                     else, or your changes will be lost."
                )),
                chrome
                    .button("Save As\u{2026}", theme::accent(t))
                    .on_press(Message::SaveTabAs(id)),
            ],
            // `view` only calls this while something is announced.
            DiskStatus::InSync | DiskStatus::Kept(_) | DiskStatus::Gone { answered: true, .. } => {
                return row![].into();
            }
            DiskStatus::Gone {
                answered: false,
                look,
            } => row![
                chrome.text(if look.is_ok() {
                    format!(
                        "\u{201c}{name}\u{201d} is there but cannot be read. Your text is kept here."
                    )
                } else {
                    format!(
                        "\u{201c}{name}\u{201d} was deleted or moved on disk. Your text is kept here."
                    )
                }),
                chrome
                    .button("Save As\u{2026}", theme::accent(t))
                    .on_press(Message::SaveTabAs(id)),
                chrome
                    .button("Keep in editor", theme::ghost(t))
                    .on_press(Message::KeepMyChanges(id, doc.disk_status)),
            ],
            // The file and the text have both changed. Reload loses the edits, so it is
            // the red button, and Save As is there to keep both.
            DiskStatus::Modified(_) if doc.dirty() => row![
                chrome.text(format!(
                    "\u{201c}{name}\u{201d} changed on disk, and you have unsaved edits."
                )),
                chrome
                    .button("Keep mine", theme::accent(t))
                    .on_press(Message::KeepMyChanges(id, doc.disk_status)),
                chrome
                    .button("Reload", theme::danger(t))
                    .on_press(Message::Core(core::Message::ReloadFromDisk { id })),
                chrome
                    .button("Save As\u{2026}", theme::ghost(t))
                    .on_press(Message::SaveTabAs(id)),
            ],
            // No unsaved edits: Reload loses nothing, so it is the main button.
            DiskStatus::Modified(_) => row![
                chrome.text(format!("\u{201c}{name}\u{201d} changed on disk.")),
                chrome
                    .button("Reload", theme::accent(t))
                    .on_press(Message::Core(core::Message::ReloadFromDisk { id })),
                chrome
                    .button("Keep mine", theme::ghost(t))
                    .on_press(Message::KeepMyChanges(id, doc.disk_status)),
            ],
        };
        let inner = inner.spacing(8).align_y(iced::Alignment::Center);
        // The long sentence of a cut off file takes the buttons onto a second line if needed.
        let bar = if doc.partly_saved().is_some() {
            container(inner.wrap())
        } else {
            container(inner)
        };
        let bar = bar.padding(10).style(theme::card(t));
        // What the words depend on.
        let says = (
            words_of(doc.disk_status),
            doc.dirty(),
            doc.partly_saved().is_some(),
        );
        pause((id, says), bar)
    }
}

/// What the words of the disk-changed bar depend on, apart from unsaved edits.
fn words_of(status: DiskStatus) -> (Discriminant<DiskStatus>, bool) {
    let cannot_be_read = matches!(status, DiskStatus::Gone { look: Ok(_), .. });
    (discriminant(&status), cannot_be_read)
}

/// The worker behind the watch for changes by other programs (#51). It starts the
/// watcher ([`watch::spawn_watch`]) and looks at the files of each batch that may have
/// changed, first of all at every file. What it sees goes out as a [`Message::DiskEvent`].
/// When other folders have to be watched, it starts from the beginning (ADR-0045).
/// `files` is the list to watch, and iced also tells the subscriptions apart by it.
/// `Subscription::run_with` only takes a plain function, so the list has to come in as an
/// argument.
// `run_with` wants a `fn(&D)`. Here `D` is the shell's shared `Arc<[PathBuf]>` (#126),
// which hashes by its content, so the same files mean the same subscription. The stream
// is boxed because `run_with` wants a single type for it, and an `impl Stream` would
// borrow from `&D` (edition 2024).
fn watch_worker(
    files: &Arc<[PathBuf]>,
) -> std::pin::Pin<Box<dyn iced::futures::Stream<Item = Message> + Send>> {
    use iced::futures::channel::mpsc::Sender;
    use iced::futures::{SinkExt, StreamExt, stream};
    // The watcher wants its own list. This runs only when the list of files
    // changes, not each time iced asks for the subscriptions, so the copy is fine.
    let files = files.to_vec();
    Box::pin(iced::stream::channel(
        16,
        move |mut output: Sender<Message>| async move {
            let mut may_be_others = false;
            loop {
                let watched = files.clone();
                let watch = on_own_thread(move || watch::spawn_watch(watched)).await;
                let Some((batches, watchers)) = watch.flatten() else {
                    // No watcher could start, neither the native one nor the poller that
                    // stands in for it (#175). Wait forever instead of ending the stream.
                    // iced would take an ended stream as done, and would not start it again
                    // until the list of files changes.
                    std::future::pending::<()>().await;
                    return;
                };
                // Neither this watch nor the one before it reports what happened in between,
                // so the first batch is all files (#343).
                let mut batches = stream::iter([files.clone()]).chain(batches);
                while let Some(paths) = batches.next().await {
                    let looks = on_own_thread(move || watch::look_at(paths)).await;
                    let looks = looks.unwrap_or_default();
                    let report = Message::DiskEvent {
                        looks,
                        may_be_others,
                    };
                    if output.send(report).await.is_err() {
                        return; // the app is gone
                    }
                    may_be_others = false;
                }
                may_be_others = true;
                // The watchers have to live as long as the inner loop: the native one, if it
                // started, and any poller (#171, #175). When they are dropped, here or because
                // iced drops the stream, the watch ends and so do its threads.
                drop(watchers);
            }
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;
    use crate::{CloseChoice, OverwriteChoice, QuitChoice};
    use notepad_core::io::NotSaved;

    // ---- External-change watch (#51) ----

    #[test]
    fn a_check_reports_the_size_of_the_text_it_has_read() {
        // The size the system gives can be wrong by then, or always, as for the files in
        // `/proc`. The tab then said that its file changed, although it had not (#209).
        use iced_test::futures::futures::executor::block_on_stream;
        use iced_test::runtime::{Action, task::into_stream};
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("a.txt");
        std::fs::write(&path, "old").expect("seed the file");
        let (mut shell, _) = Shell::new();
        drop_file(&mut shell, &path);
        std::fs::write(&path, "for a moment").expect("change the file");
        let check = into_stream(shell.update(Message::FileDropped(path.clone())));
        std::fs::write(&path, "old").expect("change it back");
        let results: Vec<_> = block_on_stream(check.expect("a file to read")).collect();
        assert_eq!(results.len(), 1, "the file is read once: {results:?}");
        for result in results {
            if let Action::Output(message) = result {
                let _ = shell.update(message);
            }
        }
        let status = shell.core.active_doc().disk_status;
        assert_eq!(status, DiskStatus::InSync, "it holds the same text");
    }

    /// The fingerprint of a file that is being written.
    fn half_written() -> DiskMeta {
        DiskMeta {
            len: 1,
            ..changed_meta()
        }
    }

    #[test]
    fn a_disk_change_marks_a_clean_tab_as_changed() {
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, "/tmp/note.txt", "hello");
        assert_eq!(shell.core.active_doc().disk_status, DiskStatus::InSync);
        // The file has been read and hashed, and this is the result.
        checked(&mut shell, id, Some(changed_meta()));
        assert!(matches!(
            shell.core.active_doc().disk_status,
            DiskStatus::Modified(_)
        ));
        let _ = shell.view(); // the disk-changed bar can be built
    }

    #[test]
    fn a_deleted_file_marks_the_tab_gone_and_keeps_the_text() {
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, "/tmp/note.txt", "hello");
        checked(&mut shell, id, None);
        let gone = DiskStatus::Gone {
            answered: false,
            look: GONE,
        };
        assert_eq!(shell.core.active_doc().disk_status, gone);
        assert_eq!(
            shell.active_editor().text().trim_end(),
            "hello",
            "the buffer is kept in memory when the source file is gone"
        );
        let _ = shell.view(); // the bar for a deleted file can be built
        // The text is in no file, so closing the tab and quitting ask first (#208).
        let _ = shell.update(close_tab(&shell, 0));
        assert_eq!(shell.asks_to_close(), Some(id));
        let _ = shell.update(Message::Core(core::Message::QuitRequested));
        assert_eq!(shell.asks_to_quit(), Some(vec![id]));
    }

    #[test]
    fn every_tab_with_the_file_is_told_about_a_change() {
        // Regression (#209): the search stopped at the first tab with that path, and the
        // other one overwrote the change without asking. Two tabs get the same file by
        // `Save As`.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("a.txt");
        let name = path.to_str().expect("a UTF-8 path");
        let (mut shell, _) = Shell::new();
        let first = open_file(&mut shell, name, "hello");
        let other = open_file(&mut shell, "/tmp/other.txt", "hello");
        let _ = shell.update(Message::Core(core::Message::NewTab));
        let second = shell.core.active_doc().id;
        let disk = shell.core.docs[0]
            .disk_meta()
            .copied()
            .expect("a fingerprint");
        saved(&mut shell, second, name, disk);

        check_file(&mut shell, &path);
        let told: Vec<TabId> = shell
            .core
            .docs
            .iter()
            .filter(|d| d.disk_status.is_announced())
            .map(|d| d.id)
            .collect();
        assert_eq!(told, [first, second], "both tabs are told, and not {other}");
    }

    #[test]
    fn keep_mine_dismisses_the_disk_changed_bar() {
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, "/tmp/note.txt", "hello");
        checked(&mut shell, id, Some(changed_meta()));
        let _ = shell.update(keep(&shell));
        assert!(!shell.announces_disk_change());
    }

    /// `first.txt` and `second.txt` have unsaved edits, and another program has changed
    /// both. The bar is drawn for `second.txt`, but when the app gets `answer` to it, the
    /// other tab is the active one. This checks that the other tab is left alone, and
    /// returns the document of `second.txt`.
    fn answer_after_a_tab_switch(answer: impl Fn(&Shell) -> Message) -> core::Document {
        let dir = tempfile::tempdir().expect("tempdir");
        let (mut shell, _) = Shell::new();
        for name in ["first.txt", "second.txt"] {
            let path = dir.path().join(name);
            std::fs::write(&path, "old").expect("seed the file");
            open_file(&mut shell, path.to_str().expect("a UTF-8 path"), "old");
            let _ = shell.update(Message::Edit(paste("mine, ")));
            std::fs::write(&path, format!("{name}, changed")).expect("change the file");
            check_file(&mut shell, &path);
        }
        let answer = answer(&shell);

        let _ = shell.update(Message::TabSelected(0));
        let results = finish(shell.update(answer));
        deliver(&mut shell, results);

        let first = shell.core.active_doc();
        assert_eq!(
            (first.title().into_owned(), first.content()),
            ("first.txt".into(), "mine, old")
        );
        assert!(first.disk_status.is_announced());
        assert_eq!(shell.active_editor().text(), "mine, old");
        shell.core.docs[1].clone()
    }

    #[test]
    fn reload_is_for_the_file_that_the_bar_names() {
        // Regression (#393): the active tab lost its unsaved text.
        let second = answer_after_a_tab_switch(|shell| {
            Message::Core(core::Message::ReloadFromDisk {
                id: shell.core.active_doc().id,
            })
        });
        assert_eq!(second.content(), "second.txt, changed");
        assert!(!second.disk_status.is_announced());
    }

    #[test]
    fn keep_mine_is_for_the_file_that_the_bar_names() {
        // Regression (#393): the bar of the active tab went away instead.
        let second = answer_after_a_tab_switch(keep);
        assert_eq!(second.content(), "mine, old");
        assert!(!second.disk_status.is_announced());
    }

    /// Regression (#305). The file is deleted, or is there again, at the moment of the click.
    #[test]
    fn keep_mine_is_for_what_the_bar_said() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("a.txt");
        let changed = |shell: &mut Shell, id| {
            std::fs::write(&path, "changed").expect("change the file");
            checked(shell, id, Some(changed_meta()));
        };
        let deleted = |shell: &mut Shell, id| {
            std::fs::remove_file(&path).expect("delete the file");
            checked(shell, id, None);
        };
        type Happens<'a> = &'a dyn Fn(&mut Shell, TabId);
        let ways: [[Happens; 2]; 2] = [[&changed, &deleted], [&deleted, &changed]];
        for [before, then] in ways {
            let (mut shell, _) = Shell::new();
            std::fs::write(&path, "old").expect("seed the file");
            let id = open_file(&mut shell, path.to_str().expect("a UTF-8 path"), "old");
            before(&mut shell, id);
            let late = keep(&shell);
            then(&mut shell, id);
            let _ = shell.update(late);
            assert!(shell.announces_disk_change(), "nobody has read that");
            let _ = shell.update(keep(&shell));
            assert!(!shell.announces_disk_change());
        }

        // The bar still says the same if the file has only changed once more.
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, path.to_str().expect("a UTF-8 path"), "old");
        changed(&mut shell, id);
        let (early, said) = (keep(&shell), shell.core.active_doc().disk_status);
        checked(&mut shell, id, Some(half_written()));
        assert_ne!(shell.core.active_doc().disk_status, said);
        let _ = shell.update(early);
        assert!(!shell.announces_disk_change());
    }

    #[test]
    fn save_as_in_the_bar_is_for_the_file_that_the_bar_names() {
        // Regression (#447): the user picked a name, and the text of the active tab was saved
        // under it.
        let (mut shell, _) = Shell::new();
        open_file(&mut shell, "/tmp/first.txt", "first");
        let second = open_file(&mut shell, "/tmp/second.txt", "second");
        let _ = shell.update(Message::TabSelected(0));
        let task = shell.update(Message::SaveTabAs(second));
        assert_eq!(task.units(), 1, "the file picker opens");
        let _ = shell.update(close_tab(&shell, 1));
        let task = shell.update(Message::SaveTabAs(second));
        assert_eq!(task.units(), 0, "no file picker for the active tab");
    }

    #[test]
    fn our_own_save_is_not_mistaken_for_an_external_change() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("note.txt");
        std::fs::write(&path, "hello").unwrap();
        let (mut shell, _) = Shell::new();
        update_and_finish(&mut shell, Message::FileDropped(path.clone()));
        let _ = shell.update(Message::Edit(paste("oh ")));
        // In this encoding the file has other bytes than the text in the app.
        let _ = shell.update(Message::Core(core::Message::SetEncoding(
            "UTF-16 LE".into(),
        )));
        // The write is done, and the tab remembers the file as it is now...
        update_and_finish(&mut shell, Message::Core(core::Message::SaveRequested));
        let saved = fingerprint(&path, &std::fs::read(&path).unwrap());
        assert_eq!(shell.core.active_doc().disk_meta(), Some(&saved));
        // ...and then the watcher reports our own write. That must change nothing and
        // show no bar.
        update_and_finish(&mut shell, watched(&path));
        assert_eq!(shell.core.active_doc().disk_status, DiskStatus::InSync);

        // Windows and network drives can set another time when the file is closed (#500).
        // The check then reads the file, finds what was saved, and the next save asks
        // nothing.
        let set_another_time = || {
            std::fs::File::options()
                .write(true)
                .open(&path)
                .and_then(|file| file.set_modified(std::time::SystemTime::UNIX_EPOCH))
                .expect("set the time");
        };
        set_another_time();
        update_and_finish(&mut shell, watched(&path));
        assert_eq!(shell.core.active_doc().disk_status, DiskStatus::InSync);
        set_another_time();
        let _ = shell.update(Message::Edit(paste("ah ")));
        update_and_finish(&mut shell, Message::Core(core::Message::SaveRequested));
        assert!(!shell.core.active_doc().dirty());
        assert_eq!(shell.core.active_doc().disk_status, DiskStatus::InSync);
    }

    /// The write of document `id` has failed.
    fn write_failed(shell: &mut Shell, id: TabId) {
        let _ = shell.update(file_saved(
            id,
            path_of(shell, id),
            String::new(),
            Err(NotSaved::Failed("disk full".into())),
        ));
    }

    #[test]
    fn reload_is_not_offered_while_quitting_waits_for_a_write() {
        // The second click of a double click on Overwrite must not press Reload for
        // the active tab and throw its text away (#207).
        let (mut shell, _) = Shell::new();
        let first = open_edited_and_changed(&mut shell, "/tmp/first.txt");
        open_edited_and_changed(&mut shell, "/tmp/second.txt");
        assert!(offers_reload(&shell));
        let _ = shell.update(Message::QuitChoiceMade(QuitChoice::SaveAll));
        let _ = answer_overwrite(&mut shell, OverwriteChoice::Overwrite);
        assert!(!offers_reload(&shell));
        // The app stays open if the write fails, and the bar is back.
        write_failed(&mut shell, first);
        assert!(offers_reload(&shell));
    }

    #[test]
    fn reload_is_not_offered_while_another_tab_waits_for_its_write_to_close() {
        let (mut shell, _) = Shell::new();
        let id = open_edited_and_changed(&mut shell, "/tmp/first.txt");
        open_edited_and_changed(&mut shell, "/tmp/second.txt");
        let choice = CloseChoice::Save;
        let _ = shell.update(Message::CloseChoiceMade { id, choice });
        let _ = answer_overwrite(&mut shell, OverwriteChoice::Overwrite);
        assert!(!offers_reload(&shell));
        write_failed(&mut shell, id);
        assert!(offers_reload(&shell));
        // The same when the file picker is closed without a choice.
        let _ = shell.update(Message::CloseChoiceMade { id, choice });
        let _ = answer_overwrite(&mut shell, OverwriteChoice::SaveAs);
        assert!(!offers_reload(&shell));
        let _ = shell.update(Message::SavePicked { id, path: None });
        assert!(offers_reload(&shell));
    }

    #[test]
    fn reload_is_not_offered_while_the_tab_is_being_saved() {
        // Regression (#334): the second click of a double click on Overwrite pressed
        // Reload, and what the user had saved was in neither the tab nor the file.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("note.txt");
        std::fs::write(&path, "from another program").expect("a file");
        let name = path.to_str().unwrap();
        let (mut shell, _) = Shell::new();
        let id = open_edited_and_changed(&mut shell, name);
        let _ = shell.update(Message::Core(core::Message::NewTab));
        let second = shell.core.active_doc().id;
        saved(&mut shell, second, name, changed_meta());
        let _ = shell.update(Message::TabSelected(0));
        assert!(offers_reload(&shell));
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        let _ = answer_overwrite(&mut shell, OverwriteChoice::Overwrite);
        assert!(!offers_reload(&shell));
        // Another tab with the file does hear of the change.
        let _ = shell.update(Message::TabSelected(1));
        assert!(!offers_reload(&shell));
        check_file(&mut shell, &path);
        assert!(offers_reload(&shell));
        // If the write fails, the file can be anything, and the bar is back.
        let _ = shell.update(Message::TabSelected(0));
        write_failed(&mut shell, id);
        assert!(offers_reload(&shell));
    }

    #[test]
    fn the_file_is_looked_at_after_a_save_and_not_during_it() {
        // On some drives the window would stand still until the write is done (#353). This
        // file does not exist, so one look is enough to see that it is gone.
        for result in [
            Ok(changed_meta()),
            Err(NotSaved::Failed("disk full".into())),
        ] {
            let (mut shell, _) = Shell::new();
            let path = tempfile::tempdir().expect("tempdir").path().join("a.txt");
            let id = open_file(&mut shell, path.to_str().unwrap(), "one");
            let status = |shell: &Shell| shell.core.active_doc().disk_status;
            let _ = shell.update(Message::Core(core::Message::SaveRequested));
            check_file(&mut shell, &path);
            assert_eq!(status(&shell), DiskStatus::InSync);
            let done = file_saved(id, path, "one", result);
            update_and_finish(&mut shell, done);
            assert_eq!(
                status(&shell),
                DiskStatus::Gone {
                    answered: false,
                    look: GONE
                }
            );
        }
    }

    #[test]
    fn what_another_program_writes_during_a_save_is_announced_after_it() {
        let dir = tempfile::tempdir().expect("tempdir");
        let [old, new] = ["old.txt", "new.txt"].map(|name| dir.path().join(name));
        for path in [&old, &new] {
            for (on_disk, is_change) in [("one", false), ("from another program", true)] {
                let (mut shell, _) = Shell::new();
                let id = open_file(&mut shell, old.to_str().unwrap(), "one");
                // "Save", or "Save As" if this is the new file.
                let _ = shell.update(Message::SavePicked {
                    id,
                    path: Some(path.clone()),
                });
                std::fs::write(path, on_disk).expect("a file");
                let done = file_saved(
                    id,
                    path.clone(),
                    "one",
                    Ok(DiskMeta {
                        modified: None,
                        ..fingerprint(path, b"one")
                    }),
                );
                update_and_finish(&mut shell, done);
                assert_eq!(offers_reload(&shell), is_change);
            }
        }
    }

    #[test]
    fn a_check_that_ends_after_a_save_does_not_announce_it() {
        let dir = tempfile::tempdir().expect("tempdir");
        for (on_disk, is_change) in [("one", false), ("from another program", true)] {
            // A file that is not there yet, so that `base` and `disk` always differ.
            let path = dir.path().join(format!("{is_change}.txt"));
            let (mut shell, _) = Shell::new();
            let id = open_file(&mut shell, path.to_str().unwrap(), "one");
            // The check began during the save, with what the tab remembered then.
            let base = shell.core.active_doc().disk_meta().copied();
            std::fs::write(&path, "one").expect("a file");
            let disk = fingerprint(&path, b"one");
            saved(&mut shell, id, path.to_str().unwrap(), disk);
            std::fs::write(&path, on_disk).expect("a file");
            let result = Message::DiskChangeObserved {
                id,
                path: path.clone(),
                base,
                meta: Ok(half_written()),
            };
            update_and_finish(&mut shell, result);
            assert_eq!(offers_reload(&shell), is_change);
        }
    }

    #[test]
    fn the_message_about_a_changed_file_offers_save_as_while_the_app_asks_about_overwriting() {
        // Regression (#575): beside the question about quitting it offered "Reload" as if
        // nothing could be lost.
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, "/tmp/a.txt", "mine");
        checked(&mut shell, id, Some(changed_meta()));
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        let _ = shell.update(Message::Core(core::Message::QuitRequested));
        let mut ui = iced_test::simulator(shell.view());
        let says = "\u{201c}a.txt\u{201d} changed on disk, and you have unsaved edits.";
        assert!(ui.find(says).is_ok());
        assert!(ui.find("Save As\u{2026}").is_ok());
    }

    #[test]
    fn a_file_moved_away_and_back_is_no_longer_announced() {
        // Regression (#232): the file has its old time and size again, so the check left
        // it alone, and with it the announcement. The next save then asked whether to
        // overwrite.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("a.txt");
        let elsewhere = dir.path().join("c.txt");
        std::fs::write(&path, "hello").expect("seed the file");
        let (mut shell, _) = Shell::new();
        open_file(&mut shell, path.to_str().expect("a UTF-8 path"), "hello");

        std::fs::rename(&path, &elsewhere).expect("move it away");
        check_file(&mut shell, &path);
        let gone = DiskStatus::Gone {
            answered: false,
            look: GONE,
        };
        assert_eq!(shell.core.active_doc().disk_status, gone);

        std::fs::rename(&elsewhere, &path).expect("move it back");
        check_file(&mut shell, &path);
        assert_eq!(shell.core.active_doc().disk_status, DiskStatus::InSync);

        let _ = shell.update(Message::Edit(paste("!")));
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        assert!(shell.asks_to_overwrite().is_none(), "the save asks nothing");
    }

    #[test]
    fn keep_in_editor_ends_when_the_file_is_there_again() {
        // The file gets its old time and size back (#278), so only its content shows
        // whether there is something to announce. If it is then deleted again, that is new.
        let old_time = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1000);
        for (content, different) in [("hello", false), ("jello", true)] {
            let dir = tempfile::tempdir().expect("tempdir");
            let path = dir.path().join("a.txt");
            write_with_time(&path, "hello", old_time);
            let (mut shell, _) = Shell::new();
            open_file(&mut shell, path.to_str().expect("a UTF-8 path"), "hello");
            let announced_by_check = |shell: &mut Shell| {
                check_file(shell, &path);
                shell.core.active_doc().disk_status.is_announced()
            };

            std::fs::remove_file(&path).expect("delete the file");
            assert!(announced_by_check(&mut shell));
            let _ = shell.update(keep(&shell));
            assert!(!announced_by_check(&mut shell), "still gone");

            write_with_time(&path, content, old_time);
            assert_eq!(announced_by_check(&mut shell), different, "{content}");
            std::fs::remove_file(&path).expect("delete it again");
            assert!(announced_by_check(&mut shell), "gone again after {content}");
        }
    }

    #[test]
    fn an_announcement_goes_away_only_when_the_file_has_its_old_content_back() {
        // Regression (#232). The time and the size alone do not tell: `jello` has those of
        // `hello`, and the next save would overwrite it without asking.
        let old_time = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1000);
        let new_time = old_time + std::time::Duration::from_secs(60);
        for deleted in [false, true] {
            for (content, time) in [
                ("hello", old_time),
                ("hello", new_time),
                ("jello", old_time),
                ("jello", new_time),
            ] {
                let dir = tempfile::tempdir().expect("tempdir");
                let path = dir.path().join("a.txt");
                write_with_time(&path, "hello", old_time);
                let (mut shell, _) = Shell::new();
                open_file(&mut shell, path.to_str().expect("a UTF-8 path"), "hello");
                // The tab has unsaved edits, and another one is selected.
                let _ = shell.update(Message::Edit(paste("mine, ")));
                let _ = shell.update(Message::Core(core::Message::NewTab));

                if deleted {
                    std::fs::remove_file(&path).expect("delete the file");
                } else {
                    write_with_time(&path, "changed", new_time);
                }
                check_file(&mut shell, &path);
                assert_ne!(shell.core.docs[0].disk_status, DiskStatus::InSync);

                write_with_time(&path, content, time);
                check_file(&mut shell, &path);
                assert_eq!(
                    shell.core.docs[0].disk_status == DiskStatus::InSync,
                    content == "hello",
                    "deleted before: {deleted}, now {content:?} with the time {time:?}"
                );
                assert_eq!(shell.core.docs[0].content(), "mine, hello");
            }
        }
    }

    #[test]
    fn a_slow_check_does_not_take_back_a_newer_announcement() {
        // The file is back, and the app reads it. That takes so long that the file changes
        // again before the result is there. At no moment may a save overwrite the change
        // without asking.
        let time = |s| std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(s);
        for (back_at, deleted) in [(1000, false), (1000, true), (1060, false), (1060, true)] {
            let dir = tempfile::tempdir().expect("tempdir");
            let path = dir.path().join("a.txt");
            write_with_time(&path, "hello", time(1000));
            let (mut shell, _) = Shell::new();
            open_file(&mut shell, path.to_str().expect("a UTF-8 path"), "hello");
            std::fs::remove_file(&path).expect("delete the file");
            check_file(&mut shell, &path);

            write_with_time(&path, "hello", time(back_at));
            let slow = start_check(&mut shell, &path);
            if deleted {
                std::fs::remove_file(&path).expect("delete it again");
            } else {
                write_with_time(&path, "jello", time(1120));
            }
            let mut results = start_check(&mut shell, &path);
            results.extend(slow);
            while let Some(result) = results.pop() {
                results.extend(finish(shell.update(result)));
                assert_ne!(
                    shell.core.active_doc().disk_status,
                    DiskStatus::InSync,
                    "back at {back_at}, deleted again: {deleted}"
                );
            }
        }
    }

    #[test]
    fn a_slow_check_does_not_announce_a_change_that_is_gone_again() {
        // While the app reads the changed file, the old one is moved back, with its old time
        // and size. That is nothing new for the tab, but the result of the read is out of date.
        let (mut shell, path, dir) = open_a_real_file();
        let old = dir.path().join("old.txt");
        std::fs::rename(&path, &old).expect("move the file away");
        std::fs::write(&path, "changed").expect("write another one");
        let slow = start_check(&mut shell, &path);
        std::fs::rename(&old, &path).expect("move the file back");
        check_file(&mut shell, &path);
        for result in slow {
            update_and_finish(&mut shell, result);
        }
        assert_eq!(shell.core.active_doc().disk_status, DiskStatus::InSync);
    }

    #[test]
    fn a_slow_check_does_not_bring_a_deleted_file_back() {
        // The file is changed and then deleted while the app still reads it. When the result
        // is there at last, the tab knows that the file is gone, and the user may have
        // answered that long ago (#278).
        for answered in [false, true] {
            let (mut shell, path, _dir) = open_a_real_file();
            std::fs::write(&path, "changed").expect("change the file");
            let slow = start_check(&mut shell, &path);
            std::fs::remove_file(&path).expect("delete the file");
            // A save that is refused says so, while the check is still running.
            let id = shell.core.active_doc().id;
            let meta = Err(GONE);
            let _ = shell.update(Message::Core(core::Message::DiskChanged { id, meta }));
            if answered {
                let _ = shell.update(keep(&shell));
            }
            deliver(&mut shell, slow);
            let gone = DiskStatus::Gone {
                answered,
                look: GONE,
            };
            assert_eq!(shell.core.active_doc().disk_status, gone);
        }
    }

    #[test]
    fn a_file_that_is_deleted_while_it_is_read_is_announced() {
        // The report comes while the check runs, so the file is looked at once more after it.
        let (mut shell, path, _dir) = open_a_real_file();
        std::fs::write(&path, "changed").expect("change the file");
        let mut results = start_check(&mut shell, &path);
        std::fs::remove_file(&path).expect("delete the file");
        check_file(&mut shell, &path);
        while let Some(message) = results.pop() {
            results.extend(finish(shell.update(message)));
        }
        let gone = DiskStatus::Gone {
            answered: false,
            look: GONE,
        };
        assert_eq!(shell.core.active_doc().disk_status, gone);
    }

    #[test]
    fn a_file_that_is_back_only_while_it_is_read_stays_gone() {
        // The file is gone, comes back with another text and is deleted again, and only then
        // the app has read it. The message changed to "changed on disk", for good, and the
        // answer was lost.
        for answered in [false, true] {
            let (mut shell, path, _dir) = open_a_real_file();
            std::fs::remove_file(&path).expect("delete the file");
            check_file(&mut shell, &path);
            if answered {
                let _ = shell.update(keep(&shell));
            }
            std::fs::write(&path, "changed").expect("another file");
            let slow = start_check(&mut shell, &path);
            std::fs::remove_file(&path).expect("delete it again");
            check_file(&mut shell, &path);
            deliver(&mut shell, slow);
            let gone = DiskStatus::Gone {
                answered,
                look: GONE,
            };
            assert_eq!(shell.core.active_doc().disk_status, gone);
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_file_that_is_back_is_announced_although_the_drive_fails_after_that() {
        // The user has answered that the file is gone, so without the message a save would
        // write over the new one. A link to itself stands in for a drive that fails.
        let (mut shell, path, _dir) = open_a_real_file();
        std::fs::remove_file(&path).expect("delete the file");
        check_file(&mut shell, &path);
        let _ = shell.update(keep(&shell));
        std::fs::write(&path, "changed").expect("another file");
        let slow = start_check(&mut shell, &path);
        std::fs::remove_file(&path).expect("make room for the link");
        std::os::unix::fs::symlink(&path, &path).expect("a link to itself");
        deliver(&mut shell, slow);
        assert!(shell.core.active_doc().disk_status.is_announced());
    }

    /// The file is deleted, and the user answers "Keep in editor". Then `path` leads to
    /// something that cannot be read. That is announced, but only once, and a save asks
    /// because it could write over it.
    fn announced_once_if_it_cannot_be_read(put_there: impl Fn(&Path)) {
        let (mut shell, path, _dir) = open_a_real_file();
        std::fs::remove_file(&path).expect("delete the file");
        check_file(&mut shell, &path);
        let _ = shell.update(keep(&shell));

        put_there(&path);
        check_file(&mut shell, &path);
        assert!(shell.core.active_doc().disk_status.is_announced());
        // Regression (#431): the answer did not hold.
        let _ = shell.update(keep(&shell));
        check_file(&mut shell, &path);
        assert!(!shell.core.active_doc().disk_status.is_announced());
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        assert!(shell.asks_to_overwrite().is_some());
    }

    #[cfg(unix)]
    #[test]
    fn a_file_that_cannot_be_looked_at_is_announced() {
        // The app cannot tell whether the file is there again, as on a drive that no longer
        // answers. A link to itself stands in for that: looking at it fails, even for root.
        announced_once_if_it_cannot_be_read(|path| {
            std::os::unix::fs::symlink(path, path).expect("a link to itself");
        });
    }

    #[test]
    fn a_folder_that_takes_the_place_of_the_file_is_announced() {
        // A save would fail (#278). Reading a folder fails, even for root.
        announced_once_if_it_cannot_be_read(|path| {
            std::fs::create_dir(path).expect("something that cannot be read");
        });
    }

    #[test]
    fn a_file_that_can_be_read_again_is_announced() {
        // After "Keep in editor" for a file that cannot be read, another program allows the app
        // to read it. That changes neither its time nor its size.
        let (mut shell, path, _dir) = open_a_real_file();
        std::fs::write(&path, "changed").expect("change the file");
        let doc = shell.core.active_doc();
        let refused = Message::DiskChangeObserved {
            id: doc.id,
            path: path.clone(),
            base: doc.disk_meta().copied(),
            meta: Err(core::io::look_of(std::fs::metadata(&path))),
        };
        let _ = shell.update(refused);
        let _ = shell.update(keep(&shell));
        assert!(!shell.core.active_doc().disk_status.is_announced());

        check_file(&mut shell, &path);
        assert!(shell.core.active_doc().disk_status.is_announced());
    }

    #[test]
    fn a_file_that_is_back_is_announced_although_it_goes_on_changing() {
        // Each result is out of date when it arrives, as with a new log on a slow drive.
        let (mut shell, path, _dir) = open_a_real_file();
        std::fs::remove_file(&path).expect("delete the file");
        check_file(&mut shell, &path);
        let _ = shell.update(keep(&shell));

        std::fs::write(&path, "line 1\n").expect("a new file");
        let slow = start_check(&mut shell, &path);
        std::fs::write(&path, "line 1\nline 2\n").expect("one more line");
        deliver(&mut shell, slow);
        assert!(shell.core.active_doc().disk_status.is_announced());
    }

    #[test]
    fn an_announcement_stays_if_the_file_is_gone_before_the_check_ends() {
        // The file has its old content back and is then deleted while the app reads it.
        let (mut shell, path, _dir) = open_a_real_file();
        std::fs::write(&path, "changed").expect("change the file");
        check_file(&mut shell, &path);
        std::fs::write(&path, "hello").expect("change it back");
        let slow = start_check(&mut shell, &path);
        std::fs::remove_file(&path).expect("delete the file");
        deliver(&mut shell, slow);
        assert!(shell.core.active_doc().disk_status.is_announced());
    }

    #[test]
    fn a_file_is_not_read_again_until_it_changes_again() {
        let time = |s| std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(s);
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("a.txt");
        write_with_time(&path, "hello", time(1000));
        let (mut shell, _) = Shell::new();
        open_file(&mut shell, path.to_str().expect("a UTF-8 path"), "hello");
        let reads = start_check(&mut shell, &path).len();
        assert_eq!(reads, 0, "nothing is announced");

        write_with_time(&path, "changed", time(1060));
        check_file(&mut shell, &path);
        assert_ne!(shell.core.active_doc().disk_status, DiskStatus::InSync);
        let reads = start_check(&mut shell, &path).len();
        assert_eq!(reads, 0, "the change is announced");
    }

    #[test]
    fn a_growing_file_is_read_once_and_not_for_each_new_line() {
        // Regression (#309): a log of 8 MB was read again for each line, for as long as the
        // message was shown, and also after "Keep mine".
        for answered in [false, true] {
            let (mut shell, path, dir) = open_a_real_file();
            std::fs::write(&path, "hello\n1").expect("a line");
            let read = start_check(&mut shell, &path);
            assert_eq!(read.len(), 1);
            deliver(&mut shell, read);
            assert!(shell.core.active_doc().disk_status.is_announced());
            if answered {
                let _ = shell.update(keep(&shell));
            }
            for lines in ["hello\n1\n2", "hello\n1\n2\n3", ""] {
                std::fs::write(&path, lines).expect("another line");
                let reads = start_check(&mut shell, &path).len();
                assert_eq!(reads, 0, "{lines:?}, answered: {answered}");
            }
            // The tab still knows its file by another path.
            let folder = dir.path().join("in");
            std::fs::create_dir(&folder).expect("a folder");
            drop_file(&mut shell, &folder.join("..").join("a.txt"));
            assert_eq!(shell.core.docs.len(), 1, "one tab for the file");
            // With the size of the loaded text, it can have its old content back.
            std::fs::write(&path, "hello").expect("the old content");
            check_file(&mut shell, &path);
            let status = shell.core.active_doc().disk_status;
            assert_eq!(status, DiskStatus::InSync, "answered: {answered}");
        }
    }

    #[test]
    fn a_kept_file_that_has_its_old_size_again_is_read_only_once() {
        // After "Keep mine" for a longer file, it can have its old content back when it has the
        // old size. If it does not, it need not be read at each report (#309).
        let (mut shell, path, _dir) = open_a_real_file();
        std::fs::write(&path, "hello, longer").expect("change the file");
        check_file(&mut shell, &path);
        let _ = shell.update(keep(&shell));
        std::fs::write(&path, "jello").expect("the old size, but another text");
        for reads in [1, 0] {
            let read = start_check(&mut shell, &path);
            assert_eq!(read.len(), reads);
            deliver(&mut shell, read);
        }
    }

    #[test]
    fn a_file_that_is_being_read_is_looked_at_again_only_after_that() {
        // Regression (#309): on a slow drive a file was read many times at once.
        let (mut shell, path, _dir) = open_a_real_file();
        std::fs::write(&path, "changed").expect("change the file");
        let slow = start_check(&mut shell, &path);
        assert_eq!(slow.len(), 1);
        write_with_time(&path, "hello", std::time::SystemTime::UNIX_EPOCH);
        for _ in 0..3 {
            assert!(start_check(&mut shell, &path).is_empty(), "read twice");
        }
        // The first read says that the file has changed, and that is no longer so.
        for result in slow {
            update_and_finish(&mut shell, result);
        }
        assert_eq!(shell.core.active_doc().disk_status, DiskStatus::InSync);
        std::fs::write(&path, "changed").expect("change the file");
        assert_eq!(start_check(&mut shell, &path).len(), 1, "checked as before");
    }

    #[test]
    fn a_read_that_never_ends_is_no_obstacle_for_the_next_file_of_the_tab() {
        // The text on a drive that no longer answers is saved to another one. There, changes
        // have to be noticed, and the old file does not matter any more.
        let (mut shell, path, dir) = open_a_real_file();
        std::fs::write(&path, "changed").expect("change the file");
        let hangs = start_check(&mut shell, &path);
        let id = shell.core.active_doc().id;
        let other = dir.path().join("other.txt");
        let to = Some(other.clone());
        update_and_finish(&mut shell, Message::SavePicked { id, path: to });
        assert_eq!(shell.core.active_doc().path, Some(other.clone()));

        std::fs::write(&other, "changed").expect("change the new file");
        check_file(&mut shell, &other);
        assert!(shell.core.active_doc().disk_status.is_announced());
        for result in hangs {
            assert!(finish(shell.update(result)).is_empty(), "nothing to read");
        }
        let status = shell.core.active_doc().disk_status;
        assert!(status.is_announced(), "the old file has no say in that");

        // If the tab gets the old file again, that is looked at like any other.
        let to = Some(path.clone());
        update_and_finish(&mut shell, Message::SavePicked { id, path: to });
        assert_eq!(shell.core.active_doc().disk_status, DiskStatus::InSync);
        std::fs::write(&path, "changed again").expect("change the old file");
        check_file(&mut shell, &path);
        assert!(shell.core.active_doc().disk_status.is_announced());
    }

    #[cfg(unix)]
    #[test]
    fn a_file_that_cannot_be_read_yet_does_not_hold_up_the_others() {
        // A pipe that nobody writes to stands in for a file on a drive that hangs (#309). It
        // comes between the look at the file and the read.
        let (mut shell, slow, dir) = open_a_real_file();
        let other = dir.path().join("other.txt");
        std::fs::write(&other, "changed").expect("write the other file");
        open_file(&mut shell, other.to_str().expect("a UTF-8 path"), "hello");
        std::fs::write(&slow, "changed").expect("change the file");
        let report = first_message_of_a_new_watch(&shell);
        std::fs::remove_file(&slow).expect("take the file away");
        let made = std::process::Command::new("mkfifo").arg(&slow).status();
        assert!(made.expect("mkfifo").success());

        // The slow read ends after ten seconds at the latest, so a failure is no hang.
        let (done, wait) = std::sync::mpsc::channel::<()>();
        let end_of_the_read = std::thread::spawn(move || {
            let _ = wait.recv_timeout(std::time::Duration::from_secs(10));
            std::fs::write(&slow, "at last").expect("let the read end");
        });
        // Like iced's window, this thread starts the reads and asks for what they found.
        let mut found = results(shell.update(report));
        let first = found.next();
        drop(done);
        assert_eq!(found.count(), 1, "the slow one");
        end_of_the_read.join().expect("write into the pipe");
        let Some(Message::DiskChangeObserved { path, .. }) = first else {
            panic!("no result: {first:?}");
        };
        assert_eq!(path, other, "the other file waits");
    }

    #[test]
    fn a_change_during_a_reload_stays_announced() {
        // The file changes again after `Reload` has read it, but before the app has the
        // text. The tab then remembers the time of `count 3` with the hash of `count 2`, so
        // time and size say that nothing has happened (#232).
        let time = |s| std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(s);
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("a.txt");
        write_with_time(&path, "count 1", time(1000));
        let (mut shell, _) = Shell::new();
        open_file(&mut shell, path.to_str().expect("a UTF-8 path"), "count 1");
        write_with_time(&path, "count 2", time(1060));
        check_file(&mut shell, &path);

        let id = shell.core.active_doc().id;
        let reload = Message::Core(core::Message::ReloadFromDisk { id });
        let reloaded = finish(shell.update(reload));
        write_with_time(&path, "count 3", time(1120));
        let checked = start_check(&mut shell, &path);
        deliver(&mut shell, reloaded);
        for result in checked {
            update_and_finish(&mut shell, result);
        }
        assert_eq!(shell.core.active_doc().content(), "count 2");
        assert_ne!(shell.core.active_doc().disk_status, DiskStatus::InSync);

        check_file(&mut shell, &path);
        assert_ne!(shell.core.active_doc().disk_status, DiskStatus::InSync);
    }

    #[test]
    fn a_change_that_keeps_the_size_is_announced_even_if_the_file_is_just_being_loaded() {
        // Regression (#384): the tab remembered the time of `count 3` with the content of
        // `count 2`. So nothing was announced, and a save overwrote it without asking.
        let time = |s| std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(s);
        type Load = fn(&Shell, &Path) -> Message;
        let loads: [(&str, Load); 3] = [
            ("opening", |_, path| Message::FileDropped(path.into())),
            ("Reload", |shell, _| {
                Message::Core(core::Message::ReloadFromDisk {
                    id: shell.core.active_doc().id,
                })
            }),
            ("Reopen as", |_, _| {
                Message::Core(core::Message::ReopenAs("Windows-1252".into()))
            }),
        ];
        for (what, load) in loads {
            // The watch reports the change before or after the app has the text.
            for reported_before in [false, true] {
                let dir = tempfile::tempdir().expect("tempdir");
                let path = dir.path().join("a.txt");
                write_with_time(&path, "count 1", time(1000));
                let (mut shell, _) = Shell::new();
                if what != "opening" {
                    drop_file(&mut shell, &path);
                }
                write_with_time(&path, "count 2", time(1060));
                let read = finish(shell.update(load(&shell, &path)));
                write_with_time(&path, "count 3", time(1120));
                if reported_before {
                    check_file(&mut shell, &path);
                }
                for message in read {
                    update_and_finish(&mut shell, message);
                }
                if what == "opening" {
                    start_watch(&mut shell);
                } else if !reported_before {
                    check_file(&mut shell, &path);
                }
                let doc = shell.core.active_doc();
                assert_eq!(doc.content(), "count 2", "{what}");
                assert!(
                    doc.disk_status.is_announced(),
                    "{what}, reported before: {reported_before}"
                );
            }
        }
    }

    /// A watch over the files of `shell` starts. Its messages arrive in the channel.
    fn messages_of_a_new_watch(shell: &Shell) -> std::sync::mpsc::Receiver<Message> {
        use iced::futures::executor::block_on_stream;
        let worker = watch_worker(&shell.watched);
        let (sender, messages) = std::sync::mpsc::channel();
        std::thread::spawn(move || block_on_stream(worker).try_for_each(|m| sender.send(m).ok()));
        messages
    }

    /// The first message of a new watch over the files of `shell`. Nothing has to happen to
    /// them for it. The limit is much longer than needed, for slow machines.
    fn first_message_of_a_new_watch(shell: &Shell) -> Message {
        messages_of_a_new_watch(shell)
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("a new watch reports something at once")
    }

    /// A watch over the files of `shell` starts, and the app checks what it has to.
    fn start_watch(shell: &mut Shell) {
        let first = first_message_of_a_new_watch(shell);
        let results = finish(shell.update(first));
        deliver(shell, results);
    }

    #[test]
    fn a_change_right_before_a_new_watch_is_announced() {
        // Regression (#343): the old watch ended before it had reported the change, the new
        // one did not know about it, and the next save overwrote it without asking.
        type Act = fn(&mut Shell, &Path);
        let acts: [(&str, Act); 3] = [
            ("closing a tab", |shell, _| {
                let _ = shell.update(close_tab(shell, 1));
            }),
            ("opening a file", |shell, dir| {
                let path = dir.join("new.txt");
                std::fs::write(&path, "new").expect("write the file");
                open_file(shell, path.to_str().expect("a UTF-8 path"), "new");
            }),
            ("saving under a new name", |shell, dir| {
                let id = shell.core.docs[1].id;
                let path = Some(dir.join("new.txt"));
                let saved = finish(shell.update(Message::SavePicked { id, path }));
                deliver(shell, saved);
            }),
        ];
        for (what, act) in acts {
            for deleted in [false, true] {
                let (mut shell, path, dir) = open_a_real_file();
                let other = dir.path().join("other.txt");
                std::fs::write(&other, "other").expect("seed the file");
                open_file(&mut shell, other.to_str().expect("a UTF-8 path"), "other");
                let old_watch = Arc::clone(&shell.watched);

                if deleted {
                    std::fs::remove_file(&path).expect("delete the file");
                } else {
                    std::fs::write(&path, "changed").expect("change the file");
                }
                act(&mut shell, dir.path());
                assert_ne!(old_watch, shell.watched, "{what} starts a new watch");
                start_watch(&mut shell);

                let announced = |doc: &core::Document| doc.disk_status.is_announced();
                let others = &shell.core.docs[1..];
                assert!(!others.iter().any(announced), "only one after {what}");
                let _ = shell.update(Message::TabSelected(0));
                let _ = shell.update(Message::Edit(paste("mine, ")));
                let _ = shell.update(Message::Core(core::Message::SaveRequested));
                assert!(
                    shell.asks_to_overwrite().is_some(),
                    "a save asks after {what} (deleted: {deleted})"
                );
            }
        }
    }

    #[test]
    fn a_change_while_the_file_is_loaded_is_announced() {
        // Regression (#343): the watch over a file only starts when its text is in the tab.
        // For a very large file that takes seconds.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("a.txt");
        std::fs::write(&path, "changed").expect("change the file");
        let (mut shell, _) = Shell::new();
        open_file(&mut shell, path.to_str().expect("a UTF-8 path"), "hello");
        start_watch(&mut shell);
        assert!(shell.core.active_doc().disk_status.is_announced());
    }

    #[cfg(unix)]
    #[test]
    fn save_as_onto_a_link_is_announced_for_the_file_behind_it() {
        // Regression (#343): the tab of `a.txt` said nothing, and its next save overwrote
        // what the other tab had written.
        let (mut shell, path, dir) = open_a_real_file();
        let link = dir.path().join("link.txt");
        std::os::unix::fs::symlink(&path, &link).expect("symlink link.txt -> a.txt");
        let _ = shell.update(Message::Core(core::Message::NewTab));
        let _ = shell.update(Message::Edit(paste("second")));
        let id = shell.core.active_doc().id;
        let path = Some(link);
        let saved = finish(shell.update(onto_an_open_file(Message::SavePicked { id, path })));
        deliver(&mut shell, saved);
        start_watch(&mut shell);

        let announced = shell.core.docs.iter().map(|d| d.disk_status.is_announced());
        assert_eq!(announced.collect::<Vec<_>>(), [true, false]);
    }

    /// Whether the active tab gets to `wanted` with what the watch reports, within twenty
    /// seconds. The other program does `change` again every second, because on macOS a report
    /// can still be about the file as it was before (#324).
    fn watch_until(
        shell: &mut Shell,
        messages: &std::sync::mpsc::Receiver<Message>,
        change: impl Fn(),
        wanted: impl Fn(DiskStatus) -> bool,
    ) -> bool {
        (0..20).any(|_| {
            change();
            if let Ok(message) = messages.recv_timeout(std::time::Duration::from_secs(1)) {
                let results = finish(shell.update(message));
                deliver(shell, results);
            }
            wanted(shell.core.active_doc().disk_status)
        })
    }

    /// A watch over the files of `shell` starts, and its first look finds nothing new.
    fn watch_in_sync(shell: &mut Shell) -> std::sync::mpsc::Receiver<Message> {
        let messages = messages_of_a_new_watch(shell);
        let limit = std::time::Duration::from_secs(10);
        let first = messages.recv_timeout(limit).expect("the first look");
        let results = finish(shell.update(first));
        assert!(results.is_empty(), "nothing has changed yet");
        messages
    }

    #[test]
    fn a_watch_goes_on_after_its_first_look() {
        let (mut shell, path, _dir) = open_a_real_file();
        let messages = watch_in_sync(&mut shell);
        // If the watch had ended, new ones would start all the time, each with a first look.
        // On macOS a late event can still lead to a report (#324).
        let second = std::time::Duration::from_secs(1);
        let more = std::iter::from_fn(|| messages.recv_timeout(second).ok());
        assert!(
            more.take(10).count() < 10,
            "nothing happens, but the app looks"
        );

        let change = || std::fs::write(&path, "changed").expect("change the file");
        assert!(
            watch_until(&mut shell, &messages, change, |now| now.is_announced()),
            "a change after the first look is announced"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_change_in_a_folder_that_may_not_be_listed_is_announced() {
        // Regression (#522): nothing was announced.
        use std::os::unix::fs::PermissionsExt;
        let (mut shell, path, dir) = open_a_real_file();
        let mode = |mode| std::fs::set_permissions(dir.path(), PermissionsExt::from_mode(mode));
        mode(0o311).expect("a folder that may not be listed");
        let messages = watch_in_sync(&mut shell);
        let change = || std::fs::write(&path, "changed").expect("change the file");
        let announced = |now: DiskStatus| now.is_announced();
        let seen = watch_until(&mut shell, &messages, change, announced);
        mode(0o755).expect("so that it can be deleted");
        assert!(seen);
    }

    #[test]
    fn a_folder_that_was_deleted_and_made_again_is_watched_again() {
        // Regression (#414): `git checkout` of a branch without the folder, and back. The new
        // folder was not watched, so the next change was overwritten without a question.
        let dir = tempfile::tempdir().expect("tempdir");
        let folder = dir.path().join("in");
        let path = folder.join("a.txt");
        let make = || {
            // On Windows the old folder can stay for a moment, until its watch has ended.
            let made = (0..100).any(|_| {
                std::fs::create_dir(&folder).is_ok() || {
                    std::thread::sleep(std::time::Duration::from_millis(100));
                    false
                }
            });
            assert!(made, "make the folder");
            std::fs::write(&path, "hello").expect("write the file");
        };
        make();
        // The folder is back before the app has seen that it was gone, or long after that.
        for seen in [false, true] {
            let (mut shell, _) = Shell::new();
            open_file(&mut shell, path.to_str().expect("a UTF-8 path"), "hello");
            let messages = watch_in_sync(&mut shell);
            // The clock for the time of a folder can stand still for up to 16 ms. A folder made
            // again before it goes on can look like the old one.
            std::thread::sleep(std::time::Duration::from_millis(50));
            std::fs::remove_dir_all(&folder).expect("delete the folder");
            if seen {
                let gone = |now| matches!(now, DiskStatus::Gone { .. });
                assert!(watch_until(&mut shell, &messages, || (), gone), "gone");
            }
            make();
            let in_sync = |now| now == DiskStatus::InSync;
            assert!(watch_until(&mut shell, &messages, || (), in_sync), "back");

            // The first change may still be found by the report that the folder was deleted.
            for content in ["changed", "changed again"] {
                let change = || std::fs::write(&path, content).expect("change the file");
                assert!(
                    watch_until(&mut shell, &messages, change, |now| now.is_announced()),
                    "{content} (the app saw that the folder was gone: {seen})"
                );
                let id = shell.core.active_doc().id;
                update_and_finish(
                    &mut shell,
                    Message::Core(core::Message::ReloadFromDisk { id }),
                );
            }
            std::fs::write(&path, "hello").expect("the old content again");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_file_on_a_drive_that_is_back_is_not_overwritten_after_keep_in_editor() {
        // Regression (#414): a drive is mounted on a folder that stays when the drive is gone.
        // Nothing reports that the drive is back, and a save overwrote what another computer
        // had written. Here the folder above changes its name, which is not reported either.
        let dir = tempfile::tempdir().expect("tempdir");
        let [mounted, drive] = ["mounted", "drive"].map(|name| dir.path().join(name));
        for top in [&mounted, &drive] {
            std::fs::create_dir_all(top.join("in")).expect("make the folders");
        }
        std::fs::write(drive.join("in/a.txt"), "theirs").expect("write the file");
        let path = mounted.join("in/a.txt");
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, path.to_str().expect("a UTF-8 path"), "hello");

        let messages = messages_of_a_new_watch(&shell);
        let gone = |now| matches!(now, DiskStatus::Gone { .. });
        assert!(watch_until(&mut shell, &messages, || (), gone), "gone");
        let _ = shell.update(keep(&shell));
        // By then the app has looked at all folders again.
        std::thread::sleep(watch::POLL_INTERVAL * 3 / 2);
        std::fs::rename(&mounted, dir.path().join("empty")).expect("make room");
        std::fs::rename(&drive, &mounted).expect("the drive is back");
        let announced = |now: DiskStatus| now.is_announced();
        assert!(watch_until(&mut shell, &messages, || (), announced));

        let _ = shell.update(Message::Edit(paste("mine, ")));
        let saved = finish(shell.update(Message::Core(core::Message::SaveRequested)));
        deliver(&mut shell, saved);
        assert_eq!(overwrite_question(&shell), Some(id));
        let text = std::fs::read_to_string(&path).expect("read the file");
        assert_eq!(text, "theirs");
    }

    #[cfg(unix)]
    #[test]
    fn the_file_that_a_link_leads_to_later_is_watched() {
        // Regression (#355): after the link was pointed at a file in a third folder, changes to
        // that file were not noticed. If a folder on the way was the link, not even the new
        // file was, and never if it had the same time and size.
        for (open, link, target, file) in [
            ("home/a.txt", "home/a.txt", "../NAME/a.txt", "NAME/a.txt"),
            ("home/now/a.txt", "home/now", "../NAME", "NAME/a.txt"),
            ("home/a.txt", "home/a.txt", "NAME.txt", "home/NAME.txt"),
        ] {
            let dir = tempfile::tempdir().expect("tempdir");
            for folder in ["home", "one", "two"] {
                std::fs::create_dir(dir.path().join(folder)).expect("make a folder");
            }
            let file = |name: &str| dir.path().join(file.replace("NAME", name));
            for name in ["one", "two"] {
                write_with_time(&file(name), name, std::time::UNIX_EPOCH);
            }
            let link = dir.path().join(link);
            let lead_to = |name: &str| {
                let _ = std::fs::remove_file(&link);
                let target = target.replace("NAME", name);
                std::os::unix::fs::symlink(target, &link).expect("make the link");
            };

            lead_to("one");
            let (mut shell, _) = Shell::new();
            let path = dir.path().join(open);
            let id = open_file(&mut shell, path.to_str().expect("a UTF-8 path"), "one");
            let messages = watch_in_sync(&mut shell);
            lead_to("two");
            assert!(
                watch_until(&mut shell, &messages, || (), |now| now.is_announced()),
                "{open} is another file now"
            );
            let reloaded =
                finish(shell.update(Message::Core(core::Message::ReloadFromDisk { id })));
            deliver(&mut shell, reloaded);
            assert_eq!(shell.core.active_doc().content(), "two");

            let change = || std::fs::write(file("two"), "changed").expect("change the file");
            assert!(
                watch_until(&mut shell, &messages, change, |now| now.is_announced()),
                "a change to the new file behind {open} is announced"
            );
            // Only the first look of a watch reads files whose time and size are the same.
            let second = std::time::Duration::from_secs(1);
            let as_usual = (0..20).any(|_| {
                change();
                let report = messages.recv_timeout(second);
                matches!(
                    report,
                    Ok(Message::DiskEvent {
                        may_be_others: false,
                        ..
                    })
                )
            });
            assert!(as_usual, "each report reads all files");
        }
    }

    #[test]
    fn a_new_watch_does_not_repeat_what_was_answered() {
        type Change = fn(&Path);
        let changes: [(&str, Change); 2] = [
            ("Keep mine", |path| {
                std::fs::write(path, "changed").expect("change the file")
            }),
            ("Keep in editor", |path| {
                std::fs::remove_file(path).expect("delete the file")
            }),
        ];
        for (answer, change) in changes {
            let (mut shell, path, _dir) = open_a_real_file();
            change(&path);
            start_watch(&mut shell);
            assert!(shell.core.active_doc().disk_status.is_announced());
            let _ = shell.update(keep(&shell));
            start_watch(&mut shell);
            let status = shell.core.active_doc().disk_status;
            assert!(!status.is_announced(), "{answer} holds");
        }
    }

    #[test]
    fn every_changed_file_is_announced() {
        // All open files change at once, as after switching to another branch in Git.
        let (mut shell, first, dir) = open_a_real_file();
        let second = dir.path().join("b.txt");
        open_file(&mut shell, second.to_str().expect("a UTF-8 path"), "hello");
        std::fs::write(&first, "changed").expect("change the file");
        std::fs::write(&second, "changed").expect("change the other file");
        start_watch(&mut shell);
        assert!(shell.core.docs.iter().all(|d| d.disk_status.is_announced()));
    }

    #[test]
    fn a_change_that_keeps_the_size_is_announced() {
        let time = |s| std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(s);
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("a.txt");
        write_with_time(&path, "hello", time(1000));
        let (mut shell, _) = Shell::new();
        open_file(&mut shell, path.to_str().expect("a UTF-8 path"), "hello");
        write_with_time(&path, "jello", time(1060));
        start_watch(&mut shell);
        assert!(shell.core.active_doc().disk_status.is_announced());
    }

    #[test]
    fn a_new_watch_does_not_announce_our_own_save() {
        // The new watch looks at the file while the app is still writing it. The save is done
        // before the app hears of that, or before the check that follows has read the file.
        for checked in [false, true] {
            let (mut shell, path, _dir) = open_a_real_file();
            let _ = shell.update(Message::Edit(paste("!")));
            let saved = finish(shell.update(Message::Core(core::Message::SaveRequested)));
            std::fs::write(&path, "!h").expect("the part that is written so far");
            let first = first_message_of_a_new_watch(&shell);
            std::fs::write(&path, "!hello").expect("the rest of it");
            let late = if checked {
                let check = shell.update(first);
                deliver(&mut shell, saved);
                finish(check)
            } else {
                deliver(&mut shell, saved);
                finish(shell.update(first))
            };
            deliver(&mut shell, late);
            let status = shell.core.active_doc().disk_status;
            assert_eq!(status, DiskStatus::InSync, "checked before: {checked}");
        }
    }

    #[test]
    fn a_save_that_makes_a_missing_file_again_is_not_followed_by_gone() {
        // Regression (#328): the watch finds the file gone, but the app has saved it before it
        // hears of that. Then it said for a moment that the file was deleted.
        let (mut shell, path, _dir) = open_a_real_file();
        std::fs::remove_file(&path).expect("delete the file");
        let gone = first_message_of_a_new_watch(&shell);
        std::fs::write(&path, "hello").expect("make it again");
        let _ = shell.update(Message::Edit(paste("!")));
        let saved = finish(shell.update(Message::Core(core::Message::SaveRequested)));
        deliver(&mut shell, saved);

        let check = shell.update(gone);
        assert_eq!(shell.core.active_doc().disk_status, DiskStatus::InSync);
        let looked = finish(check);
        deliver(&mut shell, looked);
        assert_eq!(shell.core.active_doc().disk_status, DiskStatus::InSync);
    }

    #[test]
    fn a_report_does_not_make_the_window_wait_for_the_drive() {
        // On a drive that no longer answers, one look can take a minute (#424). So the
        // window's thread goes by what the watch has seen. Here the file is not like that any
        // more, so another look would come to something else.
        let (mut shell, path, _dir) = open_a_real_file();
        let as_known = first_message_of_a_new_watch(&shell);
        std::fs::write(&path, "changed").expect("change the file");
        let changed = first_message_of_a_new_watch(&shell);
        std::fs::remove_file(&path).expect("delete the file");
        let gone = first_message_of_a_new_watch(&shell);
        std::fs::write(&path, "hello").expect("the file is back");

        assert!(finish(shell.update(as_known)).is_empty(), "no check");
        let check = shell.update(gone);
        assert_eq!(shell.core.active_doc().disk_status, DiskStatus::InSync);
        assert!(!finish(check).is_empty(), "the file is looked at again");
        let _check = shell.update(changed);
        assert_eq!(shell.core.active_doc().disk_status, DiskStatus::InSync);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_new_watch_announces_nothing_for_a_pipe_or_a_system_file_that_stays_the_same() {
        // `notepad-extra <(git diff)` opens a pipe, which is empty once it has been read. The
        // size of a file such as `/proc/version` is 0, whatever is in it.
        use std::io::Write;
        use std::os::fd::AsRawFd;
        let (reader, mut writer) = std::io::pipe().expect("a pipe");
        writer.write_all(b"hello").expect("write into the pipe");
        drop(writer);
        for path in [
            format!("/dev/fd/{}", reader.as_raw_fd()),
            "/proc/version".to_string(),
        ] {
            let (mut shell, _) = Shell::new();
            let opened = PathBuf::from(&path);
            let result = core::io::read_file_bytes(&opened);
            let _ = shell.update(file_read(opened, result));
            assert!(!shell.core.active_doc().content().is_empty());
            start_watch(&mut shell);
            // A watch that had to start again reads the files (#355), but not a pipe.
            let again = Message::DiskEvent {
                looks: watch::look_at(vec![path.clone().into()]),
                may_be_others: true,
            };
            let results = finish(shell.update(again));
            deliver(&mut shell, results);
            assert!(
                !shell.core.active_doc().disk_status.is_announced(),
                "{path}"
            );
        }
    }

    #[test]
    fn the_watched_files_are_those_of_the_open_titled_tabs() {
        let (mut shell, _) = Shell::new();
        // The first tab has no file, so there is nothing to watch and no watcher runs.
        assert!(shell.watched.is_empty());
        open_file(&mut shell, "/tmp/a.txt", "a");
        assert_eq!(&shell.watched[..], [PathBuf::from("/tmp/a.txt")]);
        // With a second file the list is longer. iced tells the subscriptions apart by
        // this list, so it starts a new watcher for both files.
        let _ = shell.update(file_read("/tmp/b.txt", read_as(b"b")));
        assert_eq!(
            &shell.watched[..],
            [PathBuf::from("/tmp/a.txt"), PathBuf::from("/tmp/b.txt")]
        );
    }

    #[test]
    fn the_app_listens_to_the_watch_as_soon_as_a_file_is_open() {
        let (mut shell, _) = Shell::new();
        let without_a_file = shell.subscription().units();
        assert_eq!(
            without_a_file, 1,
            "only to keys, the pointer and the window"
        );
        open_file(&mut shell, "/tmp/a.txt", "a");
        assert_eq!(shell.subscription().units(), without_a_file + 1);
    }

    #[test]
    fn the_watched_set_is_shared_until_a_tab_changes_it() {
        // iced asks for `subscription()` after every update (#126). While the open
        // files stay the same, the list has to be the very same `Arc`. As soon as they
        // change, there has to be a new one with the new files.
        let (mut shell, _) = Shell::new();
        open_file(&mut shell, "/tmp/a.txt", "a");
        let before = Arc::clone(&shell.watched);
        let _ = shell.update(Message::Edit(paste("more")));
        let _ = shell.update(Message::Core(core::Message::NewTab)); // untitled: nothing new to watch
        assert!(
            Arc::ptr_eq(&before, &shell.watched),
            "an edit or a tab without a file must not make the list of watched files again"
        );
        let _ = shell.update(file_read("/tmp/b.txt", read_as(b"b")));
        assert!(
            !Arc::ptr_eq(&before, &shell.watched),
            "a new tab with a file must be watched too"
        );
        assert_eq!(
            &shell.watched[..],
            [PathBuf::from("/tmp/a.txt"), PathBuf::from("/tmp/b.txt")]
        );
        // Closing `b.txt` (tab 2, which has no unsaved changes, so nothing asks) makes
        // the list shorter again. `a.txt` is still open, with its edits.
        let _ = shell.update(close_tab(&shell, 2));
        assert_eq!(shell.core.docs.len(), 2, "the clean tab closed");
        assert_eq!(&shell.watched[..], [PathBuf::from("/tmp/a.txt")]);
    }
}

#[cfg(test)]
mod ui_tests {
    use super::*;
    use crate::test_support::{ui::checked, ui::*, *};
    use crate::text_editor;
    use iced_test::simulator;
    use notepad_core::io::NotSaved;

    // ---- External-change watch (#51) ----

    #[test]
    fn a_file_that_was_only_partly_saved_is_not_offered_to_reload() {
        // Regression (#503): the app said that the file had changed on disk.
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, "/tmp/a.txt", "old");
        let _ = shell.update(Message::Edit(paste("much longer ")));
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        let failed = Err(NotSaved::Partly {
            message: "Failed to save file: full".into(),
            what: "The disk is full".into(),
        });
        let _ = shell.update(file_saved(id, "/tmp/a.txt", "much longer old", failed));
        let _ = shell.update(checked(&shell, Some(changed_meta())));
        let says = "The disk is full, so \u{201c}a.txt\u{201d} was only partly saved. \
                    Save it somewhere else, or your changes will be lost.";
        let mut ui = simulator(shell.view());
        assert!(ui.find(says).is_ok());
        assert!(ui.find("Save As\u{2026}").is_ok());
        assert!(ui.find("Reload").is_err() && ui.find("Keep mine").is_err());
        drop(ui);
        saved(&mut shell, id, "/tmp/b.txt", changed_meta());
        assert!(simulator(shell.view()).find(says).is_err());
    }

    #[test]
    fn disk_changed_bar_keep_mine_button_dismisses_it() {
        // Regression (#329): the bar came back with the next line in a log.
        let (mut shell, _) = shell_with_disk_change("/tmp/note.log");
        let mut ui = after_the_pause(simulator(shell.view()));
        // The bar has to be there, with both choices.
        assert!(
            ui.find("Reload").is_ok(),
            "the disk-changed bar offers Reload"
        );
        ui.click("Keep mine").expect("the Keep mine button");
        send(ui.into_messages(), &mut shell);
        for len in [9, 10, 11] {
            let grown = DiskMeta {
                modified: None,
                len,
                hash: len,
            };
            let _ = shell.update(checked(&shell, Some(grown)));
            assert!(simulator(shell.view()).find("Reload").is_err());
        }

        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        assert!(shell.asks_to_overwrite().is_some(), "the save asks");
    }

    #[test]
    fn deleted_file_bar_keep_in_editor_button_dismisses_it() {
        // Regression (#278): the bar came back with the next change in the folder.
        // The file must really not be there, so it is one in an empty folder.
        let dir = tempfile::tempdir().expect("tempdir");
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read(dir.path().join("a.txt"), read_as(b"hello")));
        let _ = shell.update(checked(&shell, None));

        let mut ui = after_the_pause(simulator(shell.view()));
        ui.click("Keep in editor")
            .expect("the Keep in editor button");
        send(ui.into_messages(), &mut shell);
        let _ = shell.update(checked(&shell, None));
        assert!(simulator(shell.view()).find("Keep in editor").is_err());

        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        assert!(shell.asks_to_overwrite().is_none(), "the save asks nothing");
    }

    #[test]
    fn disk_changed_bar_buttons_answer_for_the_file_that_the_bar_names() {
        // Every button of the three bars, in each of two tabs (#393, #447).
        let answers_to = |shell: &Shell, buttons: Vec<(&str, Message)>| {
            for (label, answer) in buttons {
                let mut ui = after_the_pause(simulator(shell.view()));
                ui.click(label).expect(label);
                let messages: Vec<Message> = ui.into_messages().collect();
                assert_eq!(format!("{messages:?}"), format!("{:?}", [answer]));
            }
        };
        let (mut shell, _) = Shell::new();
        for path in ["/tmp/first.txt", "/tmp/second.txt"] {
            let _ = shell.update(file_read(path, read_as(b"hello")));
        }
        for tab in [0, 1] {
            let _ = shell.update(Message::TabSelected(tab));
            let id = shell.core.docs[tab].id;
            let reload = || Message::Core(core::Message::ReloadFromDisk { id });
            let save_as = ("Save As\u{2026}", Message::SaveTabAs(id));

            let changed = DiskMeta {
                modified: None,
                len: 9,
                hash: 9,
            };
            let _ = shell.update(checked(&shell, Some(changed)));
            answers_to(
                &shell,
                vec![("Reload", reload()), ("Keep mine", keep(&shell))],
            );

            let typed = text_editor::Edit::Insert('!');
            let _ = shell.update(Message::Edit(text_editor::Action::Edit(typed)));
            answers_to(
                &shell,
                vec![
                    ("Reload", reload()),
                    ("Keep mine", keep(&shell)),
                    save_as.clone(),
                ],
            );

            let _ = shell.update(checked(&shell, None));
            answers_to(&shell, vec![save_as, ("Keep in editor", keep(&shell))]);
        }
    }

    /// Whether the window of `shell` says this.
    fn says(shell: &Shell, words: &str) -> bool {
        simulator(shell.view()).find(words).is_ok()
    }

    #[cfg(unix)]
    const UNREADABLE: &str =
        "\u{201c}a.txt\u{201d} is there but cannot be read. Your text is kept here.";
    const GONE_WORDS: &str =
        "\u{201c}a.txt\u{201d} was deleted or moved on disk. Your text is kept here.";

    #[cfg(unix)]
    #[test]
    fn a_file_that_cannot_be_read_is_announced_once_however_it_grows() {
        // Regression (#519): the window said that the file was deleted, and after "Keep in
        // editor" it said so again with each new line of a log.
        use std::io::Write;
        use std::os::unix::fs::PermissionsExt;
        let (mut shell, path, _dir) = open_a_real_file();
        let mode = |mode| std::fs::set_permissions(&path, PermissionsExt::from_mode(mode));
        // Another program may write to the file, but the app may not read it.
        mode(0o222).expect("take the right to read away");
        if std::fs::File::open(&path).is_ok() {
            return; // root may read it all the same
        }
        let append = || {
            let log = std::fs::OpenOptions::new().append(true).open(&path);
            log.and_then(|mut log| log.write_all(b"a line\n"))
                .expect("write a line");
        };
        append();
        check_file(&mut shell, &path);
        assert!(says(&shell, UNREADABLE));

        let mut ui = after_the_pause(simulator(shell.view()));
        ui.click("Keep in editor")
            .expect("the Keep in editor button");
        send(ui.into_messages(), &mut shell);
        for _ in 0..3 {
            append();
            check_file(&mut shell, &path);
            assert!(!shell.core.active_doc().disk_status.is_announced());
        }
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        assert!(shell.asks_to_overwrite().is_some(), "the save asks");

        mode(0o644).expect("the app may read it again");
        check_file(&mut shell, &path);
        assert!(shell.core.active_doc().disk_status.is_announced());
    }

    #[test]
    fn a_folder_in_the_place_of_the_file_is_not_a_file_that_cannot_be_read() {
        let (mut shell, path, _dir) = open_a_real_file();
        std::fs::remove_file(&path).expect("delete the file");
        std::fs::create_dir(&path).expect("make a folder");
        check_file(&mut shell, &path);
        assert!(says(&shell, GONE_WORDS));
    }

    #[test]
    fn keep_in_editor_does_not_answer_a_message_that_has_other_words_by_now() {
        // The user has read that the file cannot be read, and then it is deleted.
        let (mut shell, _path, _dir) = open_a_real_file();
        let id = shell.core.active_doc().id;
        let found = |look| {
            let meta = Err(look);
            Message::Core(core::Message::DiskChanged { id, meta })
        };
        let _ = shell.update(found(Ok((None, 5))));
        let answer = keep(&shell);
        let _ = shell.update(found(GONE));
        let _ = shell.update(answer);
        assert!(says(&shell, GONE_WORDS));
    }

    #[test]
    fn the_recommended_answer_is_the_first_in_the_disk_changed_bar() {
        let (mut shell, _) = shell_with_disk_change("/tmp/note.txt");
        assert_eq!(
            from_the_left(&shell, &["Keep mine", "Reload"]),
            ["Reload", "Keep mine"]
        );
        // Now "Reload" loses the letter, so it is no longer the recommended one (#243).
        let typed = text_editor::Edit::Insert('!');
        let _ = shell.update(Message::Edit(text_editor::Action::Edit(typed)));
        assert_eq!(
            from_the_left(&shell, &["Reload", "Keep mine", "Save As\u{2026}"]),
            ["Keep mine", "Reload", "Save As\u{2026}"]
        );
    }

    #[test]
    fn disk_changed_bar_reload_button_loads_the_file_again() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("note.txt");
        std::fs::write(&path, "old").expect("seed file");
        let (mut shell, _) = Shell::new();
        update_and_finish(&mut shell, Message::FileDropped(path.clone()));
        // Another program changes the file, and the watcher reports that. One byte is
        // not valid UTF-8. The file still has to load, as it would when opened.
        std::fs::write(&path, b"changed \xFF").expect("change the file");
        update_and_finish(&mut shell, watched(&path));
        assert_eq!(shell.active_editor().text(), "old", "nobody has asked yet");

        let mut ui = after_the_pause(simulator(shell.view()));
        ui.click("Reload").expect("the Reload button");
        send_and_finish(ui.into_messages(), &mut shell);
        assert_eq!(shell.active_editor().text(), "changed ÿ");
        // The next change has to be noticed as well, so the tab remembers this one.
        let doc = shell.core.active_doc();
        assert_eq!(doc.disk_status, DiskStatus::InSync);
        assert_eq!(doc.disk_meta().map(|disk| disk.len), Some(9));
    }
}
