//! The pure update core (#28): [`State`], [`Message`], [`Effect`] and [`update`].
//!
//! The state of the app changes only in `update`. It does no I/O. It returns
//! [`Effect`]s, which the shell carries out, and their results come back as new
//! [`Message`]s. The same messages always give the same state, and nothing here
//! needs a window, so tests can drive all of it (ADR-0004).

use crate::encoding::{Decode, FileEncoding};
use crate::find::{self, Match, Matcher, SearchError, SearchOptions};
use crate::history::{self, Edit};
use crate::prefs::Preferences;
use crate::text::EndOfLine;
use notepad_syntax::ThemeMode;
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

/// Which search option a [`Message::FindOptionToggled`] switches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FindOption {
    /// Upper and lower case count as different (off by default).
    CaseSensitive,
    /// Match whole words only (see [`SearchOptions::whole_word`]).
    WholeWord,
    /// The query is a regular expression (by default it is plain text).
    Regex,
}

/// The state of the find bar (#33), for find, replace and go to line. There is one
/// for all tabs. While it is open, `current`, `count` and `ordinal` are about the
/// *active* document: its matches of `query` under `options`.
#[derive(Debug, Clone, Default)]
pub struct FindState {
    /// Whether the find bar is open. While it is closed, an edit or another tab does
    /// not count the matches again, so `count` and `ordinal` can be old. Find next
    /// and previous (F3) still search and count then.
    pub open: bool,
    /// The search pattern the user typed.
    pub query: String,
    /// The replacement text.
    pub replacement: String,
    /// The options for case, whole words and regex.
    pub options: SearchOptions,
    /// The highlighted match in the active document, if any.
    pub current: Option<Match>,
    /// Total matches of `query` in the active document.
    pub count: usize,
    /// The number of `current` among all matches, counted from 1, for the "3 of 10"
    /// in the bar. `0` if there is none.
    pub ordinal: usize,
    /// The error to show for an invalid regex. `None` if the pattern is valid or
    /// empty.
    pub error: Option<String>,
}

impl FindState {
    /// Sets together what the bar says about the matches.
    fn set_readout(&mut self, count: usize, current: Option<Match>, ordinal: usize) {
        self.count = count;
        self.current = current;
        self.ordinal = ordinal;
    }
}

/// The whole application state. Always holds at least one document.
#[derive(Debug, Clone)]
pub struct State {
    pub docs: Vec<Document>,
    /// The index in `docs` of the active tab. `active < docs.len()` always holds.
    pub active: usize,
    /// The state of the find bar (#33).
    pub find: FindState,
    /// Whether the About panel is open (#40). Read with [`State::about_open`],
    /// changed by [`Message::AboutOpened`] and [`Message::AboutClosed`]. Not saved.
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
    /// its tab ([`remove_doc`]). [`go_on_quitting`] says what comes after the last one and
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
    /// The smallest font size that zooming allows. It is not zero, so that text can
    /// still be selected and the layout does not collapse (#35).
    pub const MIN_FONT_SIZE: u16 = 6;
    /// The largest font size that zooming allows. It keeps the layout usable,
    /// however often the user zooms in (#35).
    pub const MAX_FONT_SIZE: u16 = 96;
    /// The font size at the first start, and the one "reset zoom" goes back to.
    pub const DEFAULT_FONT_SIZE: u16 = 14;
    /// How much one zoom step moves the font size, in points.
    const FONT_SIZE_STEP: u16 = 1;

    /// The font of the text at the first start (#61). It must be the one that is
    /// **built into** the shell: any other may be missing on a new system
    /// (ADR-0061).
    pub const DEFAULT_EDITOR_FONT: &'static str = "DejaVu Sans Mono";
    /// The font of the interface at the first start (#61): the built-in one too,
    /// like [`State::DEFAULT_EDITOR_FONT`]. It has its own picker.
    pub const DEFAULT_UI_FONT: &'static str = "DejaVu Sans Mono";

    fn alloc_id(&mut self) -> TabId {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// Whether a tab or the app is about to close and waits for a save first.
    pub fn closing_waits_for_save(&self) -> bool {
        self.pending_quit.is_some() || !self.pending_close.is_empty()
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

    /// Whether a save of document `id` has not ended yet. Until then, a change of its file
    /// can be that save itself (#334).
    pub fn is_being_saved(&self, id: TabId) -> bool {
        self.saving_to(id).is_some()
    }

    /// Whether the About panel is open (#40).
    pub fn about_open(&self) -> bool {
        self.about_open
    }

    /// The settings as they are now (#38). The shell draws by them.
    pub fn preferences(&self) -> &Preferences {
        &self.preferences
    }

    /// Apply the settings that were loaded at the start (#38). The file may have
    /// been edited by hand, so a font size outside the zoom range is moved into it, and
    /// an empty font name becomes the default. This does not ask for a save, because
    /// nothing has changed.
    pub fn apply_preferences(&mut self, prefs: &Preferences) {
        self.preferences = prefs.clone();
        self.preferences.make_valid();
    }

    /// Change a setting and ask the shell to save them all (#38), also if the value
    /// stays as it was.
    fn change_preference(&mut self, change: impl FnOnce(&mut Preferences)) -> Vec<Effect> {
        change(&mut self.preferences);
        self.preferences.make_valid();
        vec![Effect::SavePreferences(self.preferences.clone())]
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

    /// Where the newest save of document `id` goes, if it has not ended.
    fn saving_to(&self, id: TabId) -> Option<&PathBuf> {
        let newest = self.saves.iter().rfind(|save| save.id == Some(id))?;
        Some(&newest.path)
    }
}

/// A save on its way to its file (#353). Of those to one file, only the first is being
/// written, so that they never mix.
#[derive(Debug, Clone)]
struct Save {
    /// The document, whose tab may be closed by now. `None` if its tab has gone to another
    /// file since, with "Save As", and does not come back to this one.
    id: Option<TabId>,
    path: PathBuf,
    /// The [`Document::revision`] that it has.
    revision: u64,
    /// The line ending and the encoding that it has. The text comes back from the shell.
    eol: EndOfLine,
    encoding: FileEncoding,
    /// Whether it looks at the file before it writes, if something is known about it. "Save As"
    /// does not, because its dialog has asked (ADR-0271). Nor does a save that waited for a
    /// "Save As" which failed, because nothing is known about the file.
    looks: bool,
    /// What it expects to find. The shell gets it with the write.
    expected: Option<Expected>,
    /// The [`Effect::WriteFile`] for the shell, with the text of the moment when the user
    /// saved. `None` once the shell has it.
    waiting: Option<Effect>,
}

/// The font sizes (#35) must form a range with the default inside it. This is
/// checked while compiling, so constants that do not fit together do not build.
///
/// The limits themselves, 6 and 96 pt, are checked too (ADR-0058): with 40 pt as
/// the largest size, the other checks would still pass.
const _: () = {
    assert!(State::MIN_FONT_SIZE > 0);
    assert!(State::MIN_FONT_SIZE < State::MAX_FONT_SIZE);
    assert!(State::DEFAULT_FONT_SIZE >= State::MIN_FONT_SIZE);
    assert!(State::DEFAULT_FONT_SIZE <= State::MAX_FONT_SIZE);
    // The decided values. They must not change by accident.
    assert!(State::MIN_FONT_SIZE == 6);
    assert!(State::MAX_FONT_SIZE == 96);
};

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
    /// Update the window title. `title` is the file name of the active document, or
    /// `Untitled`, and `dirty` says whether it has unsaved changes. Only the shell
    /// adds the "• " at the front and the " — Notepad Extra" at the end (#93).
    SetTitle { title: String, dirty: bool },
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
    let was_dirty = state.active_doc().dirty();
    let mut effects = apply(state, message);
    // Any message can end what quitting waits for (#313).
    effects.extend(go_on_quitting(state));
    // Send the title if the "•" changes, so that a message need not send it for that (some
    // still do, #595). A message has to send it if another tab becomes active or the name
    // changes, because neither is looked at here.
    let told = effects.iter().rev().find_map(|effect| match effect {
        Effect::SetTitle { dirty, .. } => Some(*dirty),
        _ => None,
    });
    if told.unwrap_or(was_dirty) != state.active_doc().dirty() {
        effects.extend(title_effect(state));
    }
    effects
}

/// What `message` does, without [the next step of quitting](go_on_quitting).
fn apply(state: &mut State, message: Message) -> Vec<Effect> {
    match message {
        Message::NewTab => {
            let id = state.alloc_id();
            state.docs.push(Document::blank(id));
            state.active = state.docs.len() - 1;
            resync_find_after_doc_change(state);
            title_effect(state)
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
            let mut fx = show_new_document(state, doc);
            fx.extend(lossy_effect(state.active_doc()));
            fx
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
            fx.extend(title_effect(state));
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

        Message::SaveRequested => Vec::from_iter(save(state, state.active_doc().id)),

        Message::SaveAsRequested { id } => match state.doc_mut(id) {
            Some(_) => {
                state.discarded.clear();
                vec![Effect::PickSavePath { id }]
            }
            None => vec![],
        },

        // No question about a changed file here: `disk_status` is about the *old*
        // file, and not about the path that was just chosen (ADR-0271). But if that is
        // the same file, bytes that could not be read are lost as with "Save"
        // (ADR-0224), unless a save has replaced them already or is just doing so.
        Message::SavePathChosen { id, path } => {
            state.discarded.clear(); // also if it only asks
            let is_lost = |doc: &&Document| doc.lossy() && doc.path.as_ref() == Some(&path);
            let is_saved = |save: &Save| save.id == Some(id) && save.path == path;
            let asks = state.docs.iter().any(|d| d.id == id && is_lost(&d))
                && !state.saves.iter().any(is_saved);
            Vec::from_iter(if asks {
                confirm_overwrite(state, id, path)
            } else {
                write(state, id, path, false, None)
            })
        }

        Message::FileSaved {
            id,
            path,
            disk,
            content,
            encoding,
        } => {
            let Some(index) = state.saves.iter().position(|save| save.path == path) else {
                return vec![]; // nothing has asked for this write
            };
            // For another tab with this file, the save is a change from outside (ADR-0221).
            if let Some(disk) = disk {
                let same_file = |d: &&Document| d.id != id && d.path.as_ref() == Some(&path);
                let others = state.docs.iter().filter(same_file).map(|d| d.id);
                for id in others.collect::<Vec<_>>() {
                    apply(state, Message::DiskChanged { id, meta: Ok(disk) });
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
                    // After Save As the file may have another name, so detect the
                    // language again. One that the user picked stays (ADR-0065).
                    doc.detected_lang = notepad_syntax::detect(&path.to_string_lossy());
                    doc.path = Some(path.clone());
                    doc.mark_saved(content, encoding);
                    doc.outdated = is_saving; // a newer save has another text or file
                    // The file on disk is now what we wrote. Remember its fingerprint
                    // and clear a reported change, so that nothing happens when the
                    // watch reports this write (#51).
                    doc.disk_status = DiskStatus::InSync;
                    doc.disk = disk;
                }
                // Another tab can still be about to write over the same file. Otherwise nobody
                // has to answer a question about this tab any more (#575).
                let is_asked = (state.docs.iter())
                    .any(|d| d.id == id && d.asks_to_overwrite && needs_an_answer(state, d));
                if let Some(doc) = state.doc_mut(id) {
                    doc.asks_to_overwrite = is_asked;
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
                    if let Some(pending) = &mut state.pending_quit {
                        pending.retain(|&pid| pid != id);
                    }
                }
            }
            let mut fx = title_effect(state);
            fx.extend(next_write(state, &path));
            fx.extend(question);
            fx
        }

        Message::SaveFailed { id, path, content } => {
            let Some(index) = state.saves.iter().position(|save| save.path == path) else {
                return vec![]; // nothing has asked for this write
            };
            let failed = state.saves.remove(index);
            if failed.id.is_some()
                && let Some(doc) = state.doc_mut(id)
            {
                doc.outdated = true; // the file can be empty or cut off now
            }
            // Neither the tab nor the app closes (ADR-0042). If the next save to this file
            // is a newer one of the same document, that one decides.
            let next = state.saves.iter().find(|save| save.path == path);
            if next.is_none_or(|next| next.id != failed.id) {
                state.pending_close.retain(|&pending| pending != id);
                state.pending_quit = None;
            }
            bring_back(state, id, &failed, content);
            let mut fx = title_effect(state);
            fx.extend(next_write(state, &path));
            fx
        }

        Message::SaveHeldBack {
            id,
            path,
            found,
            mut content,
        } => {
            let Some(index) = state.saves.iter().position(|save| save.path == path) else {
                return vec![]; // nothing has asked for this write
            };
            let mut held_back = state.saves.remove(index);
            // The tab can be closed by now or have gone to another file.
            let is_its_file = |d: &&Document| d.id == id && d.path.as_ref() == Some(&path);
            let mut fx = vec![];
            if state.docs.iter().any(|d| is_its_file(&d)) {
                fx = apply(state, Message::DiskChanged { id, meta: found });
            }
            let is_newer = |save: &Save| save.id == Some(id) && save.path == path;
            if state.docs.iter().any(|d| is_its_file(&d) && d.lossy())
                && let Some(newer) = state.saves.iter().position(is_newer)
            {
                // The bytes that could not be read are still in the file, and the newer save has
                // not asked about them (ADR-0224). So that one is held back too.
                held_back = state.saves.remove(newer);
                if let Some(Effect::WriteFile { content: newer, .. }) = held_back.waiting.take() {
                    content = newer;
                }
            }
            let has_newer = state.saves.iter().any(is_newer);
            fx.extend(next_write(state, &path));
            if has_newer {
                return fx; // that one asks if it has to
            }
            let doc = state.docs.iter().find(is_its_file);
            let can_ask =
                |d: &&Document| d.loaded <= held_back.revision && !state.is_being_saved(id);
            let Some(doc) = doc.filter(can_ask) else {
                // There is no tab to ask about, or the text that was saved is not in it any more,
                // because the file was loaded again. The file stays as the other program has left
                // it, and nothing closes, as after a save that failed.
                state.pending_close.retain(|&pending| pending != id);
                state.pending_quit = None;
                if held_back.id.is_some()
                    && let Some(doc) = state.doc_mut(id)
                    && doc.loaded <= held_back.revision
                {
                    doc.outdated = true; // the file does not have the text
                }
                bring_back(state, id, &held_back, content);
                fx.push(Effect::ShowError(format!(
                    "Failed to save file: another program has changed {}",
                    path.display()
                )));
                return fx;
            };
            let can_wait = state.saves_all && doc.dirty() && !state.pending_close.contains(&id);
            if let Some(pending) = &mut state.pending_quit {
                if can_wait {
                    // "Save all" asks about one file after the other.
                    pending.retain(|&pid| pid != id);
                    return fx;
                }
                pending.push(id);
            }
            fx.extend(confirm_overwrite(state, id, path));
            fx
        }

        Message::SaveAbandoned { id, asks_still } => {
            state.pending_close.retain(|&pending| pending != id);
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
                state.pending_quit = None;
            }
            if !asks_still && let Some(doc) = state.doc_mut(id) {
                doc.asks_to_overwrite = false;
            }
            vec![]
        }

        Message::TabSelected(index) => {
            if index < state.docs.len() {
                state.active = index;
            }
            resync_find_after_doc_change(state);
            title_effect(state)
        }

        Message::TabClosed(id) => {
            let Some(index) = state.docs.iter().position(|d| d.id == id) else {
                return vec![]; // closed already
            };
            match close_or_ask(state, index) {
                Some(question) => vec![question],
                None => title_effect(state),
            }
        }

        Message::TabCloseDiscard(id) => {
            if let Some(index) = state.docs.iter().position(|d| d.id == id) {
                close_doc_at(state, index);
            }
            resync_find_after_doc_change(state);
            title_effect(state)
        }

        Message::TabCloseSave(id) => {
            // Save this document, which may not be the active one. `pending_close`
            // makes [`Message::FileSaved`] close its tab.
            if state.doc_mut(id).is_none() {
                return vec![]; // unknown id: nothing to save or close
            }
            state.pending_close.push(id);
            Vec::from_iter(save(state, id))
        }

        // ---- Quitting with unsaved changes (#69) ----
        Message::QuitRequested => {
            // The question would be behind the About panel (#460).
            state.about_open = false;
            state.discarded.clear(); // an earlier answer no longer counts
            quit_or_ask(state)
        }

        Message::QuitDiscardAll { counted } => {
            state.discarded.clear(); // an earlier answer no longer counts
            if state.unsaved().iter().all(|id| counted.contains(id)) {
                state.pending_close.clear();
                state.discarded = state.docs.iter().map(|d| (d.id, d.revision)).collect();
            }
            quit_or_ask(state)
        }

        Message::QuitSaveAll => {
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

        // ---- Find / Replace / Go-to-line (#33) ----
        Message::FindOpened => {
            state.find.open = true;
            // Count the matches, but leave the caret alone (ADR-0129).
            refresh_find(state, false);
            vec![]
        }

        Message::FindOpenedWith(query) => {
            // The text that is selected on one line becomes the query (#97 item 1).
            // Count the matches, but leave the caret alone.
            state.find.open = true;
            state.find.query = query;
            state.find.current = None;
            refresh_find(state, false);
            vec![]
        }

        Message::FindClosed => {
            state.find.open = false;
            state.find.current = None;
            vec![]
        }

        Message::FindQueryChanged(query) => {
            state.find.query = query;
            refresh_find(state, true);
            reveal_match(state)
        }

        Message::ReplaceTextChanged(text) => {
            state.find.replacement = text;
            vec![]
        }

        Message::FindOptionToggled(option) => {
            let options = &mut state.find.options;
            match option {
                FindOption::CaseSensitive => options.case_sensitive = !options.case_sensitive,
                FindOption::WholeWord => options.whole_word = !options.whole_word,
                FindOption::Regex => options.regex = !options.regex,
            }
            refresh_find(state, true);
            reveal_match(state)
        }

        Message::FindNext { selection } => navigate(state, selection, true),
        Message::FindPrev { selection } => navigate(state, selection, false),
        Message::ReplaceNext { selection } => replace_current(state, selection),
        Message::ReplaceAll { selection } => replace_all_matches(state, selection),

        Message::GoToLine(line) => {
            // `line` is counted from 1 and limited to the document, as in
            // `find::goto_line_offset`. The line index gives the answer without
            // going through the text (#126).
            let offset = state.docs[state.active].line_start(line.max(1) - 1);
            vec![Effect::RevealRange {
                start: offset,
                end: offset,
            }]
        }

        Message::TextOperation { op, selection } => text_operation(state, op, selection),

        // ---- Settings (#38) ----
        // Zoom (#35), word wrap (#34), line numbers (#41), theme (#36) and fonts
        // (#61). Each only changes a setting, which the shell reads when it draws.
        // The text and the title stay.
        Message::ZoomIn => state.change_preference(|p| {
            p.font_size = p.font_size.saturating_add(State::FONT_SIZE_STEP);
        }),
        Message::ZoomOut => state.change_preference(|p| {
            p.font_size = p.font_size.saturating_sub(State::FONT_SIZE_STEP);
        }),
        Message::ZoomReset => state.change_preference(|p| p.font_size = State::DEFAULT_FONT_SIZE),
        Message::ToggleWordWrap => state.change_preference(|p| p.word_wrap = !p.word_wrap),
        Message::ToggleLineNumbers => {
            state.change_preference(|p| p.show_line_numbers = !p.show_line_numbers)
        }
        Message::ToggleTheme => state.change_preference(|p| {
            p.theme = match p.theme {
                ThemeMode::Light => ThemeMode::Dark,
                ThemeMode::Dark => ThemeMode::Light,
            };
        }),
        Message::SetEditorFont(name) => state.change_preference(|p| p.editor_font = name),
        Message::SetUiFont(name) => state.change_preference(|p| p.ui_font = name),

        // ---- Language selection (#32) ----
        // The language the user picks for the *active* document. `None` goes back
        // to the detected one. `Some(name)` has to be a known language, and
        // `canonical` gives the same `&'static str` for it that detection does.
        // Only the label in the status bar and the highlighting depend on this, so
        // there is no effect to return. Each document keeps its own choice, so it
        // is still there after a tab switch.
        Message::SetLanguage(choice) => {
            let doc = &mut state.docs[state.active];
            doc.manual_lang = match choice {
                None => None,
                // Ignore an unknown name, which the picker never sends. It must not
                // switch back to auto-detect.
                Some(name) => notepad_syntax::canonical(&name).or(doc.manual_lang),
            };
            vec![]
        }

        // ---- Character encoding selection (#50/#59/#103) ----
        // The picker in the status bar always *converts*. This sets the encoding
        // for the next save, and the tab counts as unsaved while its file has
        // another one. The save fails if the encoding has no way to write one of
        // the characters. The file is not read, and an unknown label is ignored, as
        // in `SetLanguage`.
        Message::SetEncoding(label) => {
            let Some(encoding) = FileEncoding::from_label(&label) else {
                return vec![];
            };
            let doc = &mut state.docs[state.active];
            doc.encoding = encoding;
            doc.revision += 1;
            title_effect(state)
        }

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
            let was_dirty = doc.dirty();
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
            if doc.dirty() != was_dirty {
                return title_effect(state);
            }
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
            title_effect(state)
        }

        // The user agreed to overwrite the file (#51, #214), so write it now.
        // `FileSaved` then remembers the new fingerprint and clears the status.
        Message::OverwriteConfirmed { id, path, look } => {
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
                state.discarded.clear();
                return Vec::from_iter(confirm_overwrite(state, id, path));
            } else {
                look.map(|look| Expected { look, hash: None })
            };
            Vec::from_iter(write(state, id, path, true, expected))
        }

        // ---- About panel and links (#40) ----
        // Opening and closing the panel only changes a flag. A link becomes an
        // `OpenUrl` effect only if it is a safe `https` URL, so no other link
        // reaches the system (ADR-0009).
        Message::AboutOpened => {
            state.about_open = true;
            vec![]
        }
        Message::AboutClosed => {
            state.about_open = false;
            vec![]
        }
        Message::OpenUrl(url) => {
            if crate::io::is_safe_external_url(&url) {
                vec![Effect::OpenUrl(url)]
            } else {
                vec![]
            }
        }
        Message::LicencesOpened(text) => {
            state.about_open = false;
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
            show_new_document(state, doc)
        }
    }
}

fn title_effect(state: &State) -> Vec<Effect> {
    let doc = state.active_doc();
    vec![Effect::SetTitle {
        title: doc.title().into_owned(),
        dirty: doc.dirty(),
    }]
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

/// What has to happen to save document `id`: [`write`] it, ask for a path if it has
/// none, or ask first if the save would lose something that is in the file. "Save",
/// closing a tab and quitting all start here, so none of them does that without a
/// question.
fn save(state: &mut State, id: TabId) -> Option<Effect> {
    state.discarded.clear();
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
fn file_of<'a>(state: &'a State, doc: &'a Document) -> Option<&'a PathBuf> {
    state.saving_to(doc.id).or(doc.path.as_ref())
}

/// Whether a save has to ask before it overwrites the file of `doc`: another program has
/// changed it ([`DiskStatus::save_asks`]), it has bytes that could not be read (ADR-0224), or
/// another tab is saving to it (ADR-0221). While `doc` itself is being saved, a reported
/// change can be that save, which replaces the bytes too. [`Message::SaveHeldBack`] says what
/// happens if it does not.
fn needs_an_answer(state: &State, doc: &Document) -> bool {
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
fn bring_back(state: &mut State, id: TabId, save: &Save, content: String) {
    let is_open = |doc: &Document| doc.id == id && doc.loaded <= save.revision;
    let has_it = |other: &Save| other.id == Some(id) && other.revision >= save.revision;
    let is_safe = state.docs.iter().any(is_open) || state.saves.iter().any(has_it);
    if is_safe || save.id.is_none() || content.is_empty() {
        return;
    }
    let mut doc = Document::blank(state.alloc_id());
    doc.load(content, save.eol, save.encoding, false, None);
    doc.outdated = true; // no file has this text
    state.docs.push(doc);
}

/// Ask whether to overwrite the file of document `id`. Until the answer, the document
/// counts as unsaved, so that neither its tab nor the app closes without a question
/// (#575). Every answer ends that ([`write`] and [`Message::SaveAbandoned`]), and so does a
/// save after which there is nothing to ask any more ([`Message::FileSaved`]).
fn confirm_overwrite(state: &mut State, id: TabId, path: PathBuf) -> Option<Effect> {
    let doc = state.doc_mut(id)?;
    doc.asks_to_overwrite = true;
    Some(Effect::ConfirmOverwrite { id, path })
}

/// The next step of quitting (#69), once nothing in `pending_quit` is being saved any
/// more: with "Save all", ask about the next unsaved document that cannot be saved without
/// an answer. Otherwise, or if there is none, quit. A save is never cut off, whatever it is
/// for (ADR-0249).
fn go_on_quitting(state: &mut State) -> Vec<Effect> {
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
    // The user can go on typing while a question is open, so ask again if something
    // is unsaved now.
    quit_or_ask(state)
}

/// Quit if nothing is unsaved but what the user has given up, and only when every save has
/// ended. Otherwise let the shell ask. An earlier answer no longer counts then, so that a
/// save does not quit the app after the user cancels.
fn quit_or_ask(state: &mut State) -> Vec<Effect> {
    state.pending_quit = None;
    state.saves_all = false;
    let is_given_up = |d: &Document| state.discarded.contains(&(d.id, d.revision));
    if state.docs.iter().any(|d| d.dirty() && !is_given_up(d)) {
        return vec![Effect::ConfirmQuit];
    }
    if state.saves.is_empty() {
        return vec![Effect::Quit];
    }
    state.pending_quit = Some(vec![]); // see `go_on_quitting`
    vec![]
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
    state.discarded.clear();
    let doc = state.docs.iter_mut().find(|d| d.id == id)?;
    doc.asks_to_overwrite = false;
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

/// Close the tab at `index`. If it has unsaved changes, it stays, and this returns the
/// question for the shell to ask (#31). An earlier "Save" no longer counts then, so
/// that a later save does not close the tab after the user cancels. If it has none but is
/// being saved, it closes when that is done, because the save can still fail (#353).
fn close_or_ask(state: &mut State, index: usize) -> Option<Effect> {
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

/// Take the document at `index` out of the list. It needs no saving any more, so nothing
/// waits for that (#313). A save that is running already goes on (ADR-0249).
fn remove_doc(state: &mut State, index: usize) {
    let id = state.docs.remove(index).id;
    state.pending_close.retain(|&pending| pending != id);
    if let Some(pending) = &mut state.pending_quit {
        pending.retain(|&pending| pending != id);
    }
}

/// Select the tab at `index`, which the user has asked for, so it no longer waits to close (#409).
fn go_to_tab(state: &mut State, index: usize) -> Vec<Effect> {
    let id = state.docs[index].id;
    state.pending_close.retain(|&pending| pending != id);
    apply(state, Message::TabSelected(index))
}

/// Add `doc` as the last tab and make it the active one. An untouched blank tab that is
/// alone gives up its place (ADR-0039), and a language picked there is dropped
/// (ADR-0132). `doc` still has an id of its own: a save dialog may be open for the
/// blank tab.
fn show_new_document(state: &mut State, doc: Document) -> Vec<Effect> {
    let takes_place = state.docs.len() == 1
        && state.docs[0].is_pristine_blank()
        && !state.is_being_saved(state.docs[0].id);
    if takes_place {
        remove_doc(state, 0);
    }
    state.docs.push(doc);
    state.active = state.docs.len() - 1;
    resync_find_after_doc_change(state);
    title_effect(state)
}

/// Close the document at `index`. If it was the only one, a blank one takes its
/// place. `active` stays inside the list, and if an earlier tab is removed, the
/// same document stays active. The caller updates find and the title.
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
/// `reveal`. All offsets are in the new text. [`update`] sends the title.
fn after_rewrite(
    state: &mut State,
    edit: Option<Edit>,
    highlight: Option<Match>,
    (start, end): (usize, usize),
) -> Vec<Effect> {
    state.find.current = highlight;
    refresh_find(state, false);
    let id = state.active_doc().id;
    let mut fx = Vec::from_iter(edit.map(|edit| Effect::ApplyEdit { id, edit }));
    fx.push(Effect::RevealRange { start, end });
    fx
}

/// Compile the query. Returns `None` if it is empty or invalid, and keeps the error
/// of an invalid one in `find`. All find and replace messages use this, so they all
/// show a bad pattern in the same way and none of them panics.
fn compile_query(find: &mut FindState) -> Option<Matcher> {
    match Matcher::new(&find.query, find.options) {
        Ok(matcher) => {
            find.error = None;
            Some(matcher)
        }
        Err(SearchError::EmptyPattern) => {
            find.error = None;
            None
        }
        Err(SearchError::InvalidRegex(msg)) => {
            find.error = Some(msg);
            None
        }
    }
}

/// Count the matches in the active document again, after the query, an option or
/// the text changed. With `select_first`, the first match becomes the highlighted one
/// (for searching while the user types). Otherwise `current` stays as it is. The matches
/// are not counted while the bar is closed, so typing in a huge file costs nothing extra.
fn refresh_find(state: &mut State, select_first: bool) {
    if select_first {
        state.find.current = None;
    }
    if !state.find.open {
        return;
    }
    let Some(matcher) = compile_query(&mut state.find) else {
        state.find.set_readout(0, None, 0);
        return;
    };
    let content = state.docs[state.active].content();
    let current = if select_first {
        matcher.find_from(content, 0)
    } else {
        state.find.current
    };
    // Get both numbers in one pass over the text (#126), and not in one pass each.
    let (count, ordinal) = matcher.count_and_ordinal(content, current.map(|h| h.start));
    state.find.set_readout(count, current, ordinal);
}

/// Select the highlighted match in the editor, if there is one.
fn reveal_match(state: &State) -> Vec<Effect> {
    let reveal = |hit: Match| Effect::RevealRange {
        start: hit.start,
        end: hit.end,
    };
    Vec::from_iter(state.find.current.map(reveal))
}

/// Another document has become active, or the text of the active one has changed:
/// remove the highlight, which could now point past the end of the text, and count
/// the matches again. They are only counted while the bar is open, so typing in a
/// huge file costs nothing extra.
fn resync_find_after_doc_change(state: &mut State) {
    state.find.current = None;
    refresh_find(state, false);
}

/// Find Next and Find Previous. Goes from `selection` to the next match in that
/// direction, from the last one on to the first and the other way round. Updates the
/// count and reveals the new match, if there is one.
fn navigate(state: &mut State, selection: (usize, usize), forward: bool) -> Vec<Effect> {
    let Some(matcher) = compile_query(&mut state.find) else {
        // Empty or invalid pattern: nothing to move to.
        state.find.set_readout(0, None, 0);
        return vec![];
    };
    let content = state.docs[state.active].content();
    let here = in_order(selection);
    // An empty match that is selected would be found again forever.
    let current = state.find.current.filter(|c| *c == here);
    // One pass for the match, its number and the count (#126). Each match goes with its
    // number.
    let (mut count, mut first, mut found) = (0, None, None);
    let mut last = None;
    for hit in matcher.matches(content) {
        count += 1;
        first.get_or_insert((hit, count));
        last = Some((hit, count));
        if forward {
            if found.is_none() && hit.start >= here.end && Some(hit) != current {
                found = last;
            }
        } else if hit.start < here.start {
            found = last;
        }
    }
    // Without one in that direction, go on at the other end.
    let next = found.or(if forward { first } else { last });
    let ordinal = next.map_or(0, |(_, ordinal)| ordinal);
    let next = next.map(|(hit, _)| hit);
    state.find.set_readout(count, next, ordinal);
    reveal_match(state)
}

/// `selection` from its start to its end.
fn in_order((a, b): (usize, usize)) -> find::Match {
    find::Match {
        start: a.min(b),
        end: a.max(b),
    }
}

/// Replace the match at `selection`, or the next one, and then select the one after it.
/// This can be undone. A replacement that contains the query makes the text grow with
/// each press, but not endlessly in one call.
fn replace_current(state: &mut State, selection: (usize, usize)) -> Vec<Effect> {
    let Some(matcher) = compile_query(&mut state.find) else {
        return vec![];
    };
    let replaced = {
        let content = state.docs[state.active].content();
        let here = in_order(selection);
        // A match that is selected is the one, also if `matches` does not have it, because
        // the new text has made a match that overlaps or touches it. At the caret, one that
        // ends there counts too, and comes first: after Undo the caret is behind the match
        // that came back (ADR-0025).
        let from = if state.find.current == Some(here) {
            Some(here.start)
        } else {
            let wanted = |m: &find::Match| {
                let at = if here.is_empty() { m.end } else { m.start };
                at >= here.start
            };
            let mut matches = matcher.matches(content).peekable();
            // Without one, the first in the text.
            let first = matches.peek().copied();
            matches.find(wanted).or(first).map(|m| m.start)
        };
        from.and_then(|from| matcher.replace_next(content, from, &state.find.replacement))
    };
    let Some(rep) = replaced else {
        return vec![];
    };
    // The place of the match is known. A comparison of the texts could name another one
    // between equal letters, and Undo would put the caret there (#520).
    let edit = (rep.edit.removed != rep.edit.inserted).then_some(rep.edit);
    let content = &rep.text;
    // As in `replace_all`, an empty match right behind the new text does not count (#497,
    // #514). At the end of the text there is nothing behind it.
    let end = rep.range.end;
    let same = find::Match { start: end, end };
    let mut next = matcher.find_from(content, end);
    if next == Some(same) {
        let past = find::resume_after(content, same);
        next = matcher.find_from(content, past).filter(|m| m.start > end);
    }
    let next = next.or_else(|| matcher.find_from(content, 0));
    // Reveal the next match, or the new replacement if there is none.
    let reveal = next.unwrap_or(rep.range);
    rewrite(state, rep.text, edit, next, (reveal.start, reveal.end))
}

/// Replace every match, as one undo step. `replace_all` goes through the text once,
/// so it never replaces inside a replacement. `selection` is revealed where it is
/// afterwards, so the view stays where it was if the caret was on screen (#137). The
/// shell cannot work that out from the edit, which reaches from the first change to the
/// last (#281, #331).
fn replace_all_matches(state: &mut State, mut selection: (usize, usize)) -> Vec<Effect> {
    let Some(matcher) = compile_query(&mut state.find) else {
        return vec![];
    };
    let (new_content, replaced) = {
        let content = state.docs[state.active].content();
        matcher.replace_all(content, &state.find.replacement, &mut selection)
    };
    if replaced == 0 {
        return vec![];
    }
    let edit = history::diff(state.docs[state.active].content(), &new_content);
    rewrite(state, new_content, edit, None, selection)
}

/// Run a text operation (#54) in the active document, as one undo step.
/// `selection` is what is selected in the editor, as bytes with the caret second. If both
/// are the same, that is the caret. What the operation changes then, and what is selected
/// afterwards, is up to [`crate::textops::apply_to`]. If it changes nothing, there is no
/// undo step and no effect.
fn text_operation(
    state: &mut State,
    op: crate::textops::TextOp,
    selection: (usize, usize),
) -> Vec<Effect> {
    let content = state.docs[state.active].content();
    let applied = crate::textops::apply_to(content, op, selection);
    if applied.content == *content {
        return vec![];
    }
    let edit = history::diff(content, &applied.content);
    rewrite(state, applied.content, edit, None, applied.selection)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::collections::{BTreeSet, HashMap, HashSet};

    /// The file at `path` was read and holds `content`, as UTF-8 and without a byte that
    /// could not be read. `disk` is its fingerprint.
    fn file_loaded(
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
    fn load(state: &mut State, path: &str, content: &str) -> Vec<Effect> {
        update(state, file_loaded(path, content, None))
    }

    /// Load `content` at `path` with this fingerprint, so that the tests about
    /// changed files know which one the tab remembers.
    fn load_with_meta(state: &mut State, path: &str, content: &str, disk: DiskMeta) {
        update(state, file_loaded(path, content, Some(disk)));
    }

    /// The file of document `id` was read again and holds `content`, as UTF-8 and without
    /// a byte that could not be read. `disk` is its fingerprint.
    fn file_reloaded(id: TabId, content: impl Into<String>, disk: Option<DiskMeta>) -> Message {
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
    fn file_saved(
        id: TabId,
        path: impl Into<PathBuf>,
        content: impl Into<String>,
        disk: Option<DiskMeta>,
    ) -> Message {
        Message::FileSaved {
            id,
            path: path.into(),
            disk,
            content: content.into(),
            encoding: FileEncoding::default(),
        }
    }

    /// The file of document `id` was looked at, and this is what was found.
    fn disk_changed(id: TabId, meta: Result<DiskMeta, Look>) -> Message {
        Message::DiskChanged { id, meta }
    }

    /// The file is not there.
    const GONE: Result<DiskMeta, Look> = Err(GONE_LOOK);
    const GONE_LOOK: Look = Err(ErrorKind::NotFound);

    /// A made-up fingerprint for the tests about changed files (#51). `hash` stands
    /// for the hash of the bytes and also gives the time.
    fn meta(hash: u64, len: u64) -> DiskMeta {
        DiskMeta {
            modified: Some(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(hash)),
            len,
            hash,
        }
    }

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
    fn opening_into_pristine_blank_reuses_the_tab() {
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
            let title = Effect::SetTitle {
                title: "a.txt".into(),
                dirty: true,
            };
            let fx = update(&mut s, message);
            assert_eq!(s.docs.len(), 2, "the file has got a second tab");
            assert_eq!(s.active, 0, "its tab is the active one");
            assert_eq!(fx, vec![title], "nothing is read");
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
    fn edit_sets_dirty_and_emits_title_only_on_the_edge() {
        let mut s = State::default();
        let fx = update(&mut s, Message::Edited("a".into()));
        assert!(s.active_doc().dirty());
        assert_eq!(
            fx,
            vec![Effect::SetTitle {
                title: "Untitled".into(),
                dirty: true, // this edit made it unsaved (#93)
            }]
        );
        // The tab is already unsaved after the first edit, so the second one gives
        // no title effect.
        let fx2 = update(&mut s, Message::Edited("ab".into()));
        assert!(fx2.is_empty());
    }

    #[test]
    fn reverting_to_the_saved_baseline_clears_the_dirty_marker() {
        let mut s = State::default();
        load(&mut s, "/tmp/example.txt", "saved\n");
        assert!(!s.active_doc().dirty());

        let fx = update(&mut s, Message::Edited("changed".into()));
        assert!(s.active_doc().dirty());
        assert_eq!(
            fx,
            vec![Effect::SetTitle {
                title: "example.txt".into(),
                dirty: true,
            }]
        );

        let fx = update(&mut s, Message::Edited("saved\n".into()));
        assert!(!s.active_doc().dirty());
        assert_eq!(
            fx,
            vec![Effect::SetTitle {
                title: "example.txt".into(),
                dirty: false,
            }]
        );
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
                content: "hi".into(),
                eol: EndOfLine::Lf,
                encoding: FileEncoding::default(),
                expected: None,
            }]
        );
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
                content: "a\nb\n".into(),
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

    /// The shell has carried out the first write in `fx`: the file holds just what it
    /// was given there.
    fn write_done(fx: &[Effect]) -> Message {
        write_done_as(fx, meta(3, 3))
    }

    /// Like [`write_done`], and `disk` is what the file looks like now.
    fn write_done_as(fx: &[Effect], disk: DiskMeta) -> Message {
        match write_file(fx).cloned() {
            Some(Effect::WriteFile {
                id,
                path,
                content,
                encoding,
                ..
            }) => Message::FileSaved {
                id,
                path,
                disk: Some(disk),
                content,
                encoding,
            },
            other => panic!("expected WriteFile, got {other:?}"),
        }
    }

    /// Document `id` is saved to `path`, or a save that is running there ends. Nothing is
    /// edited in the meantime.
    fn saved(state: &mut State, id: TabId, path: &str) -> Vec<Effect> {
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

    /// The file of document `id` was read again and holds `text`.
    fn load_again(state: &mut State, id: TabId, text: &str) {
        let disk = Some(meta(9, text.len() as u64));
        update(state, file_reloaded(id, text, disk));
    }

    /// The save of document `id` is cancelled, and no question about it stays.
    fn abandon(state: &mut State, id: TabId) -> Vec<Effect> {
        let asks_still = false;
        update(state, Message::SaveAbandoned { id, asks_still })
    }

    /// The user presses `Overwrite` in the question about document `id`.
    fn overwrite(state: &mut State, id: TabId, look: Option<Look>) -> Vec<Effect> {
        let doc = state.docs.iter().find(|d| d.id == id);
        let asked = doc.and_then(|d| file_of(state, d));
        let path = asked.cloned().unwrap_or_default();
        update(state, Message::OverwriteConfirmed { id, path, look })
    }

    /// The user picks `path` for document `id` in the save dialog.
    fn save_as(state: &mut State, id: TabId, path: &str) -> Vec<Effect> {
        let path = PathBuf::from(path);
        update(state, Message::SavePathChosen { id, path })
    }

    /// The shell could not carry out the first write in `fx`.
    fn write_failed(fx: &[Effect]) -> Message {
        match write_done(fx) {
            Message::FileSaved {
                id, path, content, ..
            } => Message::SaveFailed { id, path, content },
            _ => unreachable!("write_done gives a FileSaved"),
        }
    }

    /// The file was not the expected one, but `found`, so the shell has left out the first
    /// write in `fx`.
    fn held_back(fx: &[Effect], found: Result<DiskMeta, Look>) -> Message {
        match write_done(fx) {
            Message::FileSaved {
                id, path, content, ..
            } => Message::SaveHeldBack {
                id,
                path,
                found,
                content,
            },
            _ => unreachable!("write_done gives a FileSaved"),
        }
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
        let title = |dirty| Effect::SetTitle {
            title: "a.txt".into(),
            dirty,
        };
        assert_eq!(fx, vec![title(true)]);
        let fx = update(&mut s, Message::Undo);
        assert_eq!(s.active_doc().content(), "ab");
        assert!(!s.active_doc().dirty());
        assert!(fx.contains(&title(false)));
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

        // Without any change the dot comes with the failure, also in the title.
        let save = update(&mut s, Message::SaveRequested);
        assert!(!s.active_doc().dirty());
        let fx = update(&mut s, write_failed(&save));
        let title = "a.txt".to_string();
        assert_eq!(fx, [Effect::SetTitle { title, dirty: true }]);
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
    fn closing_last_tab_leaves_a_fresh_blank() {
        let mut s = State::default();
        load(&mut s, "/tmp/a.txt", "a");
        let closed = s.active_doc().id;
        close_tab(&mut s, 0);
        assert_eq!(s.docs.len(), 1);
        assert_ne!(s.active_doc().id, closed, "the tab is still open");
        assert!(s.active_doc().is_pristine_blank());
    }

    #[test]
    fn a_blank_tab_whose_encoding_was_picked_is_not_pristine() {
        // The other tests of `is_pristine_blank` use a tab that nobody has touched.
        // There all three of its conditions hold, so an `||` in place of the `&&`
        // would not fail. Picking an encoding is the only way to make a tab unsaved
        // while it is still empty and untitled. Here one condition fails, and no
        // file may take over this tab.
        let mut s = State::default();
        assert!(
            s.active_doc().is_pristine_blank(),
            "a fresh tab is pristine"
        );

        update(&mut s, Message::SetEncoding("UTF-16 LE".into()));
        assert!(
            s.active_doc().dirty(),
            "picking an encoding dirties the tab"
        );
        assert!(
            s.active_doc().content().is_empty(),
            "…while the buffer stays empty"
        );
        assert!(
            !s.active_doc().is_pristine_blank(),
            "a tab the user has touched must not count as a throwaway blank"
        );

        // So opening a file adds a tab, and the picked encoding is not lost.
        load(&mut s, "/tmp/opened.txt", "hello");
        assert_eq!(s.docs.len(), 2, "the touched blank tab is kept");
    }

    #[test]
    fn closing_a_tab_before_a_middle_active_shifts_focus_left() {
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
        assert_eq!(s.active, 1, "focus shifts left with the closed tab");
        assert_eq!(
            s.active_doc().id,
            focused,
            "the same document keeps focus, not its neighbour"
        );
    }

    #[test]
    fn save_path_chosen_for_unknown_id_is_a_noop() {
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
    fn a_write_that_nothing_has_asked_for_is_a_noop() {
        let mut s = State::default();
        update(&mut s, Message::Edited("unsaved".into()));
        let fx = update(&mut s, file_saved(9999, "/tmp/x.rs", "", None));
        assert!(fx.is_empty());
        assert!(s.active_doc().dirty());
        assert_eq!(s.active_doc().language(), "Plain Text"); // untouched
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
        assert!(matches!(
            &fx[..],
            [Effect::SetTitle { title, .. }] if title == "caf\u{FFFD}.rs"
        ));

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

    // ---- Language selection (#32) -----------------------------------------

    #[test]
    fn set_language_overrides_detection_without_losing_it() {
        let mut s = State::default();
        load(&mut s, "/tmp/main.rs", "fn main() {}\n");
        assert_eq!(s.active_doc().language(), "Rust"); // auto-detected

        let fx = update(&mut s, Message::SetLanguage(Some("Python".into())));
        assert!(fx.is_empty(), "language change has no side effect");
        assert_eq!(
            s.active_doc().language(),
            "Python",
            "override takes precedence"
        );
        assert_eq!(
            s.active_doc().detected_lang,
            "Rust",
            "detection is preserved"
        );
    }

    #[test]
    fn set_language_none_reverts_to_auto_detect() {
        let mut s = State::default();
        load(&mut s, "/tmp/main.rs", "code");
        update(&mut s, Message::SetLanguage(Some("Python".into())));
        update(&mut s, Message::SetLanguage(None));
        assert_eq!(s.active_doc().language(), "Rust");
        assert_eq!(s.active_doc().manual_lang, None);
    }

    #[test]
    fn a_language_chosen_in_the_untouched_tab_is_dropped_when_a_file_takes_its_place() {
        let mut s = State::default();
        update(&mut s, Message::SetLanguage(Some("Python".into())));
        load(&mut s, "/tmp/main.rs", "code");
        assert_eq!(s.docs.len(), 1);
        assert_eq!(s.active_doc().language(), "Rust");
    }

    #[test]
    fn plain_text_override_disables_highlighting() {
        let mut s = State::default();
        load(&mut s, "/tmp/main.rs", "code");
        update(&mut s, Message::SetLanguage(Some("Plain Text".into())));
        assert_eq!(s.active_doc().language(), "Plain Text");
    }

    #[test]
    fn unknown_language_leaves_the_current_choice_untouched() {
        let mut s = State::default();
        load(&mut s, "/tmp/main.rs", "code");
        update(&mut s, Message::SetLanguage(Some("Python".into())));
        // A name that does not exist (the picker never sends one) must not undo the
        // user's choice.
        update(
            &mut s,
            Message::SetLanguage(Some("Definitely Not A Lang".into())),
        );
        assert_eq!(s.active_doc().language(), "Python");
    }

    #[test]
    fn language_override_is_per_tab_and_restored_on_switch() {
        let mut s = State::default();
        load(&mut s, "/tmp/main.rs", "code"); // tab 0: Rust (reuses blank)
        update(&mut s, Message::NewTab); // tab 1: blank, now active
        update(&mut s, Message::SetLanguage(Some("Python".into())));
        assert_eq!(s.active_doc().language(), "Python");

        update(&mut s, Message::TabSelected(0));
        assert_eq!(s.active_doc().language(), "Rust", "tab 0 is unaffected");
        update(&mut s, Message::TabSelected(1));
        assert_eq!(
            s.active_doc().language(),
            "Python",
            "tab 1's choice is restored"
        );
    }

    #[test]
    fn manual_override_survives_edits_and_save_as() {
        let mut s = State::default();
        load(&mut s, "/tmp/main.rs", "code");
        update(&mut s, Message::SetLanguage(Some("Python".into())));

        update(&mut s, Message::Edited("edited".into()));
        assert_eq!(
            s.active_doc().language(),
            "Python",
            "editing must not clobber it"
        );

        let id = s.active_doc().id;
        saved(&mut s, id, "/tmp/notes.md");
        assert_eq!(
            s.active_doc().detected_lang,
            "Markdown",
            "re-detected on save"
        );
        assert_eq!(
            s.active_doc().language(),
            "Python",
            "saving must not clobber it"
        );
    }

    // ---- Character encoding selection (#50/#59/#103) ----------------------

    /// The `FileEncoding` with this label in the list.
    fn enc(label: &str) -> FileEncoding {
        FileEncoding::from_label(label).expect("known encoding label")
    }

    /// The first `WriteFile` among the effects, if there is one.
    fn write_file(fx: &[Effect]) -> Option<&Effect> {
        fx.iter().find(|e| matches!(e, Effect::WriteFile { .. }))
    }

    #[test]
    fn file_loaded_stores_the_detected_encoding_as_the_clean_baseline() {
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
    fn set_encoding_on_a_clean_titled_tab_converts_and_dirties() {
        // The picker always converts, even in a clean tab that has a file: it sets
        // the encoding for the next save and the tab becomes unsaved. The file is
        // not read again. A wrongly detected encoding is corrected with `ReopenAs`,
        // tested below.
        let mut s = State::default();
        load(&mut s, "/t/mojibake.txt", "text"); // clean, has a path
        let fx = update(&mut s, Message::SetEncoding("Windows-1252".into()));
        assert!(
            matches!(fx.as_slice(), [Effect::SetTitle { .. }]),
            "a convert only retitles, never reads the file: {fx:?}"
        );
        assert_eq!(s.active_doc().encoding, enc("Windows-1252"));
        assert!(
            s.active_doc().dirty(),
            "changing the save encoding marks the tab dirty"
        );
    }

    #[test]
    fn set_encoding_on_a_dirty_tab_converts_and_threads_into_the_next_save() {
        let mut s = State::default();
        load(&mut s, "/t/doc.txt", "héllo");
        update(&mut s, Message::Edited("héllo!".into())); // now dirty
        let fx = update(&mut s, Message::SetEncoding("Windows-1252".into()));
        // Converting sets the encoding without opening the file again, and the tab
        // stays unsaved.
        assert_eq!(s.active_doc().encoding, enc("Windows-1252"));
        assert!(s.active_doc().dirty());
        assert!(
            matches!(fx.as_slice(), [Effect::SetTitle { .. }]),
            "a convert only retitles, never reopens: {fx:?}"
        );
        // The next save uses the new encoding.
        let save = update(&mut s, Message::SaveRequested);
        match write_file(&save) {
            Some(Effect::WriteFile { encoding, .. }) => assert_eq!(*encoding, enc("Windows-1252")),
            other => panic!("expected WriteFile with the new encoding, got {other:?}"),
        }
    }

    #[test]
    fn set_encoding_on_an_untitled_buffer_converts() {
        let mut s = State::default();
        update(&mut s, Message::Edited("scratch".into())); // untitled, dirty
        update(&mut s, Message::SetEncoding("UTF-16 LE".into()));
        // An untitled tab converts too. Only `ReopenAs` needs a file.
        assert_eq!(s.active_doc().encoding, enc("UTF-16 LE"));
        assert!(s.active_doc().dirty());
    }

    #[test]
    fn reopen_as_on_a_titled_tab_re_reads_the_bytes() {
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
    fn reopen_as_on_an_untitled_buffer_is_a_no_op() {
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
        assert!(fx.is_empty(), "an unknown label is a no-op");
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
    fn file_reloaded_replaces_the_buffer_and_redetects_eol() {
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
        assert!(
            !s.active_doc().dirty(),
            "a reload is a fresh clean baseline"
        );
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
    fn convert_then_save_clears_the_dirty_marker() {
        let mut s = State::default();
        load(&mut s, "/t/doc.txt", "content");
        update(&mut s, Message::Edited("content!".into())); // dirty
        update(&mut s, Message::SetEncoding("Windows-1252".into())); // convert
        let id = s.active_doc().id;
        assert!(s.active_doc().dirty());
        saved(&mut s, id, "/t/doc.txt");
        assert!(
            !s.active_doc().dirty(),
            "saving records the converted encoding as the new baseline"
        );
        assert_eq!(s.active_doc().encoding, enc("Windows-1252"));
    }

    #[test]
    fn a_convert_leaves_the_eol_untouched() {
        // The encoding and the line endings have nothing to do with each other.
        // Converting must not change the line endings that the file is saved with
        // (#29).
        let mut s = State::default();
        load(&mut s, "/t/crlf.txt", "a\r\nb\r\n");
        assert_eq!(s.active_doc().eol, EndOfLine::Crlf);
        update(&mut s, Message::Edited("a\nb\nc".into())); // dirty, still CRLF source
        update(&mut s, Message::SetEncoding("Windows-1252".into()));
        assert_eq!(s.active_doc().eol, EndOfLine::Crlf, "EOL is unchanged");
        let save = update(&mut s, Message::SaveRequested);
        match write_file(&save) {
            Some(Effect::WriteFile { eol, encoding, .. }) => {
                assert_eq!(*eol, EndOfLine::Crlf, "CRLF is restored on save");
                assert_eq!(*encoding, enc("Windows-1252"));
            }
            other => panic!("expected WriteFile, got {other:?}"),
        }
    }

    #[test]
    fn unknown_encoding_label_is_ignored() {
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "x");
        update(&mut s, Message::SetEncoding("Windows-1252".into()));
        let fx = update(&mut s, Message::SetEncoding("Not An Encoding".into()));
        assert!(fx.is_empty(), "an unknown label is a no-op");
        assert_eq!(s.active_doc().encoding, enc("Windows-1252"));
    }

    // ---- Light / Dark theme (#36) -----------------------------------------

    #[test]
    fn theme_defaults_to_light() {
        assert_eq!(State::default().preferences().theme, ThemeMode::Light);
    }

    #[test]
    fn toggle_theme_flips_and_persists() {
        let mut s = State::default();
        // Each toggle switches the theme and asks the shell to save the new
        // settings.
        let fx = update(&mut s, Message::ToggleTheme);
        assert_eq!(s.preferences().theme, ThemeMode::Dark);
        assert_eq!(fx, vec![Effect::SavePreferences(s.preferences().clone())]);

        let fx = update(&mut s, Message::ToggleTheme);
        assert_eq!(
            s.preferences().theme,
            ThemeMode::Light,
            "a second toggle returns to light"
        );
        assert_eq!(fx, vec![Effect::SavePreferences(s.preferences().clone())]);
    }

    #[test]
    fn apply_preferences_restores_theme() {
        let mut s = State::default();
        let prefs = Preferences {
            theme: ThemeMode::Dark,
            ..Preferences::default()
        };
        s.apply_preferences(&prefs);
        assert_eq!(s.preferences().theme, ThemeMode::Dark);
    }

    #[test]
    fn toggling_theme_leaves_documents_untouched() {
        // The theme is only about how the app looks. Switching it must not open or
        // close a tab, change the text or make a tab unsaved.
        let mut s = State::default();
        update(&mut s, Message::Edited("keep".into()));
        let content = s.active_doc().content().to_string();
        let dirty = s.active_doc().dirty();
        update(&mut s, Message::ToggleTheme);
        assert_eq!(s.docs.len(), 1);
        assert_eq!(s.active_doc().content(), content);
        assert_eq!(s.active_doc().dirty(), dirty);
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

    /// What a click on the `×` of the tab at `index` does.
    fn close_tab(s: &mut State, index: usize) -> Vec<Effect> {
        let id = s.docs[index].id;
        update(s, Message::TabClosed(id))
    }

    /// The tab of the `ConfirmClose` among the effects, if there is one.
    fn confirm_close(fx: &[Effect]) -> Option<TabId> {
        fx.iter().find_map(|e| match e {
            Effect::ConfirmClose { id } => Some(*id),
            _ => None,
        })
    }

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
                content: "edited\n".into(),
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
        assert_eq!(s.docs.len(), 1, "the write landed → the tab closed");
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
                content: "scratch\n".into(),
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
    fn discard_for_unknown_id_is_a_harmless_noop() {
        let mut s = State::default();
        update(&mut s, Message::Edited("x".into()));
        let fx = update(&mut s, Message::TabCloseDiscard(9999));
        assert_eq!(s.docs.len(), 1); // nothing closed
        assert!(s.active_doc().dirty());
        assert_eq!(
            fx,
            vec![Effect::SetTitle {
                title: "Untitled".into(),
                dirty: true,
            }]
        );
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

    /// Whether the effects ask the shell to exit.
    fn has_quit(fx: &[Effect]) -> bool {
        fx.iter().any(|e| matches!(e, Effect::Quit))
    }

    /// The number of unsaved documents that the question about quitting is about, if the
    /// effects ask it.
    fn confirm_quit(s: &State, fx: &[Effect]) -> Option<usize> {
        fx.contains(&Effect::ConfirmQuit).then(|| s.unsaved().len())
    }

    /// The user answers "Discard all", and the question has counted all that is unsaved.
    fn discard_all(s: &mut State) -> Vec<Effect> {
        let counted = s.unsaved();
        update(s, Message::QuitDiscardAll { counted })
    }

    #[test]
    fn quitting_with_no_unsaved_changes_exits_at_once() {
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "clean"); // one clean, titled doc
        let fx = update(&mut s, Message::QuitRequested);
        assert_eq!(fx, vec![Effect::Quit], "nothing dirty → quit immediately");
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
                    content: "aa\n".into(),
                    eol: EndOfLine::Crlf,
                    encoding: enc("Windows-1252"),
                    expected: None,
                },
                Effect::WriteFile {
                    id: id1,
                    path: PathBuf::from("/t/b.txt"),
                    content: "bb".into(),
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
        assert!(!has_quit(&fx0), "one save still outstanding");
        assert_eq!(s.pending_quit, Some(vec![id1]));

        // After the last write the list is empty and the app quits.
        let fx1 = saved(&mut s, id1, "/t/b.txt");
        assert!(has_quit(&fx1), "every save landed → quit");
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
            "still pending until it lands"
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
        fn quit_exits_iff_nothing_is_dirty(dirty_flags in prop::collection::vec(any::<bool>(), 1..8)) {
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

    // ---- Find / Replace / Go-to-line (#33) ----

    /// Open the find bar and set `query`, returning the query change's effects.
    fn find_for(s: &mut State, query: &str) -> Vec<Effect> {
        update(s, Message::FindOpened);
        update(s, Message::FindQueryChanged(query.to_string()))
    }

    /// What the editor has selected after a search: the match, or else nothing, with the
    /// caret at the top.
    fn selected(s: &State) -> (usize, usize) {
        s.find.current.map_or((0, 0), |m| (m.start, m.end))
    }

    fn find_next(s: &mut State) -> Vec<Effect> {
        let selection = selected(s);
        update(s, Message::FindNext { selection })
    }

    fn find_prev(s: &mut State) -> Vec<Effect> {
        let selection = selected(s);
        update(s, Message::FindPrev { selection })
    }

    fn replace_next(s: &mut State) -> Vec<Effect> {
        let selection = selected(s);
        update(s, Message::ReplaceNext { selection })
    }

    /// The first `RevealRange` among the effects, as a `(start, end)` pair.
    fn reveal(fx: &[Effect]) -> Option<(usize, usize)> {
        fx.iter().find_map(|e| match e {
            Effect::RevealRange { start, end } => Some((*start, *end)),
            _ => None,
        })
    }

    #[test]
    fn incremental_find_reveals_first_match_and_counts() {
        let mut s = State::default();
        update(&mut s, Message::Edited("foo bar foo".into()));
        let fx = find_for(&mut s, "foo");
        assert_eq!(s.find.count, 2);
        assert_eq!(s.find.current, Some(Match { start: 0, end: 3 }));
        assert_eq!(s.find.ordinal, 1);
        assert_eq!(reveal(&fx), Some((0, 3)));
    }

    #[test]
    fn find_next_and_prev_cycle_with_wraparound() {
        let mut s = State::default();
        update(&mut s, Message::Edited("a.a.a".into())); // 'a' at 0, 2, 4
        find_for(&mut s, "a");
        assert_eq!(s.find.current, Some(Match { start: 0, end: 1 }));
        find_next(&mut s);
        assert_eq!(s.find.current, Some(Match { start: 2, end: 3 }));
        assert_eq!(s.find.ordinal, 2); // the "2" in "2 / 3"
        // Find Previous goes one match back.
        find_prev(&mut s);
        assert_eq!(s.find.current, Some(Match { start: 0, end: 1 }));
        // From the first match it goes on to the last one.
        find_prev(&mut s);
        assert_eq!(s.find.current, Some(Match { start: 4, end: 5 }));
        assert_eq!(s.find.ordinal, 3); // the "3" in "3 / 3"
        // From the last match, Find Next goes on to the first one.
        let fx = find_next(&mut s);
        assert_eq!(s.find.current, Some(Match { start: 0, end: 1 }));
        assert_eq!(reveal(&fx), Some((0, 1)));
    }

    #[test]
    fn a_search_starts_at_the_selection_or_the_caret() {
        // Regression (#231): without a current match all three started at the top.
        for (selection, next, prev, replaced) in [
            ((4, 7), 8, 0, "foo X foo foo"),
            ((7, 4), 8, 0, "foo X foo foo"),  // made backwards
            ((5, 6), 8, 4, "foo foo X foo"),  // a part of the second one
            ((7, 7), 8, 4, "foo X foo foo"),  // right behind the second one
            ((8, 8), 8, 4, "foo foo X foo"),  // right before the third one
            ((9, 9), 12, 8, "foo foo X foo"), // in the third one
            ((15, 15), 0, 12, "foo foo foo X"),
        ] {
            let mut s = State::default();
            update(&mut s, Message::Edited("foo foo foo foo".into()));
            update(&mut s, Message::FindOpenedWith("foo".into()));
            update(&mut s, Message::ReplaceTextChanged("X".into()));
            let fx = update(&mut s, Message::FindPrev { selection });
            assert_eq!(reveal(&fx), Some((prev, prev + 3)), "{selection:?}");
            // That match is still the current one, but no longer selected.
            let fx = update(&mut s, Message::FindNext { selection });
            assert_eq!(reveal(&fx), Some((next, next + 3)), "{selection:?}");
            update(&mut s, Message::ReplaceNext { selection });
            assert_eq!(s.active_doc().content(), replaced, "{selection:?}");
        }

        // The current match right behind the caret is not selected, so it is the next one.
        let mut s = State::default();
        update(&mut s, Message::Edited("foo foo foo".into()));
        find_for(&mut s, "foo");
        let fx = update(&mut s, Message::FindNext { selection: (0, 0) });
        assert_eq!(reveal(&fx), Some((0, 3)));
    }

    #[test]
    fn replace_goes_on_at_the_top() {
        let mut s = State::default();
        update(&mut s, Message::Edited("foo bar".into()));
        update(&mut s, Message::FindOpenedWith("foo".into()));
        update(&mut s, Message::ReplaceTextChanged("X".into()));
        update(&mut s, Message::ReplaceNext { selection: (7, 7) });
        assert_eq!(s.active_doc().content(), "X bar");
    }

    #[test]
    fn a_search_never_takes_a_part_of_a_match() {
        // Regression (#231): with the caret inside a match, `Next` selected the rest of
        // it, and `Replace` changed only that.
        for (text, query, selection, next, ordinal, replaced) in [
            (
                "id 12345 and 678",
                r"\d+",
                (5, 5),
                (13, 16),
                2,
                "id X and 678",
            ),
            (
                "id 12345 and 678",
                r"\d+",
                (5, 7),
                (13, 16),
                2,
                "id 12345 and X",
            ),
            ("aaaaa", "aa", (1, 1), (2, 4), 2, "Xaaa"),
        ] {
            let mut s = State::default();
            update(&mut s, Message::Edited(text.into()));
            update(&mut s, Message::FindOpened);
            update(&mut s, Message::FindOptionToggled(FindOption::Regex));
            update(&mut s, Message::FindQueryChanged(query.into()));
            update(&mut s, Message::ReplaceTextChanged("X".into()));
            let fx = update(&mut s, Message::FindNext { selection });
            assert_eq!(reveal(&fx), Some(next), "{text:?} {selection:?}");
            assert_eq!(s.find.ordinal, ordinal, "{text:?} {selection:?}");
            update(&mut s, Message::ReplaceNext { selection });
            assert_eq!(s.active_doc().content(), replaced, "{selection:?}");
        }
    }

    #[test]
    fn replace_takes_the_empty_match_that_is_shown() {
        // Regression (#231): it took the match that ends there instead. The `b` that comes
        // in makes a match `bc`, and the end of the text behind it is shown.
        let mut s = regex_replace("xc", "x|bc|$", "b");
        replace_next(&mut s);
        assert_eq!(s.find.current, Some(Match { start: 2, end: 2 }));
        update(&mut s, Message::ReplaceTextChanged("X".into()));
        replace_next(&mut s);
        assert_eq!(s.active_doc().content(), "bcX");
    }

    /// A tab with `text` and the find bar open on the regex `query`, with the first
    /// match selected.
    fn regex_replace(text: &str, query: &str, replacement: &str) -> State {
        let mut s = State::default();
        update(&mut s, Message::Edited(text.into()));
        update(&mut s, Message::FindOpened);
        update(&mut s, Message::FindOptionToggled(FindOption::Regex));
        update(&mut s, Message::FindQueryChanged(query.into()));
        update(&mut s, Message::ReplaceTextChanged(replacement.into()));
        s
    }

    #[test]
    fn replace_gets_past_an_empty_match() {
        // Regression (#497): the empty match right behind the new text was the next one.
        // Each list is the text after one press more; the last one is back at the top.
        for (text, query, replacement, presses) in [
            (
                "a\nb\nc",
                "$",
                ";",
                &["a;\nb\nc", "a;\nb;\nc", "a;\nb;\nc;", "a;;\nb;\nc;"][..],
            ),
            (
                "a\n\nb",
                "$",
                ";",
                &["a;\n\nb", "a;\n;\nb", "a;\n;\nb;"][..],
            ),
            (
                "a\r\nb\rc",
                "$",
                ";",
                &["a;\r\nb\rc", "a;\r\nb;\rc", "a;\r\nb;\rc;"][..],
            ),
            ("a\nb", "$", "\n", &["a\n\nb", "a\n\nb\n"][..]),
            ("a\nb", "^", "\n", &["\na\nb", "\na\n\nb"][..]),
            ("ab", "x*", "-", &["-ab", "-a-b", "-a-b-", "--a-b-"][..]),
            // A letter of more than one byte is passed over as a whole.
            ("éb", "x*", "-", &["-éb", "-é-b", "-é-b-"][..]),
        ] {
            let mut s = regex_replace(text, query, replacement);
            for want in presses {
                replace_next(&mut s);
                assert_eq!(s.active_doc().content(), *want, "{text:?} {query}");
            }
        }
    }

    #[test]
    fn replace_goes_on_at_the_top_from_an_empty_match_at_the_end() {
        // With an empty replacement the end of the text stays where the match was.
        let mut s = regex_replace("a\nb", "$", "");
        for want in [3, 1, 3] {
            replace_next(&mut s);
            assert_eq!(
                s.find.current,
                Some(Match {
                    start: want,
                    end: want
                })
            );
            assert_eq!(s.active_doc().content(), "a\nb");
        }

        // The end of the only line is the only match, so it is also the next one.
        let mut s = regex_replace("a", "$", ";");
        let fx = replace_next(&mut s);
        assert_eq!(reveal(&fx), Some((2, 2)));
        assert_eq!((s.find.ordinal, s.find.count), (1, 1));
        replace_next(&mut s);
        assert_eq!(s.active_doc().content(), "a;;");
    }

    #[test]
    fn replace_finds_a_match_that_is_not_empty_behind_an_empty_one() {
        let mut s = regex_replace("a", "^|a", ";");
        replace_next(&mut s);
        assert_eq!(s.find.current, Some(Match { start: 1, end: 2 }));
        replace_next(&mut s);
        assert_eq!(s.active_doc().content(), ";;");
    }

    #[test]
    fn replace_goes_on_right_behind_the_new_text() {
        // Regression (#514): with an empty replacement the search went on a letter too late.
        let mut s = regex_replace("a  b\nsee  here", " ", "");
        let fx = replace_next(&mut s);
        assert_eq!(s.active_doc().content(), "a b\nsee  here");
        assert_eq!(reveal(&fx), Some((1, 2)));
        assert_eq!((s.find.ordinal, s.find.count), (1, 3));
    }

    #[test]
    fn replace_passes_over_an_empty_match_behind_any_match() {
        // Regression (#514): behind a match that was not empty it was taken.
        let mut s = regex_replace("xb", "x*", "X");
        replace_next(&mut s);
        assert_eq!(s.find.current, Some(Match { start: 2, end: 2 }));
        assert_eq!((s.find.ordinal, s.find.count), (2, 2));
        replace_next(&mut s);
        assert_eq!(s.active_doc().content(), "XbX");
    }

    #[test]
    fn replace_gets_past_an_empty_match_after_undo() {
        let mut s = regex_replace("a\nb", "$", ";");
        replace_next(&mut s);
        update(&mut s, Message::Undo);
        // The caret is where the change was taken back.
        update(&mut s, Message::ReplaceNext { selection: (1, 1) });
        assert_eq!(s.active_doc().content(), "a;\nb");
        replace_next(&mut s);
        assert_eq!(s.active_doc().content(), "a;\nb;");
    }

    #[test]
    fn replace_after_undo_takes_the_match_that_came_back() {
        // Regression (#520): between equal letters Undo put the caret behind the second
        // of them, and `Replace` took that one.
        for (text, query, replacement, at) in [
            ("a  b\nsee  here", " ", "", (1, 2)),
            // A comparison of the texts would find an `a` put in at the start.
            ("bbb", "b", "ab", (1, 2)),
        ] {
            let mut s = regex_replace(text, query, replacement);
            let first = update(&mut s, Message::ReplaceNext { selection: at });
            let (once, next) = (s.active_doc().content().to_string(), s.find.current);
            assert_eq!(reveal(&first), next.map(|m| (m.start, m.end)));
            let fx = update(&mut s, Message::Undo);
            assert_eq!(reveal(&fx), Some((at.1, at.1)), "{text:?}");
            update(
                &mut s,
                Message::ReplaceNext {
                    selection: (at.1, at.1),
                },
            );
            assert_eq!((s.active_doc().content(), s.find.current), (&*once, next));
        }
    }

    proptest! {
        /// Undo of the first `Replace`, and `Replace` again, is as if it was not undone
        /// (#520).
        #[test]
        fn replace_undo_replace_is_replace(
            text in "[abé \n\r]{0,12}",
            query in prop::sample::select(vec![
                "a", "b", " ", "é", "a+", "aa", "a*", "$", "\n", "(?s).+",
            ]),
            replacement in r"[abé \n\r]{0,3}|\$\{0\}[ab]?|[ab]\$0",
            nth in 0usize..12,
        ) {
            let mut s = regex_replace(&text, query, &replacement);
            let matcher = Matcher::new(query, s.find.options).expect("compiles");
            let matches: Vec<_> = matcher.matches(&text).collect();
            if let Some(m) = matches.get(nth % matches.len().max(1)) {
                s.find.current = Some(*m);
                update(&mut s, Message::ReplaceNext { selection: (m.start, m.end) });
                let once = (s.active_doc().content().to_string(), s.find.current);
                if once.0 != text {
                    let fx = update(&mut s, Message::Undo);
                    let (caret, _) = reveal(&fx).expect("Undo says where the caret goes");
                    prop_assert_eq!(caret, m.end);
                    update(&mut s, Message::ReplaceNext { selection: (caret, caret) });
                    prop_assert_eq!((s.active_doc().content(), s.find.current), (&*once.0, once.1));
                }
            }
        }
    }

    proptest! {
        /// Pressing `Replace` once for each match gives what `Replace All` gives (#497,
        /// #514), for searches that the new text neither makes nor breaks.
        #[test]
        fn replace_on_each_match_is_replace_all(
            text in "[abé \n\r]{0,12}",
            query in prop::sample::select(vec![
                "^", "$", "^$", r"\b", "a*", "a?", "a|$", "a|^", "a*$", "a", "ab|a",
            ]),
            replacement in "[x; \n\r]{0,3}",
        ) {
            let mut all = regex_replace(&text, query, &replacement);
            let presses = all.find.count;
            update(&mut all, Message::ReplaceAll { selection: (0, 0) });
            let mut one = regex_replace(&text, query, &replacement);
            for _ in 0..presses {
                replace_next(&mut one);
            }
            prop_assert_eq!(one.active_doc().content(), all.active_doc().content());
        }
    }

    #[test]
    fn zero_width_matches_navigate_and_wrap() {
        let mut s = State::default();
        update(&mut s, Message::Edited("aa".into()));
        update(&mut s, Message::FindOpened);
        update(&mut s, Message::FindOptionToggled(FindOption::Regex));
        update(&mut s, Message::FindQueryChanged("a*".into()));
        assert_eq!(s.find.current, Some(Match { start: 0, end: 2 }));
        // `aa` is the only match: an empty one right behind a match does not count.
        find_next(&mut s);
        assert_eq!(s.find.current, Some(Match { start: 0, end: 2 }));
        assert_eq!((s.find.ordinal, s.find.count), (1, 1));
        update(&mut s, Message::Edited("aab".into()));
        for want in [0, 3, 0] {
            find_next(&mut s);
            assert_eq!(s.find.current.expect("a match").start, want);
        }

        // An empty match that is not the last one is passed too (#231).
        update(&mut s, Message::Edited("a\nb\nc".into()));
        update(&mut s, Message::FindQueryChanged("^".into()));
        let starts = [(); 3].map(|()| {
            find_next(&mut s);
            s.find.current.expect("a match").start
        });
        assert_eq!(starts, [2, 4, 0]);
    }

    #[test]
    fn no_match_clears_current_and_navigation_is_empty() {
        let mut s = State::default();
        update(&mut s, Message::Edited("hello".into()));
        let fx = find_for(&mut s, "zzz");
        assert_eq!(s.find.count, 0);
        assert_eq!(s.find.current, None);
        assert!(reveal(&fx).is_none());
        assert!(s.find.error.is_none());
        // With a valid pattern that is not in the text, Find Next and Find Previous
        // find nothing and do not panic.
        assert!(reveal(&find_next(&mut s)).is_none());
        assert!(reveal(&find_prev(&mut s)).is_none());
        assert_eq!(s.find.current, None);
    }

    #[test]
    fn find_next_with_a_query_that_cannot_be_searched_for_leaves_no_count() {
        // The query changes while the bar is closed, so nothing has counted again.
        let mut s = State::default();
        update(&mut s, Message::Edited("a a".into()));
        find_for(&mut s, "a");
        update(&mut s, Message::FindClosed);
        update(&mut s, Message::FindQueryChanged(String::new()));
        assert_eq!(find_next(&mut s), []);
        assert_eq!((s.find.count, s.find.ordinal), (0, 0));
    }

    #[test]
    fn a_new_search_while_the_bar_is_closed_drops_the_old_highlight() {
        let mut s = State::default();
        update(&mut s, Message::Edited("a b".into()));
        find_for(&mut s, "a");
        update(&mut s, Message::FindClosed);
        // Find Next highlights a match also while the bar is closed.
        find_next(&mut s);
        assert_eq!(s.find.current, Some(Match { start: 0, end: 1 }));
        assert_eq!(update(&mut s, Message::FindQueryChanged("b".into())), []);
        update(&mut s, Message::FindOpened);
        assert_eq!((s.find.current, s.find.ordinal), (None, 0));
    }

    #[test]
    fn invalid_regex_surfaces_error_without_panicking() {
        let mut s = State::default();
        update(&mut s, Message::Edited("hello".into()));
        update(&mut s, Message::FindOpened);
        update(&mut s, Message::FindOptionToggled(FindOption::Regex));
        let fx = update(&mut s, Message::FindQueryChanged("(unclosed".into()));
        assert!(s.find.error.is_some());
        assert_eq!(s.find.count, 0);
        assert_eq!(s.find.current, None);
        assert!(reveal(&fx).is_none());
        // The other find messages must cope with the bad pattern too.
        assert!(find_next(&mut s).is_empty());
        assert!(replace_next(&mut s).is_empty());
        assert!(update(&mut s, Message::ReplaceAll { selection: (0, 0) }).is_empty());
        assert!(s.find.error.is_some());
        // The error goes away with the bad pattern.
        update(&mut s, Message::FindQueryChanged("(closed|l)".into()));
        assert_eq!(s.find.error, None);
        assert_eq!(s.find.count, 2);
    }

    #[test]
    fn clearing_query_resets_the_readout() {
        let mut s = State::default();
        update(&mut s, Message::Edited("aaa".into()));
        find_for(&mut s, "a");
        assert_eq!(s.find.count, 3);
        let fx = update(&mut s, Message::FindQueryChanged(String::new()));
        assert_eq!(s.find.count, 0);
        assert_eq!(s.find.current, None);
        assert!(reveal(&fx).is_none());
        // An error is part of it.
        update(&mut s, Message::FindOptionToggled(FindOption::Regex));
        update(&mut s, Message::FindQueryChanged("(".into()));
        assert!(s.find.error.is_some());
        update(&mut s, Message::FindQueryChanged(String::new()));
        assert_eq!(s.find.error, None);
    }

    #[test]
    fn case_sensitivity_toggle_changes_match_count() {
        let mut s = State::default();
        update(&mut s, Message::Edited("Foo foo FOO".into()));
        find_for(&mut s, "foo");
        assert_eq!(s.find.count, 3); // case-insensitive by default
        update(
            &mut s,
            Message::FindOptionToggled(FindOption::CaseSensitive),
        );
        assert_eq!(s.find.count, 1); // only the exact "foo"
    }

    #[test]
    fn whole_word_toggle_restricts_matches() {
        let mut s = State::default();
        update(&mut s, Message::Edited("cat category cat".into()));
        find_for(&mut s, "cat");
        assert_eq!(s.find.count, 3); // substring also matches "category"
        update(&mut s, Message::FindOptionToggled(FindOption::WholeWord));
        assert_eq!(s.find.count, 2);
    }

    #[test]
    fn regex_toggle_enables_pattern_matching() {
        let mut s = State::default();
        update(&mut s, Message::Edited("a1 b2 c3".into()));
        update(&mut s, Message::FindOpened);
        update(&mut s, Message::FindQueryChanged(r"\d".into()));
        assert_eq!(s.find.count, 0); // literal "\d" is absent
        update(&mut s, Message::FindOptionToggled(FindOption::Regex));
        assert_eq!(s.find.count, 3); // now matches the digits
    }

    #[test]
    fn replace_next_replaces_advances_and_dirties() {
        let mut s = State::default();
        update(&mut s, Message::Edited("ab ab ab".into()));
        find_for(&mut s, "ab");
        update(&mut s, Message::ReplaceTextChanged("X".into()));
        let fx = replace_next(&mut s);
        assert_eq!(s.active_doc().content(), "X ab ab");
        assert!(s.active_doc().dirty());
        assert_eq!(s.find.count, 2);
        assert_eq!(s.find.current, Some(Match { start: 2, end: 4 }));
        assert_eq!(reveal(&fx), Some((2, 4)));
        // It goes on behind the replacement, also when that matches too.
        update(&mut s, Message::ReplaceTextChanged("cab".into()));
        replace_next(&mut s);
        replace_next(&mut s);
        assert_eq!(s.active_doc().content(), "X cab cab");
    }

    #[test]
    fn replacing_the_only_match_reveals_the_replacement() {
        let mut s = State::default();
        // The file is freshly loaded and clean, so the replacement makes it
        // unsaved, and a `SetTitle` comes along with the reveal.
        load(&mut s, "/t/only.txt", "ab");
        assert!(!s.active_doc().dirty());
        find_for(&mut s, "ab");
        update(&mut s, Message::ReplaceTextChanged("XYZ".into()));
        let fx = replace_next(&mut s);
        assert_eq!(s.active_doc().content(), "XYZ");
        assert!(s.active_doc().dirty(), "replacing dirties a clean doc");
        assert!(fx.contains(&Effect::SetTitle {
            title: "only.txt".into(),
            dirty: true,
        }));
        assert_eq!(s.find.current, None); // nothing left to find
        assert_eq!(reveal(&fx), Some((0, 3))); // falls back to the replacement
    }

    #[test]
    fn replace_next_with_no_match_is_a_noop() {
        let mut s = State::default();
        update(&mut s, Message::Edited("hello".into()));
        let id = s.active_doc().id;
        saved(&mut s, id, "/t/x.txt");
        find_for(&mut s, "zzz");
        let fx = replace_next(&mut s);
        assert_eq!(s.active_doc().content(), "hello");
        assert!(!s.active_doc().dirty(), "a no-match replace must not dirty");
        assert!(fx.is_empty());
    }

    #[test]
    fn identity_replacement_reveals_but_does_not_dirty() {
        let mut s = State::default();
        update(&mut s, Message::Edited("a".into()));
        let id = s.active_doc().id;
        saved(&mut s, id, "/t/x.txt");
        assert!(!s.active_doc().dirty());
        find_for(&mut s, "a");
        update(&mut s, Message::ReplaceTextChanged("a".into())); // same text
        let fx = replace_next(&mut s);
        assert_eq!(s.active_doc().content(), "a");
        assert!(
            !s.active_doc().dirty(),
            "an identity replace must not dirty"
        );
        assert!(reveal(&fx).is_some());
        assert!(
            !fx.iter().any(|e| matches!(e, Effect::ApplyEdit { .. })),
            "no edit, so no undo step"
        );

        // Replace all does not change the text either, but the match was selected, and
        // afterwards nothing is (#281).
        let fx = update(&mut s, Message::ReplaceAll { selection: (0, 1) });
        assert!(!s.active_doc().dirty());
        assert_eq!(fx, [Effect::RevealRange { start: 1, end: 1 }]);
    }

    #[test]
    fn replace_all_replaces_everything_in_one_undo_step() {
        let mut s = State::default();
        update(&mut s, Message::Edited("ab ab ab".into()));
        find_for(&mut s, "ab");
        update(&mut s, Message::ReplaceTextChanged("Xab".into()));
        update(&mut s, Message::ReplaceAll { selection: (0, 0) });
        assert_eq!(s.active_doc().content(), "Xab Xab Xab");
        assert_eq!(s.find.count, 3);
        assert_eq!(s.find.current, None);
        assert!(s.active_doc().dirty());
        // One undo brings the whole original text back.
        update(&mut s, Message::Undo);
        assert_eq!(s.active_doc().content(), "ab ab ab");
    }

    #[test]
    fn replace_all_reveals_the_selection_where_it_is_afterwards() {
        // Regression (#281, #331): the shell had to work it out from the one edit, which
        // goes from the first match to the last.
        for (selection, want) in [
            ((3, 6), (2, 5)), // "one"
            ((6, 3), (5, 2)),
            ((9, 9), (7, 7)),
            ((0, 2), (1, 1)), // a match, so that nothing is selected afterwards
        ] {
            let mut s = State::default();
            update(&mut s, Message::Edited("ab one ab".into()));
            find_for(&mut s, "ab");
            update(&mut s, Message::ReplaceTextChanged("X".into()));
            let fx = update(&mut s, Message::ReplaceAll { selection });
            assert_eq!(s.active_doc().content(), "X one X");
            assert_eq!(reveal(&fx), Some(want), "{selection:?}");
        }
    }

    #[test]
    fn a_replacement_joins_neither_the_typing_around_it_nor_another_replacement() {
        // Regression (#289): each change here only adds text right behind the one
        // before it, as typing does. One Undo then took back all of them.
        for replace in [
            Message::ReplaceNext { selection: (0, 0) },
            Message::ReplaceAll { selection: (0, 0) },
        ] {
            let mut s = State::default();
            update(&mut s, Message::Edited("foo".into()));
            find_for(&mut s, "foo");
            update(&mut s, Message::ReplaceTextChanged("foobar".into()));
            update(&mut s, replace.clone());
            update(&mut s, replace.clone());
            update(&mut s, Message::Edited("foobarbar!".into()));
            update(&mut s, Message::Edited("foobarbar!?".into()));

            for want in ["foobarbar", "foobar", "foo", ""] {
                update(&mut s, Message::Undo);
                assert_eq!(s.active_doc().content(), want, "undoing {replace:?}");
            }
            for want in ["foo", "foobar", "foobarbar", "foobarbar!?"] {
                update(&mut s, Message::Redo);
                assert_eq!(s.active_doc().content(), want, "redoing {replace:?}");
            }
        }
    }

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
    fn a_change_of_the_text_reaches_the_editor_the_title_and_the_search() {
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
        let title = |dirty| Effect::SetTitle {
            title: "a.txt".into(),
            dirty,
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

        // Replace: the text becomes unsaved, and then stays so.
        let fx = [apply(1, "", "aa"), reveal(6, 7), title(true)];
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

        // A text operation, from the saved text and then on the unsaved one.
        update(&mut s, find_next.clone());
        let fx = [apply(0, "a b\na", "A B\nA"), reveal(0, 0), title(true)];
        check(&mut s, uppercase, &fx, (0, None, 0));
        update(&mut s, Message::Undo);

        // Replace all.
        update(&mut s, find_next);
        let fx = [apply(1, " b\n", "aa b\naa"), reveal(0, 0), title(true)];
        check(
            &mut s,
            Message::ReplaceAll { selection: (0, 0) },
            &fx,
            (6, None, 0),
        );

        // Typing. The editor has the text already.
        let typed = Message::Edited("a b\na".into());
        check(&mut s, typed, &[title(false)], (2, None, 0));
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
        // Nothing has been undone, so there is nothing to redo: no new title, no
        // new search, and above all no reveal, which would move the caret.
        assert!(update(&mut s, Message::Redo).is_empty());
        assert_eq!(s.active_doc().content(), "hello");

        // The same holds after the one undone step has been redone.
        update(&mut s, Message::Undo);
        update(&mut s, Message::Redo);
        assert!(update(&mut s, Message::Redo).is_empty());
        assert_eq!(s.active_doc().content(), "hello");
    }

    #[test]
    fn regex_replace_all_expands_capture_groups() {
        let mut s = State::default();
        update(&mut s, Message::Edited("a1 b2".into()));
        update(&mut s, Message::FindOpened);
        update(&mut s, Message::FindOptionToggled(FindOption::Regex));
        update(&mut s, Message::FindQueryChanged(r"(\w)(\d)".into()));
        update(&mut s, Message::ReplaceTextChanged("$2$1".into()));
        update(&mut s, Message::ReplaceAll { selection: (0, 0) });
        assert_eq!(s.active_doc().content(), "1a 2b");
    }

    #[test]
    fn replace_all_with_no_match_is_a_noop() {
        let mut s = State::default();
        update(&mut s, Message::Edited("hello".into()));
        let id = s.active_doc().id;
        saved(&mut s, id, "/t/x.txt");
        find_for(&mut s, "zzz");
        update(&mut s, Message::ReplaceTextChanged("X".into()));
        let fx = update(&mut s, Message::ReplaceAll { selection: (0, 0) });
        assert_eq!(s.active_doc().content(), "hello");
        assert!(
            !s.active_doc().dirty(),
            "a no-match replace-all must not dirty"
        );
        assert!(fx.is_empty());
    }

    #[test]
    fn go_to_line_reveals_a_clamped_caret_without_opening_the_bar() {
        let mut s = State::default();
        update(&mut s, Message::Edited("one\ntwo\nthree".into()));
        assert_eq!(reveal(&update(&mut s, Message::GoToLine(2))), Some((4, 4)));
        assert_eq!(
            reveal(&update(&mut s, Message::GoToLine(999))),
            Some((8, 8))
        );
        assert_eq!(reveal(&update(&mut s, Message::GoToLine(0))), Some((0, 0)));
        assert!(!s.find.open, "go-to does not need the find bar");
    }

    #[test]
    fn editing_refreshes_the_readout_while_the_bar_is_open() {
        let mut s = State::default();
        update(&mut s, Message::Edited("foo".into()));
        find_for(&mut s, "foo");
        assert_eq!(s.find.count, 1);
        update(&mut s, Message::Edited("foo foo foo".into()));
        assert_eq!(s.find.count, 3);
        assert_eq!(s.find.current, None); // the old highlight is gone
    }

    #[test]
    fn undo_and_redo_reset_the_stale_find_highlight() {
        // Undo and redo change the text, so a match that was highlighted before
        // must not stay. It could lie past the end of the new text.
        let mut s = State::default();
        update(&mut s, Message::Edited("abcdef".into()));
        find_for(&mut s, "abc");
        assert_eq!(s.find.current, Some(Match { start: 0, end: 3 }));
        // Undo empties the text, and the highlighted match is gone with it.
        update(&mut s, Message::Undo);
        assert_eq!(s.active_doc().content(), "");
        assert_eq!(s.find.current, None);
        assert_eq!(s.find.count, 0);
        // Redo brings the text back. The matches are counted again, but none is
        // highlighted.
        update(&mut s, Message::Redo);
        assert_eq!(s.active_doc().content(), "abcdef");
        assert_eq!(s.find.current, None);
        assert_eq!(s.find.count, 1);
    }

    #[test]
    fn a_text_operation_resets_the_stale_find_highlight() {
        // A text operation changes the text as undo and redo do, so it must remove the
        // highlight and count again in the same way (#165).
        use crate::textops::TextOp;
        let op = |op| Message::TextOperation {
            op,
            selection: (0, 0),
        };
        let mut s = State::default();
        update(&mut s, Message::Edited("Ⱥ{\nȺ{\n".into()));
        find_for(&mut s, "{");
        assert_eq!(s.find.current, Some(Match { start: 2, end: 3 }));
        assert_eq!((s.find.count, s.find.ordinal), (2, 1));
        // The lower case "ⱥ" has three bytes, "Ⱥ" has two. A highlight left at 2..3
        // would now start inside that character.
        update(&mut s, op(TextOp::Lowercase));
        assert_eq!(s.active_doc().content(), "ⱥ{\nⱥ{\n");
        assert_eq!(s.find.current, None);
        assert_eq!((s.find.count, s.find.ordinal), (2, 0));
        // Without the duplicate line there is one match less, and the count must
        // say so.
        update(&mut s, op(TextOp::RemoveDuplicateLines));
        assert_eq!(s.active_doc().content(), "ⱥ{\n");
        assert_eq!(s.find.count, 1);
    }

    #[test]
    fn find_messages_are_inert_while_the_bar_is_closed() {
        let mut s = State::default();
        update(&mut s, Message::Edited("aaa".into()));
        // The shell never sends these while the bar is closed. If it did, the core
        // must not search or reveal anything.
        let fx = update(&mut s, Message::FindQueryChanged("a".into()));
        assert_eq!(s.find.count, 0);
        assert_eq!(s.find.current, None);
        assert!(fx.is_empty());
        assert!(!s.find.open);
    }

    #[test]
    fn changing_replacement_text_alone_has_no_effect() {
        let mut s = State::default();
        update(&mut s, Message::Edited("a b a".into()));
        update(&mut s, Message::FindOpened);
        update(&mut s, Message::FindQueryChanged("a".into()));
        let fx = update(&mut s, Message::ReplaceTextChanged("x".into()));
        assert_eq!(s.find.replacement, "x");
        assert!(fx.is_empty());
    }

    #[test]
    fn closing_the_bar_drops_the_highlight() {
        let mut s = State::default();
        update(&mut s, Message::Edited("aaa".into()));
        find_for(&mut s, "a");
        assert!(s.find.current.is_some());
        let fx = update(&mut s, Message::FindClosed);
        assert!(!s.find.open);
        assert!(s.find.current.is_none());
        assert!(fx.is_empty());
    }

    #[test]
    fn switching_tabs_repoints_find_at_the_new_document() {
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "match match"); // reuses the blank tab → doc 0
        update(&mut s, Message::NewTab); // doc 1, empty, now active
        update(&mut s, Message::Edited("a match here".into()));
        update(&mut s, Message::FindOpened);
        update(&mut s, Message::FindQueryChanged("match".into()));
        assert_eq!(s.find.count, 1); // in the active doc 1
        assert!(s.find.current.is_some());
        update(&mut s, Message::TabSelected(0)); // back to doc 0
        assert_eq!(s.find.count, 2);
        assert!(s.find.current.is_none(), "highlight resets on tab switch");
        // No match is highlighted after the switch (`current` is `None`), so Find
        // Next starts at the caret, which is at the top of doc 0.
        find_next(&mut s);
        assert_eq!(s.find.current, Some(Match { start: 0, end: 5 }));
    }

    #[test]
    fn a_new_document_repoints_find_at_its_text() {
        let mut s = State::default();
        update(&mut s, Message::Edited("a match".into()));
        find_for(&mut s, "match");
        assert_eq!(s.find.count, 1);
        load(&mut s, "/t/a.txt", "match match");
        assert_eq!((s.find.current, s.find.count), (None, 2), "a file");
        find_next(&mut s);
        update(&mut s, Message::LicencesOpened("match\n".repeat(3)));
        assert_eq!((s.find.current, s.find.count), (None, 3), "the licences");
    }

    #[test]
    fn opening_the_bar_does_not_move_the_caret_on_a_residual_query() {
        // Opening the bar again with the query of the last search counts its
        // matches, but must not select the first one. The caret stays where it is
        // until Enter or Find Next (#97 item 2).
        let mut s = State::default();
        update(&mut s, Message::Edited("foo bar foo".into()));
        find_for(&mut s, "foo");
        assert_eq!(s.find.current, Some(Match { start: 0, end: 3 }));
        update(&mut s, Message::FindClosed);
        assert_eq!(s.find.query, "foo", "the query survives a close");
        assert!(s.find.current.is_none());
        // Open it again: the count is back, but nothing is revealed or selected.
        let fx = update(&mut s, Message::FindOpened);
        assert_eq!(s.find.count, 2);
        assert!(s.find.current.is_none(), "opening must not select a match");
        assert!(reveal(&fx).is_none(), "opening must not move the caret");
        // Nor a match that Find Next highlighted while the bar was closed.
        update(&mut s, Message::FindClosed);
        update(&mut s, Message::FindNext { selection: (0, 0) });
        assert_eq!(update(&mut s, Message::FindOpened), []);
    }

    #[test]
    fn seeding_the_query_from_a_selection_counts_without_revealing() {
        // The text selected on one line becomes the query (#97 item 1). Its matches
        // are counted, but the caret stays where it is, as when the bar is opened
        // without one (item 2). The search starts with Enter or Find Next.
        let mut s = State::default();
        update(&mut s, Message::Edited("foo bar foo".into()));
        let fx = update(&mut s, Message::FindOpenedWith("foo".into()));
        assert!(s.find.open);
        assert_eq!(s.find.query, "foo");
        assert_eq!(s.find.count, 2);
        assert!(s.find.current.is_none(), "seeding must not select a match");
        assert!(reveal(&fx).is_none(), "seeding must not move the caret");
        // Find Next then goes on from the selected text.
        update(&mut s, Message::FindNext { selection: (0, 3) });
        assert_eq!(s.find.current, Some(Match { start: 8, end: 11 }));
        // Other text can become the query while the bar is open (#231).
        update(&mut s, Message::FindOpenedWith("bar".into()));
        assert_eq!((s.find.count, s.find.current), (1, None));
    }

    // ---- Editor zoom / font size (#35) ----

    #[test]
    fn fresh_state_opens_at_the_default_font_size() {
        let s = State::default();
        assert_eq!(s.preferences().font_size, State::DEFAULT_FONT_SIZE);
    }

    #[test]
    fn zoom_in_and_out_step_by_a_point_and_persist() {
        let mut s = State::default();
        let base = s.preferences().font_size;
        let fx = update(&mut s, Message::ZoomIn);
        assert_eq!(s.preferences().font_size, base + 1);
        // The font size is a saved setting (#38). Each change asks the shell to
        // save the settings as they are now.
        assert_eq!(fx, vec![Effect::SavePreferences(s.preferences().clone())]);
        update(&mut s, Message::ZoomOut);
        update(&mut s, Message::ZoomOut);
        assert_eq!(s.preferences().font_size, base - 1);
    }

    #[test]
    fn zoom_reset_returns_to_the_default_from_either_side() {
        let mut s = State::default();
        for _ in 0..10 {
            update(&mut s, Message::ZoomIn);
        }
        assert!(s.preferences().font_size > State::DEFAULT_FONT_SIZE);
        update(&mut s, Message::ZoomReset);
        assert_eq!(s.preferences().font_size, State::DEFAULT_FONT_SIZE);
        for _ in 0..10 {
            update(&mut s, Message::ZoomOut);
        }
        assert!(s.preferences().font_size < State::DEFAULT_FONT_SIZE);
        update(&mut s, Message::ZoomReset);
        assert_eq!(s.preferences().font_size, State::DEFAULT_FONT_SIZE);
    }

    #[test]
    fn zoom_out_clamps_at_the_minimum_never_zero_or_negative() {
        let mut s = State::default();
        // Far more steps than the range has: the size must stop at MIN.
        for _ in 0..1000 {
            update(&mut s, Message::ZoomOut);
        }
        assert_eq!(s.preferences().font_size, State::MIN_FONT_SIZE);
        assert!(s.preferences().font_size > 0);
    }

    #[test]
    fn zoom_in_clamps_at_the_maximum_and_cannot_overflow() {
        let mut s = State::default();
        // More steps than a u16 can count: the size must stop at MAX and never
        // overflow.
        for _ in 0..100_000 {
            update(&mut s, Message::ZoomIn);
        }
        assert_eq!(s.preferences().font_size, State::MAX_FONT_SIZE);
    }

    // ---- Word wrap (#34) ----

    #[test]
    fn word_wrap_is_off_by_default() {
        let s = State::default();
        assert!(!s.preferences().word_wrap, "wrap starts off by default");
    }

    #[test]
    fn toggle_word_wrap_flips_and_persists() {
        let mut s = State::default();
        let fx = update(&mut s, Message::ToggleWordWrap);
        assert!(s.preferences().word_wrap);
        // Word wrap is a saved setting (#38), so the toggle asks the shell to save
        // it.
        assert_eq!(fx, vec![Effect::SavePreferences(s.preferences().clone())]);
        update(&mut s, Message::ToggleWordWrap);
        assert!(!s.preferences().word_wrap, "a second toggle returns to off");
    }

    #[test]
    fn word_wrap_survives_edits_and_tab_changes() {
        // There is one word wrap setting for the whole app. Only the toggle changes
        // it, not editing and not switching tabs.
        let mut s = State::default();
        update(&mut s, Message::ToggleWordWrap);
        assert!(s.preferences().word_wrap);
        update(&mut s, Message::Edited("hello\nworld".into()));
        update(&mut s, Message::NewTab);
        update(&mut s, Message::TabSelected(0));
        assert!(
            s.preferences().word_wrap,
            "editing and switching tabs leave wrap untouched"
        );
    }

    // ---- Line numbers (#41) ----

    #[test]
    fn line_numbers_are_on_by_default() {
        let s = State::default();
        assert!(
            s.preferences().show_line_numbers,
            "line numbers start on by default"
        );
    }

    #[test]
    fn toggle_line_numbers_flips_and_persists() {
        let mut s = State::default();
        let fx = update(&mut s, Message::ToggleLineNumbers);
        assert!(!s.preferences().show_line_numbers);
        // Whether line numbers are shown is a saved setting (#38), so the toggle
        // asks the shell to save it.
        assert_eq!(fx, vec![Effect::SavePreferences(s.preferences().clone())]);
        update(&mut s, Message::ToggleLineNumbers);
        assert!(
            s.preferences().show_line_numbers,
            "a second toggle returns to on"
        );
    }

    #[test]
    fn odd_number_of_toggles_lands_on() {
        let mut s = State::default();
        for _ in 0..1001 {
            update(&mut s, Message::ToggleWordWrap);
        }
        assert!(s.preferences().word_wrap, "an odd toggle count ends on");
    }

    // ---- Font family selection (#61) ----

    #[test]
    fn default_fonts_are_the_bundled_defaults() {
        let s = State::default();
        assert_eq!(s.preferences().editor_font, State::DEFAULT_EDITOR_FONT);
        assert_eq!(s.preferences().ui_font, State::DEFAULT_UI_FONT);
    }

    #[test]
    fn set_editor_and_ui_fonts_change_independently_and_persist() {
        let mut s = State::default();
        let fx = update(&mut s, Message::SetEditorFont("Iosevka".into()));
        assert_eq!(s.preferences().editor_font, "Iosevka");
        // Unchanged: the two pickers are independent.
        assert_eq!(s.preferences().ui_font, State::DEFAULT_UI_FONT);
        // The font is a saved setting (#38).
        assert_eq!(fx, vec![Effect::SavePreferences(s.preferences().clone())]);

        let fx = update(&mut s, Message::SetUiFont("Inter".into()));
        assert_eq!(s.preferences().ui_font, "Inter");
        assert_eq!(
            s.preferences().editor_font,
            "Iosevka",
            "editor font untouched"
        );
        assert_eq!(fx, vec![Effect::SavePreferences(s.preferences().clone())]);
    }

    #[test]
    fn empty_or_whitespace_font_name_falls_back_to_default() {
        // A name that is empty or only spaces, for example from a settings file
        // edited by hand, becomes the default font.
        let mut s = State::default();
        update(&mut s, Message::SetEditorFont("Hack".into()));
        update(&mut s, Message::SetEditorFont(String::new()));
        assert_eq!(s.preferences().editor_font, State::DEFAULT_EDITOR_FONT);

        update(&mut s, Message::SetUiFont("   ".into()));
        assert_eq!(s.preferences().ui_font, State::DEFAULT_UI_FONT);
    }

    #[test]
    fn font_name_is_trimmed() {
        // One space at one end, and white space that is not a space.
        for name in ["  JetBrains Mono  ", "JetBrains Mono ", "\tJetBrains Mono"] {
            let mut s = State::default();
            update(&mut s, Message::SetEditorFont(name.into()));
            assert_eq!(s.preferences().editor_font, "JetBrains Mono", "{name:?}");
        }
    }

    #[test]
    fn unknown_font_name_is_kept_verbatim_for_the_shell_to_resolve() {
        // The core does not know which fonts are installed.
        let mut s = State::default();
        update(&mut s, Message::SetEditorFont("Nonexistent Face".into()));
        assert_eq!(s.preferences().editor_font, "Nonexistent Face");
    }

    // ---- Saved settings (#38) ----

    #[test]
    fn apply_preferences_restores_zoom_and_wrap() {
        // As at the start of the app: applying the saved settings to a new state
        // must give the same font size, word wrap, line numbers, fonts and theme.
        let prefs = Preferences {
            version: crate::prefs::CURRENT_VERSION,
            font_size: 25,
            word_wrap: true,
            show_line_numbers: false,
            editor_font: "Fira Code".to_string(),
            ui_font: "Noto Sans".to_string(),
            theme: ThemeMode::Dark,
        };
        let mut s = State::default();
        s.apply_preferences(&prefs);
        assert_eq!(s.preferences().font_size, 25);
        assert!(s.preferences().word_wrap);
        assert!(
            !s.preferences().show_line_numbers,
            "the off gutter must be restored too"
        );
        assert_eq!(
            s.preferences().editor_font,
            "Fira Code",
            "editor font restored"
        );
        assert_eq!(s.preferences().ui_font, "Noto Sans", "UI font restored");
        assert_eq!(s.preferences().theme, ThemeMode::Dark, "theme restored");
        assert_eq!(*s.preferences(), prefs);
    }

    #[test]
    fn apply_preferences_clamps_out_of_range_font_size() {
        // A settings file edited by hand can hold any size. It must end up in the
        // range that zooming keeps to.
        let mut s = State::default();
        s.apply_preferences(&Preferences {
            version: 1,
            font_size: u16::MAX,
            ..Preferences::default()
        });
        assert_eq!(s.preferences().font_size, State::MAX_FONT_SIZE);

        s.apply_preferences(&Preferences {
            version: 1,
            font_size: 0,
            ..Preferences::default()
        });
        assert_eq!(s.preferences().font_size, State::MIN_FONT_SIZE);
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
        assert_eq!(
            effects,
            [Effect::SetTitle {
                title: "THIRD-PARTY-LICENSES.txt".into(),
                dirty: false
            }]
        );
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

    #[test]
    fn about_panel_opens_and_closes_without_side_effects() {
        let mut s = State::default();
        assert!(!s.about_open(), "starts hidden");
        assert!(update(&mut s, Message::AboutOpened).is_empty());
        assert!(s.about_open());
        assert!(update(&mut s, Message::AboutClosed).is_empty());
        assert!(!s.about_open());
    }

    #[test]
    fn about_panel_does_not_disturb_the_buffer() {
        // The About panel only lies on top of the app. Opening and closing it must
        // not change the text, its unsaved state or the active tab.
        let mut s = State::default();
        update(&mut s, Message::Edited("keep me".into()));
        update(&mut s, Message::AboutOpened);
        update(&mut s, Message::AboutClosed);
        assert_eq!(s.active_doc().content(), "keep me");
        assert!(s.active_doc().dirty());
        assert_eq!(s.docs.len(), 1);
    }

    #[test]
    fn open_url_emits_an_effect_only_for_a_safe_https_link() {
        let mut s = State::default();
        let safe = "https://github.com/PierreFouquet/notepad-extra".to_string();
        assert_eq!(
            update(&mut s, Message::OpenUrl(safe.clone())),
            vec![Effect::OpenUrl(safe)]
        );
    }

    #[test]
    fn open_url_drops_unsafe_links_in_the_core() {
        // An unsafe link must not become an effect, so it never reaches the system
        // (ADR-0009).
        let mut s = State::default();
        for bad in [
            "http://example.com",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "https://exa mple.com",
            "",
        ] {
            assert!(
                update(&mut s, Message::OpenUrl(bad.to_string())).is_empty(),
                "unsafe URL {bad:?} must not produce an effect"
            );
        }
    }

    // ---- Files changed by another program (#51) ----

    #[test]
    fn file_loaded_captures_the_disk_baseline() {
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
            "marking is pure state — the bar is derived in view"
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
            "the baseline mtime is refreshed so we don't re-hash next time"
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
            [
                ask_to_overwrite(id, "a.txt"),
                Effect::SetTitle {
                    title: "a.txt".into(),
                    dirty: true
                }
            ]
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
        assert!(
            !s.active_doc().dirty(),
            "a reload is a fresh clean baseline"
        );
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
    fn reload_from_disk_without_a_path_is_a_noop() {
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
        let fx = update(s, Message::KeepMine { id });
        let title = "a.txt".into();
        assert_eq!(fx, [Effect::SetTitle { title, dirty: true }]);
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
            let title = "a.txt".into();
            let title = Effect::SetTitle {
                title,
                dirty: false,
            };
            let mut expected = vec![title];
            if what == "loaded again" {
                expected.insert(0, Effect::TextReplaced { id });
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
    fn stale_save_guard_prompts_before_overwriting_a_changed_file() {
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
            "a stale save warns instead of writing straight over the newer copy"
        );

        // After the user has agreed, the file is written, also when another tab is active.
        let written = [Effect::WriteFile {
            id,
            path: PathBuf::from("/t/a.txt"),
            content: "mine\n".into(),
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

    /// Open `path`, edit it, and let another program change the file, so that a save
    /// would overwrite that program's version. Returns the id of the document.
    fn edited_and_changed_on_disk(state: &mut State, path: &str) -> TabId {
        load_with_meta(state, path, "old", meta(1, 3));
        update(state, Message::Edited(format!("mine in {path}")));
        let id = state.active_doc().id;
        update(state, disk_changed(id, Ok(meta(2, 9))));
        id
    }

    /// The `ConfirmOverwrite` for document `id`, whose file is `name`.
    fn ask_to_overwrite(id: TabId, name: &str) -> Effect {
        Effect::ConfirmOverwrite {
            id,
            path: Path::new("/t").join(name),
        }
    }

    /// The ids of the documents that the effects write, in order.
    fn written(fx: &[Effect]) -> Vec<TabId> {
        fx.iter()
            .filter_map(|e| match e {
                Effect::WriteFile { id, .. } => Some(*id),
                _ => None,
            })
            .collect()
    }

    /// The ids of the documents that the effects ask to overwrite, in order.
    fn asked(fx: &[Effect]) -> Vec<TabId> {
        fx.iter()
            .filter_map(|e| match e {
                Effect::ConfirmOverwrite { id, .. } => Some(*id),
                _ => None,
            })
            .collect()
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
            assert_eq!(fx, [Effect::ShowError(error.into())]);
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
        let tells_the_user =
            |e: &Effect| matches!(e, Effect::ShowError(_) | Effect::ConfirmOverwrite { .. });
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
            |s, id| read_again(s, id, false),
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
        read_again(&mut s, id, true);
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
            assert_eq!(fx, [Effect::ShowError(error.into())]);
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

    /// Two tabs with the file `/t/a.txt`, and `mine` and `yours` in them as unsaved text.
    /// The second one got the file with "Save As".
    fn two_tabs_with_one_file(state: &mut State) -> [TabId; 2] {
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
            assert_eq!(fx, title_effect(s));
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

    /// Open `path`, a file with a byte that could not be read. Returns the effects.
    fn load_lossy(state: &mut State, path: &str) -> Vec<Effect> {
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
    fn read_again(state: &mut State, id: TabId, lossy: bool) -> Vec<Effect> {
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
    fn saving_over_unreadable_bytes_asks_first_and_only_once() {
        // Regression (#214): the save wrote U+FFFD in their place, even if nothing had
        // been edited.
        let mut s = State::default();
        load_lossy(&mut s, "/t/old.txt");
        let id = s.active_doc().id;
        let title = Effect::SetTitle {
            title: "old.txt".into(),
            dirty: true,
        };
        let question = vec![ask_to_overwrite(id, "old.txt"), title];
        assert_eq!(update(&mut s, Message::SaveRequested), question);
        // Cancelled, so the next save asks again.
        abandon(&mut s, id);
        assert_eq!(update(&mut s, Message::SaveRequested), question);
        let fx = overwrite(&mut s, id, None);
        assert_eq!(written(&fx), [id]);
        // The write failed, so the bytes are still there.
        update(&mut s, write_failed(&fx));
        // The tab has its "•" already now.
        assert_eq!(update(&mut s, Message::SaveRequested), question[..1]);
        overwrite(&mut s, id, None);
        saved(&mut s, id, "/t/old.txt");
        // Now the file holds what the tab holds.
        assert_eq!(written(&update(&mut s, Message::SaveRequested)), [id]);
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
        read_again(&mut s, id, true);
        assert_eq!(asked(&update(&mut s, Message::SaveRequested)), [id]);
        read_again(&mut s, id, false);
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
        assert_eq!(fx, title_effect(&s), "nothing asks again");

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

    // ---- A file is unsaved while the app asks about overwriting it (#575) ----

    /// A tab with the loaded text, whose file another program has changed. Ctrl+S has asked
    /// whether to overwrite it.
    fn asked_about_the_loaded_text(state: &mut State) -> TabId {
        load_with_meta(state, "/t/a.txt", "mine", meta(1, 4));
        let id = state.active_doc().id;
        let meta = Ok(meta(2, 9));
        update(state, disk_changed(id, meta));
        assert!(!state.is_unsaved(id), "nothing to lose yet");
        assert_eq!(asked(&update(state, Message::SaveRequested)), [id]);
        id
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
    fn the_tab_has_a_dot_while_the_app_asks_about_overwriting_its_file() {
        let mut s = State::default();
        load_with_meta(&mut s, "/t/a.txt", "mine", meta(1, 4));
        let (id, meta) = (s.active_doc().id, Ok(meta(2, 9)));
        update(&mut s, disk_changed(id, meta));
        let title = |dirty| Effect::SetTitle {
            title: "a.txt".into(),
            dirty,
        };
        let fx = update(&mut s, Message::SaveRequested);
        assert!(fx.contains(&title(true)), "{fx:?}");
        let fx = abandon(&mut s, id);
        assert_eq!(fx, [title(false)]);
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
    fn a_question_that_a_finished_save_has_taken_away_leaves_no_mark() {
        // "Save As" is on its way when the user picks the own file again, which has
        // unreadable bytes. When the first write is done, the shell drops the question.
        let mut s = State::default();
        load_lossy(&mut s, "/t/a.txt");
        let id = s.active_doc().id;
        let elsewhere = save_as(&mut s, id, "/t/elsewhere.txt");
        assert_eq!(asked(&save_as(&mut s, id, "/t/a.txt")), [id]);
        update(&mut s, write_done(&elsewhere));
        assert!(!s.is_unsaved(id));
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

    /// The tabs of the two tests below: two new ones with a text, of which the first one can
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
                    1 => Message::SavePathChosen { id, path: PathBuf::from("/t/new.txt") },
                    2 => Message::Edited(format!("typed {serial}")),
                    3 => Message::TabSelected(index),
                    4 => Message::SaveRequested,
                    5 => Message::TabCloseSave(id),
                    6 => Message::QuitSaveAll,
                    7 => Message::SaveAbandoned { id, asks_still: false },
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
                if let Message::FileReloaded { id, lossy: true, .. } = &message {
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
                running.extend(fx.into_iter().filter(|e| matches!(e, Effect::WriteFile { .. })));
            }
        }
    }

    // ---- One save of a file at a time (#353) ----

    /// The texts that the effects write, each with the name of its file.
    fn writes(fx: &[Effect]) -> Vec<(&str, &str)> {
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
    fn type_and_save(state: &mut State, text: &str) -> Vec<Effect> {
        update(state, Message::Edited(text.into()));
        update(state, Message::SaveRequested)
    }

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
        assert_eq!(fx, title_effect(&s), "it does not ask about \"two\"");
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
        assert_eq!((fx, s.saves.len()), (title_effect(&s), 3));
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
    fn a_save_that_fails_keeps_the_app_open_even_if_nothing_is_unsaved() {
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "old");
        let id = s.active_doc().id;
        let save = update(&mut s, Message::SaveRequested);
        update(&mut s, Message::QuitRequested);
        assert_eq!(close_tab(&mut s, 0), title_effect(&s));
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
            assert_eq!(saved(&mut s, other, "/t/other.txt"), title_effect(&s));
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
        assert_eq!(saved(&mut s, a, "/t/a.txt"), title_effect(&s));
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
                && !s.docs.iter().any(|d| d.id == id && d.asks_to_overwrite)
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
                        content: text,
                        expected,
                        ..
                    } => {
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
                let waits = doc.asks_to_overwrite && !by_itself;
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
                prop_assert!(waits || !doc.asks_to_overwrite, "a mark stays behind");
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
                content,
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
            let failed = Message::SaveFailed { id, path, content };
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
        // The coverage check runs the test above with one case only (ADR-0105).
        use proptest::strategy::ValueTree;
        let mut runner = proptest::test_runner::TestRunner::deterministic();
        for _ in 0..2000 {
            let steps = steps().new_tree(&mut runner).unwrap().current();
            play(&steps).unwrap_or_else(|e| panic!("{e} after {steps:?}"));
        }
    }

    #[test]
    fn an_in_sync_save_writes_directly_without_a_prompt() {
        // The ordinary case: the file has not changed, so the save asks nothing.
        let mut s = State::default();
        load_with_meta(&mut s, "/t/a.txt", "abc", meta(1, 3));
        update(&mut s, Message::Edited("mine".into()));
        let fx = update(&mut s, Message::SaveRequested);
        assert!(
            matches!(fx.as_slice(), [Effect::WriteFile { .. }]),
            "an in-sync save must not prompt: {fx:?}"
        );
    }

    #[test]
    fn save_as_to_a_new_path_ignores_a_stale_status() {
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
            "Save-As writes to the new path without a stale-save prompt: {fx:?}"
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
    fn disk_changed_for_an_unknown_id_is_a_noop() {
        let mut s = State::default();
        load_with_meta(&mut s, "/t/a.txt", "abc", meta(1, 3));
        assert!(update(&mut s, disk_changed(9999, GONE)).is_empty());
        assert_eq!(s.active_doc().disk_status, DiskStatus::InSync);
    }

    #[test]
    fn a_watch_event_with_no_load_baseline_adopts_the_fingerprint() {
        // A load for which the shell could not get a fingerprint has none
        // (`disk: None`). The first report of the watch then cannot show that the
        // content has changed, so its fingerprint is remembered and the user is not
        // asked.
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "abc");
        let id = s.active_doc().id;
        assert_eq!(s.active_doc().disk_meta(), None);
        update(&mut s, disk_changed(id, Ok(meta(4, 3))));
        assert_eq!(s.active_doc().disk_status, DiskStatus::InSync, "no alarm");
        assert_eq!(s.active_doc().disk_meta(), Some(&meta(4, 3)), "adopted");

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

    #[test]
    fn an_overwrite_confirmed_for_an_untitled_tab_asks_for_a_place() {
        // There is no file to write over, so it is a "Save" of that tab (#558).
        let mut s = State::default();
        update(&mut s, Message::Edited("scratch".into()));
        let id = s.active_doc().id;
        let fx = overwrite(&mut s, id, None);
        assert_eq!(fx, [Effect::PickSavePath { id }]);
    }

    proptest! {
        /// Whatever the watch reports (`DiskChanged`), and however often the user
        /// answers "Keep mine", the text never changes. A change on disk only marks
        /// the tab.
        #[test]
        fn watch_verdicts_never_touch_the_buffer(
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
            let mut s = State::default();
            for m in seq {
                let before: Vec<(TabId, String)> =
                    s.docs.iter().map(|d| (d.id, d.content().to_string())).collect();
                let typed = matches!(m, Message::Edited(_));
                let reloaded = match m {
                    Message::FileReloaded { id, .. } if before.iter().any(|(d, _)| *d == id) => Some(id),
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
                prop_assert_eq!(replaced, Vec::from_iter(reloaded), "the announced new texts");
                if let Some(id) = reloaded {
                    prop_assert_eq!(fx.first(), Some(&Effect::TextReplaced { id }));
                }
                if let Some(first_reveal) = fx.iter().position(|e| matches!(e, Effect::RevealRange { .. })) {
                    let edit_after_reveal = fx[first_reveal..]
                        .iter()
                        .any(|e| matches!(e, Effect::ApplyEdit { .. }));
                    prop_assert!(!edit_after_reveal, "an edit after a reveal");
                }
                for (id, old) in &before {
                    let Some(doc) = s.docs.iter().find(|d| d.id == *id) else { continue };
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
        }

        /// Whatever messages come, the find bar and the title say afterwards what is true
        /// for the active document. So a new command that changes the text cannot forget
        /// them (#165, #263).
        #[test]
        fn the_find_bar_and_the_title_are_right_after_any_message(
            seq in prop::collection::vec(prop_oneof![
                4 => arb_message(),
                1 => r"[a-c \r\n]{0,12}".prop_map(Message::Edited),
                1 => "[a-c]{1,2}".prop_map(Message::FindQueryChanged),
                1 => "[a-c]{0,3}".prop_map(Message::ReplaceTextChanged),
                1 => Just(Message::FindOpened),
            ], 0..80),
        ) {
            let mut s = State::default();
            let mut shown = ("Untitled".to_string(), false);
            for m in seq {
                let what = format!("{m:?}");
                for effect in update(&mut s, m) {
                    if let Effect::SetTitle { title, dirty } = effect {
                        shown = (title, dirty);
                    }
                }
                let (doc, find) = (s.active_doc(), &s.find);
                let title = (doc.title().into_owned(), doc.dirty());
                prop_assert_eq!(&shown, &title, "after {}", what);
                if !find.open {
                    continue;
                }
                let matcher = Matcher::new(&find.query, find.options);
                if let Some(hit) = find.current {
                    let found = matcher.as_ref().map(|m| m.find_from(doc.content(), hit.start));
                    prop_assert_eq!(found, Ok(Some(hit)), "after {}", what);
                }
                let all: Vec<_> =
                    matcher.map_or(vec![], |m| m.matches(doc.content()).collect());
                let number = |hit| all.iter().position(|m| *m == hit).map_or(0, |i| i + 1);
                let ordinal = find.current.map_or(0, number);
                prop_assert_eq!((find.count, find.ordinal), (all.len(), ordinal), "after {}", what);
            }
        }

        /// Whatever messages come, there is always a document, `active` is always
        /// inside the list, and nothing panics. Opening a file never gives it a second
        /// tab, and its tab is then the active one (#209).
        #[test]
        fn active_index_and_nonempty_invariants_hold(seq in prop::collection::vec(arb_message(), 0..80)) {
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
        fn buffer_stays_consistent_under_random_edits(edits in prop::collection::vec(any::<String>(), 0..40)) {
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

        /// However zooming in, out and reset are mixed, the font size stays in its
        /// range, and a reset always gives the default. The saved settings (#38)
        /// rely on both.
        #[test]
        fn zoom_stays_in_range_and_reset_is_exact(ops in prop::collection::vec(0u8..3, 0..300)) {
            let mut s = State::default();
            for op in ops {
                let msg = match op {
                    0 => Message::ZoomIn,
                    1 => Message::ZoomOut,
                    _ => Message::ZoomReset,
                };
                let is_reset = matches!(msg, Message::ZoomReset);
                update(&mut s, msg);
                prop_assert!(s.preferences().font_size >= State::MIN_FONT_SIZE);
                prop_assert!(s.preferences().font_size <= State::MAX_FONT_SIZE);
                if is_reset {
                    prop_assert_eq!(s.preferences().font_size, State::DEFAULT_FONT_SIZE);
                }
            }
        }

        /// Only `ToggleWordWrap` changes word wrap (#34). After any messages, it is
        /// on if there was an odd number of them.
        #[test]
        fn word_wrap_tracks_toggle_parity(seq in prop::collection::vec(arb_message(), 0..80)) {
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

    // ---- Text operations (#54) ----

    /// Run `op` on the whole active document, without a selection.
    fn text_op(state: &mut State, op: crate::textops::TextOp) -> Vec<Effect> {
        update(
            state,
            Message::TextOperation {
                op,
                selection: (0, 0),
            },
        )
    }

    const SORT_ASC: crate::textops::TextOp = crate::textops::TextOp::SortLines {
        descending: false,
        case_insensitive: false,
    };

    #[test]
    fn text_operation_rewrites_the_whole_document_and_marks_it_dirty() {
        let mut s = State::default();
        update(&mut s, Message::Edited("banana\napple\ncherry".into()));
        let id = s.active_doc().id;
        saved(&mut s, id, "/t/a.txt");
        assert!(!s.active_doc().dirty());

        let fx = text_op(&mut s, SORT_ASC);
        assert_eq!(s.active_doc().content(), "apple\nbanana\ncherry");
        assert!(s.active_doc().dirty());
        // The window title gets its dirty marker too.
        assert!(
            fx.contains(&Effect::SetTitle {
                title: "a.txt".into(),
                dirty: true,
            }),
            "{fx:?}"
        );
    }

    #[test]
    fn text_operation_is_a_single_undo_step_that_restores_exactly() {
        let mut s = State::default();
        update(&mut s, Message::Edited("banana\napple\ncherry".into()));
        text_op(&mut s, SORT_ASC);
        assert_eq!(s.active_doc().content(), "apple\nbanana\ncherry");
        // One undo brings back the text from before the sort.
        update(&mut s, Message::Undo);
        assert_eq!(s.active_doc().content(), "banana\napple\ncherry");
    }

    #[test]
    fn a_no_op_text_operation_records_nothing() {
        let mut s = State::default();
        update(&mut s, Message::Edited("apple\nbanana".into()));
        let id = s.active_doc().id;
        saved(&mut s, id, "/t/a.txt");
        // The lines are already sorted, so nothing changes: no effect, and the tab
        // stays clean.
        let fx = text_op(&mut s, SORT_ASC);
        assert!(fx.is_empty());
        assert!(!s.active_doc().dirty());
        // There is no undo step for it either, so Undo takes back the edit before
        // it, and the text is empty.
        update(&mut s, Message::Undo);
        assert_eq!(s.active_doc().content(), "");
    }

    #[test]
    fn text_operation_on_a_selection_reveals_the_transformed_span() {
        let mut s = State::default();
        update(&mut s, Message::Edited("hello world".into()));
        // Only "world" (bytes 6..11) becomes upper case.
        let fx = update(
            &mut s,
            Message::TextOperation {
                op: crate::textops::TextOp::Uppercase,
                selection: (6, 11),
            },
        );
        assert_eq!(s.active_doc().content(), "hello WORLD");
        // The changed text is selected again.
        assert_eq!(reveal(&fx), Some((6, 11)));
    }

    #[test]
    fn indenting_and_unindenting_keep_the_lines_selected_and_are_one_undo_step_each() {
        // #223. The selection goes from inside the first line to the start of the last.
        use crate::textops::TextOp;
        let mut s = State::default();
        let texts = [
            "one\n\ntwo\nsix",
            "\tone\n\n\ttwo\nsix",
            "\t\tone\n\n\t\ttwo\nsix",
        ];
        update(&mut s, Message::Edited(texts[0].into()));
        let mut selection = (1, 9);
        let unindent = TextOp::Unindent { width: 4 };
        for (op, want, selected) in [
            (TextOp::Indent, texts[1], (0, 11)),
            (TextOp::Indent, texts[2], (0, 13)),
            (unindent, texts[1], (0, 11)),
        ] {
            let fx = update(&mut s, Message::TextOperation { op, selection });
            assert_eq!(s.active_doc().content(), want);
            selection = reveal(&fx).unwrap();
            assert_eq!(selection, selected);
        }
        for want in [texts[2], texts[1], texts[0]] {
            update(&mut s, Message::Undo);
            assert_eq!(s.active_doc().content(), want);
        }
        // Nothing to take away is no step, and the selection stays as it is.
        let selection = (1, 9);
        let op = unindent;
        assert_eq!(update(&mut s, Message::TextOperation { op, selection }), []);
        update(&mut s, Message::Redo);
        assert_eq!(s.active_doc().content(), texts[1]);
    }

    #[test]
    fn unindenting_the_line_of_the_caret_is_one_undo_step() {
        // #223
        let mut s = State::default();
        update(&mut s, Message::Edited("\ta\n\t\tb\n\tc".into()));
        let op = crate::textops::TextOp::Unindent { width: 4 };
        for (at, want, caret) in [(6, "\ta\n\tb\n\tc", 5), (5, "\ta\nb\n\tc", 4)] {
            let selection = (at, at);
            let fx = update(&mut s, Message::TextOperation { op, selection });
            assert_eq!(s.active_doc().content(), want);
            assert_eq!(reveal(&fx), Some((caret, caret)));
        }
        update(&mut s, Message::Undo);
        assert_eq!(s.active_doc().content(), "\ta\n\tb\n\tc");
        update(&mut s, Message::Undo);
        assert_eq!(s.active_doc().content(), "\ta\n\t\tb\n\tc");
    }

    /// Before #289 the second tab joined the first one's step, because it only adds text
    /// right behind it.
    #[test]
    fn indenting_twice_is_two_steps_even_if_only_one_line_gets_a_tab() {
        let mut s = State::default();
        update(&mut s, Message::Edited("\nfoo".into()));
        let op = crate::textops::TextOp::Indent;
        for selection in [(0, 4), (0, 5)] {
            update(&mut s, Message::TextOperation { op, selection });
        }
        assert_eq!(s.active_doc().content(), "\n\t\tfoo");
        update(&mut s, Message::Undo);
        assert_eq!(s.active_doc().content(), "\n\tfoo");
    }

    #[test]
    fn a_text_operation_ends_a_line_at_a_single_cr() {
        // Regression (#235): only `\n` ended a line here, so a file from the classic
        // Mac OS was one line. When lines change places, the endings stay where they
        // are. A line that is removed takes its own ending with it (ADR-0223).
        use crate::textops::TextOp;
        let sort_desc_ci = TextOp::SortLines {
            descending: true,
            case_insensitive: true,
        };
        let mac = "b \ra\r\rb \rC";
        // The last line ends with a `\n`, which is not one more line (ADR-0146).
        let mixed = "b \na\r\r\nb \rC\n";
        let device = "up\n\rok\n\ron\n\rok\n\r";
        for (text, op, want) in [
            (mac, SORT_ASC, "\rC\ra\rb \rb "),
            (mac, sort_desc_ci, "C\rb \rb \ra\r"),
            (mac, TextOp::ReverseLines, "C\rb \r\ra\rb "),
            (mac, TextOp::RemoveDuplicateLines, "b \ra\r\rC"),
            (mac, TextOp::RemoveBlankLines, "b \ra\rb \rC"),
            (mac, TextOp::TrimTrailingWhitespace, "b\ra\r\rb\rC"),
            ("b\ra\r", SORT_ASC, "a\rb\r"),
            (mixed, SORT_ASC, "\nC\ra\r\nb \rb \n"),
            (mixed, sort_desc_ci, "C\nb \rb \r\na\r\n"),
            (mixed, TextOp::ReverseLines, "C\nb \r\r\na\rb \n"),
            (mixed, TextOp::RemoveDuplicateLines, "b \na\r\r\nC\n"),
            (mixed, TextOp::RemoveBlankLines, "b \na\rb \rC\n"),
            (mixed, TextOp::TrimTrailingWhitespace, "b\na\r\r\nb\rC\n"),
            // The last line goes. The one before it keeps its own ending, or has none if
            // the text had none (ADR-0146).
            ("a\r \n", TextOp::RemoveBlankLines, "a\r"),
            ("a\rb\na", TextOp::RemoveDuplicateLines, "a\rb"),
            // Some devices end their lines with `\n\r`. That is one ending.
            (device, SORT_ASC, "ok\n\rok\n\ron\n\rup\n\r"),
            (device, TextOp::RemoveDuplicateLines, "up\n\rok\n\ron\n\r"),
            (device, TextOp::RemoveBlankLines, device),
        ] {
            let mut s = State::default();
            update(&mut s, Message::Edited(text.into()));
            text_op(&mut s, op);
            assert_eq!(s.active_doc().content(), want, "{op:?} on {text:?}");
            if want != text {
                update(&mut s, Message::Undo);
                assert_eq!(s.active_doc().content(), text);
            }
        }
    }

    #[test]
    fn removing_lines_leaves_the_endings_of_the_others_alone() {
        // A log in which a progress display wrote over its own line with `\r`. The first
        // version of #235 took away the last ending for each removed line, so `done`
        // stood behind a `\r`: `grep` did not find it, and a terminal wrote over it.
        use crate::textops::TextOp;
        let log = "Reading\n\n\nGet:1\n10%\r40%\r100%\ndone\n\nSetting up\nerror\n";
        for (op, want) in [
            (
                TextOp::RemoveBlankLines,
                "Reading\nGet:1\n10%\r40%\r100%\ndone\nSetting up\nerror\n",
            ),
            (
                TextOp::RemoveDuplicateLines,
                "Reading\n\nGet:1\n10%\r40%\r100%\ndone\nSetting up\nerror\n",
            ),
        ] {
            let mut s = State::default();
            update(&mut s, Message::Edited(log.into()));
            text_op(&mut s, op);
            assert_eq!(s.active_doc().content(), want, "{op:?}");
        }
    }

    #[test]
    fn a_line_removed_from_a_selection_takes_its_ending_with_it() {
        // Regression (#235): the selection stops at the end of a line, as after
        // Shift+End. The ending of that line stayed behind and took the place of the one
        // before it, so the progress was written over `connected`.
        use crate::textops::TextOp;
        for (op, text, want, selected) in [
            (
                TextOp::RemoveDuplicateLines,
                "retry\nconnected\nretry\r 10%\r100%\nsaved\n",
                "retry\nconnected\n 10%\r100%\nsaved\n",
                (0, 15),
            ),
            (
                TextOp::RemoveBlankLines,
                "Reading\nconnected\n   \r 10%\r100%\n",
                "Reading\nconnected\n 10%\r100%\n",
                (0, 17),
            ),
        ] {
            let mut s = State::default();
            update(&mut s, Message::Edited(text.into()));
            let selection = (0, text.find('\r').unwrap());
            let fx = update(&mut s, Message::TextOperation { op, selection });
            assert_eq!(s.active_doc().content(), want, "{op:?}");
            assert_eq!(reveal(&fx), Some(selected), "{op:?}");
        }
    }

    #[test]
    fn a_text_operation_on_a_selection_ends_a_line_at_a_single_cr() {
        // Regression (#235): each of these selections grew to the whole text.
        use crate::textops::TextOp;
        let text = "c\rb\ra\r\nd\r\r \re";
        for (op, selection, want, selected) in [
            // Two whole lines, up to the start of the third.
            (SORT_ASC, (0, 4), "b\rc\ra\r\nd\r\r \re", (0, 4)),
            // From inside the second line to inside the fourth.
            (TextOp::ReverseLines, (3, 8), "c\rd\ra\r\nb\r\r \re", (2, 8)),
            // Only blank lines, so that nothing is left of them.
            (TextOp::RemoveBlankLines, (9, 12), "c\rb\ra\r\nd\re", (9, 9)),
        ] {
            let mut s = State::default();
            update(&mut s, Message::Edited(text.into()));
            let fx = update(&mut s, Message::TextOperation { op, selection });
            assert_eq!(s.active_doc().content(), want, "{op:?} on {selection:?}");
            assert_eq!(reveal(&fx), Some(selected), "{op:?} on {selection:?}");
        }
    }

    #[test]
    fn whole_document_text_operation_does_not_reveal_a_selection() {
        // Regression (#344): nothing is selected, and the caret stays in the second line,
        // behind its first letter. Without a reveal, the shell could only guess that.
        let mut s = State::default();
        update(&mut s, Message::Edited("bananas\napple\ncherry".into()));
        let selection = (9, 9);
        let op = crate::textops::TextOp::ReverseLines;
        let fx = update(&mut s, Message::TextOperation { op, selection });
        assert_eq!(s.active_doc().content(), "cherry\napple\nbananas");
        assert_eq!(reveal(&fx), Some((8, 8)));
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
                    prop_assert_eq!(doc.dirty(), expected, "dirty flag drifted");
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
