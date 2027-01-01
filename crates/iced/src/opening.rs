//! How files get into the app (#616): the open dialog, the files named at the start and
//! files that are dropped, with the overlay, and how a file is read and taken into a tab,
//! also when it is read again.
//!
//! Not here: the question before a large file is loaded and what its answers do are in
//! `questions.rs`. What happens when another program changes an open file is in
//! `outside_changes.rs`.

use super::{Chrome, Message, PendingLoad, Question, Shell, core, look_at_file, on_own_thread};
use crate::large_file::why_large;
use crate::questions::{is_pipe_like, loses_edits};
use crate::theme;
use iced::widget::container;
use iced::{Element, Fill, Task};
use notepad_core::{DiskMeta, FileToRead};
use std::path::{Path, PathBuf};

/// The text of a file, the encoding it had, whether some bytes could not be read, and what the
/// file looked like.
pub(super) type FileText = (String, core::FileEncoding, bool, DiskMeta);

/// Turn what was read from `file` into its text. For a large file whose encoding has to be
/// guessed, that takes 0.1 s or more (ADR-0259), so do it where the file is read.
pub(super) fn decode(
    file: &FileToRead,
    read: Result<(DiskMeta, Vec<u8>), String>,
) -> Result<FileText, String> {
    let (disk, bytes) = read?;
    // This takes the bytes over, so that valid UTF-8, the usual case, is not copied (#126).
    let (content, encoding, lossy) = file.decode.decode(bytes)?;
    Ok((content, encoding, lossy, disk))
}

impl Shell {
    /// Open the files from the command line, one tab for each file (#92). The `.desktop`
    /// entry's `Exec=notepad-extra %F` and the man page's `FILE…` promise it. Each goes
    /// through [`Message::FileRead`], like one that is dropped (#42). So a path that
    /// cannot be read (missing, a folder, no permission) opens no tab, and the status
    /// bar shows the error. An empty argument, or one that begins with `-`, is left out
    /// ([`arg_names_a_file`]).
    ///
    /// The files are read *one after the other*, in the order given. With a `Task` for
    /// each, the tabs would be in the order in which the reads happen to finish
    /// (ADR-0047).
    pub(super) fn open_startup_files(&mut self, paths: Vec<PathBuf>) -> Task<Message> {
        let tasks: Vec<Task<Message>> = paths
            .into_iter()
            // Leave out what a launcher adds, before reading, so that an ordinary start
            // shows no error.
            .filter(|path| arg_names_a_file(path))
            .map(|path| {
                // A drop and the picker give the full path. A tab is found by it before
                // the file is read (ADR-0221), and some languages by the folder (ADR-0288).
                let file = FileToRead::opening(std::path::absolute(&path).unwrap_or(path));
                let result = decode(&file, core::io::read_file_bytes(&file.path));
                self.dispatch(Message::FileRead { file, result })
            })
            .collect();
        Task::batch(tasks)
    }

    /// Open the file at `path`, or go to its tab if it is open (ADR-0221). The watch does
    /// not see every change, so the file of that tab is checked now, as if the watch had
    /// reported it. Otherwise the tab could show an older text without saying so.
    pub(super) fn open(&mut self, path: PathBuf) -> Task<Message> {
        let check = look_at_file(Some(path.clone()));
        let open = self.apply_core(core::Message::OpenPathChosen(path));
        // With `Task::batch` the file could be read on the window's thread, and a slow
        // drive would freeze the window. iced polls a batch again at once if one of its
        // tasks has nothing to do, and an open file is not read.
        check.chain(open)
    }

    /// The path of the tab that has the file at `path`. The tab may have opened it by
    /// another path, for example through a link. The disk is asked for the real path only
    /// of a tab for which a file with this time and size would be nothing new (ADR-0221).
    fn open_path_of(&self, path: &Path) -> Option<PathBuf> {
        if self.core.tab_of(path).is_some() {
            return Some(path.to_path_buf());
        }
        let now = core::io::look_of(std::fs::metadata(path));
        let file_of = |d: &core::Document| {
            let (file, _) = self.core.save_target(d.id)?;
            // While a tab is being saved elsewhere, it knows nothing about that file.
            let can_be_it = d.path.as_deref() != Some(file) || d.nothing_new(now);
            can_be_it.then(|| file.to_path_buf())
        };
        let mut same = self.core.docs.iter().filter_map(file_of).peekable();
        same.peek()?;
        let file = path.canonicalize().ok()?;
        same.find(|open| open.canonicalize().is_ok_and(|open| open == file))
    }

    /// The place of the question about opening the file at `path`, if there is one already
    /// (#410), by this path or by another one (ADR-0221). By another path only if the file has
    /// the same time, size and contents, so that the disk is not asked about every file that
    /// waits.
    fn waits_to_open(&self, path: &Path, disk: DiskMeta) -> Option<usize> {
        let real = |path: &Path| path.canonicalize().ok();
        self.questions.iter().position(|question| match question {
            Question::Load(p) if p.file.tab.is_none() => {
                p.file.path == path
                    || p.disk == disk
                        && real(&p.file.path).is_some_and(|open| Some(open) == real(path))
            }
            _ => false,
        })
    }

    /// Read a file and send its text as [`Message::FileRead`]. A file from the open dialog, a
    /// dropped one (#42) and one that a tab needs again all come this way. If the task is
    /// chained behind another one, as in [`Shell::open`], this happens in the background.
    pub(super) fn read_file(file: FileToRead) -> Task<Message> {
        // On a thread of its own, as a save is (#353, #396): iced's pool has one thread per
        // processor, and the shortcuts need one of them.
        Task::future(async move {
            let kept = file.clone();
            let read = on_own_thread(move || {
                let bytes = core::io::read_file_bytes(&file.path);
                decode(&file, bytes)
            });
            let error = "Failed to read file: the read could not be started. Try again.";
            let result = read.await.unwrap_or_else(|| Err(error.to_owned()));
            Message::FileRead { file: kept, result }
        })
    }

    /// Take in the text of a file that was read. Every file comes through here (#236).
    /// It goes to the core, for a new tab or in place of the text of
    /// [`FileToRead::tab`], and the editor buffer it belongs to is built. If the file is
    /// large (#102, ADR-0298), or if "Reopen as…" would lose unsaved changes (#212), this
    /// only asks, unless the user has already `agreed`.
    pub(super) fn load_file(
        &mut self,
        mut file: FileToRead,
        result: Result<FileText, String>,
        agreed: bool,
    ) -> Task<Message> {
        if let Some(id) = file.tab {
            // The tab was closed or saved under another name in the meantime.
            let docs = &self.core.docs;
            if !docs
                .iter()
                .any(|d| d.id == id && d.path.as_ref() == Some(&file.path))
            {
                return Task::none();
            }
            // Only what was read last for a tab counts, so an older question goes.
            self.take_question(|q| matches!(q, Question::Load(p) if p.file.tab == Some(id)));
        }
        // It may have got a tab since it was read or since the question came up, or a tab
        // may have opened it by another path (ADR-0221).
        if file.tab.is_none()
            && result.is_ok()
            && let Some(open) = self.open_path_of(&file.path)
        {
            return self.open(open);
        }
        let (content, encoding, lossy, disk) = match result {
            Ok(text) => text,
            Err(e) => {
                self.show_error(file.path, e);
                return Task::none();
            }
        };
        // Ask first, before everything else that waits (ADR-0275). But several files that are
        // opened keep their order (#148). The text is dropped, and `LoadConfirmed` reads the
        // file again (#210).
        if !agreed {
            let large = why_large(&content);
            // Only "Reopen as…" decodes strictly. The bar with "Reload" has already said
            // that there are unsaved edits.
            let reopened = matches!(file.decode, core::Decode::Strict(_));
            if large.is_some() || (reopened && loses_edits(&self.core, &file)) {
                if !reopened {
                    // After a yes the encoding is not guessed again, if it still fits.
                    file.decode = core::Decode::Keep(encoding);
                }
                let mut place = 0;
                if file.tab.is_none() {
                    let opens =
                        |q: &&Question| matches!(q, Question::Load(p) if p.file.tab.is_none());
                    place = self.questions.iter().take_while(opens).count();
                    match self.waits_to_open(&file.path, disk) {
                        Some(old) if old < place => return Task::none(),
                        // It is asked about already, but behind something else.
                        Some(old) => drop(self.questions.remove(old)),
                        None => {}
                    }
                }
                let kept = is_pipe_like(&file.path).then_some((content, encoding, lossy, disk));
                let pending = PendingLoad {
                    id: self.next_load_id,
                    file,
                    large,
                    disk,
                    kept,
                };
                self.next_load_id += 1;
                self.questions.insert(place, Question::Load(pending));
                return Task::none();
            }
        }
        // Before the core says what is wrong with what was read now.
        self.drop_errors_about(&file.path);
        match file.tab {
            None => self.apply_core(core::Message::FileLoaded {
                path: file.path,
                content,
                encoding,
                lossy,
                disk: Some(disk),
            }),
            Some(id) => {
                let withdrawn = self.withdraw_overwrite_question(id);
                let loaded = self.apply_core(core::Message::FileReloaded {
                    id,
                    content,
                    encoding,
                    lossy,
                    disk: Some(disk),
                });
                // What the watch has reported since the file was read was compared with the
                // old text, so look at the file once more (#384).
                withdrawn.chain(loaded).chain(look_at_file(Some(file.path)))
            }
        }
    }

    /// The overlay that shows while a file is dragged over the window (#42). It dims
    /// the window and says "Drop files to open" in the middle. It takes no input, and
    /// it is gone as soon as the files are dropped or leave the window.
    pub(super) fn drop_overlay<'a>(chrome: Chrome) -> Element<'a, Message> {
        let t = chrome.tokens;
        let card = container(chrome.text("Drop files to open").size(22))
            .padding([16, 28])
            .style(theme::drop_message(t));
        container(card)
            .center(Fill)
            .width(Fill)
            .height(Fill)
            .style(theme::bar(t.overlay))
            .into()
    }
}

/// In a test no file picker opens on the screen. A test that plays one sends the message
/// with its answer itself.
pub(super) async fn pick_open() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    rfd::AsyncFileDialog::new()
        .pick_file()
        .await
        .map(|h| h.path().to_path_buf())
}

/// Whether a command-line argument is a file to open. Launchers add arguments that are
/// not (ADR-0163): an empty one, or one that begins with `-`, such as the
/// `-psn_0_NNNNN` that macOS gives to an `.app` started from the Finder. A file whose
/// name really begins with `-` can be opened as `./-name`.
fn arg_names_a_file(arg: &Path) -> bool {
    let arg = arg.as_os_str().to_string_lossy();
    !arg.is_empty() && !arg.starts_with('-')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DiskStatus;
    use crate::large_file::tests::long_line;
    use crate::test_support::*;

    /// A read runs on a thread of its own, as a save does (#396). Without one it does not
    /// read at all, so the pool of iced, where the reads of as many files as there are
    /// processors would stop the shortcuts, is left alone.
    #[test]
    fn a_file_is_read_on_a_thread_of_its_own() {
        let (_shell, path, _dir) = open_a_real_file();
        NO_THREAD.set(true);
        let (messages, _) = outcome(Shell::read_file(FileToRead::opening(&path)));
        NO_THREAD.set(false);
        assert!(
            matches!(
                messages.as_slice(),
                [Message::FileRead { result: Err(_), .. }]
            ),
            "the file was read on iced's pool: {messages:?}",
        );
    }

    #[test]
    fn opening_a_file_that_a_tab_is_being_saved_to_goes_to_that_tab() {
        // Regression (#517), for a file that is there and one that is not yet.
        for exists in [false, true] {
            let dir = tempfile::tempdir().expect("tempdir");
            let path = dir.path().join("t.txt");
            if exists {
                std::fs::write(&path, "old").expect("write the file");
            }
            let (mut shell, _) = Shell::new();
            let _ = shell.update(Message::Edit(paste("mine")));
            let id = shell.core.active_doc().id;
            // The write is not done, as on a slow drive.
            let picked = Some(path.clone());
            let _ = shell.update(Message::SavePicked { id, path: picked });
            let _ = shell.update(Message::Core(core::Message::NewTab));
            drop_file(&mut shell, &path);
            assert_eq!(shell.core.active_doc().id, id, "exists: {exists}");
            assert_eq!((shell.core.docs.len(), &shell.error()), (2, &None));
        }
    }

    #[test]
    fn boot_opens_cli_files_one_tab_each_and_focuses_the_last() {
        // `notepad-extra a.txt b.rs` opens both files, in this order, and the last one
        // is active (#92). The `%F` in the `.desktop` entry and the `FILE…` in the man
        // page promise that.
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.txt");
        let b = dir.path().join("b.rs");
        std::fs::write(&a, "alpha").unwrap();
        std::fs::write(&b, "fn beta() {}").unwrap();

        let (shell, _) = Shell::boot_with(core::Preferences::default(), vec![a.clone(), b.clone()]);
        // The first file goes into the blank tab, so two files mean exactly two tabs.
        assert_eq!(shell.core.docs.len(), 2);
        assert_eq!(shell.core.docs[0].path.as_deref(), Some(a.as_path()));
        assert_eq!(shell.core.docs[1].path.as_deref(), Some(b.as_path()));
        assert_eq!(shell.core.active_doc().path.as_deref(), Some(b.as_path()));
        assert_eq!(shell.core.active_doc().content(), "fn beta() {}");
        // The editor shows the active file, and nothing counts as changed.
        assert_eq!(shell.active_editor().text().trim_end(), "fn beta() {}");
        assert!(shell.core.docs.iter().all(|d| !d.dirty()));
        assert!(shell.title().contains("b.rs"), "title: {}", shell.title());
    }

    #[test]
    fn boot_opens_a_file_that_is_named_twice_once() {
        // The picker and a drop give the whole path, so the tab has to have it too, or a
        // file named on the command line would get a second tab later (#209).
        let whole = std::path::absolute("Cargo.toml").expect("a working folder");
        let names = ["Cargo.toml", "build.rs", "./Cargo.toml"].map(PathBuf::from);
        let (mut shell, _) = Shell::boot_with(core::Preferences::default(), names.to_vec());
        assert_eq!(shell.core.docs.len(), 2, "one tab per file");
        assert_eq!(shell.core.active, 0, "the last file named is active");
        let _ = shell.update(Message::TabSelected(1));
        drop_file(&mut shell, &whole);
        assert_eq!(shell.core.docs.len(), 2, "it is the file named first");
        let path = &shell.core.active_doc().path;
        assert_eq!(path.as_ref(), Some(&whole), "the tab has the whole path");
    }

    #[test]
    fn boot_skips_unreadable_cli_paths_and_shows_the_error() {
        // A path that cannot be read (a missing file, a folder) opens no tab, as with
        // drag and drop (#42). The good files still open (#92).
        let dir = tempfile::tempdir().unwrap();
        let good = dir.path().join("good.md");
        std::fs::write(&good, "# ok").unwrap();
        let missing = dir.path().join("no-such-file.txt");

        let (shell, _) = Shell::boot_with(
            core::Preferences::default(),
            vec![good.clone(), missing, dir.path().to_path_buf()],
        );
        assert_eq!(shell.core.docs.len(), 1, "only the readable file opened");
        assert_eq!(
            shell.core.active_doc().path.as_deref(),
            Some(good.as_path())
        );
        assert_eq!(shell.core.active_doc().content(), "# ok");
        assert!(
            shell.error().is_some(),
            "the status bar shows that a file could not be read"
        );
    }

    #[test]
    fn boot_with_only_bad_paths_still_starts_usable() {
        // If nothing on the command line can be read, the app must not panic or be left
        // without a tab (#92). It starts with the blank tab and shows the error.
        let (shell, _) = Shell::boot_with(
            core::Preferences::default(),
            vec![PathBuf::from("/definitely/not/here.txt")],
        );
        assert_eq!(shell.core.docs.len(), 1);
        assert_eq!(shell.core.active_doc().title(), "Untitled");
        assert!(shell.error().is_some());
    }

    #[test]
    fn arg_names_a_file_skips_what_a_launcher_adds() {
        // Real paths can be opened. So can a file whose name begins with `-`, if it is
        // written as `./-name`, and a Windows path.
        assert!(arg_names_a_file(Path::new("/home/u/notes.txt")));
        assert!(arg_names_a_file(Path::new("relative.md")));
        assert!(arg_names_a_file(Path::new("./-dash-but-explicit.txt")));
        assert!(arg_names_a_file(Path::new(r"C:\Users\u\notes.txt")));
        // What launchers add cannot: the process number that the macOS Finder passes, a
        // bare switch, and an empty argument.
        assert!(!arg_names_a_file(Path::new("-psn_0_123456")));
        assert!(!arg_names_a_file(Path::new("-x")));
        assert!(!arg_names_a_file(Path::new("")));
    }

    #[test]
    fn boot_ignores_arguments_that_a_launcher_adds() {
        // Regression: on the first start the banner said "Failed to read file … (os
        // error 2)", because `-psn_…` from the Finder was taken for a missing file. Any
        // switch and any empty argument has to be ignored, so the app starts just as it
        // does without arguments.
        let (shell, _) = Shell::boot_with(
            core::Preferences::default(),
            vec![PathBuf::from("-psn_0_98765"), PathBuf::from("")],
        );
        assert_eq!(shell.core.docs.len(), 1);
        assert_eq!(shell.core.active_doc().title(), "Untitled");
        assert!(
            shell.error().is_none(),
            "what a launcher adds must not show an error, got: {:?}",
            shell.error()
        );
    }

    #[test]
    fn file_read_loads_content_into_the_active_editor() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read("/tmp/hello.rs", read_as("fn main() {}\n")));
        assert_eq!(shell.core.active_doc().title(), "hello.rs");
        assert_eq!(shell.core.active_doc().language(), "Rust");
        assert_eq!(shell.active_editor().text().trim_end(), "fn main() {}");
        assert!(shell.error().is_none());
    }

    #[test]
    fn a_failed_read_shows_an_error_without_touching_docs() {
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read("/tmp/nope", Err("boom".to_string())));
        assert_eq!(shell.core.docs.len(), 1);
        assert_eq!(shell.core.active_doc().title(), "Untitled");
        assert_eq!(shell.error(), Some("boom"));
    }

    // ---- What was read, also in another encoding (#50, #59, #103) ----

    #[test]
    fn opening_utf16_le_bom_bytes_decodes_and_status_names_the_encoding() {
        let (mut shell, _) = Shell::new();
        // "hi" as UTF-16 LE with a byte-order mark.
        let bytes = vec![0xFF, 0xFE, b'h', 0x00, b'i', 0x00];
        let _ = shell.update(file_read("/tmp/u16.txt", read_as(bytes)));
        assert_eq!(shell.core.active_doc().content(), "hi");
        assert_eq!(shell.status().encoding, "UTF-16 LE");
        assert!(shell.error().is_none());
    }

    #[test]
    fn opening_non_utf8_bytes_opens_lossily_without_error() {
        let (mut shell, _) = Shell::new();
        // 0x92 is a curly apostrophe in Windows-1252, but on its own it is not valid
        // UTF-8. The file still has to open, without an error and not as a hex dump
        // (#59).
        let bytes = vec![b'i', b't', 0x92, b's'];
        let _ = shell.update(file_read("/tmp/win.txt", read_as(bytes)));
        assert!(
            shell.error().is_none(),
            "a non-UTF-8 file opens, never errors"
        );
        assert_eq!(shell.core.active_doc().content(), "it’s");
    }

    #[test]
    fn reloading_bytes_redecodes_the_active_tab_under_the_chosen_encoding() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.txt");
        std::fs::write(&path, "é").unwrap();
        let (mut shell, _) = Shell::new();
        update_and_finish(&mut shell, Message::FileDropped(path));
        assert_eq!(shell.core.active_doc().content(), "é");
        // The two bytes of the "é" in UTF-8 are two characters in Windows-1252. The app
        // reads the file again and replaces the text.
        update_and_finish(
            &mut shell,
            Message::Core(core::Message::ReopenAs("Windows-1252".into())),
        );
        assert_eq!(shell.core.active_doc().content(), "Ã©");
        assert_eq!(shell.active_editor().text(), "Ã©");
        assert_eq!(shell.status().encoding, "Windows-1252");
    }

    #[test]
    fn a_file_that_arrives_after_its_tab_was_saved_under_another_name_is_ignored() {
        // The file is read in the background, and that can take a while. If it were
        // loaded, or asked about, the tab of b.txt would get the text of a.txt (#236).
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, "/tmp/a.txt", "mine");
        saved(&mut shell, id, "/tmp/b.txt", changed_meta());
        for text in ["old".to_string(), long_line("a")] {
            let _ = shell.update(reload_result(id, "/tmp/a.txt", &text, true));
            assert!(shell.asks_to_load().is_empty());
            assert_eq!(shell.core.active_doc().content(), "mine");
        }
    }

    #[test]
    fn reloading_bytes_invalid_in_the_chosen_encoding_is_blocked() {
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, "/tmp/x.txt", "plain");
        // A reopen as UTF-16 LE with an odd number of bytes, which cannot be valid.
        // They are refused, so the banner says so and the buffer stays as it is. A save
        // that would lose characters is stopped in the same way.
        let utf_16 = core::FileEncoding::from_label("UTF-16 LE").unwrap();
        let _ = shell.update(file_read_again(
            id,
            "/tmp/x.txt",
            core::Decode::Strict(utf_16),
            read_as(vec![0x00, 0x01, 0x02]),
        ));
        assert!(
            shell.error().is_some(),
            "a non-decodable reopen is blocked with an error"
        );
        assert_eq!(
            shell.core.active_doc().content(),
            "plain",
            "the buffer is untouched"
        );
        assert_eq!(
            shell.status().encoding,
            "UTF-8",
            "the encoding is untouched"
        );
    }

    #[test]
    fn cancelling_the_open_dialog_leaves_everything_untouched() {
        // Cancelling the open dialog (`OpenPicked(None)`) must change nothing: no new
        // tab, no error, and the text is still there.
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::Edit(paste("in progress")));
        let picker = shell.update(Message::Core(core::Message::OpenRequested));
        assert_eq!(picker.units(), 1, "the file picker opens");
        let _ = shell.update(Message::OpenPicked(None)); // user cancels
        assert_eq!(shell.core.docs.len(), 1);
        assert!(shell.error().is_none());
        assert_eq!(shell.active_editor().text().trim_end(), "in progress");
        assert!(shell.core.active_doc().dirty());
    }

    // ---- Dropping files onto the window (#42) ----

    #[test]
    fn the_drop_overlay_tracks_the_drag_phases() {
        // The overlay (#42) only shows while a file is over the window. It is gone when
        // the drag leaves the window or the file is dropped. The view can be built with
        // it and without it.
        let (mut shell, _) = Shell::new();
        assert!(!shell.drag_hover, "no overlay at rest");

        let _ = shell.update(Message::FilesHovered);
        assert!(shell.drag_hover, "hover raises the overlay");
        let _ = shell.view();

        let _ = shell.update(Message::FilesHoveredLeft);
        assert!(!shell.drag_hover, "leaving lowers it");

        // A drop also hides the overlay.
        let _ = shell.update(Message::FilesHovered);
        assert!(shell.drag_hover);
        let _ = shell.update(Message::FileDropped(PathBuf::from("/tmp/nope.txt")));
        assert!(!shell.drag_hover, "a drop lowers the overlay");
    }

    #[test]
    fn dropping_files_opens_a_tab_each() {
        // Several files dropped onto a new window open in a tab each (#42), with their
        // own text. The first one takes the blank tab, and the last one is active.
        let dir = tempfile::tempdir().expect("tempdir");
        let files = [
            ("a.rs", "fn a() {}\n"),
            ("b.txt", "bee\n"),
            ("c.md", "# cee"),
        ];
        let (mut shell, _) = Shell::new();
        for (name, body) in files {
            let path = dir.path().join(name);
            std::fs::write(&path, body).expect("seed file");
            drop_file(&mut shell, &path);
        }
        assert_eq!(shell.core.docs.len(), files.len());
        assert!(shell.error().is_none());
        assert_eq!(shell.core.active_doc().title(), "c.md");
        assert_eq!(shell.active_editor().text().trim_end_matches('\n'), "# cee");
    }

    // ---- A file that is open already, and what else can be opened ----

    #[test]
    fn opening_a_file_that_is_open_goes_to_its_tab() {
        // Regression (#209): it got a second tab that knew nothing of the first, and
        // saving there wrote older text over newer.
        let dir = tempfile::tempdir().expect("tempdir");
        let [a, b] = ["a.txt", "b.txt"].map(|name| {
            let path = dir.path().join(name);
            std::fs::write(&path, "old").expect("seed the file");
            path
        });
        let (mut shell, _) = Shell::new();
        drop_file(&mut shell, &a);
        let first = shell.core.active_doc().id;
        let _ = shell.update(Message::Edit(paste("new, ")));
        let caret = shell.active_editor().cursor();
        let picked = Message::OpenPicked(Some(a.clone()));
        for message in [Message::FileDropped(a.clone()), picked] {
            drop_file(&mut shell, &b);
            assert_ne!(shell.core.active_doc().id, first, "b.txt has its own tab");
            let _ = shell.update(message.clone());
            assert_eq!(shell.core.active_doc().id, first, "after {message:?}");
        }
        // It may also have been read already, because it was dropped twice in a row.
        drop_file(&mut shell, &b);
        drop_file(&mut shell, &a);
        assert_eq!(shell.core.docs.len(), 2, "one tab per file");
        assert_eq!(shell.core.active_doc().id, first);
        assert_eq!(shell.core.active_doc().content(), "new, old");
        assert!(shell.core.active_doc().dirty());
        assert_eq!(shell.active_editor().text().trim_end(), "new, old");
        assert_eq!(shell.active_editor().cursor(), caret, "the caret stays");
        let _ = shell.update(Message::Core(core::Message::Undo));
        assert_eq!(shell.core.active_doc().content(), "old");
    }

    #[test]
    fn a_file_that_is_open_by_another_path_is_found_too() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("a.txt");
        std::fs::write(&path, "old").expect("seed the file");
        std::fs::create_dir(dir.path().join("sub")).expect("a folder");
        let mut others = vec!["sub/../a.txt"];
        // Many disks on Windows and macOS do not tell capital letters apart.
        if dir.path().join("A.TXT").exists() {
            others.push("A.TXT");
        }
        #[cfg(unix)]
        for (target, link) in [("a.txt", "link.txt"), (".", "folder")] {
            std::os::unix::fs::symlink(target, dir.path().join(link)).expect("a link");
        }
        if cfg!(unix) {
            others.extend(["link.txt", "folder/a.txt"]);
        }
        let (mut shell, _) = Shell::new();
        drop_file(&mut shell, &path);
        let _ = shell.update(Message::Edit(paste("new, ")));
        let caret = shell.active_editor().cursor();
        let _ = shell.update(Message::Core(core::Message::NewTab));
        for other in others {
            let _ = shell.update(Message::TabSelected(1));
            drop_file(&mut shell, &dir.path().join(other));
            assert_eq!(
                (shell.core.docs.len(), shell.core.active),
                (2, 0),
                "{other} is the file in the first of two tabs"
            );
            let doc = shell.core.active_doc();
            assert_eq!(
                (doc.content(), doc.path.as_ref()),
                ("new, old", Some(&path))
            );
            assert_eq!(shell.active_editor().cursor(), caret, "the caret stays");
        }

        // Another file with the same text and the same time is not this one.
        let copy = dir.path().join("copy.txt");
        std::fs::write(&copy, "old").expect("write the copy");
        let time = std::fs::metadata(&path).and_then(|m| m.modified());
        std::fs::File::options()
            .write(true)
            .open(&copy)
            .and_then(|file| file.set_modified(time?))
            .expect("give it the time of the first");
        drop_file(&mut shell, &copy);
        assert_eq!(shell.core.docs.len(), 3, "the copy has its own tab");
        let doc = shell.core.active_doc();
        assert_eq!(doc.disk_meta(), shell.core.docs[0].disk_meta());
        assert_eq!(doc.path, Some(copy));
    }

    #[test]
    fn opening_a_file_does_not_hold_up_the_window() {
        // iced polls a new task once on the window's thread. Another thread goes on with it
        // only if it is not done by then. So the first poll must not read the file (#209).
        use iced_test::futures::futures::StreamExt;
        use iced_test::futures::futures::task::{Context, noop_waker_ref};
        use iced_test::runtime::task::into_stream;
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("a.txt");
        std::fs::write(&path, "old").expect("seed the file");
        let (mut shell, _) = Shell::new();
        let starts_reading = |shell: &mut Shell, message| {
            let mut work = into_stream(shell.update(message)).expect("a file to read");
            let first = work.poll_next_unpin(&mut Context::from_waker(noop_waker_ref()));
            assert!(first.is_pending(), "read on the window's thread: {first:?}");
        };
        starts_reading(&mut shell, Message::FileDropped(path.clone()));
        starts_reading(&mut shell, Message::OpenPicked(Some(path.clone())));
        // Now it is open and has changed, so it is read to compare it.
        drop_file(&mut shell, &path);
        std::fs::write(&path, "changed").expect("change the file");
        starts_reading(&mut shell, Message::FileDropped(path));
    }

    #[test]
    fn a_file_is_read_only_after_the_window_has_gone_on() {
        // The window stands still during `update`, so a slow drive would freeze it.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("a.txt");
        std::fs::write(&path, "old").expect("seed the file");
        let (mut shell, _) = Shell::new();
        let work = shell.update(Message::FileDropped(path.clone()));
        std::fs::write(&path, b"caf\xe9 cr\xe8me").expect("change the file");
        let results = finish(work);
        // The message brings the text, so the window does not wait for the guess either.
        let has_text = |m: &Message| matches!(m, Message::FileRead { result: Ok((text, ..)), .. } if text == "café crème");
        assert!(results.iter().any(has_text), "{results:?}");
        deliver(&mut shell, results);
        assert_eq!(shell.core.active_doc().content(), "café crème");
    }

    #[test]
    fn a_yes_does_not_guess_the_encoding_of_the_file_again() {
        let (mut shell, _) = Shell::new();
        let latin = core::FileEncoding::from_label("Windows-1252").unwrap();
        let bytes = [b"caf\xe9 cr\xe8me", long_line("a").as_bytes()].concat();
        let _ = shell.update(file_read("/tmp/cafe.txt", read_as(bytes)));
        let asked = shell.asks_to_load()[0].file.decode;
        assert_eq!(asked, core::Decode::Keep(latin));
        let _ = shell.update(Message::LoadCancelled(front_id(&shell)));
        // "Reopen as…" still takes no other encoding than the one that was picked.
        let id = open_file(&mut shell, "/tmp/plain.txt", "plain");
        let _ = shell.update(Message::Edit(paste("!")));
        let strict = core::Decode::Strict(latin);
        let read = file_read_again(id, "/tmp/plain.txt", strict, read_as("plain"));
        let _ = shell.update(read);
        assert_eq!(shell.asks_to_load()[0].file.decode, strict);
    }

    #[test]
    fn opening_a_file_that_is_open_checks_it_on_the_disk() {
        // The watch does not see every change. Without this check the tab showed the old
        // text, and the next save wrote it over the newer one (#209).
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("a.txt");
        // The last one was dropped twice, and the second read is done after the change.
        let read_before = file_read(path.clone(), read_as(b"old"));
        for message in [
            Message::FileDropped(path.clone()),
            Message::OpenPicked(Some(path.clone())),
            read_before,
        ] {
            std::fs::write(&path, "old").expect("seed the file");
            let (mut shell, _) = Shell::new();
            drop_file(&mut shell, &path);
            drop_file(&mut shell, dir.path());
            assert!(shell.error().is_some(), "a folder cannot be opened");

            std::fs::write(&path, "from another program").expect("change the file");
            update_and_finish(&mut shell, message.clone());
            assert!(shell.error().is_some(), "the folder's error stays (#240)");
            assert_eq!(shell.core.docs.len(), 1, "one tab after {message:?}");
            let doc = shell.core.active_doc();
            assert_eq!(doc.content(), "old", "the user decides");
            assert!(
                matches!(doc.disk_status, DiskStatus::Modified(_)),
                "the tab has to say that the file changed, not {:?}, after {message:?}",
                doc.disk_status
            );
        }

        let (mut shell, _) = Shell::new();
        drop_file(&mut shell, &path);
        std::fs::remove_file(&path).expect("delete the file");
        drop_file(&mut shell, &path);
        let gone = DiskStatus::Gone {
            answered: false,
            look: GONE,
        };
        assert_eq!(shell.core.active_doc().disk_status, gone);
        assert_eq!(shell.core.docs.len(), 1);
    }

    #[test]
    fn a_file_that_is_open_but_can_no_longer_be_read_goes_to_its_tab_too() {
        let (mut shell, _) = Shell::new();
        let gone = Path::new("/definitely/not/here.txt");
        let id = open_file(&mut shell, gone.to_str().expect("a UTF-8 path"), "text");
        let _ = shell.update(Message::Core(core::Message::NewTab));
        let _ = shell.update(Message::FileDropped(gone.to_path_buf()));
        assert_eq!(shell.core.active_doc().id, id, "its tab is the active one");
        assert_eq!(shell.error(), None);
        // If it was being read a second time, the failure changes nothing in the tab.
        let _ = shell.update(file_read(gone, core::io::read_file_bytes(gone)));
        assert_eq!(shell.core.docs.len(), 2);
        assert_eq!(shell.core.active_doc().content(), "text");
    }

    #[test]
    fn dropping_a_directory_is_skipped_not_opened() {
        // A folder that is dropped cannot be read. That must show an error, open no tab
        // and never panic.
        let dir = tempfile::tempdir().expect("tempdir");
        let (mut shell, _) = Shell::new();
        drop_file(&mut shell, dir.path());
        assert_eq!(shell.core.docs.len(), 1, "still just the blank tab");
        assert_eq!(shell.core.active_doc().title(), "Untitled");
        assert!(
            shell.error().is_some(),
            "an error says that the folder was not opened"
        );
    }

    #[test]
    fn dropping_a_binary_file_opens_it() {
        // Every file opens, also one that holds no text (ADR-0034).
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("program");
        std::fs::write(&path, b"\x7FELF\0\xFF").expect("write bytes");
        let (mut shell, _) = Shell::new();
        drop_file(&mut shell, &path);
        assert!(shell.error().is_none());
        assert_eq!(shell.core.active_doc().title(), "program");
        assert!(shell.active_editor().text().starts_with("\x7FELF\0"));
    }

    #[test]
    fn forty_files_dropped_one_after_the_other_all_open() {
        // Many files dropped one after the other (#42) must all open, without a panic
        // and without losing a tab.
        let dir = tempfile::tempdir().expect("tempdir");
        let (mut shell, _) = Shell::new();
        for i in 0..40 {
            let path = dir.path().join(format!("f{i}.txt"));
            std::fs::write(&path, format!("line {i}\n")).expect("seed");
            drop_file(&mut shell, &path);
        }
        assert_eq!(shell.core.docs.len(), 40);
        assert!(shell.error().is_none());
    }

    // ---- Reading a file again ----

    #[test]
    fn a_file_saved_in_another_encoding_by_another_program_survives_reload_and_save() {
        // Regression (#287): `Reload` showed U+FFFD for the `é`, and the next save wrote
        // that into the file. A file with a very long line is read by `Load anyway`.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("cafe.txt");
        for tail in [String::new(), long_line("a")] {
            std::fs::write(&path, "café").expect("write the file");
            let (mut shell, _) = Shell::new();
            drop_file(&mut shell, &path);
            let latin = [b"caf\xe9 cr\xe8me", tail.as_bytes()].concat();
            std::fs::write(&path, &latin).expect("change the file");
            let id = shell.core.active_doc().id;
            update_and_finish(
                &mut shell,
                Message::Core(core::Message::ReloadFromDisk { id }),
            );
            if !tail.is_empty() {
                let _ = shell.update(Message::LoadConfirmed(front_id(&shell)));
            }
            assert!(shell.core.active_doc().content() == format!("café crème{tail}"));
            assert_eq!(shell.status().encoding, "Windows-1252");

            let _ = shell.update(Message::Edit(paste("!")));
            update_and_finish(&mut shell, Message::Core(core::Message::SaveRequested));
            let saved = std::fs::read(&path).expect("read the file");
            assert!(saved == [b"!", latin.as_slice()].concat());
        }
    }

    #[test]
    fn a_reload_after_an_encoding_was_chosen_but_not_saved_shows_the_file() {
        // Regression (#213): the UTF-8 file was read as UTF-16.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("abc.txt");
        std::fs::write(&path, "abc").expect("write the file");
        let (mut shell, _) = Shell::new();
        drop_file(&mut shell, &path);
        let _ = shell.update(Message::Core(core::Message::SetEncoding(
            "UTF-16 LE".to_string(),
        )));
        std::fs::write(&path, "abcd").expect("change the file");
        let id = shell.core.active_doc().id;
        update_and_finish(
            &mut shell,
            Message::Core(core::Message::ReloadFromDisk { id }),
        );
        let doc = shell.core.active_doc();
        assert_eq!((doc.content(), doc.dirty()), ("abcd", false));
        assert_eq!(shell.status().encoding, "UTF-8");
    }

    #[test]
    fn a_reload_keeps_the_encoding_the_file_was_reopened_in() {
        // Letters of ASCII look like UTF-8, so recognising the encoding again would lose
        // the choice.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("plain.txt");
        std::fs::write(&path, "plain").expect("write the file");
        let (mut shell, _) = Shell::new();
        drop_file(&mut shell, &path);
        update_and_finish(
            &mut shell,
            Message::Core(core::Message::ReopenAs("ISO-8859-2".to_string())),
        );
        std::fs::write(&path, "changed").expect("change the file");
        let id = shell.core.active_doc().id;
        update_and_finish(
            &mut shell,
            Message::Core(core::Message::ReloadFromDisk { id }),
        );
        assert_eq!(shell.core.active_doc().content(), "changed");
        assert_eq!(shell.status().encoding, "ISO-8859-2");
    }

    #[test]
    fn a_reload_can_find_bytes_that_the_tab_could_not_have_before() {
        // Another program has written the file only up to the middle of a letter (#387).
        let (mut shell, _) = Shell::new();
        let id = open_file(&mut shell, "/tmp/note.txt", "\u{fc} caf\u{e9}");
        assert!(shell.error().is_none());
        let read = |decode| {
            let bytes = read_as(b"\xC3\xBC caf\xC3");
            file_read_again(id, "/tmp/note.txt", decode, bytes)
        };
        let utf_8 = core::FileEncoding::default();
        let _ = shell.update(read(core::Decode::Keep(utf_8)));
        assert_eq!(shell.core.active_doc().content(), "\u{fc} caf\u{FFFD}");
        assert!(shell.error().is_some());
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        assert_eq!(overwrite_question(&shell), Some(id));
        // "Reopen as…" with an encoding that has all of the bytes ends it.
        let latin = core::FileEncoding::from_label("Windows-1252").unwrap();
        let _ = shell.update(read(core::Decode::Strict(latin)));
        assert_eq!(shell.core.active_doc().content(), "Ã¼ cafÃ");
        assert!(shell.error().is_none());
        assert_eq!(
            shell
                .update(Message::Core(core::Message::SaveRequested))
                .units(),
            1
        );
        assert_eq!(overwrite_question(&shell), None);
    }
}
