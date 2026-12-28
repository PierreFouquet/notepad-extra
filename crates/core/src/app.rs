//! The pure update core (#28): [`State`], [`Message`], [`Effect`] and [`update`].
//!
//! The state of the app changes only in `update`. It does no I/O. It returns
//! [`Effect`]s, which the shell carries out, and their results come back as new
//! [`Message`]s. The same messages always give the same state, and nothing here
//! needs a window, so tests can drive all of it (ADR-0004).

use crate::encoding::{Decode, FileEncoding};
use crate::find::Match;
use crate::history::Edit;
use crate::prefs::Preferences;
use crate::text::EndOfLine;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The id of an open document. It never changes, so an effect that finishes later
/// (a save that ends after the user has gone to another tab) still finds its
/// document, wherever its tab is by then.
pub type TabId = u64;

/// The fingerprint of a file: what it looked like on disk when the shell read or
/// wrote it (#51). Each document remembers one. The core only compares the
/// fingerprints that the shell gives it and never looks at a file itself.
///
/// How a change is recognised from it: ADR-0044.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiskMeta {
    /// The time of the last change, or `None` if the system gives none. Then only
    /// `len` and `hash` are compared.
    pub modified: Option<SystemTime>,
    /// The file's length in bytes, as the system gives it. For files such as
    /// `/proc/version` that is 0.
    pub len: u64,
    /// A hash of the file's bytes ([`crate::io::hash_bytes`]). This decides whether the
    /// *content* is different.
    pub hash: u64,
}

impl DiskMeta {
    /// Whether both are of the same *content*. The time does not count, so a file that was
    /// only touched is unchanged here. Nor does `len`, which can be from before the last
    /// bytes were read.
    pub(crate) fn same_content(&self, other: &DiskMeta) -> bool {
        self.hash == other.hash
    }

    /// What a [`Look`] at the file shows as long as it is this version.
    pub fn look(&self) -> Look {
        Ok((self.modified, self.len))
    }
}

/// What a look at a file shows without reading it: its time and size, or why the app cannot
/// tell. The time is `None` if the system gives none.
pub type Look = Result<(Option<SystemTime>, u64), ErrorKind>;

/// The file that a save may write over without a question (ADR-0271).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Expected {
    /// What a look at it shows. It is an error if the file is gone and the user knows that.
    pub look: Look,
    /// The [`DiskMeta::hash`] of the version that the tab has loaded or saved last. The file
    /// may have that content too, whatever a look shows. `None` for a file that the tab does
    /// not know.
    pub hash: Option<u64>,
}

impl From<DiskMeta> for Expected {
    fn from(file: DiskMeta) -> Self {
        Expected {
            look: file.look(),
            hash: Some(file.hash),
        }
    }
}

/// How a document relates to its file on disk (#51). The shell shows a bar for what is
/// [announced](DiskStatus::is_announced). Why a change is only marked: ADR-0043.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DiskStatus {
    /// Nothing to report: the file is as we know it, or the tab has no file.
    #[default]
    InSync,
    /// The file has changed on disk since we loaded or saved it. The text stays as
    /// it is, and the shell offers to load the file again or to keep the text. This
    /// holds the file's new fingerprint.
    Modified(DiskMeta),
    /// The file has changed, and the user has answered "Keep mine"
    /// ([`Message::KeepMine`]). That holds until the text is saved or the file is loaded
    /// again, whatever else happens to the file (ADR-0250). This holds its fingerprint as
    /// it was seen last.
    Kept(DiskMeta),
    /// The file was deleted or renamed, or it cannot be read. The text stays in memory,
    /// and the tab does not count as unsaved yet, though it should (#208, ADR-0133).
    Gone {
        /// Whether the user has answered "Keep in editor" ([`Message::KeepMine`]).
        /// That holds until the file can be read again or `look` changes (#431).
        answered: bool,
        /// What there was to see of the file.
        look: Look,
    },
}

impl DiskStatus {
    /// Whether the file was changed or is gone, and the user has not answered that yet.
    pub fn is_announced(&self) -> bool {
        matches!(
            self,
            DiskStatus::Modified(_)
                | DiskStatus::Gone {
                    answered: false,
                    ..
                }
        )
    }

    /// Whether a save has to ask before it writes over the file (ADR-0271). It still does
    /// after "Keep mine" (ADR-0250). After "Keep in editor" it does not if the file is
    /// missing. One that cannot be read may still be written, and then it would be lost.
    pub fn save_asks(&self) -> bool {
        match self {
            DiskStatus::InSync => false,
            DiskStatus::Modified(_) | DiskStatus::Kept(_) => true,
            DiskStatus::Gone { answered, look } => !answered || *look != Err(ErrorKind::NotFound),
        }
    }
}

// `Document` has its own module. It keeps the counts, the line index and the
// unsaved state next to its text, because the shell reads them all the time. It is
// exported again here, so that `app::Document` works too.
pub use crate::document::Document;

mod about;
mod closing;
mod find_bar;
mod language_and_encoding;
mod saving;
mod settings;
mod text_operations;
use find_bar::resync_find_after_doc_change;
pub use find_bar::{FindOption, FindState};
use saving::Save;

/// The whole application state. Always holds at least one document.
#[derive(Debug, Clone)]
pub struct State {
    pub docs: Vec<Document>,
    /// The index in `docs` of the active tab. `active < docs.len()` always holds.
    pub active: usize,
    /// The state of the find bar (#33).
    pub find: FindState,
    /// Whether the About panel is open (#40). Read with [`State::about_open`],
    /// changed by [`Message::AboutOpened`] and [`Message::AboutClosed`].
    /// [`Message::QuitRequested`] and [`Message::LicencesOpened`] close it too. Not saved.
    about_open: bool,
    /// The settings that are kept from one run to the next (#38), one set for all
    /// tabs. Read with [`State::preferences`]. Only [`State::apply_preferences`] and
    /// [`State::change_preference`] change them, and both make them valid.
    preferences: Preferences,
    /// The documents whose tabs close as soon as their own save is done (#31, #234).
    /// [`Message::TabCloseSave`] puts one in, and [`Message::FileSaved`] uses it.
    /// [`Message::SaveAbandoned`] and [`Message::SaveFailed`] take it out if that save is
    /// cancelled or fails, and so does the app whenever it asks again
    /// ([`Effect::ConfirmClose`]). Otherwise the next ordinary save of that document
    /// would close its tab. [`Message::OpenPathChosen`] and [`Message::LicencesOpened`] take
    /// it out too, if they go to that tab.
    pending_close: Vec<TabId>,
    /// The documents that are being saved before the app quits (#69). `None` if the
    /// app is not quitting. Each [`Message::FileSaved`] takes one out, and so does closing
    /// its tab ([`remove_doc`]). [`closing::go_on_quitting`] says what comes after the last one and
    /// after the last of `saves`. A [`Message::SaveAbandoned`] for one of them, or for one that
    /// "Save all" has yet to come to, calls quitting off, and so does any
    /// [`Message::SaveFailed`] unless the same document has a newer save for that file. So does
    /// a [`Message::SaveHeldBack`] that nobody can be asked about, a file that opens (#516) and
    /// [`Message::LicencesOpened`].
    /// The app then stays open (ADR-0042).
    pending_quit: Option<Vec<TabId>>,
    /// Whether that is for "Save all". Only then does the app ask about overwriting files
    /// that have changed on disk (ADR-0171).
    saves_all: bool,
    /// The texts that the user gave up with the last [`Message::QuitDiscardAll`]: each
    /// document and its revision. What is typed after that answer is asked about again
    /// (ADR-0171). Whoever then saves, or is asked about closing a tab, has taken the
    /// answer back, and the list is empty.
    discarded: Vec<(TabId, u64)>,
    /// The saves that have not ended, oldest first (#353).
    saves: Vec<Save>,
    next_id: TabId,
}

impl Default for State {
    fn default() -> Self {
        let mut state = State {
            docs: Vec::new(),
            active: 0,
            find: FindState::default(),
            about_open: false,
            preferences: Preferences::default(),
            pending_close: Vec::new(),
            pending_quit: None,
            saves_all: false,
            discarded: Vec::new(),
            saves: Vec::new(),
            next_id: 1,
        };
        let id = state.alloc_id();
        state.docs.push(Document::blank(id));
        state
    }
}

impl State {
    fn alloc_id(&mut self) -> TabId {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// Whether document `id` is open and has unsaved changes.
    pub fn is_unsaved(&self, id: TabId) -> bool {
        self.docs.iter().any(|d| d.id == id && d.dirty())
    }

    /// The documents with unsaved changes.
    pub fn unsaved(&self) -> Vec<TabId> {
        let unsaved = self.docs.iter().filter(|d| d.dirty());
        unsaved.map(|d| d.id).collect()
    }

    /// The document in the active tab.
    pub fn active_doc(&self) -> &Document {
        &self.docs[self.active]
    }

    /// The index in `docs` of the tab that has the file at `path`, if it is open. Paths
    /// are only compared, so the caller has to give the full path (ADR-0221).
    pub fn tab_of(&self, path: &Path) -> Option<usize> {
        self.docs
            .iter()
            .position(|d| d.path.as_deref() == Some(path))
    }

    fn doc_mut(&mut self, id: TabId) -> Option<&mut Document> {
        self.docs.iter_mut().find(|d| d.id == id)
    }
}

/// Everything that can happen: what the user wants (`OpenRequested`), what the
/// shell reports (`FileLoaded`) and what the editor sends (`Edited`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    /// Create a fresh empty tab and focus it.
    NewTab,
    /// The user wants to open a file. The shell shows the dialog.
    OpenRequested,
    /// The user has chosen a file to open, in the dialog or by dropping it. If it is open
    /// already, this goes to its tab (ADR-0221), and a tab that was going to close after
    /// a save stays open (#409). Otherwise the shell reads it ([`Effect::ReadFile`]). If the
    /// app was going to quit after a save, it stays open too (#516).
    OpenPathChosen(PathBuf),
    /// The shell has read a file that the user chose or dropped. It has detected
    /// `encoding` from the bytes ([`Decode::Detect`]). `lossy` says whether
    /// some of them are not valid in it, so that `content` has U+FFFD in their place
    /// (#214). `disk` is the file's fingerprint at that moment, and what the watch
    /// reports later is compared with it (#51). `None` if the shell could not get one.
    /// If the file has got a tab in the meantime, this only goes to it (ADR-0221). If not, and
    /// the app is going to quit after a save, it stays open (#516).
    FileLoaded {
        path: PathBuf,
        content: String,
        encoding: FileEncoding,
        lossy: bool,
        disk: Option<DiskMeta>,
    },
    /// The shell has read the file of the open document `id` again, either with an
    /// encoding the user chose ([`Message::ReopenAs`]) or because it changed on
    /// disk ([`Message::ReloadFromDisk`]). As after a load, the text and its
    /// encoding are replaced, the line endings are detected again, the undo history
    /// is empty, the tab is clean, and a reported change on disk is cleared. The
    /// path and the language stay. `lossy` is as for [`Message::FileLoaded`], and
    /// `disk` is the new fingerprint (#51).
    FileReloaded {
        id: TabId,
        content: String,
        encoding: FileEncoding,
        lossy: bool,
        disk: Option<DiskMeta>,
    },
    /// The editor's text for the active document changed.
    Edited(String),
    /// Undo the most recent edit to the active document.
    Undo,
    /// Redo the most recently undone edit to the active document.
    Redo,
    /// The user wants to save the active document.
    SaveRequested,
    /// The user wants to save document `id` under a new name. It need not be the
    /// active one, because a question about overwriting can be about another tab
    /// ([`Effect::ConfirmOverwrite`]).
    SaveAsRequested { id: TabId },
    /// The user has chosen a path for document `id` in the save dialog. If the document
    /// is [`Document::lossy`] and this is its own file, the shell gives the path that the
    /// document has, so that the two are equal. For other documents it does not look.
    SavePathChosen { id: TabId, path: PathBuf },
    /// The shell has written document `id` to `path`. `disk` is the file's
    /// fingerprint right after that (#51). It is remembered, so that the watch does
    /// not take our own save for a change by another program. `content` and `encoding`
    /// come back just as they were in the [`Effect::WriteFile`]. The document may have
    /// changed since then, and is compared with them (#163). The line ending does not
    /// come back, because it does not count for that.
    FileSaved {
        id: TabId,
        path: PathBuf,
        disk: Option<DiskMeta>,
        content: String,
        encoding: FileEncoding,
    },
    /// The shell could not write document `id` to `path`, as [`Effect::WriteFile`] asked.
    /// The document counts as unsaved until a save or a reload works, because the file can
    /// be empty or cut off now (#353). If the tab was going to close or the app to quit
    /// after this save, that is called off (#31, #69), unless a second save of the document
    /// has waited for this one. That one is tried now, and decides (#353).
    ///
    /// `content` comes back as in [`Message::FileSaved`]. If the tab was closed or loaded again,
    /// it gets a new one (ADR-0274). `content` is empty if the shell has lost it.
    SaveFailed {
        id: TabId,
        path: PathBuf,
        content: String,
    },
    /// The shell has not written document `id` to `path`, because the file is not the one that
    /// the [`Effect::WriteFile`] expected there. `found` is what it is now, as for
    /// [`Message::DiskChanged`]. The user is asked about it (ADR-0271). If the tab was going to
    /// close or the app to quit after this save, that waits for the answer. If the tab is closed,
    /// has gone to another file or was loaded again meanwhile, the user is only told, and closing
    /// and quitting are called off. If a second save of the document waits for the same file, that
    /// one asks if it has to. But if the tab has bytes that could not be read, the second save is
    /// held back too, because it has not asked about those (ADR-0224). `content` is as in
    /// [`Message::SaveFailed`].
    SaveHeldBack {
        id: TabId,
        path: PathBuf,
        found: Result<DiskMeta, Look>,
        content: String,
    },
    /// The user cancelled the save of document `id`, in the dialog or in the question
    /// about overwriting. If the tab was going to close or the app to quit after this
    /// save, that is called off (#31, #69). `asks_still` says that the window still asks
    /// about overwriting a file for this tab, which can happen when a file picker is
    /// closed. The tab then stays unsaved for that question (#575).
    SaveAbandoned { id: TabId, asks_still: bool },
    /// Focus the tab at `index` (ignored if out of range).
    TabSelected(usize),
    /// Close the tab of document `id` (ignored if there is none). The place would not
    /// do: a busy app gets two clicks on one `×` at once, and by the second one another
    /// tab is at that place (#529). A clean tab closes at once, or when its save is done if
    /// one is running (#353). For a tab with unsaved changes, [`Effect::ConfirmClose`]
    /// lets the shell ask the user first, and the answer is one of the two messages
    /// below. An earlier [`Message::TabCloseSave`] for that tab no longer counts then.
    /// After the last tab closes, a blank one opens.
    TabClosed(TabId),
    /// The user chose not to save an unsaved tab: close it now (#31).
    TabCloseDiscard(TabId),
    /// The user chose to save an unsaved tab before closing it (#31). Its tab
    /// closes when the file is written, unless the file is opened again before that
    /// ([`Message::OpenPathChosen`]). If something was typed in the meantime,
    /// [`Effect::ConfirmClose`] asks again instead (#163).
    TabCloseSave(TabId),

    // ---- Quitting with unsaved changes (#69) ----
    /// The user wants to quit (the ✕ in the title bar, `Alt+F4`, `Ctrl+Q` or
    /// `Cmd+Q`, …). If nothing is unsaved, this returns [`Effect::Quit`] and the
    /// shell exits at once, or later if a file is still being written (#353). Otherwise
    /// it returns [`Effect::ConfirmQuit`], and nothing changes until the user answers
    /// with one of the two messages below, except that an earlier
    /// [`Message::QuitSaveAll`] no longer counts. If the user cancels, the shell sends
    /// nothing.
    QuitRequested,
    /// The user chose to quit without saving (#69): [`Effect::Quit`] follows at once, or
    /// after the last save that is still on its way (#353). If something is changed until
    /// then, [`Effect::ConfirmQuit`] asks again. It also does if a document is unsaved that
    /// is not in `counted`, the ones that the question was about (#448).
    QuitDiscardAll { counted: Vec<TabId> },
    /// The user chose to save every unsaved document before quitting (#69). Each
    /// one is written, or a path is asked for first if it has none
    /// (`PickSavePath`). After that come the ones that a save has to ask about first,
    /// with one [`Effect::ConfirmOverwrite`] at a time. When the last one is saved or
    /// closed, the app quits, or asks again with [`Effect::ConfirmQuit`] if something is
    /// unsaved by then. If one save is cancelled or fails ([`Message::SaveAbandoned`],
    /// [`Message::SaveFailed`]), the app stays open.
    QuitSaveAll,

    // ---- Find / Replace / Go-to-line (#33) ----
    /// Open the find bar and count the matches. The caret stays where it is, also
    /// if the bar still has the query of the last search (ADR-0129).
    FindOpened,
    /// Open the find bar with `query`, which is the text selected on one line in
    /// the editor (#97 item 1). As with [`Message::FindOpened`], the matches are
    /// counted and the caret stays. The bar can be open already (#231).
    FindOpenedWith(String),
    /// Close the find bar and remove the highlight.
    FindClosed,
    /// The query changed. The first match is selected while the user types.
    FindQueryChanged(String),
    /// The replacement text changed.
    ReplaceTextChanged(String),
    /// Switch one search option on or off (case, whole words, regex).
    FindOptionToggled(FindOption),
    /// Select the next match after `selection`, which is what is selected in the editor,
    /// as bytes. If nothing is selected, both are the caret. The shell gets it from its
    /// widget, because the core has none. After the last match comes the first.
    FindNext { selection: (usize, usize) },
    /// Select the match before `selection`. Before the first one comes the last.
    FindPrev { selection: (usize, usize) },
    /// Replace the first match in or after `selection`, then select the next. If nothing
    /// is selected, a match at the caret comes first, also one that ends there.
    ReplaceNext { selection: (usize, usize) },
    /// Replace every match, as one undo step. The same text is selected afterwards. In
    /// `selection`, the caret comes second.
    ReplaceAll { selection: (usize, usize) },
    /// Move the caret to `line`, counted from 1. A number past the end goes to the
    /// last line. The core's lines end at `\n` only, so if the text holds a `\r`, the
    /// shell asks its editor instead (ADR-0223).
    GoToLine(usize),

    // ---- Text operations (#54) ----
    /// Run a text operation in the active document, as one undo step.
    /// `selection` is what is selected in the editor, as bytes with the caret second. The
    /// shell gets it from its widget, because the core has none. If both are the same, that
    /// is the caret. It means the whole document, or for
    /// [`crate::textops::TextOp::Unindent`] the line of the caret.
    TextOperation {
        op: crate::textops::TextOp,
        selection: (usize, usize),
    },

    // ---- Editor zoom / font size (#35) ----
    /// Make the font of the text one step larger, up to the maximum (Ctrl+ +).
    ZoomIn,
    /// Make the font of the text one step smaller, down to the minimum (Ctrl+ -).
    ZoomOut,
    /// Set the font of the text back to the default size (Ctrl+0).
    ZoomReset,

    // ---- Word wrap (#34) ----
    /// Switch word wrap on or off, for all tabs.
    ToggleWordWrap,

    // ---- Line numbers (#41) ----
    /// Show or hide the line numbers, for all tabs.
    ToggleLineNumbers,

    // ---- Light / Dark theme (#36) ----
    /// Switch between the light and the dark theme. The shell then draws the
    /// interface and the code in the new colours.
    ToggleTheme,

    // ---- Font family selection (#61) ----
    /// Set the font of the text. An empty name gives the default font.
    SetEditorFont(String),
    /// Set the font of the interface. An empty name gives the default font.
    SetUiFont(String),

    // ---- Language selection (#32) ----
    /// Set the language of the active tab. `None` is "Auto-detect", and
    /// `Some("Plain Text")` switches the highlighting off. An unknown name is
    /// ignored, and the tab keeps its language. The choice is only for this tab and
    /// is not saved.
    SetLanguage(Option<String>),

    // ---- Character encoding selection (#50/#59/#103) ----
    /// Set the encoding the active tab is saved with, from the picker in the status
    /// bar. This always *converts*. The tab counts as unsaved while its file has
    /// another encoding, and the next save writes the text in the new one, or fails
    /// if that has no way to write one of the characters ([`Effect::WriteFile`]).
    /// The file is not read again. To correct a wrongly detected encoding, use
    /// [`Message::ReopenAs`] (ADR-0038). An unknown label
    /// ([`crate::encoding::FileEncoding::from_label`]) is ignored, as in
    /// [`Message::SetLanguage`].
    SetEncoding(String),

    /// Read the active tab's file again and decode it with an encoding the user
    /// chose, to correct a wrongly detected one (ADR-0038). It is decoded *strictly*
    /// ([`Decode::Strict`]): if the bytes are not valid in that encoding, the text
    /// stays as it is, just as a save is refused when it would lose characters. If the
    /// tab has unsaved changes, the shell asks before it loads the text (#212). An
    /// unknown label ([`crate::encoding::FileEncoding::from_label`]) is ignored, and
    /// so is a tab without a path, because it has no file to read.
    ReopenAs(String),

    // ---- Files changed by another program (#51) ----
    /// The shell's watch has noticed a change to the file of document `id`. This
    /// only *marks* the tab and never changes its text.
    ///
    /// * `Ok` is the file's new fingerprint, to compare with the remembered one.
    ///   If both are equal, it was our own write or the file is back. If the
    ///   content is the same, only the new time is remembered. In both cases the
    ///   status becomes [`DiskStatus::InSync`]. If the content is different, it
    ///   becomes [`DiskStatus::Modified`], or stays [`DiskStatus::Kept`].
    /// * `Err` means that the file was deleted or renamed, or that it is there but
    ///   cannot be read: [`DiskStatus::Gone`]. After "Keep in editor" this is announced
    ///   again only if the file looks different now.
    DiskChanged {
        id: TabId,
        meta: Result<DiskMeta, Look>,
    },
    /// The user wants to load the file of document `id` again after it changed on
    /// disk, and to drop unsaved edits. [`Effect::ReadFile`] reads it, and
    /// [`Message::FileReloaded`] brings the text. Until then the text and the
    /// reported change stay. Nothing happens for a tab without a path.
    ReloadFromDisk { id: TabId },
    /// The user wants to keep the text of document `id`, whose file was changed or is
    /// gone. The text stays, and nothing more is announced: for a changed file until it is
    /// saved or loaded again (ADR-0250), for a missing one until it is there again. After a
    /// change the text counts as unsaved, because the file has another one. While the file
    /// is missing it does not yet, though it should (#208).
    KeepMine { id: TabId },
    /// The user agreed to overwrite the file at `path` with the text of document `id` (see
    /// [`Effect::ConfirmOverwrite`], whose `path` it is). The [`Effect::WriteFile`] that was
    /// held back follows now. `look` is what the file looked like when the question came up. If
    /// it has changed again since, the user is asked again (ADR-0271), or for a file that is not
    /// the tab's, told that the save has failed. `None` if the shell does not know. Then it is
    /// what was last reported of the tab's own file, and of another one the user is asked again.
    /// If the document has no file any more, because its "Save As" has failed,
    /// [`Effect::PickSavePath`] follows instead (#558).
    OverwriteConfirmed {
        id: TabId,
        path: PathBuf,
        look: Option<Look>,
    },

    // ---- About panel and links (#40) ----
    /// Show the About panel.
    AboutOpened,
    /// Hide the About panel.
    AboutClosed,
    /// Open a link of the About panel in the user's browser. Only a safe `https`
    /// URL leads to an [`Effect::OpenUrl`]. Any other is dropped here and never
    /// reaches the system.
    OpenUrl(String),
    /// The text of the licences of the libraries in the app, for the About panel's button
    /// (ADR-0277). The panel closes, and the text is shown in a tab named
    /// `THIRD-PARTY-LICENSES.txt` that has no file and no unsaved changes. If that tab is
    /// still there, it is selected instead.
    LicencesOpened(String),
}

/// The title of the tab with the licences (ADR-0277).
const LICENCES_TITLE: &str = "THIRD-PARTY-LICENSES.txt";

/// A file that the shell has to read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileToRead {
    pub path: PathBuf,
    /// The open document whose text is replaced with the file's
    /// ([`Message::FileReloaded`]), or `None` to open the file as a new one
    /// ([`Message::FileLoaded`]).
    pub tab: Option<TabId>,
    pub decode: Decode,
}

impl FileToRead {
    /// The file at `path`, to be opened as a new document.
    pub fn opening(path: impl Into<PathBuf>) -> Self {
        FileToRead {
            path: path.into(),
            tab: None,
            decode: Decode::Detect,
        }
    }
}

/// Something the shell has to do. `update` returns these and does no I/O itself
/// (ADR-0004).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Show the system's dialog for opening a file.
    PickOpenPath,
    /// Read this file, decode it and report it with the message that
    /// [`FileToRead::tab`] names. If that fails, the shell shows the error instead.
    /// Nothing follows if the user decides not to load a very large file (ADR-0048) or to
    /// keep the unsaved changes of the tab ([`Message::ReopenAs`]), or if the tab was
    /// closed or belongs to another file by then.
    ReadFile(FileToRead),
    /// Show the system's save dialog for document `id`.
    PickSavePath { id: TabId },
    /// Give `content` the line ending `eol` ([`EndOfLine::join`]), encode it as
    /// `encoding` ([`crate::encoding::encode_for_save`]), write the bytes to `path` and
    /// report [`Message::FileSaved`]. If the encoding has no way to write one of the
    /// characters, nothing is written, and the file stays as it was. Then, or if writing
    /// fails, the shell shows the error and sends [`Message::SaveFailed`].
    ///
    /// If the file is not `expected` right before it is written, nothing is written either,
    /// and the shell sends [`Message::SaveHeldBack`]. With `None` it does not look, because
    /// the user has just picked the file in the system's dialog. One of the three messages has
    /// to come, because the next save of this file waits for it (#353).
    WriteFile {
        id: TabId,
        path: PathBuf,
        content: String,
        eol: EndOfLine,
        encoding: FileEncoding,
        expected: Option<Expected>,
    },
    /// Select the bytes from `start` to `end` in the active editor, with the caret at
    /// `end`, and scroll to the caret: a match, or a replacement that was just made. If
    /// `start == end`, only the caret moves there, as for go to line. `start` can be
    /// behind `end`, for a selection that was made backwards.
    RevealRange { start: usize, end: usize },
    /// The core has put another text into document `id`, which was open before and so
    /// has an editor buffer (a reload or a reopen). The shell must build that buffer
    /// again from the document's text (ADR-0041). The document need not be the active
    /// one (#143). This comes before all other effects of the same message. A new
    /// document needs no such effect, because it has no buffer yet.
    TextReplaced { id: TabId },
    /// The core has changed the text of document `id` (undo, redo, replace or a
    /// text operation). The shell must make the same `edit` in that document's editor
    /// buffer (ADR-0252). `edit.at` is a byte offset in the text *before* the edit,
    /// which the buffer still holds. This always comes before an
    /// [`Effect::RevealRange`] of the same message, whose offsets are in the text
    /// *after* the edit.
    ApplyEdit {
        id: TabId,
        edit: crate::history::Edit,
    },
    /// The user wants to close document `id`, which has unsaved changes (#31). This
    /// also comes after [`Message::TabCloseSave`] if there are some again when the file
    /// is written. The shell asks what to do and answers with
    /// [`Message::TabCloseSave`], [`Message::TabCloseDiscard`], or nothing to cancel.
    ConfirmClose { id: TabId },
    /// The user wants to quit while documents have unsaved changes (#69). This also comes
    /// after [`Message::QuitSaveAll`] if something is still unsaved when the last file is
    /// written. The shell shows one question for all of [`State::unsaved`], with their
    /// number and the buttons "Save all", "Discard all" and "Cancel". It answers with
    /// [`Message::QuitSaveAll`], [`Message::QuitDiscardAll`], or nothing to cancel.
    ConfirmQuit,
    /// A save of document `id` would overwrite the file at `path`: another program has
    /// changed it since the app loaded or saved it (ADR-0271), it has bytes that could not be
    /// read ([`Document::lossy`], ADR-0224), or another tab is saving to it (ADR-0221). The
    /// shell must ask the user first. It answers with [`Message::OverwriteConfirmed`] to
    /// write it anyway, [`Message::SaveAsRequested`] to save under another name, or
    /// [`Message::SaveAbandoned`] to cancel.
    ConfirmOverwrite {
        id: TabId,
        /// The file that the question is about, and is named after.
        path: PathBuf,
    },
    /// Show this message where errors from reading and saving are shown (ADR-0166).
    ShowError(String),
    /// The app can exit now: nothing is unsaved, the user chose to discard the
    /// changes, or every save before quitting is done, and no file is being written. The
    /// shell closes the window (#69). The core never ends the program itself.
    Quit,
    /// Save the settings of the app (#38). Emitted when a saved setting changes;
    /// the shell writes the JSON and does not report a write error (ADR-0051).
    SavePreferences(Preferences),
    /// Open `url` in the user's browser, for a link in the About panel (#40). The
    /// core has already checked it with [`crate::io::is_safe_external_url`], and
    /// the shell opens it with [`crate::io::open_external`]. The app makes no
    /// network request itself.
    OpenUrl(String),
}

/// Apply `message` to `state`, returning the effects the shell must run.
pub fn update(state: &mut State, message: Message) -> Vec<Effect> {
    let mut effects = apply(state, message);
    // Any message can end what quitting waits for (#313).
    effects.extend(closing::go_on_quitting(state));
    effects
}

/// What `message` does, without [the next step of quitting](closing::go_on_quitting).
fn apply(state: &mut State, message: Message) -> Vec<Effect> {
    match message {
        Message::NewTab => {
            let id = state.alloc_id();
            state.docs.push(Document::blank(id));
            state.active = state.docs.len() - 1;
            resync_find_after_doc_change(state);
            vec![]
        }

        Message::OpenRequested => vec![Effect::PickOpenPath],

        // The user has asked for the file, so neither the app (#516) nor its tab (#409) waits
        // to close any more.
        Message::OpenPathChosen(path) => {
            state.pending_quit = None;
            match state.tab_of(&path) {
                Some(index) => go_to_tab(state, index),
                None => vec![Effect::ReadFile(FileToRead::opening(path))],
            }
        }

        Message::FileLoaded {
            path,
            content,
            encoding,
            lossy,
            disk,
        } => {
            // It may have got a tab while it was being read (ADR-0221). `disk` may be out
            // of date by now, so it says nothing about that tab.
            if let Some(index) = state.tab_of(&path) {
                return apply(state, Message::TabSelected(index));
            }
            state.pending_quit = None; // the user may have agreed to load it only now (#516)
            let (eol, normalized) = EndOfLine::normalize(content);
            let language = notepad_syntax::detect(&path.to_string_lossy());

            let mut doc = Document::blank(state.alloc_id());
            doc.path = Some(path);
            doc.detected_lang = language;
            doc.load(normalized, eol, encoding, lossy, disk);
            show_new_document(state, doc);
            Vec::from_iter(lossy_effect(state.active_doc()))
        }

        Message::FileReloaded {
            id,
            content,
            encoding,
            lossy,
            disk,
        } => {
            // The same file is read again, so do what a load does: replace the
            // text, detect the line endings again, start a new undo history,
            // remember the new fingerprint and clear a reported change on disk.
            // Only the path and the language stay (ADR-0065).
            let (eol, normalized) = EndOfLine::normalize(content);
            let is_saving = state.is_being_saved(id);
            let mut fx = Vec::new();
            if let Some(doc) = state.doc_mut(id) {
                doc.load(normalized, eol, encoding, lossy, disk);
                doc.outdated = is_saving; // the file gets the text of that save
                fx.push(Effect::TextReplaced { id });
                fx.extend(lossy_effect(doc));
            }
            resync_find_after_doc_change(state);
            fx
        }

        Message::Edited(content) => {
            // The text comes from the editor, so its buffer needs no change.
            state.docs[state.active].commit(content);
            resync_find_after_doc_change(state);
            vec![]
        }

        Message::Undo => undo_or_redo(state, Document::undo),
        Message::Redo => undo_or_redo(state, Document::redo),

        Message::SaveRequested => saving::save_requested(state),

        Message::SaveAsRequested { id } => saving::save_as_requested(state, id),

        Message::SavePathChosen { id, path } => saving::save_path_chosen(state, id, path),

        Message::FileSaved {
            id,
            path,
            disk,
            content,
            encoding,
        } => saving::save_done(state, id, path, disk, content, encoding),

        Message::SaveFailed { id, path, content } => saving::save_failed(state, id, path, content),

        Message::SaveHeldBack {
            id,
            path,
            found,
            content,
        } => saving::save_held_back(state, id, path, found, content),

        Message::SaveAbandoned { id, asks_still } => saving::save_abandoned(state, id, asks_still),

        Message::TabSelected(index) => {
            if index < state.docs.len() {
                state.active = index;
            }
            resync_find_after_doc_change(state);
            vec![]
        }

        Message::TabClosed(id) => closing::tab_closed(state, id),

        Message::TabCloseDiscard(id) => closing::tab_close_discard(state, id),

        Message::TabCloseSave(id) => closing::tab_close_save(state, id),

        // ---- Quitting with unsaved changes (#69) ----
        Message::QuitRequested => closing::quit_requested(state),

        Message::QuitDiscardAll { counted } => closing::quit_discard_all(state, counted),

        Message::QuitSaveAll => closing::quit_save_all(state),

        // ---- Find / Replace / Go-to-line (#33) ----
        Message::FindOpened => find_bar::open(state),
        Message::FindOpenedWith(query) => find_bar::open_with(state, query),
        Message::FindClosed => find_bar::close(state),
        Message::FindQueryChanged(query) => find_bar::set_query(state, query),
        Message::ReplaceTextChanged(text) => find_bar::set_replacement(state, text),
        Message::FindOptionToggled(option) => find_bar::toggle(state, option),
        Message::FindNext { selection } => find_bar::navigate(state, selection, true),
        Message::FindPrev { selection } => find_bar::navigate(state, selection, false),
        Message::ReplaceNext { selection } => find_bar::replace_current(state, selection),
        Message::ReplaceAll { selection } => find_bar::replace_all_matches(state, selection),
        Message::GoToLine(line) => find_bar::go_to_line(state, line),

        Message::TextOperation { op, selection } => text_operations::run(state, op, selection),

        // ---- Settings (#38) ----
        Message::ZoomIn => settings::zoom_in(state),
        Message::ZoomOut => settings::zoom_out(state),
        Message::ZoomReset => settings::zoom_reset(state),
        Message::ToggleWordWrap => settings::toggle_word_wrap(state),
        Message::ToggleLineNumbers => settings::toggle_line_numbers(state),
        Message::ToggleTheme => settings::toggle_theme(state),
        Message::SetEditorFont(name) => settings::set_editor_font(state, name),
        Message::SetUiFont(name) => settings::set_ui_font(state, name),

        // ---- Language and encoding of a tab (#32, #50) ----
        Message::SetLanguage(choice) => language_and_encoding::set_language(state, choice),
        Message::SetEncoding(label) => language_and_encoding::set_encoding(state, label),

        // "Reopen as…": read the active file again and decode it strictly with the
        // chosen encoding, to correct a wrongly detected one. Bytes that are not
        // valid in it are refused. An unknown label is ignored, and so is an
        // untitled tab, because it has no file.
        Message::ReopenAs(label) => {
            let Some(encoding) = FileEncoding::from_label(&label) else {
                return vec![];
            };
            read_again(state.active_doc(), Decode::Strict(encoding))
        }

        // ---- Files changed by another program (#51) ----
        // The watch reports the file's new fingerprint, or `Err` if the file was
        // deleted, renamed or cannot be read. Compare it with the remembered one (ADR-0044) and
        // only *mark* the tab. Never touch the text here (ADR-0043).
        Message::DiskChanged { id, meta } => {
            let Some(doc) = state.doc_mut(id) else {
                return vec![]; // the tab was closed before the event arrived
            };
            let kept = matches!(doc.disk_status, DiskStatus::Kept(_));
            match meta {
                Err(_) if kept => {}
                // The text stays in memory, and the shell offers Save As. The tab
                // should count as unsaved then, but does not yet (#208, ADR-0133).
                Err(look) => {
                    let as_answered = DiskStatus::Gone {
                        answered: true,
                        look,
                    };
                    if doc.disk_status != as_answered {
                        doc.disk_status = DiskStatus::Gone {
                            answered: false,
                            look,
                        };
                    }
                }
                // Our own write, a file that is back, or only a new time (`touch`).
                // Clear any status and tell the user nothing. The time is remembered,
                // so that the shell's quick check matches next time.
                Ok(fresh) if doc.file_is_unchanged(&fresh) => {
                    doc.disk = Some(fresh);
                    doc.disk_status = DiskStatus::InSync;
                }
                // After "Keep mine" nothing more is announced (ADR-0250).
                Ok(fresh) if kept => doc.disk_status = DiskStatus::Kept(fresh),
                // The content is different. Mark the tab. The text is not touched, so
                // unsaved edits stay, and the shell shows the bar that asks what to do.
                Ok(fresh) => doc.disk_status = DiskStatus::Modified(fresh),
            }
            // The shell's view derives the bar from `disk_status`.
            vec![]
        }

        // Load the file again and drop unsaved edits. The shell answers with
        // `FileReloaded`, which replaces the text and clears the status.
        Message::ReloadFromDisk { id } => match state.doc_mut(id) {
            Some(doc) => read_again(doc, Decode::Keep(doc.file_encoding())),
            None => vec![],
        },

        // Keep the text and not the changed file, and announce nothing more. The tab is
        // unsaved from now on (ADR-0250).
        Message::KeepMine { id } => {
            let Some(doc) = state.doc_mut(id) else {
                return vec![];
            };
            match &mut doc.disk_status {
                DiskStatus::Modified(file) => doc.disk_status = DiskStatus::Kept(*file),
                DiskStatus::Gone { answered, .. } => *answered = true,
                DiskStatus::InSync | DiskStatus::Kept(_) => {}
            }
            vec![]
        }

        Message::OverwriteConfirmed { id, path, look } => {
            saving::overwrite_confirmed(state, id, path, look)
        }

        // ---- About panel and links (#40) ----
        Message::AboutOpened => about::open(state),
        Message::AboutClosed => about::close(state),
        Message::OpenUrl(url) => about::open_url(url),
        Message::LicencesOpened(text) => {
            about::close(state);
            // The user has asked for a text, as for a file (#516).
            state.pending_quit = None;
            let open = state
                .docs
                .iter()
                .position(|d| d.path.is_none() && d.name == Some(LICENCES_TITLE));
            if let Some(index) = open {
                return go_to_tab(state, index);
            }
            let mut doc = Document::blank(state.alloc_id());
            doc.name = Some(LICENCES_TITLE);
            // A checkout may have changed the line endings of the file it was made from.
            let (eol, text) = EndOfLine::normalize(text);
            doc.load(text, eol, FileEncoding::default(), false, None);
            show_new_document(state, doc);
            vec![]
        }
    }
}

/// The [`Effect::ReadFile`] that reads the file of `doc` again, or nothing if it has
/// no file.
fn read_again(doc: &Document, decode: Decode) -> Vec<Effect> {
    let Some(path) = doc.path.clone() else {
        return vec![];
    };
    vec![Effect::ReadFile(FileToRead {
        path,
        tab: Some(doc.id),
        decode,
    })]
}

/// The error for a file that was just read into `doc`, if some of its bytes could not
/// be read (#214, ADR-0224).
fn lossy_effect(doc: &Document) -> Option<Effect> {
    doc.lossy().then(|| {
        Effect::ShowError(format!(
            "Parts of \u{201c}{}\u{201d} could not be read and show as \u{FFFD}. If the encoding \
             is wrong, close this message and choose another one under \
             \u{201c}Reopen as\u{2026}\u{201d}.",
            doc.title()
        ))
    })
}

/// Take the document at `index` out of the list. It needs no saving any more, so nothing
/// waits for that (#313). A save that is running already goes on (ADR-0249).
fn remove_doc(state: &mut State, index: usize) {
    let id = state.docs.remove(index).id;
    closing::keep_tab_open(state, id);
    closing::stop_waiting_for(state, id);
}

/// Select the tab at `index`, which the user has asked for, so it no longer waits to close (#409).
fn go_to_tab(state: &mut State, index: usize) -> Vec<Effect> {
    let id = state.docs[index].id;
    closing::keep_tab_open(state, id);
    apply(state, Message::TabSelected(index))
}

/// Add `doc` as the last tab and make it the active one. An untouched blank tab that is
/// alone gives up its place (ADR-0039), and a language picked there is dropped
/// (ADR-0132). `doc` still has an id of its own: a save dialog may be open for the
/// blank tab.
fn show_new_document(state: &mut State, doc: Document) {
    let takes_place = state.docs.len() == 1
        && state.docs[0].is_pristine_blank()
        && !state.is_being_saved(state.docs[0].id);
    if takes_place {
        remove_doc(state, 0);
    }
    state.docs.push(doc);
    state.active = state.docs.len() - 1;
    resync_find_after_doc_change(state);
}

/// Undo or Redo, whichever `step` is. The caret goes to the end of what changed
/// (ADR-0025, #94).
fn undo_or_redo(state: &mut State, step: fn(&mut Document) -> Option<Edit>) -> Vec<Effect> {
    let Some(edit) = step(&mut state.docs[state.active]) else {
        return vec![];
    };
    let caret = edit.at + edit.inserted.len();
    after_rewrite(state, Some(edit), None, (caret, caret))
}

/// Make `new_content` the text of the active document, for a replacement or a text
/// operation. `edit` is what turns the old text into it, or `None` if they are equal.
/// `highlight` and `reveal` are for [`after_rewrite`].
fn rewrite(
    state: &mut State,
    new_content: String,
    edit: Option<Edit>,
    highlight: Option<Match>,
    reveal: (usize, usize),
) -> Vec<Effect> {
    if let Some(edit) = &edit {
        state.docs[state.active].commit_rewrite(new_content, edit.clone());
    }
    after_rewrite(state, edit, highlight, reveal)
}

/// Everything that follows a change that the core has made to the text of the active
/// document by `edit`: count the matches again, with `highlight` as the current one,
/// let the shell make the same edit in the editor's buffer (#137), and then select
/// `reveal`. All offsets are in the new text.
fn after_rewrite(
    state: &mut State,
    edit: Option<Edit>,
    highlight: Option<Match>,
    (start, end): (usize, usize),
) -> Vec<Effect> {
    find_bar::recount(state, highlight);
    let id = state.active_doc().id;
    let mut fx = Vec::from_iter(edit.map(|edit| Effect::ApplyEdit { id, edit }));
    fx.push(Effect::RevealRange { start, end });
    fx
}

#[cfg(test)]
mod test_support;

#[cfg(test)]
mod tests {
    use super::test_support::read_again;
    use super::test_support::*;
    use super::*;
    use crate::find::{self, Matcher};
    use proptest::prelude::*;
    use std::collections::{BTreeSet, HashMap};

    #[test]
    fn starts_with_one_blank_untitled_tab() {
        let s = State::default();
        assert_eq!(s.docs.len(), 1);
        assert_eq!(s.active, 0);
        assert_eq!(s.active_doc().title(), "Untitled");
        assert!(!s.active_doc().dirty());
    }

    #[test]
    fn open_requested_only_asks_the_shell_for_a_path() {
        // Opening takes two steps: this message makes the shell show its dialog,
        // and only the `FileLoaded` that follows changes the documents.
        let mut s = State::default();
        update(&mut s, Message::Edited("draft".into()));
        assert_eq!(
            update(&mut s, Message::OpenRequested),
            vec![Effect::PickOpenPath]
        );
        assert_eq!(s.docs.len(), 1);
        assert_eq!(s.active_doc().content(), "draft");
    }

    #[test]
    fn opening_into_an_untouched_blank_tab_reuses_it() {
        let mut s = State::default();
        load(&mut s, "/tmp/hello.rs", "fn main() {}\n");
        assert_eq!(s.docs.len(), 1, "should reuse the lone blank tab");
        assert_eq!(s.active_doc().title(), "hello.rs");
        assert_eq!(s.active_doc().language(), "Rust");
        assert!(!s.active_doc().dirty());
    }

    #[test]
    fn a_save_of_the_blank_tab_does_not_reach_the_file_that_took_its_place() {
        let mut s = State::default();
        let blank = s.active_doc().id;
        update(&mut s, Message::SaveRequested);
        load(&mut s, "/tmp/a.txt", "a");
        assert_eq!(
            save_as(&mut s, blank, "/tmp/note.txt"),
            [],
            "nothing is written"
        );
        assert_eq!(s.docs.len(), 1);
        assert_eq!(s.active_doc().title(), "a.txt");

        // If the empty text is being written when the file comes, the blank tab stays.
        let mut s = State::default();
        let blank = s.active_doc().id;
        let save = save_as(&mut s, blank, "/tmp/note.txt");
        load(&mut s, "/tmp/a.txt", "a");
        update(&mut s, write_done(&save));
        let tabs: Vec<_> = (s.docs.iter())
            .map(|d| (d.title().into_owned(), d.content()))
            .collect();
        assert_eq!(tabs, [("note.txt".into(), ""), ("a.txt".into(), "a")]);
    }

    #[test]
    fn dropping_many_files_reuses_the_blank_once_then_appends() {
        // Each dropped file comes as its own `FileLoaded` (#42). The first one uses
        // the blank tab and every other one gets a new tab, so N files give N tabs.
        // The last one is active, and each tab has the text of its file.
        let mut s = State::default();
        let files = [
            ("/tmp/a.rs", "fn a() {}\n"),
            ("/tmp/b.txt", "bee\n"),
            ("/tmp/c.md", "# cee\n"),
        ];
        for (path, content) in files {
            load(&mut s, path, content);
        }
        assert_eq!(s.docs.len(), files.len(), "one tab per dropped file");
        assert_eq!(s.active, files.len() - 1, "focus follows the last drop");
        for (i, (_, content)) in files.iter().enumerate() {
            assert_eq!(s.docs[i].content(), content.replace("\r\n", "\n"));
        }
        assert_eq!(s.active_doc().title(), "c.md");
    }

    #[test]
    fn a_file_that_is_open_is_not_opened_again() {
        // Regression (#209): it got a second tab, which knew nothing of the first.
        let mut s = State::default();
        load_with_meta(&mut s, "/t/a.txt", "old", meta(1, 3));
        update(&mut s, Message::Edited("mine".into()));
        update(&mut s, Message::SetEncoding("UTF-16 LE".into()));
        load(&mut s, "/t/b.txt", "bee");
        let before = s.docs.clone();
        let a = || PathBuf::from("/t/a.txt");
        let read_twice = file_loaded(a(), "before the change", Some(meta(1, 3)));
        // Another program changes the file. What was read before says nothing about that.
        let (id, changed) = (s.docs[0].id, meta(2, 15));
        let meta = Ok(changed);
        update(&mut s, disk_changed(id, meta));
        for message in [Message::OpenPathChosen(a()), read_twice] {
            update(&mut s, Message::TabSelected(1));
            let fx = update(&mut s, message);
            assert_eq!(s.docs.len(), 2, "the file has got a second tab");
            assert_eq!(s.active, 0, "its tab is the active one");
            assert_eq!(fx, [], "nothing is read");
            let status = s.active_doc().disk_status;
            assert_eq!(status, DiskStatus::Modified(changed), "the change is known");
        }
        // The text, the unsaved edits and the encoding are as they were, and so are the
        // undo steps.
        for (before, now) in before.iter().zip(&s.docs) {
            assert_eq!(before.content(), now.content());
            assert_eq!(before.encoding, now.encoding);
        }
        update(&mut s, Message::Undo);
        assert_eq!(s.active_doc().content(), "old");

        let c = PathBuf::from("/t/c.txt");
        let fx = update(&mut s, Message::OpenPathChosen(c.clone()));
        let read = Effect::ReadFile(FileToRead::opening(c));
        assert_eq!(fx, vec![read], "this one is not open");
        assert_eq!(s.active, 0, "it has no tab before it is read");
    }

    #[test]
    fn rapid_repeated_loads_never_panic_and_keep_appending() {
        // Hundreds of files dropped at once (#42): nothing panics, no tab is
        // missing, and only the first file uses the blank tab.
        let mut s = State::default();
        for i in 0..500 {
            load(&mut s, &format!("/tmp/f{i}.txt"), &format!("line {i}\n"));
        }
        assert_eq!(s.docs.len(), 500);
        assert_eq!(s.active, 499);
    }

    #[test]
    fn opening_after_edit_adds_a_tab() {
        let mut s = State::default();
        update(&mut s, Message::Edited("dirty".into()));
        load(&mut s, "/tmp/a.txt", "x");
        assert_eq!(s.docs.len(), 2, "dirty blank must not be reused");
        assert_eq!(s.active, 1);
    }

    #[test]
    fn an_edit_makes_a_clean_document_unsaved() {
        let mut s = State::default();
        assert_eq!(update(&mut s, Message::Edited("a".into())), []);
        assert!(s.active_doc().dirty());
        assert_eq!(update(&mut s, Message::Edited("ab".into())), []);
        assert!(s.active_doc().dirty());
    }

    #[test]
    fn going_back_to_the_saved_text_clears_the_dirty_marker() {
        let mut s = State::default();
        load(&mut s, "/tmp/example.txt", "saved\n");
        assert!(!s.active_doc().dirty());

        assert_eq!(update(&mut s, Message::Edited("changed".into())), []);
        assert!(s.active_doc().dirty());

        assert_eq!(update(&mut s, Message::Edited("saved\n".into())), []);
        assert!(!s.active_doc().dirty());
    }

    #[test]
    fn a_blank_tab_whose_encoding_was_picked_does_not_count_as_untouched() {
        // The other tests of `is_pristine_blank` use a tab that nobody has touched.
        // There all three of its conditions hold, so an `||` in place of the `&&`
        // would not fail. Picking an encoding is the only way to make a tab unsaved
        // while it is still empty and untitled. Here one condition fails, and no
        // file may take over this tab.
        let mut s = State::default();
        assert!(
            s.active_doc().is_pristine_blank(),
            "a new tab counts as untouched"
        );

        update(&mut s, Message::SetEncoding("UTF-16 LE".into()));
        assert!(
            s.active_doc().dirty(),
            "picking an encoding marks the tab unsaved"
        );
        assert!(
            s.active_doc().content().is_empty(),
            "…while the buffer stays empty"
        );
        assert!(
            !s.active_doc().is_pristine_blank(),
            "a blank tab that the user has changed must not be used for the file"
        );

        // So opening a file adds a tab, and the picked encoding is not lost.
        load(&mut s, "/tmp/opened.txt", "hello");
        assert_eq!(s.docs.len(), 2, "the touched blank tab is kept");
    }

    #[test]
    fn title_is_the_basename_not_the_full_path() {
        // The title of the window and of the tab is the name of the file, never its
        // full path (ADR-0040). A new document is called Untitled.
        let mut s = State::default();
        assert_eq!(s.active_doc().title(), "Untitled");

        load(&mut s, "/home/user/notes/todo.txt", "hi");
        let title = s.active_doc().title();
        assert_eq!(title, "todo.txt");
        assert!(
            !title.contains('/'),
            "the title must not leak any directory component"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_file_whose_name_is_not_utf_8_gets_its_language() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        let path = |bytes: &[u8]| PathBuf::from(OsStr::from_bytes(bytes));

        // When it is loaded.
        let mut s = State::default();
        let fx = update(
            &mut s,
            file_loaded(path(b"/old/caf\xe9.rs"), "fn main() {}", None),
        );
        assert_eq!(s.active_doc().language(), "Rust");
        assert_eq!(fx, []);
        assert_eq!(s.active_doc().title(), "caf\u{FFFD}.rs");

        // And when it is saved under another name.
        let id = s.active_doc().id;
        let new = path(b"/old/caf\xe9.py");
        let chosen = Message::SavePathChosen {
            id,
            path: new.clone(),
        };
        update(&mut s, chosen);
        let done = file_saved(id, new, s.active_doc().content(), Some(meta(3, 3)));
        update(&mut s, done);
        assert_eq!(s.active_doc().language(), "Python");
        assert_eq!(s.active_doc().title(), "caf\u{FFFD}.py");
    }

    // ---- Character encoding selection (#50/#59/#103) ----------------------

    #[test]
    fn a_loaded_file_keeps_its_detected_encoding_and_counts_as_saved() {
        let mut s = State::default();
        update(
            &mut s,
            Message::FileLoaded {
                path: PathBuf::from("/t/legacy.txt"),
                content: "café".to_string(),
                encoding: enc("Windows-1252"),
                lossy: false,
                disk: None,
            },
        );
        assert_eq!(s.active_doc().encoding, enc("Windows-1252"));
        assert!(!s.active_doc().dirty(), "a freshly loaded file is clean");
    }

    #[test]
    fn reopen_as_on_a_titled_tab_reads_the_file_again() {
        // "Reopen as…" reads the file again and decodes it strictly, to correct a
        // wrongly detected encoding. The text only changes when `FileReloaded`
        // comes. Until then the tab stays clean and keeps its encoding.
        let mut s = State::default();
        load(&mut s, "/t/mojibake.txt", "text"); // clean, has a path
        let id = s.active_doc().id;
        let fx = update(&mut s, Message::ReopenAs("Windows-1252".into()));
        assert_eq!(
            fx,
            vec![Effect::ReadFile(FileToRead {
                path: PathBuf::from("/t/mojibake.txt"),
                tab: Some(id),
                decode: Decode::Strict(enc("Windows-1252")),
            })],
            "a titled tab re-reads its bytes to re-decode"
        );
        assert_eq!(s.active_doc().encoding, FileEncoding::default());
        assert!(
            !s.active_doc().dirty(),
            "the buffer is untouched until FileReloaded"
        );
    }

    #[test]
    fn reopen_as_on_an_untitled_tab_does_nothing() {
        // There is no file to read again, so nothing happens: the text and its
        // encoding stay as they are.
        let mut s = State::default();
        update(&mut s, Message::Edited("scratch".into())); // untitled
        let fx = update(&mut s, Message::ReopenAs("Windows-1252".into()));
        assert!(fx.is_empty(), "no path means no reopen");
        assert_eq!(s.active_doc().encoding, FileEncoding::default());
    }

    #[test]
    fn reopen_as_ignores_an_unknown_label() {
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "plain");
        let fx = update(&mut s, Message::ReopenAs("Not An Encoding".into()));
        assert!(fx.is_empty(), "an unknown label does nothing");
    }

    #[test]
    fn a_reload_announces_the_new_text_before_anything_else() {
        // The shell builds the tab's buffer again only when it is told to (#258). The
        // same text is announced too, so that the caret goes to the start as after any
        // reload. A tab that is not there has no buffer.
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "a");
        let id = s.active_doc().id;
        update(&mut s, Message::NewTab);
        for text in ["b", "b"] {
            let fx = update(&mut s, file_reloaded(id, text, None));
            assert_eq!(fx.first(), Some(&Effect::TextReplaced { id }), "{fx:?}");
            let again = fx[1..]
                .iter()
                .any(|e| matches!(e, Effect::TextReplaced { .. }));
            assert!(!again, "{fx:?}");
        }
        let fx = update(&mut s, file_reloaded(TabId::MAX, "c", None));
        assert!(
            !fx.iter().any(|e| matches!(e, Effect::TextReplaced { .. })),
            "{fx:?}"
        );
    }

    #[test]
    fn a_reloaded_file_replaces_the_text_and_its_line_ending() {
        let mut s = State::default();
        load(&mut s, "/t/win.txt", "a\nb"); // starts LF
        update(&mut s, Message::SetLanguage(Some("Python".into())));
        update(&mut s, Message::Edited("a\nb\nc".into()));
        let id = s.active_doc().id;
        update(
            &mut s,
            Message::FileReloaded {
                id,
                content: "x\r\ny\r\nz".to_string(), // now CRLF
                encoding: enc("Windows-1252"),
                lossy: false,
                disk: None,
            },
        );
        assert_eq!(s.active_doc().content(), "x\ny\nz"); // kept with LF
        assert_eq!(s.active_doc().eol, EndOfLine::Crlf); // detected again
        assert_eq!(s.active_doc().encoding, enc("Windows-1252"));
        assert!(!s.active_doc().dirty(), "a reloaded text counts as saved");
        assert_eq!(
            s.active_doc().title(),
            "win.txt",
            "the path (and so the title) survives a reload"
        );
        assert_eq!(s.active_doc().language(), "Python", "the user's choice");
        // The edit from before belongs to a text that is gone. Taking it back in the new
        // one would remove something else.
        assert_eq!(update(&mut s, Message::Undo), []);
        assert_eq!(s.active_doc().content(), "x\ny\nz");
    }

    #[test]
    fn out_of_range_tab_ops_are_ignored() {
        let mut s = State::default();
        let id = s.active_doc().id;
        update(&mut s, Message::NewTab);
        update(&mut s, Message::TabSelected(0));
        update(&mut s, Message::TabSelected(42));
        assert!(update(&mut s, Message::TabClosed(42)).is_empty());
        assert_eq!((s.active_doc().id, s.docs.len()), (id, 2));
    }

    #[test]
    fn opening_a_file_whose_tab_waits_to_close_keeps_the_tab() {
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "a");
        update(&mut s, Message::Edited("mine".into()));
        let id = s.active_doc().id;
        load(&mut s, "/t/b.txt", "b");
        close_tab(&mut s, 0);
        update(&mut s, Message::TabCloseSave(id));

        update(&mut s, Message::OpenPathChosen("/t/a.txt".into()));
        assert_eq!(s.active_doc().id, id);
        saved(&mut s, id, "/t/a.txt");
        assert_eq!(s.docs.len(), 2, "the file was asked for, so it stays");
        assert!(!s.active_doc().dirty());

        // The answer is forgotten: the next save does not close the tab either.
        update(&mut s, Message::Edited("more".into()));
        saved(&mut s, id, "/t/a.txt");
        assert_eq!(s.docs.len(), 2);
    }

    #[test]
    fn a_click_on_a_tab_and_another_file_do_not_keep_a_tab_that_waits_to_close() {
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "a");
        update(&mut s, Message::Edited("mine".into()));
        let id = s.active_doc().id;
        load(&mut s, "/t/b.txt", "b");
        close_tab(&mut s, 0);
        update(&mut s, Message::TabCloseSave(id));

        update(&mut s, Message::TabSelected(0));
        update(&mut s, Message::OpenPathChosen("/t/b.txt".into()));
        update(&mut s, Message::OpenPathChosen("/t/c.txt".into()));
        saved(&mut s, id, "/t/a.txt");
        assert_eq!(s.docs.len(), 1);
        assert_eq!(s.active_doc().title(), "b.txt");
    }

    // ---- What a change of the text tells the shell ----

    #[test]
    fn undo_and_redo_reveal_the_edit_site() {
        let mut s = State::default();
        update(&mut s, Message::Edited("hello world".into()));
        update(&mut s, Message::Edited("hello BIG world".into())); // insert "BIG " at 6

        // Undo removes "BIG ". The caret goes to where it was (byte 6), so the user
        // sees what changed (#94).
        let undo_fx = update(&mut s, Message::Undo);
        assert_eq!(s.active_doc().content(), "hello world");
        assert_eq!(reveal(&undo_fx), Some((6, 6)));

        // Redo puts it back, and the caret goes to its end.
        let redo_fx = update(&mut s, Message::Redo);
        assert_eq!(s.active_doc().content(), "hello BIG world");
        assert_eq!(reveal(&redo_fx), Some((10, 10)));
    }

    /// The [`Effect::ApplyEdit`]s among the effects, as `(id, edit)` pairs.
    fn applied_edits(fx: &[Effect]) -> Vec<(TabId, crate::history::Edit)> {
        fx.iter()
            .filter_map(|e| match e {
                Effect::ApplyEdit { id, edit } => Some((*id, edit.clone())),
                _ => None,
            })
            .collect()
    }

    /// An edit replacing `removed` at byte `at` with `inserted`.
    fn edit_at(at: usize, removed: &str, inserted: &str) -> crate::history::Edit {
        crate::history::Edit {
            at,
            removed: removed.to_string(),
            inserted: inserted.to_string(),
        }
    }

    #[test]
    fn undo_and_redo_hand_the_shell_the_exact_edit_first() {
        // The shell makes this edit in the editor buffer it already has and does
        // not build it again from the whole text (#137). The edit must come before
        // the reveal, whose offsets are in the text after the edit.
        let mut s = State::default();
        let id = s.active_doc().id;
        update(&mut s, Message::Edited("hello world".into()));
        update(&mut s, Message::Edited("hello BIG world".into()));

        let undo_fx = update(&mut s, Message::Undo);
        assert_eq!(
            undo_fx.first(),
            Some(&Effect::ApplyEdit {
                id,
                edit: edit_at(6, "BIG ", ""),
            })
        );
        assert!(matches!(undo_fx.last(), Some(Effect::RevealRange { .. })));

        let redo_fx = update(&mut s, Message::Redo);
        assert_eq!(
            redo_fx.first(),
            Some(&Effect::ApplyEdit {
                id,
                edit: edit_at(6, "", "BIG "),
            })
        );
        assert!(matches!(redo_fx.last(), Some(Effect::RevealRange { .. })));
    }

    #[test]
    fn replace_and_text_operations_hand_the_shell_the_exact_edit_first() {
        let mut s = State::default();
        let id = s.active_doc().id;
        update(&mut s, Message::Edited("a1 b a2".into()));
        update(&mut s, Message::FindOpened);
        update(&mut s, Message::FindQueryChanged("a".into()));
        update(&mut s, Message::ReplaceTextChanged("xy".into()));

        // Replace one match, then reveal the next one.
        let fx = replace_next(&mut s);
        assert_eq!(s.active_doc().content(), "xy1 b a2");
        assert_eq!(applied_edits(&fx), [(id, edit_at(0, "a", "xy"))]);
        assert!(matches!(fx.first(), Some(Effect::ApplyEdit { .. })));
        assert!(matches!(fx.last(), Some(Effect::RevealRange { .. })));

        // Replace all: one edit, from the first change to the last.
        let fx = update(&mut s, Message::ReplaceAll { selection: (0, 0) });
        assert_eq!(s.active_doc().content(), "xy1 b xy2");
        assert_eq!(applied_edits(&fx), [(id, edit_at(6, "a", "xy"))]);

        // A text operation on the whole document.
        let fx = update(
            &mut s,
            Message::TextOperation {
                op: crate::textops::TextOp::Uppercase,
                selection: (0, 0),
            },
        );
        assert_eq!(s.active_doc().content(), "XY1 B XY2");
        assert_eq!(
            applied_edits(&fx),
            // Only what has changed: the "2" at the end is not part of it.
            [(id, edit_at(0, "xy1 b xy", "XY1 B XY"))]
        );
    }

    #[test]
    fn a_change_of_the_text_reaches_the_editor_and_the_search() {
        use crate::textops::TextOp;
        /// The count, where the highlighted match starts and its number.
        type Readout = (usize, Option<usize>, usize);

        // What the shell is told, and what the find bar says then.
        fn check(s: &mut State, message: Message, effects: &[Effect], readout: Readout) {
            let what = format!("{message:?}");
            assert_eq!(update(s, message), effects, "{what}");
            let find = &s.find;
            let current = find.current.map(|hit| hit.start);
            assert_eq!((find.count, current, find.ordinal), readout, "{what}");
        }

        let mut s = State::default();
        load(&mut s, "/t/a.txt", "a b\na");
        let id = s.active_doc().id;
        let apply = |at, removed, inserted| Effect::ApplyEdit {
            id,
            edit: edit_at(at, removed, inserted),
        };
        let reveal = |start, end| Effect::RevealRange { start, end };
        update(&mut s, Message::FindOpened);
        update(
            &mut s,
            Message::FindOptionToggled(FindOption::CaseSensitive),
        );
        update(&mut s, Message::FindQueryChanged("a".into()));
        update(&mut s, Message::ReplaceTextChanged("aaa".into()));
        let replace = |selection| Message::ReplaceNext { selection };
        let find_next = Message::FindNext { selection: (0, 0) };
        let uppercase = Message::TextOperation {
            op: TextOp::Uppercase,
            selection: (0, 0),
        };

        // Replace.
        let fx = [apply(1, "", "aa"), reveal(6, 7)];
        check(&mut s, replace((0, 1)), &fx, (4, Some(6), 4));
        let fx = [apply(7, "", "aa"), reveal(0, 1)];
        check(&mut s, replace((6, 7)), &fx, (6, Some(0), 1));
        let fx = [apply(7, "aa", ""), reveal(7, 7)];
        check(&mut s, Message::Undo, &fx, (4, None, 0));
        update(&mut s, find_next.clone());
        let fx = [apply(7, "", "aa"), reveal(9, 9)];
        check(&mut s, Message::Redo, &fx, (6, None, 0));
        update(&mut s, Message::Undo);
        update(&mut s, Message::Undo);

        // A text operation.
        update(&mut s, find_next.clone());
        let fx = [apply(0, "a b\na", "A B\nA"), reveal(0, 0)];
        check(&mut s, uppercase, &fx, (0, None, 0));
        update(&mut s, Message::Undo);

        // Replace all.
        update(&mut s, find_next);
        let fx = [apply(1, " b\n", "aa b\naa"), reveal(0, 0)];
        check(
            &mut s,
            Message::ReplaceAll { selection: (0, 0) },
            &fx,
            (6, None, 0),
        );

        // Typing. The editor has the text already.
        let typed = Message::Edited("a b\na".into());
        check(&mut s, typed, &[], (2, None, 0));
    }

    #[test]
    fn typing_hands_the_shell_no_edit() {
        // Typed text comes from the editor. Making the edit there again would
        // double it.
        let mut s = State::default();
        let fx = update(&mut s, Message::Edited("typed".into()));
        assert!(applied_edits(&fx).is_empty());
        let fx = update(&mut s, Message::Edited("typed more".into()));
        assert!(applied_edits(&fx).is_empty());
    }

    #[test]
    fn redo_with_nothing_to_redo_changes_nothing_and_reveals_nothing() {
        let mut s = State::default();
        update(&mut s, Message::Edited("hello".into()));
        // Nothing has been undone, so there is nothing to redo: no new search,
        // and above all no reveal, which would move the caret.
        assert!(update(&mut s, Message::Redo).is_empty());
        assert_eq!(s.active_doc().content(), "hello");

        // The same holds after the one undone step has been redone.
        update(&mut s, Message::Undo);
        update(&mut s, Message::Redo);
        assert!(update(&mut s, Message::Redo).is_empty());
        assert_eq!(s.active_doc().content(), "hello");
    }

    // ---- About panel and links (#40) ----

    const LICENCES: &str = "Licences\nof others\n";

    fn open_licences(s: &mut State) -> Vec<Effect> {
        update(s, Message::LicencesOpened(LICENCES.into()))
    }

    #[test]
    fn the_licences_open_in_an_unchanged_tab_and_close_the_about_panel() {
        let mut s = State::default();
        update(&mut s, Message::AboutOpened);
        let effects = open_licences(&mut s);
        assert!(!s.about_open());
        assert_eq!(
            s.docs.len(),
            1,
            "the untouched blank tab gives up its place"
        );
        assert_eq!(effects, []);
        let doc = s.active_doc();
        assert_eq!(doc.title(), "THIRD-PARTY-LICENSES.txt");
        assert_eq!(doc.content(), LICENCES);
        assert_eq!(doc.path, None, "there is no file to save over");
        assert!(!doc.dirty());
        assert_eq!(update(&mut s, Message::Undo), [], "nothing to undo");
        close_tab(&mut s, 0);
        assert_eq!(
            s.active_doc().title(),
            "Untitled",
            "closed without a question"
        );
    }

    #[test]
    fn the_licences_keep_crlf_apart_from_the_text() {
        let mut s = State::default();
        update(&mut s, Message::LicencesOpened("a\r\nb\r\n".into()));
        assert_eq!(s.active_doc().content(), "a\nb\n");
        assert_eq!(s.active_doc().eol, EndOfLine::Crlf);
    }

    #[test]
    fn the_licences_that_are_open_are_shown_again_and_not_opened_twice() {
        let mut s = State::default();
        update(&mut s, Message::Edited("mine".into()));
        open_licences(&mut s);
        assert_eq!(s.docs.len(), 2, "a tab with text in it stays");
        update(&mut s, Message::Edited("changed".into()));
        update(&mut s, Message::TabSelected(0));
        open_licences(&mut s);
        assert_eq!(s.docs.len(), 2);
        assert_eq!(s.active, 1);
        assert_eq!(s.active_doc().content(), "changed", "what was typed stays");
    }

    #[test]
    fn licences_saved_as_a_file_are_a_file_like_any_other() {
        let mut s = State::default();
        open_licences(&mut s);
        let id = s.active_doc().id;
        let fx = save_as(&mut s, id, "/tmp/mine.txt");
        update(&mut s, write_done(&fx));
        assert_eq!(s.active_doc().title(), "mine.txt");
        open_licences(&mut s);
        assert_eq!(
            s.docs.len(),
            2,
            "the app's own text again, in a tab of its own"
        );
        assert_eq!(s.active_doc().title(), "THIRD-PARTY-LICENSES.txt");
    }

    #[test]
    fn asking_for_the_licences_calls_off_quitting_and_closing_their_tab() {
        let mut s = State::default();
        open_licences(&mut s);
        let id = s.active_doc().id;
        s.pending_close.push(id);
        s.pending_quit = Some(vec![id]);
        open_licences(&mut s);
        assert_eq!(s.pending_quit, None);
        assert!(s.pending_close.is_empty());

        let mut s = State {
            pending_quit: Some(vec![]),
            ..State::default()
        };
        let effects = open_licences(&mut s);
        assert!(!effects.contains(&Effect::Quit), "{effects:?}");
        assert_eq!(s.pending_quit, None);
    }

    // ---- Files changed by another program (#51) ----

    #[test]
    fn the_fingerprint_of_a_loaded_file_is_kept() {
        let mut s = State::default();
        let m = meta(7, 3);
        load_with_meta(&mut s, "/t/a.txt", "abc", m);
        assert_eq!(s.active_doc().disk_meta(), Some(&m));
        assert_eq!(s.active_doc().disk_status, DiskStatus::InSync);
    }

    #[test]
    fn external_change_while_clean_marks_modified_without_touching_the_buffer() {
        let mut s = State::default();
        load_with_meta(&mut s, "/t/a.txt", "abc", meta(1, 3));
        let id = s.active_doc().id;
        let fx = update(
            &mut s,
            // different content
            disk_changed(id, Ok(meta(2, 4))),
        );
        assert!(
            fx.is_empty(),
            "only the state is marked, and `view` makes the bar from it"
        );
        assert_eq!(s.active_doc().disk_status, DiskStatus::Modified(meta(2, 4)));
        assert_eq!(s.active_doc().disk_meta(), Some(&meta(2, 4)));
        assert_eq!(
            s.active_doc().content(),
            "abc",
            "the buffer is never touched"
        );
    }

    #[test]
    fn external_change_while_dirty_preserves_unsaved_edits() {
        // The most important case: when another program changes the file, what the
        // user has typed must never be lost.
        let mut s = State::default();
        load_with_meta(&mut s, "/t/a.txt", "abc", meta(1, 3));
        update(&mut s, Message::Edited("abc + mine".into()));
        assert!(s.active_doc().dirty());
        let id = s.active_doc().id;
        update(&mut s, disk_changed(id, Ok(meta(2, 9))));
        assert_eq!(s.active_doc().disk_status, DiskStatus::Modified(meta(2, 9)));
        assert_eq!(
            s.active_doc().content(),
            "abc + mine",
            "unsaved edits survive"
        );
        assert!(s.active_doc().dirty(), "and the tab stays dirty");
    }

    #[test]
    fn our_own_write_is_not_seen_as_an_external_change() {
        let mut s = State::default();
        load_with_meta(&mut s, "/t/a.txt", "abc", meta(1, 3));
        let id = s.active_doc().id;
        let changed = Ok(meta(2, 9));
        update(&mut s, disk_changed(id, changed));
        // We save over that, and the shell reports the new fingerprint of the file.
        let fx = overwrite(&mut s, id, None);
        update(&mut s, write_done_as(&fx, meta(5, 3)));
        assert_eq!(s.active_doc().disk_status, DiskStatus::InSync);
        assert_eq!(s.active_doc().disk_meta(), Some(&meta(5, 3)));
        // Then the watch reports our own write, with that same fingerprint. Nothing
        // must happen, and no bar may appear.
        update(&mut s, disk_changed(id, Ok(meta(5, 3))));
        assert_eq!(s.active_doc().disk_status, DiskStatus::InSync);
    }

    #[test]
    fn a_touch_with_no_content_change_does_not_prompt() {
        let mut s = State::default();
        // The remembered time is UNIX_EPOCH + 1 s (from `meta(1, 3)`).
        load_with_meta(&mut s, "/t/a.txt", "abc", meta(1, 3));
        let id = s.active_doc().id;
        // The same hash, so the same content, and only a newer time, as `touch` gives. The
        // size is newer too: another program wrote the last letter while the file was read.
        let touched = DiskMeta {
            modified: Some(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(99)),
            len: 4,
            hash: 1,
        };
        update(&mut s, disk_changed(id, Ok(touched)));
        assert_eq!(
            s.active_doc().disk_status,
            DiskStatus::InSync,
            "no false alarm"
        );
        assert_eq!(
            s.active_doc().disk_meta(),
            Some(&touched),
            "the new time is kept, so the file is not read again next time"
        );
    }

    #[test]
    fn a_deleted_file_is_marked_gone_and_keeps_the_buffer() {
        let mut s = State::default();
        load_with_meta(&mut s, "/t/a.txt", "abc", meta(1, 3));
        let id = s.active_doc().id;
        update(&mut s, disk_changed(id, GONE));
        assert_eq!(
            s.active_doc().disk_status,
            DiskStatus::Gone {
                answered: false,
                look: Err(ErrorKind::NotFound)
            }
        );
        assert_eq!(s.active_doc().disk_meta(), None);
        assert_eq!(
            s.active_doc().content(),
            "abc",
            "the buffer is kept in memory"
        );
        // Somebody has deleted or moved the file, so saving does not simply write it again
        // (ADR-0271).
        assert_eq!(
            update(&mut s, Message::SaveRequested),
            [ask_to_overwrite(id, "a.txt")]
        );
    }

    #[test]
    fn reload_from_disk_emits_a_reload_then_replaces_the_buffer() {
        let mut s = State::default();
        let encoding = enc("Windows-1252");
        update(
            &mut s,
            Message::FileLoaded {
                path: PathBuf::from("/t/a.txt"),
                content: "old".into(),
                encoding,
                lossy: false,
                disk: Some(meta(1, 3)),
            },
        );
        let id = s.active_doc().id;
        update(&mut s, disk_changed(id, Ok(meta(2, 3))));
        // The user clicks Reload: the core asks the shell to re-read the file, in the same
        // encoding.
        let fx = update(&mut s, Message::ReloadFromDisk { id });
        assert_eq!(
            fx,
            vec![Effect::ReadFile(FileToRead {
                path: PathBuf::from("/t/a.txt"),
                tab: Some(id),
                decode: Decode::Keep(encoding),
            })]
        );
        // Until the shell answers, which may take an answer of the user first
        // (ADR-0048), the text and the reported change stay.
        assert_eq!(s.active_doc().content(), "old");
        assert_eq!(s.active_doc().disk_status, DiskStatus::Modified(meta(2, 3)));
        // The shell sends back the new text and the new fingerprint.
        update(
            &mut s,
            Message::FileReloaded {
                id,
                content: "new from disk".into(),
                encoding,
                lossy: false,
                disk: Some(meta(2, 3)),
            },
        );
        assert_eq!(s.active_doc().content(), "new from disk");
        assert_eq!(s.active_doc().disk_status, DiskStatus::InSync);
        assert_eq!(s.active_doc().disk_meta(), Some(&meta(2, 3)));
        assert!(!s.active_doc().dirty(), "a reloaded text counts as saved");
    }

    /// Read `file`, whose bytes are `bytes`, and report it, as the shell does.
    fn read(s: &mut State, file: FileToRead, bytes: &[u8]) {
        let (content, encoding, lossy) = file.decode.decode(bytes.to_vec()).expect("valid bytes");
        let disk = None;
        let message = match file.tab {
            None => Message::FileLoaded {
                path: file.path,
                content,
                encoding,
                lossy,
                disk,
            },
            Some(id) => Message::FileReloaded {
                id,
                content,
                encoding,
                lossy,
                disk,
            },
        };
        update(s, message);
    }

    /// A tab for a file with these bytes.
    fn opened(bytes: &[u8]) -> State {
        let mut s = State::default();
        read(&mut s, FileToRead::opening("/t/a.txt"), bytes);
        s
    }

    /// Send `message`, which reads the active tab's file again. By now the file has
    /// these bytes. Returns the new text and the name of its encoding.
    fn read_again_after(s: &mut State, message: Message, bytes: &[u8]) -> (String, &'static str) {
        let mut fx = update(s, message);
        let Some(Effect::ReadFile(file)) = fx.pop() else {
            panic!("nothing is read");
        };
        read(s, file, bytes);
        let doc = s.active_doc();
        assert!(!doc.dirty(), "the tab has the text of the file");
        (doc.content().to_string(), doc.encoding.label())
    }

    fn reload(s: &mut State, bytes: &[u8]) -> (String, &'static str) {
        let id = s.active_doc().id;
        read_again_after(s, Message::ReloadFromDisk { id }, bytes)
    }

    /// Pick an encoding in the list and save the file in it.
    fn convert(s: &mut State, label: &str) {
        update(s, Message::SetEncoding(label.into()));
        let id = s.active_doc().id;
        saved(s, id, "/t/a.txt");
    }

    fn bytes_in(label: &str, text: &str) -> Vec<u8> {
        crate::encoding::encode_for_save(text, enc(label)).expect("has these characters")
    }

    #[test]
    fn a_reload_recognises_the_encoding_again_if_the_bytes_show_a_different_one() {
        // Regression (#287, #386): the file was read in the encoding it had before.
        for (had, now, text) in [
            // Some bytes are not valid in the old encoding.
            ("UTF-8", "Windows-1252", "café crème"),
            ("Shift_JIS", "Windows-1252", "café crème"),
            ("GBK", "ISO-8859-2", "Zażółć gęślą jaźń."),
            // Valid UTF-8 with a letter that is not ASCII.
            ("Windows-1252", "UTF-8", "café"),
            ("Shift_JIS", "UTF-8", "日本"),
            // There is a BOM.
            ("UTF-8", "UTF-8 BOM", "plain"),
            ("Windows-1252", "UTF-8 BOM", "café crème"),
            ("ISO-8859-2", "UTF-16 LE", "café"),
            // The BOM is gone. These four bytes are also valid in UTF-16.
            ("UTF-8 BOM", "UTF-8", "abcd"),
            ("UTF-16 LE", "UTF-8", "abcd"),
            ("UTF-16 BE", "Windows-1252", "café crème"),
        ] {
            let mut s = opened(b"");
            convert(&mut s, had);
            let got = reload(&mut s, &bytes_in(now, text));
            assert_eq!(got, (text.to_string(), now), "it was in {had}");
        }
    }

    #[test]
    fn a_reload_does_not_use_an_encoding_that_was_not_saved() {
        // Regression (#213): the file was read in the encoding chosen for the next
        // save, which it does not have.
        let mut s = opened(b"abc");
        update(&mut s, Message::SetEncoding("UTF-16 LE".into()));
        assert_eq!(reload(&mut s, b"abcd"), ("abcd".to_string(), "UTF-8"));

        // Nor does such a choice take the place of one that was saved.
        convert(&mut s, "ISO-8859-2");
        update(&mut s, Message::SetEncoding("UTF-16 LE".into()));
        let polish = bytes_in("ISO-8859-2", "żółw");
        assert_eq!(reload(&mut s, &polish), ("żółw".to_string(), "ISO-8859-2"));
    }

    #[test]
    fn a_reload_keeps_the_encoding_if_the_bytes_show_no_other() {
        // Recognising these files again would give another encoding: ASCII looks like
        // UTF-8, and so does UTF-16 without a BOM, and a short text is easily taken for
        // something else. It makes no difference how the tab got its encoding.
        for (label, long, short) in [
            ("ISO-8859-2", "Zażółć gęślą jaźń.", "żółw"),
            ("Shift_JIS", "日本語のテキストです。", "これは日本語です。"),
            ("GBK", "中文文本", "你好"),
            ("Windows-1252", "café crème", "“€€€€€€€€”"),
        ] {
            let recognised = opened(&bytes_in(label, long));
            let mut reopened = opened(b"plain");
            read_again_after(&mut reopened, Message::ReopenAs(label.into()), b"plain");
            let mut converted = opened(b"plain");
            convert(&mut converted, label);
            for mut s in [recognised, reopened, converted] {
                for text in ["", "plain.", short, "", short] {
                    let got = reload(&mut s, &bytes_in(label, text));
                    assert_eq!(got, (text.to_string(), label));
                }
            }
        }

        // An empty file keeps its BOM too.
        for label in ["UTF-8 BOM", "UTF-16 LE", "UTF-16 BE"] {
            let mut s = opened(&bytes_in(label, "é"));
            assert_eq!(reload(&mut s, b""), (String::new(), label));
        }

        let bare = |text| bytes_in("UTF-16 LE", text)[2..].to_vec();
        let mut s = opened(&bare("a"));
        read_again_after(&mut s, Message::ReopenAs("UTF-16 LE".into()), &bare("a"));
        for text in ["ab", "abc", "日本"] {
            assert_eq!(reload(&mut s, &bare(text)), (text.to_string(), "UTF-16LE"));
        }
    }

    #[test]
    fn a_reload_cannot_see_every_new_encoding() {
        // The price of ADR-0247: these files are read in a wrong encoding.
        for (had, now, shown) in [
            // Every byte is valid in Windows-1252.
            ("Windows-1252", bytes_in("Shift_JIS", "日本"), "“ú–{"),
            ("Windows-1252", bytes_in("ISO-8859-2", "żółw"), "¿ó³w"),
            // One letter in GBK that is also one in UTF-8.
            ("GBK", bytes_in("GBK", "一"), "һ"),
            // In Windows-1252 this is "café", but the last byte can be half a letter in GBK.
            ("GBK", b"caf\xe9".to_vec(), "caf\u{FFFD}"),
            // UTF-16 without the BOM it had.
            ("UTF-16 LE", b"a\0b\0".to_vec(), "a\0b\0"),
        ] {
            let mut s = opened(b"");
            convert(&mut s, had);
            assert_eq!(reload(&mut s, &now).0, shown);
        }

        // ASCII in a file that never had a BOM and was reopened as UTF-16.
        let mut s = opened(b"a\0");
        read_again_after(&mut s, Message::ReopenAs("UTF-16 LE".into()), b"a\0");
        assert_eq!(reload(&mut s, b"abcd").0, "扡摣");
        assert_eq!(reload(&mut s, b"abc").0, "扡�");
    }

    #[test]
    fn a_growing_log_in_an_old_encoding_keeps_it_wherever_it_was_cut_off() {
        for (label, encoding, text) in [
            ("Shift_JIS", encoding_rs::SHIFT_JIS, "日本語"),
            ("GBK", encoding_rs::GBK, "中文文本"),
            ("UTF-16 LE", encoding_rs::UTF_16LE, "log 日😀"),
        ] {
            let log = bytes_in(label, text);
            // UTF-16 without its BOM.
            let log = log.strip_prefix(b"\xFF\xFE").unwrap_or(&log);
            for end in 0..=log.len() {
                let mut s = opened(b"");
                read_again_after(&mut s, Message::ReopenAs(label.into()), b"");
                let (expected, _) = encoding.decode_without_bom_handling(&log[..end]);
                assert_eq!(reload(&mut s, &log[..end]).0, expected);
                assert_eq!(reload(&mut s, log).0, text);
            }
        }
    }

    #[test]
    fn a_log_that_is_opened_in_the_middle_of_a_letter_is_right_after_a_reload() {
        // Regression (#468): it opened as Windows-1252, and `Reload` kept that.
        let log = bytes_in(
            "GBK",
            "2026-12-26 服务已启动\n2026-12-26 错误，文件已更改\n",
        );
        let cut_off = log.len() - 12;
        let mut s = opened(&log[..cut_off]);
        let shown = "2026-12-26 服务已启动\n2026-12-26 错误�";
        assert_eq!(s.active_doc().content(), shown);
        let shown = "2026-12-26 服务已启动\n2026-12-26 错误，文件已更改\n";
        assert_eq!(reload(&mut s, &log), (shown.to_string(), "GBK"));
    }

    #[test]
    fn one_byte_that_does_not_fit_makes_a_reload_guess() {
        // Also the price of ADR-0247: the guess is mostly Windows-1252, and "Reopen as…"
        // refuses the right encoding then.
        let damaged = |bytes: &[u8]| [&bytes[..4], b"\xFF", &bytes[5..]].concat();
        let log = "Der Dienst läuft, geprüft.".as_bytes();
        let japanese = &bytes_in("Shift_JIS", "日本語のテキストです。")[..];
        for (label, good, bad, shown) in [
            ("UTF-8", log, damaged(log), "Der ÿienst lÃ¤uft"),
            ("Shift_JIS", japanese, damaged(japanese), "“ú–{ÿê"),
        ] {
            let mut s = opened(b"");
            read_again_after(&mut s, Message::ReopenAs(label.into()), good);
            let (text, now) = reload(&mut s, &bad);
            assert!(text.starts_with(shown), "{text}");
            assert_eq!(now, "Windows-1252");
            assert!(Decode::Strict(enc(label)).decode(bad).is_err());

            // When the bytes are right again, only UTF-8 is recognised. In Windows-1252
            // every byte is valid, so the others stay that.
            let utf_8 = reload(&mut s, good).1 == "UTF-8";
            assert_eq!(utf_8, label == "UTF-8");
        }
    }

    #[test]
    fn a_growing_log_ends_up_right_wherever_it_was_cut_off() {
        // Regression (#387): if the last letter was cut off, all of the text turned into
        // wrong letters. That still happens if there is no other letter that is not
        // ASCII, but only until the next `Reload`.
        let log = "log: ü läuft 日本 😀\n".as_bytes();
        let only_letter = log.iter().position(|b| !b.is_ascii()).unwrap() + 1;
        for first in 0..=log.len() {
            for next in first..=log.len() {
                let mut s = opened(&log[..first]);
                let (text, label) = reload(&mut s, &log[..next]);
                if next == only_letter {
                    assert_ne!(label, "UTF-8");
                } else {
                    let expected = String::from_utf8_lossy(&log[..next]);
                    assert_eq!((&*text, label), (&*expected, "UTF-8"));
                }
            }
        }
    }

    #[test]
    fn reload_from_disk_without_a_path_does_nothing() {
        let mut s = State::default();
        // A fresh untitled tab has no path.
        let id = s.active_doc().id;
        assert!(update(&mut s, Message::ReloadFromDisk { id }).is_empty());
    }

    /// A clean tab with the file `/t/a.txt`, which another program has changed, and the
    /// answer "Keep mine". Returns the id of the document.
    fn kept_mine(s: &mut State) -> TabId {
        load_with_meta(s, "/t/a.txt", "abc", meta(1, 3));
        let id = s.active_doc().id;
        let changed = Ok(meta(2, 9));
        update(s, disk_changed(id, changed));
        assert!(s.active_doc().disk_status.is_announced());
        assert!(!s.active_doc().dirty(), "nothing was edited or answered");
        assert_eq!(update(s, Message::KeepMine { id }), []);
        assert!(s.active_doc().dirty());
        id
    }

    #[test]
    fn a_file_is_read_again_only_if_something_new_can_be_in_it() {
        let opened = || {
            let mut s = State::default();
            load_with_meta(&mut s, "/t/a.txt", "abc", meta(1, 3));
            s
        };
        let nothing_new = |s: &State, now: DiskMeta| {
            let look = Ok((now.modified, now.len));
            s.active_doc().nothing_new(look)
        };
        let s = opened();
        assert!(nothing_new(&s, meta(1, 3)));
        assert!(!nothing_new(&s, meta(2, 3)), "another time");
        assert!(!nothing_new(&s, meta(1, 4)), "another size");
        assert!(!s.active_doc().nothing_new(Err(ErrorKind::NotFound)));

        // It is known to have changed. With another size than at first it cannot have its old
        // content back, so a log that grows is not read each time (#309).
        for answered in [false, true] {
            let mut s = opened();
            let id = s.active_doc().id;
            let changed = Ok(meta(2, 9));
            update(&mut s, disk_changed(id, changed));
            if answered {
                update(&mut s, Message::KeepMine { id });
            }
            assert!(nothing_new(&s, meta(2, 9)));
            assert!(nothing_new(&s, meta(3, 12)), "it grows");
            assert!(!nothing_new(&s, meta(3, 3)), "the old size");
        }

        // Whatever is there after the file was gone is new.
        let mut s = opened();
        let id = s.active_doc().id;
        update(&mut s, disk_changed(id, GONE));
        assert!(!nothing_new(&s, meta(1, 3)));
    }

    #[test]
    fn after_keep_mine_nothing_is_announced_but_a_save_asks() {
        // Regression (#329): each new line in a log brought the message back.
        let mut s = State::default();
        let id = kept_mine(&mut s);
        for file in [Ok(meta(2, 9)), Ok(meta(3, 12)), GONE, Ok(meta(4, 5)), GONE] {
            update(&mut s, disk_changed(id, file));
            let doc = s.active_doc();
            assert!(!doc.disk_status.is_announced(), "the file is now {file:?}");
            assert_eq!((doc.content(), doc.dirty()), ("abc", true));
            let fx = update(&mut s, Message::SaveRequested);
            assert_eq!(fx, [ask_to_overwrite(id, "a.txt")], "{file:?}");
        }
    }

    #[test]
    fn keep_mine_ends_when_the_file_and_the_text_are_the_same_again() {
        type End = fn(TabId) -> Message;
        let ends: [(&str, End); 3] = [
            ("saved", |id| Message::OverwriteConfirmed {
                id,
                path: PathBuf::from("/t/a.txt"),
                look: None,
            }),
            ("loaded again", |id| {
                file_reloaded(id, "new", Some(meta(2, 9)))
            }),
            ("has its old content back", |id| {
                disk_changed(id, Ok(meta(1, 3)))
            }),
        ];
        for (what, end) in ends {
            let mut s = State::default();
            let id = kept_mine(&mut s);
            let mut fx = update(&mut s, end(id));
            if !writes(&fx).is_empty() {
                fx = update(&mut s, write_done(&fx));
            }
            let mut expected = vec![];
            if what == "loaded again" {
                expected.push(Effect::TextReplaced { id });
            }
            assert_eq!(fx, expected, "{what}");
            let doc = s.active_doc();
            let now = (doc.disk_status, doc.dirty());
            assert_eq!(now, (DiskStatus::InSync, false), "{what}");
            let changed = Ok(meta(7, 7));
            update(&mut s, disk_changed(id, changed));
            assert!(s.active_doc().disk_status.is_announced(), "{what}");
        }
    }

    #[test]
    fn a_text_that_was_kept_is_unsaved() {
        // Regression (#404): closing the tab or quitting asked nothing, and the text was gone,
        // because the file has the one of the other program.
        let mut s = State::default();
        let id = kept_mine(&mut s);
        let fx = close_tab(&mut s, 0);
        assert!(matches!(fx.as_slice(), [Effect::ConfirmClose { id: asked }] if *asked == id));
        let fx = update(&mut s, Message::QuitRequested);
        assert_eq!(fx, [Effect::ConfirmQuit]);
        assert_eq!(s.unsaved().len(), 1);
        // An edit that is taken back does not make it a saved one either.
        update(&mut s, Message::Edited("abcd".into()));
        update(&mut s, Message::Undo);
        assert!(s.active_doc().dirty());
        // "Save all" does not overwrite the file without asking.
        let fx = update(&mut s, Message::QuitSaveAll);
        assert_eq!(fx, [ask_to_overwrite(id, "a.txt")]);
    }

    #[test]
    fn keep_in_editor_remembers_that_the_file_is_gone() {
        // Regression (#278): the answer cleared the status, so the next report about the
        // missing file looked like news.
        let mut s = State::default();
        let known = meta(1, 3);
        load_with_meta(&mut s, "/t/a.txt", "abc", known);
        let id = s.active_doc().id;
        let save_asks = |s: &mut State| {
            let fx = update(s, Message::SaveRequested);
            match fx.as_slice() {
                [Effect::ConfirmOverwrite { .. }, ..] => true,
                [Effect::WriteFile { .. }, ..] => {
                    // It fails, so that the tab still knows the file as it was before.
                    update(s, write_failed(&fx));
                    false
                }
                fx => panic!("a save asks or writes: {fx:?}"),
            }
        };

        // It is deleted again after it was back with the content we know, and again after
        // it was back with another one.
        for back in [known, meta(2, 9)] {
            update(&mut s, disk_changed(id, GONE));
            assert!(save_asks(&mut s), "gone, before the answer");
            update(&mut s, Message::KeepMine { id });
            assert!(!save_asks(&mut s), "gone, after the answer");

            let meta = Ok(back);
            update(&mut s, disk_changed(id, meta));
            assert_eq!(save_asks(&mut s), back != known, "back as {back:?}");
        }
        update(&mut s, disk_changed(id, GONE));
        assert!(save_asks(&mut s), "gone once more");
    }

    #[test]
    fn keep_in_editor_holds_for_a_file_that_cannot_be_read_until_it_looks_different() {
        // Regression (#431): the message came back with each change in the folder.
        let time = |s| SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(s);
        let looks: [Look; 5] = [
            Ok((Some(time(1)), 5)),
            Ok((Some(time(2)), 5)),
            Ok((Some(time(2)), 6)),
            Err(ErrorKind::TimedOut),
            Err(ErrorKind::NotFound),
        ];
        let mut s = State::default();
        load_with_meta(&mut s, "/t/a.log", "abc", meta(1, 3));
        update(&mut s, Message::Edited("mine".into()));
        let id = s.active_doc().id;
        for look in looks {
            let report = disk_changed(id, Err(look));
            update(&mut s, report.clone());
            assert!(s.active_doc().disk_status.is_announced(), "{look:?}");
            assert_eq!(asked(&update(&mut s, Message::SaveRequested)), [id]);
            update(&mut s, Message::KeepMine { id });
            update(&mut s, report);
            assert!(!s.active_doc().disk_status.is_announced(), "{look:?}");
            // Only a missing file cannot be lost. One that cannot be read can be, and the
            // user was not told that there is one.
            let fx = update(&mut s.clone(), Message::SaveRequested);
            let is_missing = look == Err(ErrorKind::NotFound);
            assert_eq!(written(&fx).is_empty(), !is_missing, "{look:?}");
            assert_eq!(asked(&fx).is_empty(), is_missing, "{look:?}");
        }
    }

    #[test]
    fn a_file_that_is_opened_while_the_app_waits_to_close_keeps_it_open() {
        // Regression (#516): the app closed as soon as the save was done.
        let quits = |s: &State| {
            let counted = s.unsaved();
            [Message::QuitSaveAll, Message::QuitDiscardAll { counted }]
        };
        let file = |path: &str| Message::OpenPathChosen(path.into());
        for way in 0..2 {
            let mut s = State::default();
            load(&mut s, "/t/a.txt", "a");
            update(&mut s, Message::Edited("mine".into()));
            let writes = update(&mut s, Message::SaveRequested);
            let quit = quits(&s)[way].clone();
            assert!(!has_quit(&update(&mut s, quit)), "it waits for the save");

            // Without a file, it closes.
            assert!(has_quit(&update(&mut s.clone(), write_done(&writes))));
            // The save can end before the new file is read. Its own file needs no reading.
            for path in ["/t/b.txt", "/t/a.txt"] {
                let mut s = s.clone();
                update(&mut s, file(path));
                assert!(!has_quit(&update(&mut s, write_done(&writes))), "{path}");
                assert!(s.docs.iter().all(|d| !d.dirty()));
                // The next Ctrl+Q closes the app as always.
                assert!(has_quit(&update(&mut s, Message::QuitRequested)));
            }
            // A large file opens when the user agrees, and was asked for before that.
            load(&mut s, "/t/large.txt", "large");
            assert!(!has_quit(&update(&mut s, write_done(&writes))));
        }
    }

    /// The messages that the effects show as errors.
    fn errors(fx: &[Effect]) -> Vec<&str> {
        fx.iter()
            .filter_map(|e| match e {
                Effect::ShowError(message) => Some(message.as_str()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_file_with_unreadable_bytes_says_so_when_it_is_read() {
        let mut s = State::default();
        let fx = load_lossy(&mut s, "/t/old.txt");
        assert_eq!(
            errors(&fx),
            [
                "Parts of \u{201c}old.txt\u{201d} could not be read and show as \u{FFFD}. If the \
                 encoding is wrong, close this message and choose another one under \
                 \u{201c}Reopen as\u{2026}\u{201d}."
            ]
        );
        // The message names the file that was read, also if another tab is active.
        let id = s.active_doc().id;
        assert!(errors(&load(&mut s, "/t/fine.txt", "fine")).is_empty());
        let fx = read_again(&mut s, id, true);
        assert_eq!(errors(&fx).len(), 1);
        assert!(errors(&fx)[0].starts_with("Parts of \u{201c}old.txt\u{201d} could not be read "));
        assert!(errors(&read_again(&mut s, id, false)).is_empty());
    }

    #[test]
    fn a_file_does_not_open_in_a_blank_tab_that_is_being_saved() {
        // Otherwise the tab would get the path of the blank file in the end.
        let mut s = State::default();
        let blank = s.active_doc().id;
        let save = save_as(&mut s, blank, "/t/blank.txt");
        load(&mut s, "/t/a.txt", "a");
        update(&mut s, write_done(&save));
        let titles: Vec<_> = s.docs.iter().map(Document::title).collect();
        assert_eq!(titles, ["blank.txt", "a.txt"]);
    }

    #[test]
    fn disk_changed_for_an_unknown_id_does_nothing() {
        let mut s = State::default();
        load_with_meta(&mut s, "/t/a.txt", "abc", meta(1, 3));
        assert!(update(&mut s, disk_changed(9999, GONE)).is_empty());
        assert_eq!(s.active_doc().disk_status, DiskStatus::InSync);
    }

    #[test]
    fn a_file_without_a_fingerprint_takes_the_one_of_the_first_report() {
        // A load for which the shell could not get a fingerprint has none
        // (`disk: None`). The first report of the watch then cannot show that the
        // content has changed, so its fingerprint is remembered and the user is not
        // asked.
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "abc");
        let id = s.active_doc().id;
        assert_eq!(s.active_doc().disk_meta(), None);
        update(&mut s, disk_changed(id, Ok(meta(4, 3))));
        assert_eq!(
            s.active_doc().disk_status,
            DiskStatus::InSync,
            "nothing is announced"
        );
        assert_eq!(
            s.active_doc().disk_meta(),
            Some(&meta(4, 3)),
            "the fingerprint is kept"
        );

        // From now on, a different fingerprint is a change.
        update(&mut s, disk_changed(id, Ok(meta(5, 3))));
        assert_eq!(s.active_doc().disk_status, DiskStatus::Modified(meta(5, 3)));
    }

    #[test]
    fn answers_to_a_disk_prompt_for_a_closed_tab_touch_nothing() {
        // The answers (reload, keep mine, overwrite) carry the id of the tab they
        // are for, and so does the text that a reload has read. If that tab has been
        // closed in the meantime, they must not act on another one.
        let mut s = State::default();
        // Tab A: clean, changed on disk, about to be closed.
        load_with_meta(&mut s, "/t/a.txt", "abc", meta(1, 3));
        let closed = s.active_doc().id;
        update(&mut s, disk_changed(closed, Ok(meta(2, 9))));
        // Tab B: unsaved and changed on disk too. An answer that wrongly reached B
        // would reload it, remember the new fingerprint or write the file.
        load_with_meta(&mut s, "/t/b.txt", "def", meta(3, 3));
        update(&mut s, Message::Edited("mine".into()));
        let open = s.active_doc().id;
        update(&mut s, disk_changed(open, Ok(meta(4, 9))));
        close_tab(&mut s, 0); // A is clean: it closes at once
        assert_eq!(s.docs.len(), 1);
        assert_eq!(s.active_doc().id, open);

        assert!(update(&mut s, Message::ReloadFromDisk { id: closed }).is_empty());
        assert!(update(&mut s, Message::KeepMine { id: closed }).is_empty());
        assert!(overwrite(&mut s, closed, None).is_empty());
        update(&mut s, file_reloaded(closed, "from disk", Some(meta(2, 9))));
        let doc = s.active_doc();
        assert_eq!(doc.disk_status, DiskStatus::Modified(meta(4, 9)));
        assert_eq!(doc.disk, Some(meta(3, 3)));
        assert_eq!(doc.content(), "mine");
    }

    proptest! {
        /// Whatever the watch reports (`DiskChanged`), and however often the user
        /// answers "Keep mine", the text never changes. A change on disk only marks
        /// the tab.
        #[test]
        fn what_the_watch_finds_never_changes_the_text(
            content in ".{0,80}",
            verdicts in prop::collection::vec(
                prop_oneof![
                    Just(None),
                    (any::<u64>(), 0u64..128).prop_map(|(h, l)| Some((h, l))),
                ],
                0..40,
            ),
        ) {
            let mut s = State::default();
            load_with_meta(&mut s, "/t/a.txt", &content, meta(0, content.len() as u64));
            let id = s.active_doc().id;
            for v in verdicts {
                let msg = match v {
                    None => disk_changed(id, GONE),
                    Some((h, l)) => disk_changed(id, Ok(DiskMeta { modified: None, len: l, hash: h })),
                };
                update(&mut s, msg);
                update(&mut s, Message::KeepMine { id });
                prop_assert_eq!(s.active_doc().content(), &content, "buffer must be untouched");
            }
        }
    }

    // ---- Random tests (epic #25, Definition of Done) ----

    /// What is selected in the editor, in either direction, or only the caret.
    fn arb_selection() -> impl Strategy<Value = (usize, usize)> {
        prop_oneof![
            (0usize..80).prop_map(|caret| (caret, caret)),
            (0usize..80, 0usize..80),
        ]
    }

    fn arb_message() -> impl Strategy<Value = Message> {
        prop_oneof![
            Just(Message::NewTab),
            Just(Message::OpenRequested),
            Just(Message::SaveRequested),
            (0u64..8).prop_map(|id| Message::SaveAsRequested { id }),
            any::<String>().prop_map(Message::Edited),
            Just(Message::Undo),
            Just(Message::Redo),
            (0usize..6).prop_map(Message::TabSelected),
            (0u64..8).prop_map(Message::TabClosed),
            // Closing a tab with unsaved changes (#31). The ids are small, so that
            // they often belong to a real document and both answers get tested.
            (0u64..8).prop_map(Message::TabCloseDiscard),
            (0u64..8).prop_map(Message::TabCloseSave),
            (0u64..8).prop_map(|id| Message::SaveAbandoned {
                id,
                asks_still: false,
            }),
            // Writes that start, end and fail (#353). There are only a few names, so that
            // some of the ends belong to a write that is running.
            (r"/t/[a-c]\.txt", 0u64..8, any::<String>(), 0u8..4).prop_map(|(path, id, c, kind)| {
                let path = PathBuf::from(path);
                let found = GONE;
                match kind {
                    0 => Message::SavePathChosen { id, path },
                    1 => Message::SaveFailed {
                        id,
                        path,
                        content: c,
                    },
                    2 => Message::SaveHeldBack {
                        id,
                        path,
                        found,
                        content: c,
                    },
                    _ => file_saved(id, path, c, None),
                }
            }),
            // Quitting (#69): ask, discard all, save all. The stream goes on after an
            // `Effect::Quit`, because the core never ends the app itself.
            prop_oneof![
                Just(Message::QuitRequested),
                prop::collection::vec(1u64..6, 0..4)
                    .prop_map(|counted| Message::QuitDiscardAll { counted }),
                Just(Message::QuitSaveAll),
            ],
            // A file to open (#209). There are only a few names, so that some of the files
            // are open already.
            r"/t/[a-c]\.txt".prop_map(|path| Message::OpenPathChosen(PathBuf::from(path))),
            (r"/t/[a-c]\.txt", any::<String>(), any::<bool>()).prop_map(|(path, c, lossy)| {
                Message::FileLoaded {
                    path: PathBuf::from(path),
                    content: c,
                    encoding: FileEncoding::default(),
                    lossy,
                    disk: None,
                }
            }),
            // Find, replace and go to line (#33). The query has regex characters,
            // so that invalid patterns and ones that look very slow come up too.
            Just(Message::FindOpened),
            Just(Message::FindClosed),
            arb_selection().prop_map(|selection| Message::FindNext { selection }),
            arb_selection().prop_map(|selection| Message::FindPrev { selection }),
            arb_selection().prop_map(|selection| Message::ReplaceNext { selection }),
            arb_selection().prop_map(|selection| Message::ReplaceAll { selection }),
            r"[a-c*+?.()\[\]\\^$|{}]{0,6}".prop_map(Message::FindQueryChanged),
            // The query from a selection on one line (#97 item 1): the same
            // characters, no newline.
            r"[a-c*+?.()\[\]\\^$|{}]{0,6}".prop_map(Message::FindOpenedWith),
            any::<String>().prop_map(Message::ReplaceTextChanged),
            prop_oneof![
                Just(FindOption::CaseSensitive),
                Just(FindOption::WholeWord),
                Just(FindOption::Regex),
            ]
            .prop_map(Message::FindOptionToggled),
            (0usize..500).prop_map(Message::GoToLine),
            // Zoom (#35), so that the range of the font size is checked in long
            // random streams too.
            Just(Message::ZoomIn),
            Just(Message::ZoomOut),
            Just(Message::ZoomReset),
            // Word wrap (#34), line numbers (#41) and the theme (#36). Nothing else in
            // the core may depend on them.
            prop_oneof![
                Just(Message::ToggleWordWrap),
                Just(Message::ToggleLineNumbers),
                Just(Message::ToggleTheme),
            ],
            // Fonts (#61): known names, the empty name, which must become the
            // default, and any other text, which must be kept.
            prop_oneof![
                Just("Cascadia Code".to_string()),
                Just("Iosevka".to_string()),
                Just(String::new()),
                any::<String>(),
            ]
            .prop_map(Message::SetEditorFont),
            prop_oneof![
                Just("DejaVu Sans".to_string()),
                Just("Inter".to_string()),
                any::<String>(),
            ]
            .prop_map(Message::SetUiFont),
            // Languages (#32): "Auto-detect" (`None`), a known one, Plain Text, and
            // any other text, which must be ignored.
            prop_oneof![
                Just(Message::SetLanguage(None)),
                Just(Message::SetLanguage(Some("Rust".to_string()))),
                Just(Message::SetLanguage(Some("Plain Text".to_string()))),
                any::<String>().prop_map(|s| Message::SetLanguage(Some(s))),
            ],
            // Encodings (#50/#59/#103): known labels, for converting and for
            // reopening, and any other text, which must be ignored. Then
            // `FileReloaded` with small ids, so that it often reaches a real
            // document.
            prop_oneof![
                Just(Message::SetEncoding("UTF-8".to_string())),
                Just(Message::SetEncoding("Windows-1252".to_string())),
                Just(Message::SetEncoding("UTF-16 LE".to_string())),
                any::<String>().prop_map(Message::SetEncoding),
                Just(Message::ReopenAs("Windows-1252".to_string())),
                Just(Message::ReopenAs("UTF-16 LE".to_string())),
                any::<String>().prop_map(Message::ReopenAs),
            ],
            ("[a-z]{1,6}", 0u64..8, any::<bool>()).prop_map(|(c, id, lossy)| {
                Message::FileReloaded {
                    id,
                    content: c,
                    encoding: FileEncoding::default(),
                    lossy,
                    disk: None,
                }
            }),
            // Files changed by another program (#51): reports of the watch, that a
            // file is gone or has a new fingerprint, and the answers reload, keep
            // mine and overwrite. The ids are small, so that some are real and some
            // are not.
            prop_oneof![
                (0u64..8).prop_map(|id| disk_changed(id, GONE)),
                (0u64..8, any::<u64>(), 0u64..64).prop_map(|(id, hash, len)| {
                    disk_changed(
                        id,
                        Ok(DiskMeta {
                            modified: None,
                            len,
                            hash,
                        }),
                    )
                }),
                (0u64..8).prop_map(|id| Message::ReloadFromDisk { id }),
                (0u64..8).prop_map(|id| Message::KeepMine { id }),
                (0u64..8).prop_map(|id| Message::OverwriteConfirmed {
                    id,
                    path: PathBuf::from("/t/asked.txt"),
                    look: None,
                }),
            ],
            // Text operations (#54), on a random selection (`textops`
            // moves its ends to character boundaries) or on the whole document, so
            // that they are tested like replace and undo (#137).
            (
                prop_oneof![
                    (any::<bool>(), any::<bool>()).prop_map(|(descending, case_insensitive)| {
                        crate::textops::TextOp::SortLines {
                            descending,
                            case_insensitive,
                        }
                    }),
                    Just(crate::textops::TextOp::ReverseLines),
                    Just(crate::textops::TextOp::RemoveDuplicateLines),
                    Just(crate::textops::TextOp::RemoveBlankLines),
                    Just(crate::textops::TextOp::Uppercase),
                    Just(crate::textops::TextOp::Lowercase),
                    Just(crate::textops::TextOp::TitleCase),
                    Just(crate::textops::TextOp::ToggleCase),
                    Just(crate::textops::TextOp::TrimTrailingWhitespace),
                    (1usize..9).prop_map(|width| crate::textops::TextOp::TabsToSpaces { width }),
                    (1usize..9).prop_map(|width| crate::textops::TextOp::SpacesToTabs { width }),
                    Just(crate::textops::TextOp::Indent),
                    (1usize..9).prop_map(|width| crate::textops::TextOp::Unindent { width }),
                ],
                arb_selection(),
            )
                .prop_map(|(op, selection)| Message::TextOperation { op, selection }),
            // The About panel (#40), with a link that may be opened and with any other
            // text, which must be dropped.
            prop_oneof![
                Just(Message::AboutOpened),
                Just(Message::AboutClosed),
                any::<String>().prop_map(Message::LicencesOpened),
                Just(Message::OpenUrl("https://example.com".to_string())),
                any::<String>().prop_map(Message::OpenUrl),
            ],
        ]
    }

    /// Makes `KINDS` and `kind` from one list. The `match` has no `_` arm, so a new kind
    /// of message does not compile until it is in the list, and then the two tests below
    /// ask for it.
    macro_rules! kinds_of_message {
        ($($name:ident,)*) => {
            /// The names of all kinds of messages.
            const KINDS: &[&str] = &[$(stringify!($name)),*];

            fn kind(message: &Message) -> &'static str {
                match message {
                    // A new kind goes into the list below, not here.
                    $(Message::$name { .. } => stringify!($name),)*
                }
            }
        };
    }

    // In the order of `Message`.
    kinds_of_message! {
        NewTab,
        OpenRequested,
        OpenPathChosen,
        FileLoaded,
        FileReloaded,
        Edited,
        Undo,
        Redo,
        SaveRequested,
        SaveAsRequested,
        SavePathChosen,
        FileSaved,
        SaveFailed,
        SaveHeldBack,
        SaveAbandoned,
        TabSelected,
        TabClosed,
        TabCloseDiscard,
        TabCloseSave,
        QuitRequested,
        QuitDiscardAll,
        QuitSaveAll,
        FindOpened,
        FindOpenedWith,
        FindClosed,
        FindQueryChanged,
        ReplaceTextChanged,
        FindOptionToggled,
        FindNext,
        FindPrev,
        ReplaceNext,
        ReplaceAll,
        GoToLine,
        TextOperation,
        ZoomIn,
        ZoomOut,
        ZoomReset,
        ToggleWordWrap,
        ToggleLineNumbers,
        ToggleTheme,
        SetEditorFont,
        SetUiFont,
        SetLanguage,
        SetEncoding,
        ReopenAs,
        DiskChanged,
        ReloadFromDisk,
        KeepMine,
        OverwriteConfirmed,
        AboutOpened,
        AboutClosed,
        OpenUrl,
        LicencesOpened,
    }

    /// Fails if a kind of message is not among the `names` that `place` makes.
    fn assert_every_kind(names: &BTreeSet<&str>, place: &str) {
        let missing: Vec<_> = KINDS.iter().filter(|k| !names.contains(*k)).collect();
        assert!(missing.is_empty(), "add to {place}: {missing:?}");
    }

    #[test]
    fn the_random_message_stream_reaches_every_kind_of_message() {
        // The random tests below only cover the messages that `arb_message` really
        // gives them. So this one draws from it and requires every kind of message.
        // It uses proptest's runner with the fixed seed, so the result does not
        // depend on PROPTEST_CASES or on another seed. It also runs all of the
        // strategy's own code every time, which the coverage check with one case
        // needs (ADR-0105).
        use proptest::strategy::ValueTree;
        use proptest::test_runner::TestRunner;

        let strategy = arb_message();
        let mut runner = TestRunner::deterministic();
        let drawn: Vec<Message> = (0..5_000)
            .map(|_| strategy.new_tree(&mut runner).unwrap().current())
            .collect();
        assert_every_kind(&drawn.iter().map(kind).collect(), "`arb_message`");
        // The watch reports two different things: a file is gone, or it has changed.
        let gone: BTreeSet<bool> = drawn
            .iter()
            .filter_map(|message| match message {
                Message::DiskChanged { meta, .. } => Some(meta.is_err()),
                _ => None,
            })
            .collect();
        assert_eq!(gone.len(), 2);
    }

    /// What [`every_core_rewrite_is_announced_as_the_exact_edit`] checks for one row of messages.
    fn check_the_announced_edits(seq: Vec<Message>) -> Result<(), TestCaseError> {
        let mut s = State::default();
        for m in seq {
            let before: Vec<(TabId, String)> = s
                .docs
                .iter()
                .map(|d| (d.id, d.content().to_string()))
                .collect();
            let typed = matches!(m, Message::Edited(_));
            let reloaded = match m {
                Message::FileReloaded { id, .. } if before.iter().any(|(d, _)| *d == id) => {
                    Some(id)
                }
                _ => None,
            };
            let fx = update(&mut s, m);
            let edits = applied_edits(&fx);
            let replaced: Vec<TabId> = fx
                .iter()
                .filter_map(|e| match e {
                    Effect::TextReplaced { id } => Some(*id),
                    _ => None,
                })
                .collect();
            prop_assert_eq!(
                replaced,
                Vec::from_iter(reloaded),
                "the announced new texts"
            );
            if let Some(id) = reloaded {
                prop_assert_eq!(fx.first(), Some(&Effect::TextReplaced { id }));
            }
            if let Some(first_reveal) = fx
                .iter()
                .position(|e| matches!(e, Effect::RevealRange { .. }))
            {
                let edit_after_reveal = fx[first_reveal..]
                    .iter()
                    .any(|e| matches!(e, Effect::ApplyEdit { .. }));
                prop_assert!(!edit_after_reveal, "an edit after a reveal");
            }
            for (id, old) in &before {
                let Some(doc) = s.docs.iter().find(|d| d.id == *id) else {
                    continue;
                };
                let mine: Vec<_> = edits.iter().filter(|(e, _)| e == id).collect();
                if doc.content() == old || reloaded == Some(*id) {
                    prop_assert!(mine.is_empty(), "an edit that the shell must not make");
                } else if !typed {
                    prop_assert_eq!(mine.len(), 1, "a rewrite with no edit for the shell");
                    prop_assert!(reveal(&fx).is_some(), "an edit with no place for the caret");
                    let mut replayed = old.clone();
                    mine[0].1.apply(&mut replayed);
                    prop_assert_eq!(&replayed, doc.content());
                }
            }
        }
        Ok(())
    }

    /// What [`the_find_bar_is_right_after_any_message`] checks for one row of messages.
    fn check_the_find_bar(seq: Vec<Message>) -> Result<(), TestCaseError> {
        let mut s = State::default();
        for m in seq {
            let what = format!("{m:?}");
            update(&mut s, m);
            let (doc, find) = (s.active_doc(), &s.find);
            if !find.open {
                continue;
            }
            let matcher = Matcher::new(&find.query, find.options);
            if let Some(hit) = find.current {
                let found = matcher
                    .as_ref()
                    .map(|m| m.find_from(doc.content(), hit.start));
                prop_assert_eq!(found, Ok(Some(hit)), "after {}", what);
            }
            let all: Vec<_> = matcher.map_or(vec![], |m| m.matches(doc.content()).collect());
            let number = |hit| all.iter().position(|m| *m == hit).map_or(0, |i| i + 1);
            let ordinal = find.current.map_or(0, number);
            prop_assert_eq!(
                (find.count, find.ordinal),
                (all.len(), ordinal),
                "after {}",
                what
            );
        }
        Ok(())
    }

    /// The messages for [`the_find_bar_is_right_after_any_message`]: any, and often ones that
    /// change the text or the search.
    fn arb_find_message() -> impl Strategy<Value = Message> {
        prop_oneof![
            4 => arb_message(),
            1 => r"[a-c \r\n]{0,12}".prop_map(Message::Edited),
            1 => "[a-c]{1,2}".prop_map(Message::FindQueryChanged),
            1 => "[a-c]{0,3}".prop_map(Message::ReplaceTextChanged),
            1 => Just(Message::FindOpened),
        ]
    }

    #[test]
    fn every_core_rewrite_of_the_same_random_messages_is_announced() {
        // The coverage check runs the random test with one case only (ADR-0105).
        use proptest::strategy::ValueTree;
        let mut runner = proptest::test_runner::TestRunner::deterministic();
        let strategy = prop::collection::vec(arb_message(), 0..80);
        for _ in 0..500 {
            let seq = strategy.new_tree(&mut runner).unwrap().current();
            check_the_announced_edits(seq).unwrap();
        }
    }

    #[test]
    fn the_find_bar_is_right_after_the_same_random_messages_as_every_time() {
        // The coverage check runs the random test with one case only (ADR-0105).
        use proptest::strategy::ValueTree;
        let mut runner = proptest::test_runner::TestRunner::deterministic();
        let strategy = prop::collection::vec(arb_find_message(), 0..80);
        for _ in 0..500 {
            let seq = strategy.new_tree(&mut runner).unwrap().current();
            check_the_find_bar(seq).unwrap();
        }
    }

    #[test]
    fn the_fuzz_target_makes_every_kind_of_message() {
        // The fuzz crate is only built on its own (ADR-0106) and makes its messages by
        // hand (ADR-0107), so this looks for their names in its source.
        let source = include_str!("../fuzz/fuzz_targets/update_sequence.rs");
        let made = source
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .filter_map(|line| line.split_once("Ok(Message::"))
            .filter_map(|(_, rest)| rest.split(|c: char| !c.is_alphanumeric()).next())
            .collect();
        assert_every_kind(&made, "`MESSAGES` in `update_sequence.rs`");
    }

    proptest! {
        /// The shell's editor buffers stay the same as the core's texts only if the
        /// core announces every change that it makes itself (#137, #258). It does not
        /// announce typing, because that text comes from the editor, nor a new
        /// document, which has no buffer yet. For any messages, a reload of an open
        /// document must come with one [`Effect::TextReplaced`] before all other
        /// effects, and no other message may send one. Every other change to the text
        /// of a document that stays must come with one [`Effect::ApplyEdit`], before
        /// any reveal, and its edit must turn the old text into the new one. A
        /// document whose text did not change must get no edit.
        #[test]
        fn every_core_rewrite_is_announced_as_the_exact_edit(seq in prop::collection::vec(arb_message(), 0..80)) {
            check_the_announced_edits(seq)?;
        }

        /// Whatever messages come, the find bar says afterwards what is true for the active
        /// document. So a new command that changes the text cannot forget it (#165, #263).
        #[test]
        fn the_find_bar_is_right_after_any_message(seq in prop::collection::vec(arb_find_message(), 0..80)) {
            check_the_find_bar(seq)?;
        }

        /// Whatever messages come, there is always a document, `active` is always
        /// inside the list, and nothing panics. Opening a file never gives it a second
        /// tab, and its tab is then the active one (#209).
        #[test]
        fn there_is_always_a_tab_and_the_active_one_exists(seq in prop::collection::vec(arb_message(), 0..80)) {
            let mut s = State::default();
            for m in seq {
                let (opened, loaded) = match &m {
                    Message::OpenPathChosen(path) => (Some(path.clone()), false),
                    Message::FileLoaded { path, .. } => (Some(path.clone()), true),
                    _ => (None, false),
                };
                let tabs = |s: &State| {
                    let with_path = s.docs.iter().filter(|d| d.path.is_some());
                    with_path.filter(|d| d.path == opened).count()
                };
                let before = tabs(&s);
                let _ = update(&mut s, m);
                prop_assert!(!s.docs.is_empty());
                prop_assert!(s.active < s.docs.len());
                let expected = if loaded { before.max(1) } else { before };
                prop_assert_eq!(tabs(&s), expected, "tabs with {:?}", opened);
                prop_assert!(
                    tabs(&s) == 0 || s.active_doc().path == opened,
                    "the tab with {:?} is not the active one",
                    opened
                );
                // However zooming in, out and reset are mixed, the font size stays
                // in its range (#35).
                prop_assert!(s.preferences().font_size >= State::MIN_FONT_SIZE);
                prop_assert!(s.preferences().font_size <= State::MAX_FONT_SIZE);
                // The language is always one that the shell can find (#32).
                prop_assert!(notepad_syntax::canonical(s.active_doc().language()).is_some());
            }
        }

        /// Loading a text and saving it gives the same bytes again, for random text
        /// and with both line endings.
        #[test]
        fn load_then_save_round_trips_bytes(body in "[a-zA-Z0-9 \n]{0,200}", crlf in any::<bool>()) {
            let original = if crlf { body.replace('\n', "\r\n") } else { body.clone() };
            let mut s = State::default();
            load(&mut s, "/t/f.txt", &original);
            let fx = update(&mut s, Message::SaveRequested);
            let written = match fx.first() {
                Some(Effect::WriteFile { content, eol, .. }) => eol.join(content).into_owned(),
                other => panic!("expected WriteFile, got {other:?}"),
            };
            prop_assert_eq!(written, original);
        }

        /// Undoing all edits gives the empty text again, and redoing them all gives
        /// the final text.
        #[test]
        fn undo_all_then_redo_all_round_trips(edits in prop::collection::vec("[a-z\n]{0,8}", 0..25)) {
            let mut s = State::default();
            let mut content = String::new();
            let mut steps = 0usize;
            for chunk in &edits {
                // Append each chunk, and count the ones that changed the text.
                let next = format!("{content}{chunk}");
                if next != content {
                    update(&mut s, Message::Edited(next.clone()));
                    steps += 1;
                    content = next;
                }
            }
            let final_content = s.active_doc().content().to_string();
            prop_assert_eq!(&final_content, &content);

            // Undo everything. Some edits may have been joined into one step, so
            // this can be more undos than needed.
            for _ in 0..=steps {
                update(&mut s, Message::Undo);
            }
            prop_assert_eq!(s.active_doc().content(), "");
            prop_assert!(!s.active_doc().dirty());

            // Redo everything, back to the final text.
            for _ in 0..=steps {
                update(&mut s, Message::Redo);
            }
            prop_assert_eq!(s.active_doc().content().to_string(), final_content);
        }

        /// The text and the undo history always agree: after any edits, undoing
        /// everything and redoing it gives the same text again.
        #[test]
        fn random_edits_are_kept_and_can_be_undone_and_redone(edits in prop::collection::vec(any::<String>(), 0..40)) {
            let mut s = State::default();
            for e in edits {
                update(&mut s, Message::Edited(e.clone()));
                prop_assert_eq!(s.active_doc().content(), e);
            }
            let top = s.active_doc().content().to_string();
            // Undo a lot, then redo a lot: we must return to the same top.
            for _ in 0..60 { update(&mut s, Message::Undo); }
            prop_assert_eq!(s.active_doc().content(), "");
            for _ in 0..60 { update(&mut s, Message::Redo); }
            prop_assert_eq!(s.active_doc().content().to_string(), top);
        }

        /// No message changes more than one setting, and only one that saves the
        /// settings changes any (#632).
        #[test]
        fn a_message_changes_at_most_one_setting(seq in prop::collection::vec(arb_message(), 0..80)) {
            let settings = |s: &State| serde_json::to_value(s.preferences()).unwrap();
            let mut s = State::default();
            for m in seq {
                let before = settings(&s);
                let fx = update(&mut s, m.clone());
                let after = settings(&s);
                let names = before.as_object().unwrap().keys();
                let changed: Vec<_> = names.filter(|name| before[*name] != after[*name]).collect();
                let saves = fx.iter().any(|e| matches!(e, Effect::SavePreferences(_)));
                prop_assert!(changed.len() <= usize::from(saves), "{m:?} changes {changed:?}");
            }
        }

        /// Only `ToggleWordWrap` changes word wrap (#34). After any messages, it is
        /// on if there was an odd number of them.
        #[test]
        fn word_wrap_is_on_after_an_odd_number_of_toggles(seq in prop::collection::vec(arb_message(), 0..80)) {
            let mut s = State::default();
            let mut toggles = 0usize;
            for m in seq {
                if m == Message::ToggleWordWrap {
                    toggles += 1;
                }
                update(&mut s, m);
                prop_assert_eq!(s.preferences().word_wrap, toggles % 2 == 1);
            }
        }

        /// After any messages, the find state fits the active text: a highlighted
        /// match and every `RevealRange` lie inside the text, and they start and
        /// end at character boundaries. Only a selection that was made backwards is
        /// revealed backwards.
        #[test]
        fn find_state_and_reveals_stay_in_bounds(seq in prop::collection::vec(arb_message(), 0..80)) {
            let mut s = State::default();
            for m in seq {
                let backwards = matches!(
                    m,
                    Message::ReplaceAll { selection: (a, b) }
                        | Message::TextOperation { selection: (a, b), .. }
                        if a > b
                );
                let effects = update(&mut s, m);
                let content = s.active_doc().content();
                if let Some(hit) = s.find.current {
                    prop_assert!(hit.start <= hit.end);
                    prop_assert!(hit.end <= content.len());
                    prop_assert!(content.is_char_boundary(hit.start));
                    prop_assert!(content.is_char_boundary(hit.end));
                }
                for e in &effects {
                    if let Effect::RevealRange { start, end } = e {
                        prop_assert!(start <= end || backwards);
                        prop_assert!(*start.max(end) <= content.len());
                        prop_assert!(content.is_char_boundary(*start));
                        prop_assert!(content.is_char_boundary(*end));
                    }
                }
            }
        }
    }

    // ---- The remembered counts and the line index (#126) ----

    /// One step of the random test below: every message that changes a text, plus
    /// new and selected tabs, so that several documents change, and saves and
    /// encodings, which change what counts as unsaved. A save begins in one step and
    /// ends in another, or never.
    #[derive(Debug, Clone)]
    enum Rewrite {
        /// Replace `len` bytes at `pos` with `text`. As the editor does it, the
        /// whole new text is sent in `Message::Edited`.
        Edit {
            pos: usize,
            len: usize,
            text: String,
        },
        Undo,
        Redo,
        ReplaceAll {
            query: String,
            replacement: String,
        },
        ReplaceNext {
            query: String,
            replacement: String,
        },
        TextOp {
            op: crate::textops::TextOp,
            selection: (usize, usize),
        },
        Load(String),
        Reload(String),
        Save,
        /// One of the running saves is done, not always the oldest one.
        SaveDone(usize),
        SetEncoding(&'static str),
        NewTab,
        SelectTab(usize),
    }

    fn arb_text_op() -> impl Strategy<Value = crate::textops::TextOp> {
        use crate::textops::TextOp;
        prop_oneof![
            Just(TextOp::SortLines {
                descending: false,
                case_insensitive: true,
            }),
            Just(TextOp::ReverseLines),
            Just(TextOp::RemoveDuplicateLines),
            Just(TextOp::RemoveBlankLines),
            Just(TextOp::Uppercase),
            Just(TextOp::Lowercase),
            Just(TextOp::TitleCase),
            Just(TextOp::ToggleCase),
            Just(TextOp::TrimTrailingWhitespace),
            Just(TextOp::TabsToSpaces { width: 2 }),
            Just(TextOp::SpacesToTabs { width: 2 }),
            Just(TextOp::Indent),
            Just(TextOp::Unindent { width: 2 }),
        ]
    }

    fn arb_rewrite() -> impl Strategy<Value = Rewrite> {
        use crate::document::strategies::seam_text;
        // Queries of plain text that are common in seam text. With the newline, a
        // replacement can join or split lines.
        let query = prop_oneof![
            Just("a"),
            Just("ab"),
            Just("你"),
            Just("\n"),
            Just("'"),
            Just(" "),
        ]
        .prop_map(str::to_string);
        prop_oneof![
            8 => (0usize..80, 0usize..12, seam_text(10))
                .prop_map(|(pos, len, text)| Rewrite::Edit { pos, len, text }),
            3 => Just(Rewrite::Undo),
            2 => Just(Rewrite::Redo),
            1 => (query.clone(), seam_text(4))
                .prop_map(|(query, replacement)| Rewrite::ReplaceAll { query, replacement }),
            1 => (query, seam_text(4))
                .prop_map(|(query, replacement)| Rewrite::ReplaceNext { query, replacement }),
            1 => (arb_text_op(), arb_selection())
                .prop_map(|(op, selection)| Rewrite::TextOp { op, selection }),
            1 => seam_text(40).prop_map(Rewrite::Load),
            1 => seam_text(40).prop_map(Rewrite::Reload),
            2 => Just(Rewrite::Save),
            2 => (0usize..4).prop_map(Rewrite::SaveDone),
            1 => prop_oneof![Just("UTF-8"), Just("Windows-1252")].prop_map(Rewrite::SetEncoding),
            1 => Just(Rewrite::NewTab),
            1 => (0usize..4).prop_map(Rewrite::SelectTab),
        ]
    }

    proptest! {
        /// What a document remembers about its text must be right after **every**
        /// kind of change (#126): typing, undo, redo, replacements, text operations,
        /// load, reload, saves that run meanwhile, another encoding, new and selected
        /// tabs. The counts of characters, words and lines and the line index must be
        /// what a full recount gives, and `status()` must report the same numbers.
        /// `dirty()` must agree with this test's own record of the saved text (#140).
        /// The random texts are made of newlines, apostrophes, Chinese characters,
        /// emoji, flags, joiners, combining marks and a lone CR, so that counting
        /// the words line by line is tested at every awkward boundary of UAX #29.
        #[test]
        fn cached_totals_match_a_recount_after_every_rewrite_path(
            steps in prop::collection::vec(arb_rewrite(), 0..40),
        ) {
            use unicode_segmentation::UnicodeSegmentation;
            // Each tab's saved text and encoding: from when it was created (the
            // first tab, a new tab), or from its last load or reload, or what the
            // last finished save has written, which need not be the text by then
            // (#163). The test keeps them itself, because a clean document holds no
            // second copy of its text (#140).
            fn rebaseline(s: &State, saved: &mut HashMap<TabId, (String, FileEncoding)>) {
                let doc = s.active_doc();
                saved.insert(doc.id, (doc.content().to_string(), doc.encoding));
            }
            let mut s = State::default();
            let mut saved = HashMap::new();
            // The writes that have not ended: the document, what is written, the end of the
            // write, and whether that changes the file. If so, the document counts as
            // unsaved until then, whatever its text is (#353).
            let mut running: Vec<(TabId, (String, FileEncoding), Message, bool)> = Vec::new();
            // The same for the save of each document that waits for a running one.
            let mut waiting: HashMap<TabId, ((String, FileEncoding), bool)> = HashMap::new();
            fn unsaved(
                doc: &Document,
                saved: &HashMap<TabId, (String, FileEncoding)>,
                running: &[(TabId, (String, FileEncoding), Message, bool)],
                waiting: &HashMap<TabId, ((String, FileEncoding), bool)>,
            ) -> bool {
                let (text, encoding) = &saved[&doc.id];
                doc.content() != text
                    || doc.encoding != *encoding
                    || running.iter().any(|(id, .., changes)| *id == doc.id && *changes)
                    || waiting.get(&doc.id).is_some_and(|(_, changes)| *changes)
            }
            rebaseline(&s, &mut saved);
            update(&mut s, Message::FindOpened); // replacing needs the open bar
            for (serial, step) in steps.into_iter().enumerate() {
                match step {
                    Rewrite::Edit { pos, len, text } => {
                        let cur = s.active_doc().content();
                        let lo = find::floor_boundary(cur, pos);
                        let hi = find::floor_boundary(cur, lo + len);
                        let next = format!("{}{}{}", &cur[..lo], text, &cur[hi..]);
                        update(&mut s, Message::Edited(next));
                    }
                    Rewrite::Undo => {
                        update(&mut s, Message::Undo);
                    }
                    Rewrite::Redo => {
                        update(&mut s, Message::Redo);
                    }
                    Rewrite::ReplaceAll { query, replacement } => {
                        update(&mut s, Message::FindQueryChanged(query));
                        update(&mut s, Message::ReplaceTextChanged(replacement));
                        update(&mut s, Message::ReplaceAll { selection: (0, 0) });
                    }
                    Rewrite::ReplaceNext { query, replacement } => {
                        update(&mut s, Message::FindQueryChanged(query));
                        update(&mut s, Message::ReplaceTextChanged(replacement));
                        replace_next(&mut s);
                    }
                    Rewrite::TextOp { op, selection } => {
                        update(&mut s, Message::TextOperation { op, selection });
                    }
                    Rewrite::Load(text) => {
                        load(&mut s, &format!("/t/loaded{serial}.txt"), &text);
                        rebaseline(&s, &mut saved);
                    }
                    Rewrite::Reload(content) => {
                        let id = s.active_doc().id;
                        update(&mut s, file_reloaded(id, content, None));
                        rebaseline(&s, &mut saved);
                        // The file still gets the text from before.
                        let of_doc = running.iter_mut().filter(|(doc, ..)| *doc == id);
                        of_doc.for_each(|(.., changes)| *changes = true);
                        waiting.entry(id).and_modify(|(_, changes)| *changes = true);
                    }
                    Rewrite::Save => {
                        let doc = s.active_doc();
                        let id = doc.id;
                        let changes = unsaved(doc, &saved, &running, &waiting);
                        let written = (doc.content().to_string(), doc.encoding);
                        let fx = save_as(&mut s, id, &format!("/t/saved{id}.txt"));
                        let waits = |save: &Save| save.id == Some(id) && save.waiting.is_some();
                        if write_file(&fx).is_some() {
                            running.push((id, written, write_done(&fx), changes));
                        } else if s.saves.iter().any(waits) {
                            waiting.insert(id, (written, changes));
                        }
                    }
                    Rewrite::SaveDone(i) => {
                        if i < running.len() {
                            let (id, written, done, _) = running.remove(i);
                            let fx = update(&mut s, done);
                            saved.insert(id, written);
                            let next = waiting.remove(&id);
                            prop_assert_eq!(write_file(&fx).is_some(), next.is_some());
                            if let Some((written, _)) = next {
                                running.push((id, written, write_done(&fx), true));
                            }
                        }
                    }
                    Rewrite::SetEncoding(label) => {
                        update(&mut s, Message::SetEncoding(label.to_string()));
                    }
                    Rewrite::NewTab => {
                        update(&mut s, Message::NewTab);
                        rebaseline(&s, &mut saved);
                    }
                    Rewrite::SelectTab(i) => {
                        update(&mut s, Message::TabSelected(i));
                    }
                }
                for doc in &s.docs {
                    // The private fields against a recount,
                    doc.assert_derived_data_matches_recount();
                    // `dirty()` against this test's record of the saved text,
                    let expected = unsaved(doc, &saved, &running, &waiting);
                    prop_assert_eq!(doc.dirty(), expected, "the dirty flag is wrong");
                    // and the public methods against a full count of the text.
                    let text = doc.content();
                    prop_assert_eq!(doc.char_count(), text.chars().count());
                    prop_assert_eq!(doc.word_count(), text.unicode_words().count());
                    prop_assert_eq!(doc.line_count(), find::line_count(text));
                    for line in 0..doc.line_count() {
                        prop_assert_eq!(doc.line_start(line), find::goto_line_offset(text, line + 1));
                    }
                }
                let doc = s.active_doc();
                let st = crate::status::status(doc, doc.content().len(), None);
                prop_assert_eq!(
                    (st.chars, st.words, st.lines),
                    (doc.char_count(), doc.word_count(), doc.line_count())
                );
            }
        }
    }
}
