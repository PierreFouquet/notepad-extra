//! Undo and redo (#30): an [`Edit`] is one changed place in the text, [`diff`]
//! finds it by comparing two versions, and [`History`] keeps a limited number of
//! them.
//!
//! The shell sends the lines around an edit with [`crate::Message::PartEdited`]. The core
//! compares them with the old ones and stores only the part that changed (ADR-0023).
//! Undo and redo return the [`Edit`] to apply to the text.

use std::collections::VecDeque;
use std::ops::Range;

/// One replacement in one place: the bytes `content[at..at + removed.len()]` become
/// `inserted`. Every change has this shape: [`diff`] gives one place for the whole
/// difference, and `Replace` knows its own.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Edit {
    /// Byte offset into the text. Always a character boundary.
    pub at: usize,
    /// The old text at `at`.
    pub removed: String,
    /// The new text at `at`.
    pub inserted: String,
}

impl Edit {
    /// Make this change in `content`, which must be the text the edit was made for.
    /// In any other text it may change the wrong place without any sign, or panic.
    pub fn apply(&self, content: &mut String) {
        content.replace_range(self.at..self.at + self.removed.len(), &self.inserted);
    }

    /// The opposite edit, which takes this one back.
    pub fn invert(&self) -> Edit {
        Edit {
            at: self.at,
            removed: self.inserted.clone(),
            inserted: self.removed.clone(),
        }
    }
}

/// The smallest change in one place that turns `old` into `new`: what is left
/// without the start and the end they share. `None` if they are equal. It never
/// splits a character, even when two different ones share some of their bytes.
/// It costs O(length of the texts).
pub fn diff(old: &str, new: &str) -> Option<Edit> {
    // The texts can be a whole document, for example after a paste over everything. So
    // `common_prefix` and `common_suffix` compare them in blocks (ADR-0125). Do not add an
    // `old == new` before them: `shared_start` already finds that out.
    let (ob, nb) = (old.as_bytes(), new.as_bytes());
    let p = shared_start(old, new);
    if p == ob.len() && p == nb.len() {
        return None;
    }

    // The shared end, without the part that already belongs to the shared start. It
    // must begin at a character boundary in both texts.
    let max_suf = (ob.len() - p).min(nb.len() - p);
    let mut s = common_suffix(&ob[ob.len() - max_suf..], &nb[nb.len() - max_suf..]);
    while s > 0 && (!old.is_char_boundary(old.len() - s) || !new.is_char_boundary(new.len() - s)) {
        s -= 1;
    }

    Some(Edit {
        at: p,
        removed: old[p..old.len() - s].to_string(),
        inserted: new[p..new.len() - s].to_string(),
    })
}

/// How many bytes `old` and `new` share at the start. It never splits a character.
pub(crate) fn shared_start(old: &str, new: &str) -> usize {
    let len = old.len().min(new.len());
    let mut shared = common_prefix(&old.as_bytes()[..len], &new.as_bytes()[..len]);
    while !old.is_char_boundary(shared) {
        shared -= 1;
    }
    shared
}

/// Only added text without a line break can start or continue a run of typing.
fn is_typing(edit: &Edit) -> bool {
    edit.removed.is_empty() && !edit.inserted.contains(['\n', '\r'])
}

/// Move `edit`, which only adds text, to the left to byte `to`, if the result is the same
/// there. `text` is the one with or without the edit.
fn move_left(edit: &mut Edit, to: usize, text: &str) {
    let Some(between) = text.get(to..edit.at) else {
        return;
    };
    // Then `between` also stands behind the added text. This mostly ends at the first letter.
    let added = edit.inserted.bytes().rev();
    let mut behind = added.chain(between.bytes().rev());
    if between.bytes().rev().all(|b| behind.next() == Some(b)) {
        edit.at = to;
        edit.inserted.insert_str(0, between);
        edit.inserted.truncate(edit.inserted.len() - between.len());
    }
}

/// Block sizes for [`common_prefix`] and [`common_suffix`]. Comparing two blocks is
/// one `memcmp`, which is fast. The search goes in large blocks up to the first
/// difference, then in small ones, and byte by byte only within the last 64. Why
/// these sizes: ADR-0125.
const COARSE_BLOCK: usize = 4096;
const FINE_BLOCK: usize = 64;

/// How many bytes two slices of the same length share at the start.
fn common_prefix(a: &[u8], b: &[u8]) -> usize {
    debug_assert_eq!(a.len(), b.len());
    let mut p = 0;
    for block in [COARSE_BLOCK, FINE_BLOCK] {
        while p + block <= a.len() && a[p..p + block] == b[p..p + block] {
            p += block;
        }
    }
    while p < a.len() && a[p] == b[p] {
        p += 1;
    }
    p
}

/// How many bytes two slices of the same length share at the end.
fn common_suffix(a: &[u8], b: &[u8]) -> usize {
    debug_assert_eq!(a.len(), b.len());
    let n = a.len();
    let mut s = 0;
    for block in [COARSE_BLOCK, FINE_BLOCK] {
        while s + block <= n && a[n - s - block..n - s] == b[n - s - block..n - s] {
            s += block;
        }
    }
    while s < n && a[n - 1 - s] == b[n - 1 - s] {
        s += 1;
    }
    s
}

/// How many undo steps are kept. After that the oldest ones are dropped (ADR-0124).
const MAX_UNDO: usize = 500;

/// One undo step: an [`Edit`] and a number that is never used again. The shell
/// remembers its replacements by it ([`crate::Document::next_steps`]). It stays the
/// same when more typing joins the step, and every new step gets a new one.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    edit: Edit,
    id: u64,
}

/// The undo and redo steps of one [`crate::Document`], or of one field of the find
/// bar (#224). Whether a text is saved is not known here: that is
/// [`crate::Document::dirty`], which compares the text (ADR-0019).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct History {
    /// Oldest at the front, newest at the back. A deque, because at [`MAX_UNDO`]
    /// the oldest is dropped from the front, once for each new step (ADR-0124).
    undo: VecDeque<Entry>,
    /// Only its end is ever used, so a `Vec` is enough.
    redo: Vec<Entry>,
    next_id: u64,
    /// Whether typing right behind the newest step may join it. An undo, a redo, a
    /// save, a deletion, a new line or a change by the core ends that (ADR-0024). So
    /// while this is set, the newest step is typing and no save has seen it.
    coalescible: bool,
}

impl History {
    /// An empty history.
    pub fn new() -> Self {
        History::default()
    }

    /// End the run of typing, so that what is typed next is a new step. A save does
    /// this, so that undo can stop at the saved text (ADR-0024).
    pub fn end_typing(&mut self) {
        self.coalescible = false;
    }

    /// Like the function [`diff`], for an edit that [`History::record`] gets next.
    /// `old` is the text after the newest step, and `new` is what stands there now instead
    /// of its bytes `part`.
    ///
    /// If a letter is typed right before the same letter, the texts do not tell which of
    /// the two is new, and `diff` takes the last one. So the newest step or this edit can
    /// be too far to the right. If they meet further left, they are moved there, and all
    /// the letters of a word join one step (#426).
    pub fn diff_as_typed(&mut self, old: &str, part: Range<usize>, new: &str) -> Option<Edit> {
        let start = part.start;
        let mut edit = diff(&old[part], new)?;
        edit.at += start;
        // Only typing is moved: Undo of anything else goes to where it was made
        // (ADR-0025).
        if self.coalescible
            && is_typing(&edit)
            && let Some(Entry { edit: top, .. }) = self.undo.back_mut()
        {
            let end = top.at + top.inserted.len();
            if end <= edit.at {
                move_left(&mut edit, end, old);
            } else if let Some(to) = edit.at.checked_sub(top.inserted.len()) {
                move_left(top, to, old);
            }
        }
        Some(edit)
    }

    /// Add an edit that comes from the editor, such as a typed letter or a paste. It
    /// joins the last step if it is more of the same typing (ADR-0024), and is a new
    /// step otherwise.
    pub fn record(&mut self, edit: Edit) {
        let typing = is_typing(&edit);
        match self.coalescible_top(&edit, typing) {
            // More of the same typing: add the new text to the step, without
            // copying it. There is nothing to redo, because an undo ends the run.
            Some(top) => top.edit.inserted.push_str(&edit.inserted),
            None => {
                self.record_alone(edit);
                // More typing can join it only if it is typing itself.
                self.coalescible = typing;
            }
        }
    }

    /// Add an edit that is not typing, such as a replacement. It is always a new step,
    /// and no typing joins it (ADR-0024). Like every new step, it clears the redo steps,
    /// and drops the oldest step when there are too many.
    pub fn record_alone(&mut self, edit: Edit) {
        self.redo.clear();
        let id = self.next_id;
        self.next_id += 1;
        self.undo.push_back(Entry { edit, id });
        self.coalescible = false;
        if self.undo.len() > MAX_UNDO {
            self.undo.pop_front();
        }
    }

    /// Take back the newest step. Returns the [`Edit`] the caller has to apply to
    /// the text, or `None` when there is nothing to undo.
    pub fn undo(&mut self) -> Option<Edit> {
        let entry = self.undo.pop_back()?;
        let inverse = entry.edit.invert();
        self.redo.push(entry);
        self.coalescible = false;
        Some(inverse)
    }

    /// Bring back the step that was undone last. Returns the [`Edit`] to apply, or
    /// `None` when there is nothing to redo.
    pub fn redo(&mut self) -> Option<Edit> {
        let entry = self.redo.pop()?;
        let forward = entry.edit.clone();
        self.undo.push_back(entry);
        self.coalescible = false;
        Some(forward)
    }

    /// The number of the step that the next undo takes back, and of the one that the next
    /// redo brings back.
    pub fn next_steps(&self) -> [Option<u64>; 2] {
        [self.undo.back(), self.redo.last()].map(|entry| entry.map(|entry| entry.id))
    }

    /// The step that `edit` should join, or `None` if it becomes a new one. Both
    /// must be typing without a line break, and `edit` must be right behind the step.
    fn coalescible_top(&mut self, edit: &Edit, typing: bool) -> Option<&mut Entry> {
        if !self.coalescible || !typing {
            return None;
        }
        self.undo
            .back_mut()
            .filter(|top| edit.at == top.edit.at + top.edit.inserted.len())
    }

    /// Current undo depth, for this module's tests.
    #[cfg(test)]
    pub(crate) fn undo_depth(&self) -> usize {
        self.undo.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    // ---- diff ----

    /// The simple `diff` that goes byte by byte (ADR-0137). `diff` must return the
    /// same for any input, also where a character must not be split and where the
    /// shared start and end would overlap.
    fn reference_diff(old: &str, new: &str) -> Option<Edit> {
        if old == new {
            return None;
        }
        let (ob, nb) = (old.as_bytes(), new.as_bytes());

        let max_pre = ob.len().min(nb.len());
        let mut p = 0;
        while p < max_pre && ob[p] == nb[p] {
            p += 1;
        }
        while p > 0 && !old.is_char_boundary(p) {
            p -= 1;
        }

        let max_suf = (ob.len() - p).min(nb.len() - p);
        let mut s = 0;
        while s < max_suf && ob[ob.len() - 1 - s] == nb[nb.len() - 1 - s] {
            s += 1;
        }
        while s > 0
            && (!old.is_char_boundary(old.len() - s) || !new.is_char_boundary(new.len() - s))
        {
            s -= 1;
        }

        Some(Edit {
            at: p,
            removed: old[p..old.len() - s].to_string(),
            inserted: new[p..new.len() - s].to_string(),
        })
    }

    /// `unit` repeated until it has at least `target` bytes, or nothing for an
    /// empty `unit`. Makes a shared start or end that is longer than a block.
    fn stretch(unit: &str, target: usize) -> String {
        unit.repeat(target / unit.len().max(1) + 1)
    }

    /// A mix of ASCII and characters of 2, 3 and 4 bytes. In `é` and `©` the last
    /// byte is the same although the characters differ, so the shared end stops
    /// inside them and has to be moved.
    fn seam_text(max: usize) -> impl Strategy<Value = String> {
        prop::collection::vec(
            prop_oneof![
                Just("a"),
                Just("b"),
                Just("\n"),
                Just("é"),
                Just("©"),
                Just("你"),
                Just("😀"),
            ],
            0..max,
        )
        .prop_map(|parts| parts.concat())
    }

    /// Lengths just below, at and just above the block sizes of 64 bytes and 4 KiB.
    fn block_straddling_len() -> impl Strategy<Value = usize> {
        prop_oneof![Just(0usize), 0usize..130, 4000usize..4200, 8100usize..8300,]
    }

    proptest! {
        /// `diff` returns the same as the version that goes byte by byte, for any
        /// two texts: equal, empty, with nothing in common, or with a shared start
        /// and end of any length around the block sizes. The changed part has
        /// characters that share some of their bytes (#126).
        #[test]
        fn chunked_diff_matches_the_reference(
            pre_unit in seam_text(6),
            pre_len in block_straddling_len(),
            old_mid in seam_text(6),
            new_mid in seam_text(6),
            suf_unit in seam_text(6),
            suf_len in block_straddling_len(),
        ) {
            let pre = stretch(&pre_unit, pre_len);
            let suf = stretch(&suf_unit, suf_len);
            let old = format!("{pre}{old_mid}{suf}");
            let new = format!("{pre}{new_mid}{suf}");
            let edit = diff(&old, &new);
            prop_assert_eq!(&edit, &reference_diff(&old, &new));
            prop_assert_eq!(diff(&new, &old), reference_diff(&new, &old));
            prop_assert_eq!(diff(&old, &old), None);
            prop_assert_eq!(diff(&new, &new), None);
            // `None` means the texts are equal. Otherwise the edit must turn `old`
            // into `new`.
            prop_assert_eq!(edit.is_none(), old == new);
            let mut buf = old.clone();
            if let Some(edit) = &edit {
                edit.apply(&mut buf);
            }
            prop_assert_eq!(buf, new);
        }
    }

    #[test]
    fn the_reference_diff_agrees_with_diff_on_every_hand_written_case() {
        // Every branch of the simple version must run each time, not only when the
        // random texts happen to reach it (ADR-0105). These are the cases that the
        // tests below check for `diff`.
        for (old, new) in [
            ("", ""),
            ("same", "same"),
            ("ab", "abc"),
            ("b", "ab"),
            ("cat", "carat"),
            ("abc", "ac"),
            ("cat", "cut"),
            ("abcXbc", "abc"),
            ("ab", "abab"),
            ("a😀b", "a🎉b"), // the emoji share their first bytes
            ("café", "cafe"),
            ("e", "e\u{0301}"),
            ("é", "©"), // different characters with the same last byte
            ("aéaa", "aèaa"),
            ("line1\nline2", "line1\nCHANGED\nline2"),
        ] {
            assert_eq!(
                diff(old, new),
                reference_diff(old, new),
                "{old:?} -> {new:?}"
            );
            assert_eq!(
                diff(new, old),
                reference_diff(new, old),
                "{new:?} -> {old:?}"
            );
        }
    }

    #[test]
    fn diff_narrows_to_the_byte_at_every_block_boundary() {
        // One changed byte at the start, in the middle and at the end, in texts
        // just shorter than, as long as and just longer than the blocks. The edit
        // must be that one character. This finds a search that goes past a block,
        // stops one too early or gets the last, shorter block wrong.
        for len in [
            1, 2, 63, 64, 65, 127, 128, 129, 4095, 4096, 4097, 4159, 4160, 4161, 8191, 8192, 8193,
            12_289,
        ] {
            let base: String = (0..len)
                .map(|i| char::from(b'a' + (i % 26) as u8))
                .collect();
            assert_eq!(diff(&base, &base), None, "len {len}: equal is None");
            for at in [0, len / 2, len - 1] {
                let mut changed = base.clone();
                changed.replace_range(at..at + 1, "Z");
                let expected = Some(Edit {
                    at,
                    removed: base[at..at + 1].to_string(),
                    inserted: "Z".into(),
                });
                assert_eq!(diff(&base, &changed), expected, "len {len}, change at {at}");
                assert_eq!(diff(&changed, &base), expected.map(|e| e.invert()));
                assert_eq!(
                    diff(&base, &changed),
                    reference_diff(&base, &changed),
                    "len {len}, change at {at}: disagrees with the byte loop"
                );
            }
            // Text added and text removed in the middle. The two texts then have
            // different lengths, so the search from the end starts at a different
            // place in each.
            let mut grown = base.clone();
            grown.insert_str(len / 2, "XY");
            assert_eq!(
                diff(&base, &grown),
                Some(Edit {
                    at: len / 2,
                    removed: String::new(),
                    inserted: "XY".into(),
                }),
                "len {len}: insertion"
            );
            assert_eq!(
                diff(&grown, &base),
                reference_diff(&grown, &base),
                "len {len}: deletion"
            );
        }
    }

    #[test]
    fn diff_of_equal_is_none() {
        assert_eq!(diff("same", "same"), None);
        assert_eq!(diff("", ""), None);
    }

    #[test]
    fn diff_pure_insertion_at_end() {
        assert_eq!(
            diff("ab", "abc"),
            Some(Edit {
                at: 2,
                removed: String::new(),
                inserted: "c".into()
            })
        );
    }

    #[test]
    fn diff_insertion_at_start_and_middle() {
        assert_eq!(
            diff("b", "ab"),
            Some(Edit {
                at: 0,
                removed: String::new(),
                inserted: "a".into()
            })
        );
        assert_eq!(
            diff("cat", "carat"),
            Some(Edit {
                at: 2,
                removed: String::new(),
                inserted: "ra".into()
            })
        );
    }

    #[test]
    fn diff_deletion_and_replacement() {
        assert_eq!(
            diff("abc", "ac"),
            Some(Edit {
                at: 1,
                removed: "b".into(),
                inserted: String::new()
            })
        );
        assert_eq!(
            diff("cat", "cut"),
            Some(Edit {
                at: 1,
                removed: "a".into(),
                inserted: "u".into()
            })
        );
    }

    #[test]
    fn diff_suffix_never_overlaps_the_prefix() {
        // The deleted text ends like the text before it. "abc|Xbc" and "abc" share
        // "abc" at the start and "bc" at the end, and those overlap. Without the
        // limit on the shared end, `diff` would slice `new[3..1]` and panic.
        assert_eq!(
            diff("abcXbc", "abc"),
            Some(Edit {
                at: 3,
                removed: "Xbc".into(),
                inserted: String::new()
            })
        );
        // The other way round: the added text repeats the start.
        assert_eq!(
            diff("ab", "abab"),
            Some(Edit {
                at: 2,
                removed: String::new(),
                inserted: "ab".into()
            })
        );
    }

    #[test]
    fn diff_respects_utf8_boundaries() {
        // The two emoji start with the same bytes. The edit must hold them whole.
        let d = diff("a😀b", "a🎉b").unwrap();
        assert_eq!(
            d,
            Edit {
                at: 1,
                removed: "😀".into(),
                inserted: "🎉".into()
            }
        );
        // é (2 bytes) becomes e (1 byte). Their last bytes differ, so there is no
        // shared end.
        let d = diff("café", "cafe").unwrap();
        assert_eq!(
            d,
            Edit {
                at: 3,
                removed: "é".into(),
                inserted: "e".into()
            }
        );
        // An accent added as a separate character.
        let d = diff("e", "e\u{0301}").unwrap();
        assert_eq!(d.at, 1);
        assert_eq!(d.inserted, "\u{0301}");
    }

    #[test]
    fn diff_backs_off_a_suffix_that_matches_mid_char() {
        // In all the cases above, the shared end already begins at a character
        // boundary. Here it does not, and has to be moved.
        //
        // 'é' is C3 A9 and '©' is C2 A9. The last byte is the same although the
        // characters differ, so there is no shared end, and neither character may
        // be split.
        assert_eq!("é".as_bytes(), &[0xC3, 0xA9]);
        assert_eq!("©".as_bytes(), &[0xC2, 0xA9]);
        assert_eq!(
            diff("é", "©"),
            Some(Edit {
                at: 0,
                removed: "é".into(),
                inserted: "©".into()
            }),
            "bytes that match only inside a character stay part of the change"
        );

        // 'é' (C3 A9) and 'è' (C3 A8) in a longer text. The shared end "aa" must
        // stay. If it were moved back too far, the edit would also hold the text
        // after the change.
        assert_eq!(
            diff("aéaa", "aèaa"),
            Some(Edit {
                at: 1,
                removed: "é".into(),
                inserted: "è".into()
            }),
            "whole characters at the end stay out of the change"
        );
    }

    #[test]
    fn apply_then_invert_round_trips() {
        for (old, new) in [
            ("", "hello"),
            ("hello", ""),
            ("cat", "cut"),
            ("a😀b", "a🎉bc"),
            ("line1\nline2", "line1\nCHANGED\nline2"),
        ] {
            let edit = diff(old, new).unwrap();
            let mut buf = old.to_string();
            edit.apply(&mut buf);
            assert_eq!(buf, new, "forward apply");
            edit.invert().apply(&mut buf);
            assert_eq!(buf, old, "inverse apply");
        }
    }

    // ---- History: undo / redo ----

    /// Change the text the way the core does: compare, record, and keep the new
    /// text.
    fn type_into(h: &mut History, content: &mut String, new: &str) {
        if let Some(edit) = h.diff_as_typed(content, 0..content.len(), new) {
            h.record(edit);
            *content = new.to_string();
        }
    }

    fn undo(h: &mut History, content: &mut String) -> bool {
        match h.undo() {
            Some(edit) => {
                edit.apply(content);
                true
            }
            None => false,
        }
    }

    fn redo(h: &mut History, content: &mut String) -> bool {
        match h.redo() {
            Some(edit) => {
                edit.apply(content);
                true
            }
            None => false,
        }
    }

    #[test]
    fn undo_redo_walks_content_back_and_forth() {
        let mut h = History::new();
        let mut c = String::new();
        type_into(&mut h, &mut c, "a");
        type_into(&mut h, &mut c, "ab");
        // End the run of typing, so that there are two undo steps.
        h.coalescible = false;
        type_into(&mut h, &mut c, "ab\n");
        type_into(&mut h, &mut c, "ab\nx");

        assert_eq!(c, "ab\nx");
        assert!(undo(&mut h, &mut c));
        assert_eq!(c, "ab\n");
        assert!(undo(&mut h, &mut c));
        assert_eq!(c, "ab");
        assert!(redo(&mut h, &mut c));
        assert_eq!(c, "ab\n");
        assert!(redo(&mut h, &mut c));
        assert_eq!(c, "ab\nx");
    }

    #[test]
    fn undo_and_redo_with_nothing_to_undo_or_redo_do_nothing() {
        let mut h = History::new();
        let mut c = String::new();
        assert!(!undo(&mut h, &mut c));
        assert!(!redo(&mut h, &mut c));
        assert_eq!(c, "");
    }

    #[test]
    fn letters_typed_one_after_the_other_are_one_step() {
        let mut h = History::new();
        let mut c = String::new();
        for word in ["h", "he", "hel", "hell", "hello"] {
            type_into(&mut h, &mut c, word);
        }
        assert_eq!(h.undo_depth(), 1, "one continuous run is one undo step");
        assert!(undo(&mut h, &mut c));
        assert_eq!(c, "", "a single undo removes the whole word");
    }

    /// Type `word` letter by letter at byte `at` of `text`, then undo and redo it.
    fn type_at(text: &str, at: usize, word: &str) {
        let mut h = History::new();
        let mut c = text.to_string();
        for (i, letter) in word.char_indices() {
            let mut new = c.clone();
            new.insert(at + i, letter);
            type_into(&mut h, &mut c, &new);
        }
        let typed = c.clone();
        assert_eq!(h.undo_depth(), 1, "{word:?} at {at} of {text:?}");
        undo(&mut h, &mut c);
        assert_eq!(c, text);
        redo(&mut h, &mut c);
        assert_eq!(c, typed);
    }

    #[test]
    fn typing_before_the_same_letters_is_one_step() {
        // Regression (#426): the text does not tell which of two spaces side by side is
        // the new one. The next letter then seemed to be at another place.
        type_at("The cat sat.", 7, " quickly");
        type_at("the cat", 0, "then ");
        // The first letter seems to be one place further right, the second one two.
        type_at("aba", 0, "ab");
        type_at("-----", 0, "- -");
        type_at("a é b", 1, " é è");
    }

    #[test]
    fn redo_of_a_moved_step_brings_back_what_was_pasted() {
        // Moving a step also turns its letters round, which one typed letter does not show.
        for [first, second, third] in [
            ["a", "aba", "abca"],      // the step before is moved
            ["aba", "xaba", "xababa"], // the new edit is moved
        ] {
            let mut h = History::new();
            let mut c = first.to_string();
            type_into(&mut h, &mut c, second);
            type_into(&mut h, &mut c, third);
            assert_eq!(h.undo_depth(), 1, "{third:?}");
            undo(&mut h, &mut c);
            assert_eq!(c, first);
            redo(&mut h, &mut c);
            assert_eq!(c, third);
        }
    }

    #[test]
    fn typing_at_another_place_is_another_step() {
        for (first, second) in [
            ("€aéé", "x€aéé"),   // before all of it
            ("€aéé", "€xaéé"),   // two bytes before that is the middle of the `€`
            ("a aéé", "aéa éé"), // the same letter, but not beside it
            ("€éa", "€éaé"),     // behind it, with another letter between them
        ] {
            let mut h = History::new();
            let mut c = first.replacen('é', "", 1);
            type_into(&mut h, &mut c, first);
            type_into(&mut h, &mut c, second);
            assert_eq!(h.undo_depth(), 2, "{first:?} to {second:?}");
            undo(&mut h, &mut c);
            assert_eq!(c, first);
        }
    }

    /// Only added text is moved (#426). A replacement moved left would take out other
    /// text than it did.
    #[test]
    fn a_replacement_is_never_moved() {
        for texts in [
            // The new step is a replacement, behind a typed letter.
            ["aZ", "baZ", "baa"],
            // The step before is one, behind the typed letter.
            ["aZ", "aa", "aba"],
        ] {
            let mut h = History::new();
            let mut c = texts[0].to_string();
            type_into(&mut h, &mut c, texts[1]);
            type_into(&mut h, &mut c, texts[2]);
            for want in [texts[1], texts[0]] {
                assert!(undo(&mut h, &mut c));
                assert_eq!(c, want, "{texts:?}");
            }
        }
    }

    #[test]
    fn a_new_line_stays_where_it_was_put() {
        // Regression (#426): Undo of it went back to the last typed letter, across all
        // the blank lines in between.
        let mut h = History::new();
        let mut c = "a\n\n\n".to_string();
        type_into(&mut h, &mut c, "as\n\n\n");
        type_into(&mut h, &mut c, "as\n\n\n\n");
        assert_eq!(h.undo().map(|edit| edit.at), Some(5));
    }

    #[test]
    fn a_newline_breaks_the_typing_run() {
        let mut h = History::new();
        let mut c = String::new();
        type_into(&mut h, &mut c, "hi");
        type_into(&mut h, &mut c, "hi\n"); // the new line ends the run
        type_into(&mut h, &mut c, "hi\nx");
        assert_eq!(h.undo_depth(), 3);
    }

    #[test]
    fn a_paste_with_a_line_break_joins_no_typing() {
        // Regression (#415): a single `\r` did not count as a line break, so one Undo
        // took back such a paste and the typing on both sides of it.
        for paste in ["one\ntwo", "one\rtwo", "\r"] {
            let mut h = History::new();
            let mut c = String::new();
            for typed in ["a", "b", paste, "c", "d"] {
                let next = format!("{c}{typed}");
                type_into(&mut h, &mut c, &next);
            }
            for want in [format!("ab{paste}"), "ab".into(), String::new()] {
                assert!(undo(&mut h, &mut c));
                assert_eq!(c, want, "{paste:?}");
            }
        }
    }

    #[test]
    fn a_deletion_is_its_own_step_and_ends_the_run_of_typing() {
        let mut h = History::new();
        let mut c = String::new();
        type_into(&mut h, &mut c, "abc");
        type_into(&mut h, &mut c, "ab"); // delete 'c'
        type_into(&mut h, &mut c, "abd"); // typing again starts a new step
        assert_eq!(h.undo_depth(), 3);
        // Also when what is deleted comes right behind what was typed.
        type_into(&mut h, &mut c, "Xabd");
        type_into(&mut h, &mut c, "Xbd");
        assert_eq!(h.undo_depth(), 5);
    }

    #[test]
    fn typing_after_an_undo_or_a_redo_is_a_new_step() {
        let mut h = History::new();
        let mut c = String::new();
        type_into(&mut h, &mut c, "\n");
        type_into(&mut h, &mut c, "\na");
        undo(&mut h, &mut c);
        type_into(&mut h, &mut c, "\nb");
        assert_eq!(h.undo_depth(), 2, "the \"b\" joined the line break");
        undo(&mut h, &mut c);
        redo(&mut h, &mut c);
        type_into(&mut h, &mut c, "\nbc");
        assert_eq!(h.undo_depth(), 3, "the \"c\" joined the \"b\"");
    }

    #[test]
    fn a_new_edit_after_undo_clears_the_redo_future() {
        let mut h = History::new();
        let mut c = String::new();
        type_into(&mut h, &mut c, "a");
        h.coalescible = false;
        type_into(&mut h, &mut c, "ab");
        undo(&mut h, &mut c); // back to "a", redo has "ab"
        assert_eq!(c, "a");
        type_into(&mut h, &mut c, "aX"); // type something else
        assert!(!redo(&mut h, &mut c), "there must be nothing left to redo");
        assert_eq!(c, "aX");
    }

    proptest! {
        /// Also where the word is made of the letters around it (#426).
        #[test]
        fn typing_a_word_anywhere_is_one_step(
            before in "[ab é]{0,6}",
            word in "[ab é]{1,6}",
            after in "[ab é]{0,6}",
        ) {
            type_at(&format!("{before}{after}"), before.len(), &word);
        }
    }

    #[test]
    fn typing_after_a_save_starts_a_new_step() {
        let mut h = History::new();
        let mut c = String::new();
        type_into(&mut h, &mut c, "ab");
        h.end_typing(); // as a save does
        type_into(&mut h, &mut c, "abc"); // right behind it, but the save is in between
        type_into(&mut h, &mut c, "abcd"); // joins the step after the save
        assert_eq!(h.undo_depth(), 2);
        undo(&mut h, &mut c);
        assert_eq!(c, "ab", "undo stops at the saved text");
    }

    #[test]
    fn more_typing_makes_the_step_longer_and_keeps_its_number() {
        // More typing makes the step longer but does not replace it: a step keeps
        // its number, and only the new letter is added.
        let mut h = History::new();
        let mut c = String::new();
        type_into(&mut h, &mut c, "a");
        let id = h.undo.back().expect("one step").id;
        type_into(&mut h, &mut c, "ab");
        type_into(&mut h, &mut c, "abc");
        let top = h.undo.back().expect("still one step");
        assert_eq!((top.id, top.edit.inserted.as_str()), (id, "abc"));
        assert_eq!(h.undo_depth(), 1);
        // Typing in another place must start a new step, even in the middle of a
        // run.
        type_into(&mut h, &mut c, "Xabc");
        assert_eq!(h.undo_depth(), 2);
    }

    // ---- History: depth cap ----

    #[test]
    fn the_undo_stack_drops_its_oldest_steps_at_the_limit() {
        let mut h = History::new();
        let mut c = String::new();
        // Each of these ends with a line break, so each is a separate step.
        for i in 0..(MAX_UNDO + 200) {
            let next = format!("{c}{i}\n");
            type_into(&mut h, &mut c, &next);
        }
        assert_eq!(h.undo_depth(), MAX_UNDO, "the number of steps has a limit");
        // The oldest steps were dropped. Undoing everything goes back MAX_UNDO
        // steps and stops there, before it reaches the start of the session.
        let mut undone = 0;
        while undo(&mut h, &mut c) {
            undone += 1;
        }
        assert_eq!(undone, MAX_UNDO);
        assert!(c.starts_with("0\n") && c.ends_with("199\n"), "{c:?}");
        assert_eq!(
            c.lines().count(),
            200,
            "the 200 steps that were dropped stay applied"
        );
    }
}
