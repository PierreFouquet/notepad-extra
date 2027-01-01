//! One open document (#126): its text, and the values the shell reads all the time.
//!
//! [`Document`] owns its text (ADR-0018) and keeps four things next to it, which
//! each edit updates (ADR-0122):
//!
//! * how many characters and words the text has ([`Document::char_count`],
//!   [`Document::word_count`]), and how many `\r`. With a `\r` in the text, the
//!   editor's lines can differ from the ones here ([`Document::has_cr`], ADR-0027).
//! * where each line starts, as byte offsets (the line index). This gives the
//!   number of lines, and turns a line and column into a byte offset and back
//!   without reading the text ([`Document::line_start`], [`Document::offset_at`],
//!   [`Document::line_col_of`]).
//! * which brackets have no partner. [`Document::lone_brackets`] and
//!   [`Document::bracket_pair`] give those to mark, so none in Plain Text (ADR-0289).
//! * whether the text is the same as the saved one ([`Document::dirty`]). A second
//!   text is kept only while the two differ (ADR-0307).
//!
//! The text changes only through the methods of `Document`.

use crate::app::{DiskMeta, DiskStatus, Expected, Look, TabId};
use crate::brackets::{self, BracketMatch};
use crate::encoding::FileEncoding;
use crate::find;
use crate::history::{Edit, History};
use crate::text::{self, EndOfLine};
use std::borrow::Cow;
use std::cell::Cell;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use unicode_segmentation::UnicodeSegmentation;

/// One open document.
///
/// The text is private. Read it with [`Document::content`]. Only methods of
/// `Document` change it, and they update everything that depends on it (ADR-0018).
/// From outside the core, that happens through [`crate::update`].
#[derive(Debug, Clone)]
pub struct Document {
    pub id: TabId,
    /// `None` until the document is first saved.
    pub path: Option<PathBuf>,
    /// The title of a document that the app itself filled, such as the licences of the
    /// libraries. It counts only while there is no `path`.
    pub(crate) name: Option<&'static str>,
    /// The text, with `\n` line endings only (see [`EndOfLine`]). Private: a change
    /// that does not go through a method here leaves the values below wrong
    /// (ADR-0018). The saved text and a save on its way can share it (ADR-0307).
    content: Arc<String>,
    /// The line ending of the file, which a save puts back.
    pub eol: EndOfLine,
    /// The language that [`notepad_syntax::detect`] finds from the path (#32), or
    /// [`notepad_syntax::PLAIN_TEXT`] for a new document or an unknown name. Worked
    /// out again on every load and save. A language chosen by hand comes first.
    pub detected_lang: &'static str,
    /// The language chosen by hand for this tab (#32), or `None` for "auto-detect",
    /// which uses [`Document::detected_lang`]. Loading and saving leave it alone,
    /// so it lasts as long as the tab (ADR-0065).
    pub manual_lang: Option<&'static str>,
    /// The encoding of the next save (#50, #59, #103). It is the one the file has,
    /// until another is picked in the status bar ([`crate::Message::SetEncoding`]).
    /// The text in memory is always UTF-8. The line ending ([`Document::eol`]) is
    /// separate.
    pub encoding: FileEncoding,
    /// The undo and redo steps. Private, because a step that is taken from here must
    /// also be made in the text. [`Document::undo`] and [`Document::redo`] do both.
    history: History,
    /// How the document compares with its file on disk (#51), as far as the file
    /// watch has noticed. `InSync` for a new document. The shell shows its bar
    /// about a changed or missing file from this.
    pub disk_status: DiskStatus,
    /// What the file looked like at the last load or save (#51), or `None` if there
    /// was none. The watch compares the file with this, to tell a change by another
    /// program from our own save.
    pub(crate) disk: Option<DiskMeta>,
    /// How many characters, words and `\r` there are in `content` (#126).
    totals: Totals,
    /// The byte offset where each line of `content` starts. The first entry is
    /// always `0`, and every other one is right after a `\n`. So there are as many
    /// entries as lines, counted as in [`find::line_count`]. Every edit updates
    /// them (#126).
    line_starts: Vec<usize>,
    /// The byte offsets of the brackets in `content` that have no partner, in order. It is
    /// right in every language, also in Plain Text, where nobody asks for it (ADR-0289).
    all_lone_brackets: Vec<usize>,
    /// The caret that [`Document::bracket_pair`] was asked about last, and its answer, until
    /// the text changes (#702, ADR-0316).
    last_pair: Cell<Option<(usize, Option<BracketMatch>)>>,
    /// The text as it was last loaded or saved, kept only while `content` differs
    /// from it, and its encoding. This decides whether the tab shows the "•".
    saved: Baseline,
    /// Whether the file may not hold that text any more: changes are being saved, or a
    /// save has failed, which can leave half a file. Then no text counts as saved (#353).
    pub(crate) outdated: bool,
    /// Set after a save that has left only a part of the text in the document's own file,
    /// until the document is saved or loaded: what went wrong.
    pub(crate) partly: Option<String>,
    /// Goes up with every change of the text or the encoding. A save, or an answer of the
    /// user, keeps the number to say which text it is about (#353).
    pub(crate) revision: u64,
    /// The `revision` of the last load. The text of an older save is not in the tab any more,
    /// and not in its undo history either (#211).
    pub(crate) loaded: u64,
    /// Set while the app waits for an answer: may this text go over this file? After an answer
    /// that opens the file picker, it is set until that is closed.
    pub(crate) asks_to_overwrite: Option<PathBuf>,
}

/// Counts for the whole document: two that the status bar shows (ADR-0122), and the
/// `\r` that the shell asks for on every message (ADR-0027). The number of lines is
/// not here, because it is the length of the list of line starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Totals {
    chars: usize,
    words: usize,
    crs: usize,
}

impl Totals {
    /// Count all of `text`, once for each load.
    fn of(text: &str) -> Totals {
        Totals {
            chars: text.chars().count(),
            words: words(text),
            crs: crs(text),
        }
    }
}

/// What was last loaded or saved, to tell whether the document has unsaved changes.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Baseline {
    /// The text as last loaded or saved, or `None` while `content` is the same
    /// (ADR-0307). So `text.is_some()` means that the document differs from what
    /// was last loaded or saved. The file itself may have changed since.
    ///
    /// The first edit away from the saved text leaves the old text here. If the text was
    /// edited during a save, the end of the save puts the written text here. An edit back to
    /// the saved text removes it again.
    text: Option<Arc<String>>,
    /// The encoding at the last load or save, which the file has. Choosing another
    /// one makes an unchanged document unsaved, so that the next save converts the
    /// file.
    encoding: FileEncoding,
    /// See [`Document::lossy`].
    lossy: bool,
}

impl Document {
    /// A new, empty document without a file.
    pub(crate) fn blank(id: TabId) -> Self {
        Document {
            id,
            path: None,
            name: None,
            content: Arc::default(),
            eol: EndOfLine::default(),
            detected_lang: notepad_syntax::PLAIN_TEXT,
            manual_lang: None,
            encoding: FileEncoding::default(),
            history: History::new(),
            disk_status: DiskStatus::InSync,
            disk: None,
            totals: Totals::default(),
            line_starts: vec![0],
            all_lone_brackets: Vec::new(),
            last_pair: Cell::new(None),
            saved: Baseline {
                text: None,
                encoding: FileEncoding::default(),
                lossy: false,
            },
            outdated: false,
            partly: None,
            revision: 0,
            loaded: 0,
            asks_to_overwrite: None,
        }
    }

    // ---- readers --------------------------------------------------------------

    /// The text, with `\n` line endings only.
    pub fn content(&self) -> &str {
        &self.content
    }

    /// The number of the step that the next undo takes back, and of the one that the next
    /// redo brings back. A step keeps its number, and no other step gets it until a new
    /// text is loaded.
    pub fn next_steps(&self) -> [Option<u64>; 2] {
        self.history.next_steps()
    }

    /// Number of characters in the document (#37). O(1) (#126).
    pub fn char_count(&self) -> usize {
        self.totals.chars
    }

    /// Number of words in the document (#55) by the Unicode rules (UAX #29,
    /// ADR-0022): `don't` is one word, `你好` is two, and spaces and punctuation are
    /// none. O(1) (#126).
    pub fn word_count(&self) -> usize {
        self.totals.words
    }

    /// Whether the text holds a `\r` (#153). The editor also ends a line at a lone
    /// `\r`, and takes `\r\n` and `\n\r` as one line ending each. The line starts
    /// here know only `\n`, and count a `\r` as a column. So the two disagree about
    /// everything behind a `\r`. When this is true, positions have to go through
    /// the editor's own lines and not through [`Document::offset_at`] and
    /// [`Document::line_col_of`] (ADR-0027). O(1).
    pub fn has_cr(&self) -> bool {
        self.totals.crs > 0
    }

    /// Number of lines: one more than there are `\n`, as in [`find::line_count`].
    /// So a `\n` at the end starts one more, empty line. O(1) (#126).
    pub fn line_count(&self) -> usize {
        self.line_starts.len()
    }

    /// The byte offset where `line` starts, counted from 0. A number that is too
    /// large gives the last line. O(1).
    pub fn line_start(&self, line: usize) -> usize {
        self.line_starts[line.min(self.line_starts.len() - 1)]
    }

    /// The byte offset where each line starts. O(1).
    pub fn line_starts(&self) -> &[usize] {
        &self.line_starts
    }

    /// Whether the editor marks brackets here: in every language but Plain Text, where a
    /// `1)` or a `:(` is no mistake (ADR-0289).
    fn marks_brackets(&self) -> bool {
        self.language() != notepad_syntax::PLAIN_TEXT
    }

    /// The byte offsets of the brackets to mark as those without a partner, in order (#658).
    /// None in Plain Text. In Markdown, those of list numbers are to be left out
    /// ([`Document::spares_list_numbers`]). O(1).
    pub fn lone_brackets(&self) -> &[usize] {
        if self.marks_brackets() {
            &self.all_lone_brackets
        } else {
            &[]
        }
    }

    /// Whether a bracket without a partner gets no mark if it is the `)` of a list number, which
    /// [`crate::is_list_number`] tells. So it is in Markdown, where that is no mistake (#667).
    pub fn spares_list_numbers(&self) -> bool {
        self.language() == "Markdown"
    }

    /// The bracket beside byte `caret` and its partner, to mark them as a pair (#41). `None`
    /// if there is no bracket, or one without a partner, and in Plain Text. If there is one on
    /// each side, only the one before the caret counts (ADR-0128). Any `caret` is allowed.
    /// O(distance between the two), and O(1) if the last call was about the same `caret` and
    /// the text has not changed since.
    pub fn bracket_pair(&self, caret: usize) -> Option<BracketMatch> {
        if !self.marks_brackets() {
            return None;
        }
        if let Some((asked, pair)) = self.last_pair.get()
            && asked == caret
        {
            return pair;
        }
        let pair = brackets::match_at(&self.content, &self.all_lone_brackets, caret);
        self.last_pair.set(Some((caret, pair)));
        pair
    }

    /// The byte offset of a 0-based `line` and byte `column`, as the editor's
    /// cursor has them. The same as [`find::offset_at`], but O(1) (#126). Any
    /// numbers are allowed: the line stops at the last one, the column at the end
    /// of its line, and the result is always a character boundary.
    pub fn offset_at(&self, line: usize, column: usize) -> usize {
        let line = line.min(self.line_starts.len() - 1);
        let start = self.line_starts[line];
        // The line ends at its `\n`, one byte before the next line starts. The last
        // line ends where the text does.
        let end = self
            .line_starts
            .get(line + 1)
            .map_or(self.content.len(), |next| next - 1);
        find::floor_boundary(&self.content, start.saturating_add(column).min(end))
    }

    /// The 0-based line and **byte** column of `offset`, which is moved to a
    /// character boundary inside the text first. The same as [`find::line_col_of`],
    /// but O(log lines) (#126). The shell uses it to place the editor's cursor.
    pub fn line_col_of(&self, offset: usize) -> (usize, usize) {
        let offset = find::floor_boundary(&self.content, offset);
        let line = self.line_of(offset);
        (line, offset - self.line_starts[line])
    }

    /// The lines from the one with byte `from` to the one with byte `to`, without the `\n` at
    /// their end, and where they start. Both must be in the text. O(log lines).
    pub(crate) fn lines_with(&self, from: usize, to: usize) -> (usize, &str) {
        let start = self.line_starts[self.line_of(from)];
        let next = self.line_starts.get(self.line_of(to) + 1);
        let end = next.map_or(self.content.len(), |next| next - 1);
        (start, &self.content[start..end])
    }

    /// Whether the document is unsaved, which the tab shows as "•". So it is if the text
    /// differs from the saved one, or another encoding was chosen and the file is
    /// not converted yet. Changing the text back clears that (ADR-0019), but not while the
    /// changes are being saved, nor after a save that failed (#353). A text that was kept
    /// with "Keep mine" is unsaved as well, because the file has another one (ADR-0250),
    /// and so is one whose file is gone (ADR-0133), or that the app asks about writing
    /// over a file (#575).
    /// O(1) (#126, #140).
    pub fn dirty(&self) -> bool {
        self.asks_to_overwrite() || self.has_changes()
    }

    /// Whether the app asks whether to overwrite a file with this text.
    pub fn asks_to_overwrite(&self) -> bool {
        self.asks_to_overwrite.is_some()
    }

    /// Whether reading the file again loses something. A question about overwriting does
    /// not count while the file still has what was read from it.
    pub fn loses_changes_if_read_again(&self) -> bool {
        self.has_changes() || self.asks_to_overwrite() && self.disk_status != DiskStatus::InSync
    }

    /// [`Document::dirty`] without the question about overwriting.
    fn has_changes(&self) -> bool {
        self.saved.text.is_some()
            || self.encoding != self.saved.encoding
            || self.outdated
            || matches!(
                self.disk_status,
                DiskStatus::Kept(_) | DiskStatus::Gone { .. }
            )
    }

    /// The encoding that the file had when it was last loaded or saved. Another one may
    /// be chosen for the next save ([`Document::encoding`]).
    pub(crate) fn file_encoding(&self) -> FileEncoding {
        self.saved.encoding
    }

    /// Whether the file held bytes that are not valid in its encoding when it was last
    /// read, and no save has replaced them since. The text had U+FFFD in their place,
    /// so a save over the file loses them and has to ask first (#214, ADR-0224).
    pub fn lossy(&self) -> bool {
        self.saved.lossy
    }

    /// What went wrong, if a save has left only a part of the text in the document's file,
    /// and it has not been saved or loaded since (#503).
    pub fn partly_saved(&self) -> Option<&str> {
        self.partly.as_deref()
    }

    /// The language in use: the one chosen by hand, or else the one found from the
    /// path. The status bar shows it, and the shell colours the text with it
    /// (#32).
    pub fn language(&self) -> &'static str {
        self.manual_lang.unwrap_or(self.detected_lang)
    }

    /// The file as the app last read or wrote it (#51): the changed version after a change by
    /// another program, and otherwise the one of the last load or save. `None` if the file is
    /// gone or was never seen.
    pub fn disk_meta(&self) -> Option<&DiskMeta> {
        match &self.disk_status {
            DiskStatus::InSync => self.disk.as_ref(),
            DiskStatus::Modified(file) | DiskStatus::Kept(file) => Some(file),
            DiskStatus::Gone { .. } => None,
        }
    }

    /// What a look at the file showed when it was last reported or saved. `None` if it was
    /// never seen.
    pub(crate) fn last_look(&self) -> Option<Look> {
        match self.disk_status {
            DiskStatus::Gone { look, .. } => Some(look),
            _ => Some(self.disk_meta()?.look()),
        }
    }

    /// The file that a save to `path` may write over without a question: the version that was
    /// loaded or saved last, or none if the user knows that it is gone (ADR-0271). `None` if
    /// `path` is not the document's own file or if the app has never seen that.
    pub(crate) fn expected(&self, path: &Path) -> Option<Expected> {
        let is_own = self.path.as_deref() == Some(path);
        let mut expected = Expected::from(self.disk.filter(|_| is_own)?);
        // Any other change can be reported during a save, and then nobody was asked about it.
        if let DiskStatus::Gone {
            answered: true,
            look,
        } = self.disk_status
        {
            expected.look = look;
        }
        Some(expected)
    }

    /// Whether nothing new can be in the file, so that it does not have to be read, if it looks
    /// like this now (ADR-0044). It has the time and size that the app knows, or it is known to
    /// have changed and its size shows that it does not have its old content back (#309).
    pub fn nothing_new(&self, look: Look) -> bool {
        let Ok((_, len)) = look else {
            return false;
        };
        let has_changed = matches!(
            self.disk_status,
            DiskStatus::Modified(_) | DiskStatus::Kept(_)
        );
        self.disk_meta().is_some_and(|known| known.look() == look)
            || (has_changed && self.disk.is_some_and(|loaded| loaded.len != len))
    }

    /// Whether the file still has the content of the last load or save, if `fresh` is what
    /// it looks like now (#51). Without a fingerprint from then, nothing shows that the
    /// content has changed, so this is `true` (ADR-0044).
    pub fn file_is_unchanged(&self, fresh: &DiskMeta) -> bool {
        self.disk.is_none_or(|known| fresh.same_content(&known))
    }

    /// The title of the tab and the window: the file name without its folder
    /// (ADR-0040). A document without a file has the name the app gave it (ADR-0277), or
    /// `Untitled`. A name that is not UTF-8 has `\u{FFFD}` where it cannot be read, and only
    /// then is it a new string. The shell adds " — Notepad Extra".
    pub fn title(&self) -> Cow<'_, str> {
        let name = match &self.path {
            Some(path) => text::basename(path),
            None => Cow::Borrowed(self.name.unwrap_or_default()),
        };
        if name.is_empty() {
            Cow::Borrowed("Untitled")
        } else {
            name
        }
    }

    /// An `Untitled` document nobody has touched. Opening a file replaces it if it
    /// is the only tab (ADR-0039).
    pub(crate) fn is_pristine_blank(&self) -> bool {
        self.path.is_none() && !self.dirty() && self.content.is_empty()
    }

    /// The 0-based line that holds byte `offset`: the last one that starts at or
    /// before it.
    fn line_of(&self, offset: usize) -> usize {
        // The first entry is 0, so at least one is not after `offset`.
        self.line_starts.partition_point(|&start| start <= offset) - 1
    }

    // ---- mutation -------------------------------------------------------------

    /// Take `text` as the new content and as the saved text: a file is opened,
    /// reloaded after a change by another program, or reopened in another encoding.
    /// It empties the history and costs O(length of `text`). `text` is moved and not
    /// copied, and a clean document keeps no second copy (ADR-0307). The caller
    /// sets the path and the language, because a reload keeps them and a load does
    /// not.
    pub(crate) fn load(
        &mut self,
        mut text: String,
        eol: EndOfLine,
        encoding: FileEncoding,
        lossy: bool,
        disk: Option<DiskMeta>,
    ) {
        // Decoding reserves memory for the worst case, about three times the text
        // for a one-byte encoding. The document would keep it for as long as it is open,
        // so give back what is not needed. The usual allocators do that without a copy.
        text.shrink_to_fit();
        self.totals = Totals::of(&text);
        self.line_starts = line_starts(&text);
        self.all_lone_brackets = brackets::without_partner(&text);
        self.last_pair.set(None);
        self.saved = Baseline {
            text: None, // the same as the content (#140)
            encoding,
            lossy,
        };
        self.outdated = false;
        self.partly = None;
        self.content = Arc::new(text);
        self.eol = eol;
        self.encoding = encoding;
        self.history = History::new();
        self.disk_status = DiskStatus::InSync;
        self.disk = disk;
        self.revision += 1;
        self.loaded = self.revision;
    }

    /// The text, to be written to the file. It is not copied, and no later edit changes it
    /// (ADR-0307). What is typed from now on is a new undo step, so undo can stop at exactly
    /// this text (ADR-0024), even if the user types on while the file is being written (#163).
    pub(crate) fn text_to_save(&mut self) -> Arc<String> {
        self.outdated = self.dirty();
        self.history.end_typing();
        Arc::clone(&self.content)
    }

    /// The file now holds `text` in this `encoding`, so they are the saved ones. The
    /// "•" goes if the document has not changed since [`Document::text_to_save`].
    pub(crate) fn mark_saved(&mut self, text: Arc<String>, encoding: FileEncoding) {
        // The document may have changed during the save, so keep `text` to compare
        // with (#163). `refresh_dirty` drops it again if it has not (ADR-0307).
        self.saved = Baseline {
            text: Some(text),
            encoding,
            lossy: false,
        };
        self.outdated = false;
        self.partly = None;
        self.refresh_dirty();
    }

    /// Put `new` in the place of the bytes `part` of the text. It comes from the editor, so
    /// if it only adds more of the same typing, that joins the last undo step (ADR-0024).
    /// Returns the [`Edit`] that this has made, or `None` if the text is the same. `part` may
    /// hold any numbers: each is moved to a character boundary in the text.
    pub(crate) fn commit(&mut self, part: Range<usize>, new: &str) -> Option<Edit> {
        let start = find::floor_boundary(&self.content, part.start);
        let end = find::floor_boundary(&self.content, part.end).max(start);
        let edit = self.history.diff_as_typed(&self.content, start..end, new)?;
        self.splice(&edit);
        self.history.record(edit.clone());
        Some(edit)
    }

    /// Like [`Document::commit`], for a change the core makes itself: replace next,
    /// replace all, and the text operations (#54). It is always an undo step of its
    /// own. The shell makes the same `edit` in its editor (ADR-0252). An edit of the user goes
    /// through `commit`, because the editor already has that text.
    pub(crate) fn commit_rewrite(&mut self, edit: Edit) {
        self.splice(&edit);
        self.history.record_alone(edit);
    }

    /// Take back the newest step in the text. Returns the [`Edit`], so that the
    /// caller can show where it was, or `None` when there is nothing to undo.
    pub(crate) fn undo(&mut self) -> Option<Edit> {
        let edit = self.history.undo()?;
        self.splice(&edit);
        Some(edit)
    }

    /// Bring back the step that was undone last. Returns the [`Edit`], or `None`
    /// when there is nothing to redo.
    pub(crate) fn redo(&mut self) -> Option<Edit> {
        let edit = self.history.redo()?;
        self.splice(&edit);
        Some(edit)
    }

    /// Make `edit` in the text, and update everything that depends on the text from the
    /// edit alone (#126).
    ///
    /// * saved text: if the document was clean, the old text is kept as the saved one (#140);
    /// * characters and `\r`: add those in the new text, take off those in the old;
    /// * line starts: those in the removed text go, those in the new text come in,
    ///   and all later ones move by the difference in length;
    /// * brackets without a partner: the later ones move too. Only if the removed or the
    ///   new text has a bracket whose partner is not in it, the whole text is searched again
    ///   (ADR-0312);
    /// * words: those between the nearest two signs that end every word are counted before
    ///   and after ([`ends_a_word`], ADR-0306);
    /// * unsaved or not: worked out again, see [`Document::refresh_dirty`].
    ///
    /// The cost depends on the edit, the words around it, and the number of lines and of
    /// brackets without a partner after it, not on the length of the text, with three
    /// exceptions: the first edit after a load or a save, and one that needs more memory, copy
    /// the text once, an edit that makes the text as long as the saved one compares the two, and
    /// an edit with only one bracket of a pair searches the text for those without a partner.
    fn splice(&mut self, edit: &Edit) {
        let at = edit.at;
        let removed_end = at + edit.removed.len();
        // `lo` is the first line that starts after `at`, and `hi` the first one that
        // starts after the removed text. The lines `lo..hi` start inside the removed
        // text and go with it.
        let lo = self.line_starts.partition_point(|&s| s <= at);
        let hi = self.line_starts.partition_point(|&s| s <= removed_end);
        let (before, behind) = (&self.content[..at], &self.content[removed_end..]);
        let from = before.bytes().rposition(ends_a_word).unwrap_or(0);
        let up_to = behind.bytes().position(ends_a_word);
        let up_to = up_to.unwrap_or(behind.len());
        let old_words = words(&self.content[from..removed_end + up_to]);
        let removed_chars = edit.removed.chars().count();
        let inserted_chars = edit.inserted.chars().count();
        let removed_crs = crs(&edit.removed);
        let inserted_crs = crs(&edit.inserted);

        let inserted_end = at + edit.inserted.len();
        let new_len = inserted_end + behind.len();

        self.saved
            .text
            .get_or_insert_with(|| Arc::clone(&self.content));
        match Arc::get_mut(&mut self.content).filter(|text| text.capacity() >= new_len) {
            Some(text) => edit.apply(text),
            // Somebody else needs the old text, or there is no room for the new one. A full
            // `String` would double its room, and a large text does not need as much again.
            None => {
                let mut text = String::with_capacity(new_len + new_len.min(SPARE_ROOM));
                text.push_str(&self.content[..at]);
                text.push_str(&edit.inserted);
                text.push_str(&self.content[removed_end..]);
                self.content = Arc::new(text);
            }
        }

        let new_words = words(&self.content[from..inserted_end + up_to]);

        let tail = self.line_starts.len() - hi; // line starts after the edit
        self.line_starts.splice(
            lo..hi,
            edit.inserted.match_indices('\n').map(|(i, _)| at + i + 1),
        );
        let shifted_from = self.line_starts.len() - tail;
        let shift = |places: &mut [usize]| {
            for place in places {
                // All of these are behind the removed text, so subtracting first cannot
                // go below zero.
                *place = *place - edit.removed.len() + edit.inserted.len();
            }
        };
        shift(&mut self.line_starts[shifted_from..]);
        // If all brackets of a piece have their partner in it, no other bracket gets or loses
        // one (ADR-0312).
        let only_pairs = |piece: &str| brackets::without_partner(piece).is_empty();
        if only_pairs(&edit.removed) && only_pairs(&edit.inserted) {
            let behind = self
                .all_lone_brackets
                .partition_point(|&bracket| bracket < at);
            shift(&mut self.all_lone_brackets[behind..]);
        } else {
            self.all_lone_brackets = brackets::without_partner(&self.content);
        }
        self.last_pair.set(None);
        self.totals.chars = self.totals.chars - removed_chars + inserted_chars;
        self.totals.crs = self.totals.crs - removed_crs + inserted_crs;
        self.totals.words = self.totals.words - old_words + new_words;
        self.revision += 1;
        self.refresh_dirty();
    }

    /// Check whether the text is the saved one, after either of them has changed, and
    /// drop the copy of the saved text if so (#140). The bytes are read only if both
    /// have the same length (#126).
    fn refresh_dirty(&mut self) {
        self.saved.text.take_if(|saved| *saved == self.content);
    }

    /// Count everything from scratch and check that the kept values agree. The
    /// random tests call this after every message (#126).
    ///
    /// It cannot fully check whether the document is unsaved. If a copy of the
    /// saved text is kept, it must differ from the content, and that is the last
    /// check here. A clean document has no such copy (#140), so nothing in it could
    /// show that an edit was missed. The random tests therefore remember the saved
    /// text themselves and compare [`Document::dirty`] with that
    /// (`incremental_splices_match_a_full_recount`, and
    /// `cached_totals_match_a_recount_after_every_rewrite_path` in `app.rs`).
    #[cfg(test)]
    pub(crate) fn assert_derived_data_matches_recount(&self) {
        assert_eq!(
            self.totals,
            Totals::of(&self.content),
            "the count of chars, words or CRs is wrong"
        );
        assert_eq!(
            self.line_starts,
            line_starts(&self.content),
            "the line index is wrong"
        );
        assert_eq!(self.line_count(), find::line_count(&self.content));
        assert_eq!(
            self.all_lone_brackets,
            brackets::without_partner(&self.content),
            "the list of brackets without a partner is wrong"
        );
        if let Some((caret, pair)) = self.last_pair.get() {
            assert_eq!(
                pair,
                brackets::match_at(&self.content, &self.all_lone_brackets, caret),
                "the kept pair is from another text"
            );
        }
        assert_ne!(
            self.saved.text.as_ref(),
            Some(&self.content),
            "a clean document holds a second copy of its text (#140)"
        );
    }
}

/// How many bytes a large text can grow by before it needs new memory.
const SPARE_ROOM: usize = 64 * 1024;

/// Number of words in `text` by the Unicode rules (UAX #29, ADR-0022). Letters and
/// digits in a row are a word, even with an apostrophe inside, and so is each
/// Chinese character. Spaces and punctuation are none: `"a,b,c"` is three words,
/// `"你好"` is two.
fn words(text: &str) -> usize {
    text.unicode_words().count()
}

/// Whether every word ends right before `byte`, whatever is around it (ADR-0306). The
/// signs left out here can join two parts, as in `don't`, `3.14`, and `a_b`.
fn ends_a_word(byte: u8) -> bool {
    byte.is_ascii() && !byte.is_ascii_alphanumeric() && !b"'\"._:,;".contains(&byte)
}

/// Number of `\r` in `text` (#153). A load searches the whole text, an edit only
/// the part it changes.
fn crs(text: &str) -> usize {
    text.matches('\r').count()
}

/// Where each line of `text` starts: at `0` and after every `\n`. The list gets its
/// exact size first, from [`find::line_count`]. `extend` cannot know it here, and a
/// list that grows can end up with twice the memory it needs (ADR-0122).
fn line_starts(text: &str) -> Vec<usize> {
    let mut starts = Vec::with_capacity(find::line_count(text));
    starts.push(0);
    starts.extend(text.match_indices('\n').map(|(i, _)| i + 1));
    starts
}

/// Random texts for the tests here and in `app.rs` (#126).
#[cfg(test)]
pub(crate) mod strategies {
    use proptest::prelude::*;

    /// Characters that make finding words hard (UAX #29) when an edit cuts next to
    /// them (#126): letters and digits, the signs of ASCII that can stand inside a word,
    /// others that end one, a Hebrew letter, which a quote can follow, letters of several
    /// bytes, Chinese characters, an emoji, two letters that make a flag together, a joiner
    /// without width, a separate accent, a vowel sign that counts as a letter, a lone `\r`,
    /// and `\n`. And brackets, for the list of those that have no partner (#658).
    pub(crate) fn seam_char() -> impl Strategy<Value = char> {
        prop_oneof![
            Just('a'),
            Just('b'),
            Just('1'),
            Just(' '),
            Just('\n'),
            Just('\''),
            Just(':'),
            Just(','),
            Just('.'),
            Just('_'),
            Just(';'),
            Just('"'),
            Just('-'),
            Just('\t'),
            Just('é'),
            Just('א'),
            Just('你'),
            Just('好'),
            Just('😀'),
            Just('\u{1F1EB}'),
            Just('\u{1F1F7}'),
            Just('\u{200D}'),
            Just('\u{0301}'),
            Just('\u{0902}'),
            Just('\r'),
            Just('('),
            Just(')'),
            Just('['),
            Just(']'),
        ]
    }

    pub(crate) fn seam_text(max: usize) -> impl Strategy<Value = String> {
        prop::collection::vec(seam_char(), 0..max).prop_map(|cs| cs.into_iter().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::strategies::seam_text;
    use super::*;
    use proptest::prelude::*;

    /// A document that was just loaded with `text`.
    fn doc(text: &str) -> Document {
        let mut d = Document::blank(1);
        d.load(
            text.to_string(),
            EndOfLine::Lf,
            FileEncoding::default(),
            false,
            None,
        );
        d
    }

    /// The editor's text is now `text`.
    fn commit(d: &mut Document, text: &str) -> bool {
        d.commit(0..usize::MAX, text).is_some()
    }

    /// The saved text, if the document differs from it.
    fn kept(d: &Document) -> Option<&str> {
        d.saved.text.as_ref().map(|text| text.as_str())
    }

    /// Save `d`, with nothing edited while the file is written.
    fn save(d: &mut Document) {
        let text = d.text_to_save();
        d.mark_saved(text, d.encoding);
    }

    #[test]
    fn a_blank_document_has_one_empty_line_and_is_clean() {
        let d = Document::blank(7);
        assert_eq!(d.id, 7);
        assert_eq!(d.content(), "");
        assert_eq!(d.char_count(), 0);
        assert_eq!(d.word_count(), 0);
        assert_eq!(d.line_count(), 1);
        assert_eq!(d.line_start(0), 0);
        assert!(!d.dirty());
        assert!(d.is_pristine_blank());
        assert_eq!(d.title(), "Untitled");
        assert_eq!(d.language(), notepad_syntax::PLAIN_TEXT);
        assert!(d.disk_meta().is_none());
        d.assert_derived_data_matches_recount();
    }

    #[test]
    fn load_counts_everything_once_and_moves_the_text() {
        let text = "don't stop\n你好 a,b,c\n".to_string();
        let place = text.as_ptr();
        let mut d = Document::blank(1);
        d.load(text, EndOfLine::Lf, FileEncoding::default(), false, None);
        assert_eq!(d.content().as_ptr(), place, "the text was copied");
        assert_eq!(d.char_count(), "don't stop\n你好 a,b,c\n".chars().count());
        assert_eq!(d.word_count(), 2 + 2 + 3);
        assert_eq!(d.line_count(), 3);
        assert_eq!(d.line_start(0), 0);
        assert_eq!(d.line_start(1), 11);
        assert_eq!(d.line_start(2), "don't stop\n你好 a,b,c\n".len());
        assert_eq!(d.line_starts(), [0, 11, d.content().len()]);
        assert_eq!(
            d.line_start(999),
            d.line_start(2),
            "clamps to the last line"
        );
        assert!(!d.dirty());
        assert!(!d.is_pristine_blank());
        d.assert_derived_data_matches_recount();
        // The list of line starts gets its exact size at once (#126). A list that
        // grew would have room for 4 here, not 3.
        assert_eq!(d.line_starts.capacity(), d.line_starts.len());
        assert_eq!(d.line_starts.len(), 3);
    }

    #[test]
    fn commit_updates_counts_incrementally_and_records_one_step() {
        let mut d = doc("ab\ncd");
        // A space for the `\n`: two lines become one, and there are still two
        // words.
        assert!(commit(&mut d, "ab cd"));
        assert_eq!(d.content(), "ab cd");
        assert_eq!((d.char_count(), d.word_count(), d.line_count()), (5, 2, 1));
        d.assert_derived_data_matches_recount();
        // Without the space, "abcd" is one word.
        assert!(commit(&mut d, "abcd"));
        assert_eq!((d.char_count(), d.word_count(), d.line_count()), (4, 1, 1));
        assert!(d.dirty());
        d.assert_derived_data_matches_recount();
        // The same text again is only a move of the caret: nothing is recorded.
        assert!(!commit(&mut d, "abcd"));
        // Two steps were recorded. Undoing both gives the loaded text.
        assert!(d.undo().is_some());
        assert!(d.undo().is_some());
        assert_eq!(d.content(), "ab\ncd");
        assert!(!d.dirty());
        assert!(d.undo().is_none(), "there is nothing left to undo");
        d.assert_derived_data_matches_recount();
    }

    /// The brackets without a partner are known after every kind of change (#658).
    #[test]
    fn the_brackets_without_a_partner_follow_loads_edits_undo_and_redo() {
        let mut d = doc("a) { b");
        d.manual_lang = Some("Rust");
        assert_eq!(d.lone_brackets(), [1, 3]);
        // No bracket in the edit: before both, between them, right behind one, and over
        // several characters. Then one with whole pairs. Those behind it move.
        for (text, lone) in [
            ("é a) { b", [4, 6]),
            ("é a) xy { b", [4, 9]),
            ("é a)z xy { b", [4, 10]),
            ("é a)y { b", [4, 7]),
            ("é a)y { b\n", [4, 7]),
            ("é a){[]}()y { b\n", [4, 13]),
            ("é a)y { b\n", [4, 7]),
        ] {
            assert!(commit(&mut d, text));
            assert_eq!(d.lone_brackets(), lone, "in {text:?}");
            d.assert_derived_data_matches_recount();
        }
        // One bracket gives another one its partner, and takes it away again.
        assert!(commit(&mut d, "é a)y { b}\n"));
        assert_eq!(d.lone_brackets(), [4]);
        assert!(d.undo().is_some());
        assert_eq!(d.lone_brackets(), [4, 7]);
        assert!(d.redo().is_some());
        assert_eq!(d.lone_brackets(), [4]);
        // Deleted, and a whole new text.
        assert!(commit(&mut d, "é ay { b}\n"));
        assert!(d.lone_brackets().is_empty());
        d.load(
            "(".into(),
            EndOfLine::Lf,
            FileEncoding::default(),
            false,
            None,
        );
        assert_eq!(d.lone_brackets(), [0]);
        assert!(Document::blank(1).lone_brackets().is_empty());
    }

    /// The pair is kept until the text changes (#702), whatever changes it.
    #[test]
    fn the_pair_beside_the_caret_follows_loads_edits_and_undo() {
        let mut d = doc("(a)");
        d.manual_lang = Some("Rust");
        let partner = |d: &Document, caret| d.bracket_pair(caret).map(|m| m.partner);
        assert_eq!(partner(&d, 1), Some(2));
        assert_eq!(partner(&d, 3), Some(0), "another caret");
        assert_eq!(partner(&d, 1), Some(2));
        assert!(commit(&mut d, "(ab)"));
        assert_eq!(partner(&d, 1), Some(3));
        assert!(d.undo().is_some());
        assert_eq!(partner(&d, 1), Some(2));
        let encoding = FileEncoding::default();
        d.load("(abc)".into(), EndOfLine::Lf, encoding, false, None);
        assert_eq!(partner(&d, 1), Some(4));
        d.assert_derived_data_matches_recount();
    }

    /// In Plain Text no bracket is marked, and in any other language all are, also if the
    /// language changes and the text does not.
    #[test]
    fn brackets_are_marked_in_every_language_but_plain_text() {
        let mut d = doc("1) (a) :(");
        let marked = |d: &Document| {
            let pair = d.bracket_pair(4).map(|m| (m.here, m.partner));
            (d.lone_brackets().to_vec(), pair)
        };
        let all = (vec![1, 8], Some((3, 5)));
        let none = (vec![], None);
        assert_eq!(d.language(), notepad_syntax::PLAIN_TEXT);
        assert_eq!(marked(&d), none);
        d.manual_lang = Some("Markdown");
        assert_eq!(marked(&d), all);
        // A file that the app takes for Rust, and Plain Text chosen for it by hand.
        d.manual_lang = None;
        d.detected_lang = "Rust";
        assert_eq!(marked(&d), all);
        d.manual_lang = Some(notepad_syntax::PLAIN_TEXT);
        assert_eq!(marked(&d), none);
        // The list is kept all the same, so it is there as soon as the language changes.
        assert!(commit(&mut d, "1) (a) :( {"));
        assert_eq!(marked(&d), none);
        d.manual_lang = None;
        assert_eq!(marked(&d), (vec![1, 8, 10], Some((3, 5))));
    }

    #[test]
    fn list_numbers_are_spared_in_markdown_only() {
        let mut d = doc("1) a");
        for (path, spared) in [("a.md", true), ("a.rs", false), ("a.txt", false)] {
            d.detected_lang = notepad_syntax::detect(path);
            assert_eq!(d.spares_list_numbers(), spared, "{path}");
        }
    }

    #[test]
    fn the_cr_flag_follows_loads_edits_undo_and_redo() {
        // The shell decides by this on every message how to convert positions
        // (#153), so it must be right after every kind of change.
        assert!(!doc("one\ntwo").has_cr());
        let mut d = doc("one\rtwo\rthree"); // lone `\r` are kept
        assert!(d.has_cr());
        // Removing one of two `\r` leaves the other.
        assert!(commit(&mut d, "one two\rthree"));
        assert!(d.has_cr());
        // The last `\r` goes, as part of a longer replaced text.
        assert!(commit(&mut d, "one three"));
        assert!(!d.has_cr());
        d.assert_derived_data_matches_recount();
        // A paste brings one back, undo removes it, and redo brings it back again.
        assert!(commit(&mut d, "one\rthree"));
        assert!(d.has_cr());
        assert!(d.undo().is_some());
        assert!(!d.has_cr());
        assert!(d.redo().is_some());
        assert!(d.has_cr());
        d.assert_derived_data_matches_recount();
        // A reload counts from scratch.
        d.load(
            "plain".into(),
            EndOfLine::Lf,
            FileEncoding::default(),
            false,
            None,
        );
        assert!(!d.has_cr());
        d.assert_derived_data_matches_recount();
    }

    #[test]
    fn inserting_newlines_splices_the_line_index_and_shifts_the_tail() {
        let mut d = doc("aa\nbb\ncc");
        // Add "x\ny\n" at the start of line 1. That gives two more line starts, and
        // "cc" now starts 4 bytes later.
        assert!(commit(&mut d, "aa\nx\ny\nbb\ncc"));
        assert_eq!(d.line_count(), 5);
        assert_eq!(
            (0..5).map(|l| d.line_start(l)).collect::<Vec<_>>(),
            vec![0, 3, 5, 7, 10]
        );
        assert_eq!(d.word_count(), 5);
        d.assert_derived_data_matches_recount();
        // Remove "y\nbb\nc", which reaches over lines. The line starts inside it
        // go.
        assert!(commit(&mut d, "aa\nx\nc"));
        assert_eq!(d.line_count(), 3);
        assert_eq!(d.word_count(), 3);
        d.assert_derived_data_matches_recount();
    }

    #[test]
    fn a_word_spliced_across_a_line_edge_is_recounted_not_double_counted() {
        // "don" and "'t" are two words on two lines, because the apostrophe only
        // joins letters in the same line. Joining the lines makes one word.
        let mut d = doc("don\n't");
        assert_eq!(d.word_count(), 2);
        assert!(commit(&mut d, "don't"));
        assert_eq!(d.word_count(), 1);
        d.assert_derived_data_matches_recount();
        // Two Chinese characters are two words, on one line or on two.
        let mut d = doc("你好");
        assert!(commit(&mut d, "你\n好"));
        assert_eq!(d.word_count(), 2);
        d.assert_derived_data_matches_recount();
    }

    #[test]
    fn an_undo_step_keeps_its_number() {
        let mut d = doc("a");
        assert_eq!(d.next_steps(), [None, None]);
        commit(&mut d, "ab");
        let [first, _] = d.next_steps();
        commit(&mut d, "b");
        let [second, redo] = d.next_steps();
        assert!(first.is_some() && second.is_some() && first != second);
        assert_eq!(redo, None);
        d.undo();
        assert_eq!(d.next_steps(), [first, second]);
        d.undo();
        assert_eq!(d.next_steps(), [None, first]);
        d.redo();
        assert_eq!(d.next_steps(), [first, second]);
        // A new step does not get the number of the one that is gone.
        commit(&mut d, "b");
        let [third, _] = d.next_steps();
        assert!(third != first && third != second);
    }

    #[test]
    fn undo_and_redo_apply_in_place_and_track_the_dirty_flag() {
        let mut d = doc("one\ntwo");
        assert!(commit(&mut d, "one\ntwo\nthree"));
        assert!(d.dirty());
        let undone = d.undo().expect("a step to undo");
        assert_eq!(undone.at, 7);
        assert_eq!(d.content(), "one\ntwo");
        assert!(!d.dirty(), "the saved text is back, so nothing is unsaved");
        d.assert_derived_data_matches_recount();
        let redone = d.redo().expect("a step to redo");
        assert_eq!(redone.inserted, "\nthree");
        assert_eq!(d.content(), "one\ntwo\nthree");
        assert!(d.dirty());
        d.assert_derived_data_matches_recount();
        assert!(d.redo().is_none(), "nothing left to redo");
    }

    #[test]
    fn mark_saved_makes_the_text_and_encoding_the_saved_ones() {
        let mut d = doc("a");
        commit(&mut d, "ab");
        d.encoding = FileEncoding::from_label("Windows-1252").unwrap();
        assert!(d.dirty());
        save(&mut d);
        assert!(!d.dirty());
        d.assert_derived_data_matches_recount();
        // Only choosing another encoding makes the document unsaved.
        d.encoding = FileEncoding::default();
        assert!(d.dirty());
        d.assert_derived_data_matches_recount();
        d.encoding = FileEncoding::from_label("Windows-1252").unwrap();
        assert!(!d.dirty());
        // One undo takes back only what was typed after saving.
        commit(&mut d, "abc");
        d.undo();
        assert_eq!(d.content(), "ab");
        assert!(!d.dirty());
    }

    #[test]
    fn a_loaded_text_counts_as_saved_even_if_an_older_save_is_not_done() {
        let mut d = doc("a");
        commit(&mut d, "ab");
        d.text_to_save();
        commit(&mut d, "a");
        assert!(d.dirty(), "the file is getting another text");
        let encoding = FileEncoding::default();
        d.load("a".into(), EndOfLine::Lf, encoding, false, None);
        assert!(!d.dirty());
    }

    #[test]
    fn a_clean_document_holds_its_text_once() {
        // The saved text of a loaded document is its content, so there is no copy
        // (#140).
        let mut d = doc("saved");
        assert_eq!(d.saved.text, None);
        let loaded = d.content().as_ptr();
        // The first edit leaves it as the saved text and works on a copy, and later edits
        // copy nothing.
        assert!(commit(&mut d, "saved!"));
        assert_eq!(kept(&d), Some("saved"));
        let changed = d.content().as_ptr();
        assert!(commit(&mut d, "saved!!"));
        assert_eq!(d.content().as_ptr(), changed);
        assert_eq!(kept(&d).map(str::as_ptr), Some(loaded));
        d.assert_derived_data_matches_recount();
        // An edit back to the saved text drops it.
        assert!(commit(&mut d, "saved"));
        assert_eq!(d.saved.text, None);
        assert!(!d.dirty());
        // So does a save.
        assert!(commit(&mut d, "edited\n"));
        assert!(d.saved.text.is_some());
        save(&mut d);
        assert_eq!(d.saved.text, None);
        assert!(!d.dirty());
        d.assert_derived_data_matches_recount();
        // And so does a reload of an unsaved document.
        assert!(commit(&mut d, "edited again"));
        assert!(d.saved.text.is_some());
        d.load(
            "on disk".into(),
            EndOfLine::Lf,
            FileEncoding::default(),
            false,
            None,
        );
        assert_eq!(d.saved.text, None);
        assert!(!d.dirty());
        d.assert_derived_data_matches_recount();
    }

    #[test]
    fn a_save_moves_the_written_text_in_if_the_document_has_changed_since() {
        let mut d = doc("a");
        assert!(commit(&mut d, "ab"));
        let written = d.text_to_save();
        let memory = written.as_ptr();
        assert!(commit(&mut d, "abc"));
        assert_eq!(*written, "ab", "a later edit has changed what is written");
        d.mark_saved(written, d.encoding);
        // Moved and not cloned, in place of the older text.
        assert_eq!(kept(&d), Some("ab"));
        assert_eq!(kept(&d).map(str::as_ptr), Some(memory));
        d.assert_derived_data_matches_recount();
        // An edit back to it drops the copy.
        assert!(commit(&mut d, "ab"));
        assert_eq!(d.saved.text, None);
        assert!(!d.dirty());
        d.assert_derived_data_matches_recount();
    }

    #[test]
    fn the_first_letter_does_not_double_the_memory() {
        let line = "one line of the text\n";
        let mut d = doc(&line.repeat(50_000));
        let len = d.content.len();
        assert!(d.commit(len..len, "x").is_some());
        assert!(d.content.capacity() <= len + 1 + SPARE_ROOM);
        // The next letters go into that room.
        let memory = d.content.as_ptr();
        assert!(d.commit(0..0, "y").is_some());
        assert_eq!(d.content.as_ptr(), memory);
        // Once that is full, it is the same again.
        assert!(d.commit(0..0, &"y".repeat(SPARE_ROOM)).is_some());
        assert!(d.content.capacity() <= d.content.len() + SPARE_ROOM);
    }

    #[test]
    fn a_part_that_is_not_in_the_text_is_moved_into_it() {
        // The shell sends no such numbers. The core must not panic all the same.
        let mut d = doc("aé");
        // 2 is inside the é.
        for (start, end, new, text) in [(2, 99, "é!", "aé!"), (3, 1, "-", "aé-!")] {
            assert!(d.commit(start..end, new).is_some());
            assert_eq!(d.content(), text);
            d.assert_derived_data_matches_recount();
        }
    }

    /// A `,` or `;` joins only two digits, and a `"` only two Hebrew letters, so random texts
    /// seldom show that such a sign does not end every word (ADR-0306).
    #[test]
    fn a_sign_that_ends_a_word_does_so_between_any_two_neighbours() {
        let neighbours = [
            "", "a", "1", "א", "é", "你", "_", " ", "\r", "\n", "\u{301}", "\u{200D}", "😀",
        ];
        for sign in (0..=u8::MAX).filter(|&byte| ends_a_word(byte)) {
            for (before, behind) in neighbours.iter().flat_map(|a| neighbours.map(|b| (a, b))) {
                let behind = format!("{}{behind}", char::from(sign));
                let text = format!("{before}{behind}");
                assert_eq!(words(&text), words(before) + words(&behind), "{text:?}");
            }
        }
    }

    #[test]
    fn a_load_gives_back_the_memory_that_it_does_not_need() {
        // A decoded file comes in memory reserved for the worst case.
        let cp1252 = FileEncoding::from_label("Windows-1252").unwrap();
        let read = crate::Decode::Strict(cp1252).decode(b"caf\xe9".to_vec());
        let (text, encoding, _) = read.unwrap();
        assert!(
            text.capacity() > text.len(),
            "the decoded text has spare memory to give back"
        );
        let mut d = Document::blank(1);
        d.load(text, EndOfLine::Lf, encoding, false, None);
        assert_eq!(d.content.capacity(), d.content.len());
    }

    #[test]
    fn undo_or_redo_from_a_clean_document_copies_the_text_it_leaves() {
        // Undo and redo must leave the saved text alone too (#140).
        let mut d = doc("a");
        assert!(commit(&mut d, "ab"));
        save(&mut d);
        assert_eq!(d.saved.text, None);
        assert!(d.undo().is_some());
        assert_eq!(d.content(), "a");
        assert_eq!(kept(&d), Some("ab"));
        assert!(d.dirty());
        d.assert_derived_data_matches_recount();
        // Redo gives the saved text again, so the copy goes.
        assert!(d.redo().is_some());
        assert_eq!(d.saved.text, None);
        assert!(!d.dirty());
        // A redo away from the saved text copies it too: save after an undo, then
        // redo.
        assert!(d.undo().is_some());
        save(&mut d);
        assert_eq!(d.saved.text, None);
        assert!(d.redo().is_some());
        assert_eq!(d.content(), "ab");
        assert_eq!(kept(&d), Some("a"));
        assert!(d.dirty());
        d.assert_derived_data_matches_recount();
    }

    #[test]
    fn only_the_very_same_text_counts_as_saved() {
        let mut d = doc("ab");
        // Another length, then the same length with the same counts, with fewer words
        // and with more lines.
        for other in ["abc", "ac", "--", "a\n"] {
            commit(&mut d, other);
            assert!(d.dirty(), "{other:?} is not the saved text");
        }
        commit(&mut d, "ab");
        assert!(!d.dirty());
        d.assert_derived_data_matches_recount();
    }

    #[test]
    fn offset_at_and_line_col_of_match_the_pure_helpers_on_a_mixed_text() {
        let text = "ab\ncdé\nx\n"; // 'é' is two bytes; 4 lines, the last is empty
        let d = doc(text);
        assert_eq!(d.line_count(), 4);
        for off in 0..=text.len() + 2 {
            assert_eq!(
                d.line_col_of(off),
                find::line_col_of(text, off),
                "offset {off}"
            );
        }
        for line in 0..6 {
            assert_eq!(
                d.line_start(line),
                find::goto_line_offset(text, line + 1),
                "line {line}"
            );
            for col in 0..6 {
                assert_eq!(
                    d.offset_at(line, col),
                    find::offset_at(text, line, col),
                    "({line}, {col})"
                );
            }
        }
        // A column past the end of its line gives the end of that line, not the
        // next line.
        assert_eq!(d.offset_at(0, 99), 2);
        // A column inside 'é' gives the start of 'é'.
        assert_eq!(d.offset_at(1, 3), 5);
        // Huge numbers give the end of the text, no panic and no overflow.
        assert_eq!(d.offset_at(usize::MAX, usize::MAX), text.len());
        assert_eq!(d.line_col_of(usize::MAX), (3, 0));
    }

    #[test]
    fn title_is_the_basename_or_untitled() {
        let mut d = doc("");
        d.path = Some(PathBuf::from("/deep/path/to/notes.txt"));
        assert_eq!(d.title(), "notes.txt");
        d.path = Some(PathBuf::from("dir/"));
        assert_eq!(
            d.title(),
            "Untitled",
            "a path without a file name gives \"Untitled\""
        );
        d.manual_lang = Some("Rust");
        assert_eq!(d.language(), "Rust");
    }

    #[cfg(unix)]
    #[test]
    fn a_name_that_is_not_utf_8_is_shown_with_a_replacement_character() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let mut d = doc("");
        d.path = Some(PathBuf::from(OsStr::from_bytes(b"/old/caf\xe9.rs")));
        assert_eq!(d.title(), "caf\u{FFFD}.rs");
        // Only the name counts. A folder that is not UTF-8 costs no new string (#126).
        d.path = Some(PathBuf::from(OsStr::from_bytes(b"/caf\xe9/main.rs")));
        assert!(matches!(d.title(), Cow::Borrowed("main.rs")));
    }

    proptest! {
        /// Converting positions with the list of line starts gives the same as the
        /// plain functions in `find`, for any text and any numbers, also too large
        /// ones and ones inside a character, and never panics (#126).
        #[test]
        fn indexed_position_maths_agree_with_the_pure_helpers(
            text in seam_text(60),
            line in 0usize..80,
            column in 0usize..80,
            offset in 0usize..200,
        ) {
            let d = doc(&text);
            prop_assert_eq!(d.line_count(), find::line_count(&text));
            prop_assert_eq!(d.line_start(line), find::goto_line_offset(&text, line + 1));
            prop_assert_eq!(d.offset_at(line, column), find::offset_at(&text, line, column));
            prop_assert_eq!(d.line_col_of(offset), find::line_col_of(&text, offset));
            // The start of every line survives the way there and back.
            for l in 0..d.line_count() {
                let start = d.line_start(l);
                prop_assert_eq!(d.line_col_of(start), (l, 0));
                prop_assert_eq!(d.offset_at(l, 0), start);
            }
            // Huge numbers are fine and do not panic.
            prop_assert_eq!(d.offset_at(usize::MAX, usize::MAX), text.len());
            prop_assert_eq!(d.line_col_of(usize::MAX), find::line_col_of(&text, usize::MAX));
        }

        /// The words of a text are those before any sign that ends a word, and those from it
        /// on, added up (ADR-0306).
        #[test]
        fn words_add_up_across_every_sign_that_ends_them(
            before in seam_text(8),
            behind in seam_text(8),
        ) {
            for sign in (0..=u8::MAX).filter(|&byte| ends_a_word(byte)) {
                let behind = format!("{}{behind}", char::from(sign));
                let text = format!("{before}{behind}");
                prop_assert_eq!(words(&text), words(&before) + words(&behind), "{:?}", text);
            }
        }

        /// Random edits through `commit`, some of them with whole pairs of brackets, then undo
        /// and redo of all of them. After each step the kept counts, line starts, brackets
        /// without a partner, and the pair beside the caret must agree with those worked out
        /// from scratch. Whether the document is unsaved is compared with the loaded text,
        /// which the test keeps itself, because a clean document has no copy of it (#140).
        ///
        /// One document gets only the lines around each edit, as the shell sends them, and
        /// `whole` gets the whole text. Both must have the same text and the same undo steps
        /// all the time (ADR-0299).
        #[test]
        fn incremental_splices_match_a_full_recount(
            base in seam_text(40),
            edits in prop::collection::vec(
                (
                    0usize..60,
                    0usize..12,
                    prop_oneof![4 => seam_text(10), 1 => Just("([]a){}".to_string())],
                ),
                0..12,
            ),
        ) {
            let mut d = doc(&base);
            d.manual_lang = Some("Rust");
            let mut whole = d.clone();
            for (pos, len, insert) in edits {
                let text = d.content();
                let lo = find::floor_boundary(text, pos);
                let hi = find::floor_boundary(text, lo + len);
                let mut next = String::with_capacity(text.len() + insert.len());
                next.push_str(&text[..lo]);
                next.push_str(&insert);
                next.push_str(&text[hi..]);
                let first = d.line_start(d.line_col_of(lo).0.saturating_sub(1));
                let last = d.offset_at(d.line_col_of(hi).0 + 1, usize::MAX);
                let lines = format!("{}{insert}{}", &text[first..lo], &text[hi..last]);
                let changed = d.commit(first..last, &lines).is_some();
                prop_assert_eq!(changed, commit(&mut whole, &next));
                prop_assert_eq!(d.content(), next);
                prop_assert_eq!(d.next_steps(), whole.next_steps());
                d.assert_derived_data_matches_recount();
                prop_assert_eq!(d.dirty(), d.content() != base);
                d.bracket_pair(pos);
            }
            while d.undo().is_some() {
                whole.undo();
                prop_assert_eq!(d.content(), whole.content());
                d.assert_derived_data_matches_recount();
                d.bracket_pair(1);
                prop_assert_eq!(d.dirty(), d.content() != base);
            }
            prop_assert_eq!(d.content(), base.as_str());
            prop_assert!(!d.dirty());
            while d.redo().is_some() {
                whole.redo();
                prop_assert_eq!(d.content(), whole.content());
                d.assert_derived_data_matches_recount();
                prop_assert_eq!(d.dirty(), d.content() != base);
            }
        }
    }
}
