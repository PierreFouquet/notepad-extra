//! Find, Replace and Go to line over a text (#33).
//!
//! The result depends only on the text, the pattern and the options (ADR-0004). The
//! current match is kept in [`crate::app`], which calls these functions when a
//! `Message` asks for it.
//!
//! Searching takes **linear time**, so no pattern can hang the app (ADR-0030).
//! The one exception is the option for backreferences and lookaround (ADR-0031): it uses
//! an engine that backtracks, and gives up after a limit (ADR-0355).

use std::borrow::Cow;
use std::cell::Cell;
use std::time::{Duration, Instant};

use regex::{Regex, RegexBuilder, Replacer};

use crate::history::{Edit, shared_start};

/// The byte range `[start, end)` of a match in the text (ADR-0138). Both ends are
/// always on UTF-8 character boundaries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Match {
    pub start: usize,
    pub end: usize,
}

impl Match {
    /// Whether the match is empty, as `a*` or `^` can give. A search that goes on
    /// from an empty match has to step over a character, or it finds the same one
    /// again.
    pub fn is_empty(self) -> bool {
        self.start == self.end
    }
}

/// How a pattern is read. These are the options in the find bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SearchOptions {
    /// `true` tells upper and lower case apart. `false`, the default, does not.
    pub case_sensitive: bool,
    /// Match whole words only: a match has to begin and end at the edge of a word.
    /// A word here is letters, digits and `_` in a row, not a word of
    /// [`crate::Document::word_count`]: `don` is found in `don't`, `你` not in `你好`.
    pub whole_word: bool,
    /// Read the pattern as a regular expression. Otherwise it is plain text, and
    /// every character stands for itself.
    pub regex: bool,
    /// With [`SearchOptions::regex`], the expression can also use backreferences such as `\1`
    /// and look around, as in `(?=…)`. The search can then give up, see [`Matcher::gave_up`]
    /// (ADR-0031, ADR-0355).
    pub backreferences: bool,
}

/// Why a pattern could not become a [`Matcher`]. Wrong input is normal here, so it
/// is an error to show in the find bar and not a panic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchError {
    /// The pattern is empty. That is no search at all, so it is not shown as an
    /// error (ADR-0033).
    EmptyPattern,
    /// The regex did not compile: wrong syntax, or larger than the limit.
    InvalidRegex(String),
}

impl std::fmt::Display for SearchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SearchError::EmptyPattern => write!(f, "empty search"),
            SearchError::InvalidRegex(msg) => write!(f, "invalid regex: {msg}"),
        }
    }
}

/// What [`Matcher::replace_next`] returns: the change, and where the replacement is in the
/// text after it, so that it can be selected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replacement {
    /// The bytes the replacement takes up in the new text.
    pub range: Match,
    /// The change: the match and what has taken its place, both without the start that they
    /// share. If they are equal, nothing is left of either.
    pub edit: Edit,
}

/// Whether each match of `pattern` is surely within one line and depends on nothing outside
/// it. Then the matches of a text are those of its lines, added up (ADR-0305). `has_cr` says
/// whether the text has a `\r`.
pub(crate) fn in_one_line(pattern: &str, options: SearchOptions, has_cr: bool) -> bool {
    if options.regex {
        !has_cr && !options.backreferences && stays_in_its_line(pattern)
    } else {
        !pattern.contains('\n')
    }
}

/// Whether the regular expression `pattern` surely matches no `\n` and looks no further than
/// the character beside a match. `false` means that it may. `pattern` is what the user typed,
/// without what [`Matcher::new`] puts around it.
fn stays_in_its_line(pattern: &str) -> bool {
    // Options and named groups, classes of all that is *not* something, and `[\t-z]`, the one
    // range that can start before the `\n`.
    if ["(?", "[^", "[:", r"\t-"]
        .iter()
        .any(|sign| pattern.contains(sign))
    {
        return false;
    }
    let mut chars = pattern.chars();
    while let Some(c) = chars.next() {
        let is_known = if c == '\\' {
            let known = |c: char| c.is_ascii_punctuation() || "bBdStw".contains(c);
            chars.next().is_some_and(known)
        } else {
            !c.is_control()
        };
        if !is_known {
            return false;
        }
    }
    true
}

/// A limit on the compiled pattern, so that one like `a{999999}{999999}` is refused
/// instead of eating the memory (ADR-0032).
const COMPILE_SIZE_LIMIT: usize = 1 << 20; // 1 MiB

/// How long a search of all matches with backreferences may take (ADR-0355).
const SEARCH_TIME: Duration = Duration::from_secs(2);

/// The steps that one look for a match with backreferences may take, besides one for each
/// byte of the text (ADR-0355).
const STEPS_PER_LOOK: usize = 1_000_000;

/// What runs a search: the second one only for [`SearchOptions::backreferences`].
#[derive(Debug, Clone)]
enum Engine {
    Linear(Regex),
    Backtracking(fancy_regex::Regex),
}

/// A compiled search. For a regular expression, a replacement can use groups such
/// as `$1`; for plain text it is inserted as it is.
///
/// No method gives or replaces an empty match inside a `\n\r` that is one line ending
/// (ADR-0134).
///
/// A search with backreferences can reach its limit. From then on the matcher finds and
/// replaces nothing, and [`Matcher::gave_up`] says so: what it returned before that is not
/// the whole answer.
#[derive(Debug, Clone)]
pub struct Matcher {
    re: Engine,
    expand: bool,
    gave_up: Cell<bool>,
}

impl Matcher {
    /// Compile `pattern`. An empty pattern, or a regex that does not compile, gives
    /// a [`SearchError`]. Never panics.
    pub fn new(pattern: &str, options: SearchOptions) -> Result<Matcher, SearchError> {
        Matcher::for_text(pattern, options, 0)
    }

    /// Like [`Matcher::new`], for a text of `len` bytes: with backreferences, one look for
    /// a match may take a step more for each of them.
    pub fn for_text(
        pattern: &str,
        options: SearchOptions,
        len: usize,
    ) -> Result<Matcher, SearchError> {
        if pattern.is_empty() {
            return Err(SearchError::EmptyPattern);
        }
        // Plain text: escape it, so that every character stands for itself. Regex:
        // put it in a group that captures nothing. Then `\b` applies to all of
        // `a|b`, and the user's own groups keep their numbers (`$1` is still their
        // first).
        let core = if options.regex {
            format!("(?:{pattern})")
        } else {
            regex::escape(pattern)
        };
        let full = if options.whole_word {
            format!(r"\b{core}\b")
        } else {
            core
        };
        let invalid = |e: String| SearchError::InvalidRegex(e);
        // `^` and `$` match at every line (ADR-0134), and a `\r` ends one too, also for
        // `.` (ADR-0223). Both engines are told the same.
        let re = if options.regex && options.backreferences {
            fancy_regex::RegexBuilder::new(&full)
                .case_insensitive(!options.case_sensitive)
                .multi_line(true)
                .crlf(true)
                .delegate_size_limit(COMPILE_SIZE_LIMIT)
                .backtrack_limit(STEPS_PER_LOOK.saturating_add(len))
                .build()
                .map(Engine::Backtracking)
                .map_err(|e| invalid(e.to_string()))?
        } else {
            RegexBuilder::new(&full)
                .case_insensitive(!options.case_sensitive)
                .multi_line(true)
                .crlf(true)
                .size_limit(COMPILE_SIZE_LIMIT)
                .build()
                .map(Engine::Linear)
                .map_err(|e| invalid(e.to_string()))?
        };
        Ok(Matcher {
            re,
            expand: options.regex,
            gave_up: Cell::new(false),
        })
    }

    /// Whether a search with backreferences has reached its limit (ADR-0355).
    pub fn gave_up(&self) -> bool {
        self.gave_up.get()
    }

    /// What one look of the backtracking engine has found. Its error is the limit.
    fn looked<T>(&self, found: fancy_regex::Result<Option<T>>) -> Option<T> {
        self.gave_up.set(self.gave_up.get() || found.is_err());
        found.ok().flatten()
    }

    /// The matches of the backtracking engine, up to where it gives up. The time is checked
    /// between two of them.
    fn in_time<'a, T: 'a>(
        &'a self,
        found: impl Iterator<Item = fancy_regex::Result<T>> + 'a,
    ) -> impl Iterator<Item = T> + 'a {
        let start = Instant::now();
        found.map_while(move |next| {
            let next = next.ok().filter(|_| start.elapsed() < SEARCH_TIME);
            self.gave_up.set(next.is_none());
            next
        })
    }

    /// The first match that starts at byte `from` or later. Any `from` is allowed:
    /// it is moved back to a character boundary inside the text.
    pub fn find_from(&self, text: &str, from: usize) -> Option<Match> {
        let mut from = floor_boundary(text, from);
        let mut lf_cr = LfCr::new(text);
        loop {
            if self.gave_up() {
                return None;
            }
            let found = match &self.re {
                Engine::Linear(re) => to_match(re.find_at(text, from)?),
                Engine::Backtracking(re) => {
                    to_fancy_match(self.looked(re.find_from_pos(text, from))?)
                }
            };
            if !lf_cr.holds(found) {
                return Some(found);
            }
            from = resume_after(text, found);
        }
    }

    /// The matches from first to last, without overlaps. Searching from a place in the
    /// middle of one can find a part of it, so what goes to the next or the previous
    /// match takes it from here (#231).
    pub fn matches<'a>(&'a self, text: &'a str) -> impl Iterator<Item = Match> + 'a {
        let mut lf_cr = LfCr::new(text);
        let all: Box<dyn Iterator<Item = Match> + 'a> = match &self.re {
            Engine::Linear(re) => Box::new(re.find_iter(text).map(to_match)),
            Engine::Backtracking(_) if self.gave_up() => Box::new(std::iter::empty()),
            Engine::Backtracking(re) => {
                Box::new(self.in_time(re.find_iter(text)).map(to_fancy_match))
            }
        };
        all.filter(move |&found| !lf_cr.holds(found))
    }

    /// How many matches there are, and which of them starts at byte `start`, counted
    /// from 1 (`0` when `start` is `None` or no match starts there), for "3 of 10" in
    /// the find bar. It gives both in one pass over the text.
    pub fn count_and_ordinal(&self, text: &str, start: Option<usize>) -> (usize, usize) {
        // The find bar needs both after every edit, so do not count twice (#126).
        let mut count = 0usize;
        let mut ordinal = 0usize;
        for m in self.matches(text) {
            count += 1;
            if start == Some(m.start) {
                ordinal = count;
            }
        }
        (count, ordinal)
    }

    /// Replace every match. Returns the new text and the number of replacements.
    /// For a regular expression, `replacement` can use groups (`$1`, `${name}`);
    /// for plain text it is inserted as it is.
    ///
    /// `selection` is any two offsets in `text`, and becomes the offsets of the same
    /// two places in the new text. A place inside a match goes behind its replacement.
    /// If only a match or a part of one is selected, both do, so that nothing is
    /// selected any more (#281).
    ///
    /// It takes one pass over the text (ADR-0136).
    pub fn replace_all(
        &self,
        text: &str,
        replacement: &str,
        selection: &mut (usize, usize),
    ) -> (String, usize) {
        let floor = |place| floor_boundary(text, place);
        *selection = (floor(selection.0), floor(selection.1));
        let mut expander = Expander {
            count: 0,
            old: *selection,
            new: selection,
            lf_cr: LfCr::new(text),
        };
        let out = match &self.re {
            Engine::Linear(re) => {
                let replacer = |caps: &regex::Captures| {
                    let mut new = String::new();
                    self.expand_into(caps, replacement, &mut new);
                    new
                };
                re.replace_all(text, LinearReplacer(&mut expander, replacer))
                    .into_owned()
            }
            Engine::Backtracking(re) => {
                let replacement = braced(replacement);
                let mut out = String::with_capacity(text.len());
                let mut copied = 0;
                for caps in self.in_time(re.captures_iter(text)) {
                    let m = to_fancy_match(caps.get(0).expect("group 0 always present on a match"));
                    out.push_str(&text[copied..m.start]);
                    copied = m.end;
                    expander.take(m, &mut out, |dst| {
                        caps.expand(&replacement, dst);
                    });
                }
                out.push_str(&text[copied..]);
                out
            }
        };
        (out, expander.count)
    }

    /// Replace the next match at byte `from` or later, or the first one in the text
    /// if there is none. Returns the edit that does it and where the replacement is then,
    /// or `None` if nothing matches.
    pub fn replace_next(&self, text: &str, from: usize, replacement: &str) -> Option<Replacement> {
        let found = self
            .find_from(text, from)
            .or_else(|| self.find_from(text, 0))?;
        // Again from where it starts, for its groups.
        let mut new = String::with_capacity(replacement.len());
        let Match { start, end } = match &self.re {
            Engine::Linear(re) => {
                let caps = re.captures_at(text, found.start)?;
                self.expand_into(&caps, replacement, &mut new);
                to_match(caps.get(0).expect("group 0 always present on a match"))
            }
            Engine::Backtracking(re) => {
                let caps = self.looked(re.captures_from_pos(text, found.start))?;
                caps.expand(&braced(replacement), &mut new);
                to_fancy_match(caps.get(0).expect("group 0 always present on a match"))
            }
        };
        let range = Match {
            start,
            end: start + new.len(),
        };
        // Without the start they share, `$0;` for a match over many lines changes only its
        // end. A shared end has to stay, because Undo puts the caret behind it (#520).
        let shared = shared_start(&text[start..end], &new);
        let edit = Edit {
            at: start + shared,
            removed: text[start + shared..end].to_string(),
            inserted: new.split_off(shared),
        };
        Some(Replacement { range, edit })
    }

    /// Write the replacement for one match into `dst`. Only a regular expression
    /// expands `$1`; in a plain text search a `$` is just a `$`.
    fn expand_into(&self, caps: &regex::Captures, replacement: &str, dst: &mut String) {
        if self.expand {
            caps.expand(replacement, dst);
        } else {
            dst.push_str(replacement);
        }
    }
}

/// `replacement` with braces around each name behind a `$`. Without them the backtracking
/// engine reads `$1é` as a group `1é`, and the other one as group 1 and an `é`.
fn braced<'a>(replacement: &'a str) -> Cow<'a, str> {
    if !replacement.contains('$') {
        return Cow::Borrowed(replacement);
    }
    let mut out = String::with_capacity(replacement.len() + 8);
    let mut rest = replacement;
    while let Some(at) = rest.find('$') {
        out.push_str(&rest[..=at]);
        rest = &rest[at + 1..];
        let name = rest
            .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .unwrap_or(rest.len());
        if name > 0 {
            out.extend(["{", &rest[..name], "}"]);
            rest = &rest[name..];
        } else if let Some(behind) = rest.strip_prefix('$') {
            out.push('$');
            rest = behind;
        }
    }
    out.push_str(rest);
    Cow::Owned(out)
}

/// Counts the replacements of [`Matcher::replace_all`] and moves the selection along
/// (ADR-0136).
struct Expander<'a> {
    count: usize,
    /// The selection in the old text.
    old: (usize, usize),
    /// Where it is in the new text, as far as that is written.
    new: &'a mut (usize, usize),
    lf_cr: LfCr<'a>,
}

impl Expander<'_> {
    /// Write the replacement for the match `m` into `dst`, the new text up to there.
    fn take(&mut self, m: Match, dst: &mut String, expand: impl FnOnce(&mut String)) {
        // It is empty, so writing nothing leaves the text as it is.
        if self.lf_cr.holds(m) {
            return;
        }
        self.count += 1;
        expand(dst);
        let (a, b) = self.old;
        let selects_this = a != b && m.start <= a.min(b) && a.max(b) <= m.end;
        let moved = |old: usize| dst.len() + old.saturating_sub(m.end);
        if a > m.start || selects_this {
            self.new.0 = moved(a);
        }
        if b > m.start || selects_this {
            self.new.1 = moved(b);
        }
    }
}

/// [`Expander`] for the linear engine, with what writes one replacement.
struct LinearReplacer<'a, 'b, F>(&'a mut Expander<'b>, F);

impl<F: Fn(&regex::Captures<'_>) -> String> Replacer for LinearReplacer<'_, '_, F> {
    fn replace_append(&mut self, caps: &regex::Captures<'_>, dst: &mut String) {
        let m = to_match(caps.get(0).expect("group 0 always present on a match"));
        let LinearReplacer(expander, replacement) = self;
        expander.take(m, dst, |dst| dst.push_str(&replacement(caps)));
    }
}

/// Finds the empty matches that lie inside a `\n\r` that is one line ending, which the
/// `regex` crate takes for two (ADR-0134). Line endings are read from left to right, as
/// the editor reads a file: in `\r\n\r\n` there is no `\n\r`, and in `\n\r\n` no `\r\n`.
struct LfCr<'a> {
    text: &'a [u8],
    /// Where the last ending that was looked at begins, or the text.
    ending: usize,
}

impl<'a> LfCr<'a> {
    fn new(text: &'a str) -> Self {
        LfCr {
            text: text.as_bytes(),
            ending: 0,
        }
    }

    /// Whether `m` is empty and inside such an ending. It has to be asked with matches from
    /// first to last. Then all calls together walk through the text at most once.
    fn holds(&mut self, m: Match) -> bool {
        let Some(lf) = m.start.checked_sub(1) else {
            return false;
        };
        if !m.is_empty() || !self.text[lf..].starts_with(b"\n\r") {
            return false;
        }
        // Where `\n` and `\r` take turns, they pair up from the first of them. So it
        // depends on whether that one is a `\n`.
        let mut first = lf;
        while first > self.ending && matches!(&self.text[first - 1..=first], b"\r\n" | b"\n\r") {
            first -= 1;
        }
        let inside = self.text[first] == b'\n';
        self.ending = if inside { lf } else { lf - 1 };
        inside
    }
}

/// Where to go on searching after `m`. That is its end, or one character further
/// for an empty match, which would otherwise be found again forever.
pub fn resume_after(text: &str, m: Match) -> usize {
    if m.is_empty() {
        boundary_after(text, m.start)
    } else {
        m.end
    }
}

/// The number of lines in `text`: one more than it has `\n`. An empty text has one
/// line, and a `\n` at the end starts one more, empty line, because the caret can
/// go there.
///
/// It costs O(length of the text). For a document,
/// [`crate::Document::line_count`] has the number ready (#126).
pub fn line_count(text: &str) -> usize {
    count_newlines(text.as_bytes()) + 1
}

/// Block size for [`count_newlines`] and [`goto_line_offset`]. It must not be more
/// than 255, or the `u8` that counts a block can overflow. The `u8` is what lets
/// the compiler handle many bytes at once (ADR-0135).
const NEWLINE_BLOCK: usize = 128;

/// Count the `\n` in `block`, which may hold at most [`NEWLINE_BLOCK`] bytes.
fn newlines_in_block(block: &[u8]) -> usize {
    debug_assert!(block.len() <= NEWLINE_BLOCK);
    let mut tally = 0u8;
    for &b in block {
        tally += u8::from(b == b'\n');
    }
    usize::from(tally)
}

/// Count the `\n` in `bytes`. Why in blocks, and not with a plain loop or `memchr`:
/// ADR-0135.
fn count_newlines(bytes: &[u8]) -> usize {
    bytes.chunks(NEWLINE_BLOCK).map(newlines_in_block).sum()
}

/// The byte offset where `line` starts, counted from 1. Line 0 gives the first
/// line, and a number that is too large gives the last one. The offset is always on
/// a character boundary.
///
/// It reads the text up to that line. For a document,
/// [`crate::Document::line_start`] has the offset ready, but counts the lines from 0
/// (#126).
pub fn goto_line_offset(text: &str, line: usize) -> usize {
    let line = line.max(1);
    if line == 1 {
        return 0;
    }
    let want = line - 1; // how many `\n` come before the line
    let bytes = text.as_bytes();
    let mut seen = 0usize;
    let mut pos = 0usize;
    // The last block with a `\n`, in case there are not enough lines.
    let mut last_with_newline: Option<(usize, &[u8])> = None;
    // Whole blocks are only counted. Just the block with the right `\n` is searched
    // byte by byte (ADR-0135).
    for block in bytes.chunks(NEWLINE_BLOCK) {
        let n = newlines_in_block(block);
        if seen + n >= want {
            // The `\n` we want is in this block: find it.
            let mut need = want - seen;
            for (i, &b) in block.iter().enumerate() {
                if b == b'\n' {
                    need -= 1;
                    if need == 0 {
                        return pos + i + 1;
                    }
                }
            }
        }
        if n > 0 {
            last_with_newline = Some((pos, block));
        }
        seen += n;
        pos += block.len();
    }
    // There are fewer lines than asked for, so return the start of the last one:
    // just after the last `\n`, or 0 when there is none.
    last_with_newline.map_or(0, |(start, block)| {
        let last = block
            .iter()
            .rposition(|&b| b == b'\n')
            .expect("block was recorded as holding a newline");
        start + last + 1
    })
}

/// The 0-based line and byte column of `offset` in `text`. An offset past the end
/// or inside a character is moved back to a valid one.
///
/// It costs O(length of the text). For a document,
/// [`crate::Document::line_col_of`] is faster, O(log lines) (#126).
pub fn line_col_of(text: &str, offset: usize) -> (usize, usize) {
    let offset = floor_boundary(text, offset);
    let prefix = &text[..offset];
    // Two quick steps: count the `\n` in blocks, then `rfind` looks back over the
    // last line only.
    let line = count_newlines(prefix.as_bytes());
    let line_start = prefix.rfind('\n').map_or(0, |i| i + 1);
    (line, offset - line_start)
}

/// The byte offset of a 0-based `line` and byte `column`, the reverse of
/// [`line_col_of`]. Any numbers are allowed: the result is always a valid offset,
/// and the column never reaches into the next line.
///
/// It costs O(length of the text). For a document,
/// [`crate::Document::offset_at`] is O(1) (#126).
pub fn offset_at(text: &str, line: usize, column: usize) -> usize {
    let line_start = goto_line_offset(text, line.saturating_add(1));
    let line_end = text[line_start..]
        .find('\n')
        .map_or(text.len(), |i| line_start + i);
    floor_boundary(text, line_start.saturating_add(column).min(line_end))
}

fn to_fancy_match(m: fancy_regex::Match) -> Match {
    Match {
        start: m.start(),
        end: m.end(),
    }
}

fn to_match(m: regex::Match) -> Match {
    Match {
        start: m.start(),
        end: m.end(),
    }
}

/// Move `i` back to the nearest character boundary, or to the end of the text if it
/// is past it. After that it is safe to slice at `i` or to search from it. Used for
/// every offset that comes from the editor.
pub(crate) fn floor_boundary(text: &str, i: usize) -> usize {
    if i >= text.len() {
        return text.len();
    }
    let mut i = i;
    while i > 0 && !text.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// The next character boundary after `i`, or the end of the text.
fn boundary_after(text: &str, i: usize) -> usize {
    if i >= text.len() {
        return text.len();
    }
    let mut j = i + 1;
    while j < text.len() && !text.is_char_boundary(j) {
        j += 1;
    }
    j
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn opts(case_sensitive: bool, whole_word: bool, regex: bool) -> SearchOptions {
        SearchOptions {
            case_sensitive,
            whole_word,
            regex,
            ..SearchOptions::default()
        }
    }

    /// The engine of a search without backreferences.
    fn linear(m: &Matcher) -> &Regex {
        match &m.re {
            Engine::Linear(re) => re,
            Engine::Backtracking(_) => panic!("no backreferences"),
        }
    }

    fn literal(pattern: &str) -> Matcher {
        Matcher::new(pattern, SearchOptions::default()).expect("compiles")
    }

    /// `text` after this replacement.
    fn replaced(text: &str, replacement: &Replacement) -> String {
        let mut text = text.to_string();
        replacement.edit.apply(&mut text);
        text
    }

    /// All matches in a list.
    fn find_all(m: &Matcher, text: &str) -> Vec<Match> {
        m.matches(text).collect()
    }

    // ---- compilation & errors ------------------------------------------------

    #[test]
    fn empty_pattern_is_a_named_error() {
        let err = Matcher::new("", SearchOptions::default()).unwrap_err();
        assert_eq!(err, SearchError::EmptyPattern);
        assert_eq!(err.to_string(), "empty search");
    }

    #[test]
    fn invalid_regex_gives_an_error_and_does_not_panic() {
        let err = Matcher::new("(unclosed", opts(false, false, true)).unwrap_err();
        match &err {
            SearchError::InvalidRegex(msg) => assert!(!msg.is_empty()),
            other => panic!("expected InvalidRegex, got {other:?}"),
        }
        assert!(err.to_string().starts_with("invalid regex:"));
    }

    #[test]
    fn a_regex_stays_in_its_line_only_if_that_is_certain() {
        for pattern in [
            r"\d+",
            "foo|bar",
            "^#",
            "a.*b",
            r"\bfn \w+\(",
            ";$",
            "[a-z]+",
            r"\S+",
            r"[ \t]",
            "é{2}",
        ] {
            assert!(stays_in_its_line(pattern), "{pattern}");
        }
        for pattern in [
            r"\s+",
            r"\W",
            r"\D",
            "[^x]",
            "[[:^alpha:]]",
            r"\PL",
            "(?s).",
            r"\A",
            r"\z",
            r"\n",
            r"\x0a",
            "a\nb",
            "a\tb",
            r"[\t-z]",
            r"[\t-~]",
            r"a\",
        ] {
            assert!(!stays_in_its_line(pattern), "{pattern}");
        }
        // With backreferences, every edit searches the whole text again (ADR-0355).
        let options = SearchOptions {
            backreferences: true,
            ..opts(false, false, true)
        };
        assert!(!in_one_line("a", options, false));
        assert!(in_one_line("a", opts(false, false, true), false));
    }

    /// Patterns without backreferences or looking around, which both engines read alike.
    const FOR_BOTH: [&str; 11] = [
        "a+", "a*", "b?", ".", "[^a]", r"\b", "^", "$", "^$", "(a)|b", r"\s+",
    ];

    /// The matches and what `All` makes of the text, with the engine of `backreferences`.
    /// The look ahead that is always true makes that one backtrack.
    fn results(text: &str, pattern: &str, backreferences: bool) -> (Vec<Match>, String) {
        let pattern = if backreferences {
            format!(r"(?!\x00){pattern}")
        } else {
            pattern.to_string()
        };
        let options = SearchOptions {
            backreferences,
            ..opts(false, false, true)
        };
        let m = Matcher::new(&pattern, options).expect("compiles");
        let found = m.matches(text).collect();
        let (new, _) = m.replace_all(text, "<$0$1>", &mut (0, 0));
        assert!(!m.gave_up());
        (found, new)
    }

    #[test]
    fn both_engines_agree_on_line_endings_and_empty_matches() {
        for pattern in FOR_BOTH {
            let text = "ab a\r\n\n\rb\n\r\rÉa\n";
            assert_eq!(
                results(text, pattern, true),
                results(text, pattern, false),
                "{pattern:?}"
            );
        }
    }

    /// `\1` and `é` behind it are a group and a letter for both engines.
    #[test]
    fn a_replacement_is_read_alike_with_and_without_backreferences() {
        let templates = [
            "$1é",
            "$1a",
            "${1}a",
            "$$1",
            "$$$1",
            "$",
            "a$",
            "$-",
            "$9",
            "$name!",
            "${name}é",
            "${",
            "é$0",
        ];
        for replacement in templates {
            let new = |backreferences| {
                let options = SearchOptions {
                    backreferences,
                    ..opts(false, false, true)
                };
                let pattern = r"(?!\x00)(?<name>b)";
                let pattern = if backreferences {
                    pattern
                } else {
                    "(?<name>b)"
                };
                let m = Matcher::new(pattern, options).expect("compiles");
                let all = m.replace_all("abc", replacement, &mut (0, 0)).0;
                let next = m.replace_next("abc", 0, replacement).expect("a match");
                assert_eq!(replaced("abc", &next), all, "{replacement}");
                all
            };
            assert_eq!(new(true), new(false), "{replacement}");
        }
    }

    #[test]
    fn literal_mode_escapes_metacharacters() {
        // As plain text, `a.c` must not match `abc`, only "a.c".
        let m = literal("a.c");
        assert_eq!(find_all(&m, "abc a.c"), vec![Match { start: 4, end: 7 }]);
    }

    #[test]
    fn huge_pattern_hits_the_size_limit_gracefully() {
        // A pattern larger than COMPILE_SIZE_LIMIT must be refused, without eating
        // the memory or a panic.
        let err = Matcher::new(r"a{100000}{100000}", opts(true, false, true)).unwrap_err();
        assert!(matches!(err, SearchError::InvalidRegex(_)));
    }

    // ---- finding -------------------------------------------------------------

    #[test]
    fn case_insensitive_is_the_default() {
        let m = literal("foo");
        assert_eq!(m.matches("Foo FOO foo").count(), 3);
        let sensitive = Matcher::new("foo", opts(true, false, false)).unwrap();
        assert_eq!(sensitive.matches("Foo FOO foo").count(), 1);
    }

    #[test]
    fn whole_word_only_matches_bounded_words() {
        let m = Matcher::new("cat", opts(false, true, false)).unwrap();
        assert_eq!(m.matches("cat category concat cat!").count(), 2); // "cat" and "cat!"
        // Both ends count for every choice in a regex.
        let m = Matcher::new("cat|dog", opts(false, true, true)).unwrap();
        assert_eq!(m.matches("cat category hotdog dog").count(), 2);
    }

    #[test]
    fn find_from_and_next_walk_forward() {
        let m = literal("ab");
        let text = "ab_ab_ab";
        let first = m.find_from(text, 0).unwrap();
        assert_eq!(first, Match { start: 0, end: 2 });
        let second = m.find_from(text, resume_after(text, first)).unwrap();
        assert_eq!(second, Match { start: 3, end: 5 });
    }

    #[test]
    fn no_match_returns_none_everywhere() {
        let m = literal("zzz");
        assert_eq!(m.find_from("abc", 0), None);
        assert_eq!(m.matches("abc").count(), 0);
        assert_eq!(m.count_and_ordinal("abc", Some(0)), (0, 0));
    }

    #[test]
    fn count_and_ordinal_reports_both_in_one_pass() {
        let m = literal("x");
        let text = "x_x_x"; // matches at 0, 2, 4
        assert_eq!(m.count_and_ordinal(text, Some(0)), (3, 1)); // first
        assert_eq!(m.count_and_ordinal(text, Some(2)), (3, 2)); // middle
        assert_eq!(m.count_and_ordinal(text, Some(4)), (3, 3)); // last
        assert_eq!(m.count_and_ordinal(text, Some(1)), (3, 0)); // not a match start
        assert_eq!(m.count_and_ordinal(text, None), (3, 0)); // no current match
        assert_eq!(m.count_and_ordinal("abc", Some(0)), (0, 0)); // no matches at all
        assert_eq!(literal("zzz").count_and_ordinal("", None), (0, 0));
        // The simple version that the random test compares with (ADR-0105).
        for start in 0..=text.len() {
            let ordinal = reference::ordinal_of(&m, text, start);
            assert_eq!(m.count_and_ordinal(text, Some(start)), (3, ordinal));
        }
    }

    #[test]
    fn count_and_ordinal_handles_empty_matches() {
        // `a*` gives an empty match at 0, "aa" at 1..3 and an empty match at 4.
        // There is none at 3, because the engine reports no empty match where the
        // last match ended. That makes three matches with different starts, each
        // with its own number.
        let m = Matcher::new("a*", opts(false, false, true)).unwrap();
        let text = "xaax";
        assert_eq!(
            find_all(&m, text),
            vec![
                Match { start: 0, end: 0 },
                Match { start: 1, end: 3 },
                Match { start: 4, end: 4 },
            ]
        );
        assert_eq!(m.count_and_ordinal(text, Some(0)), (3, 1)); // the first one is empty
        assert_eq!(m.count_and_ordinal(text, Some(1)), (3, 2));
        assert_eq!(m.count_and_ordinal(text, Some(4)), (3, 3)); // the last one is empty
        // Byte 2 is inside "aa" and byte 3 is its end. No match starts at either.
        assert_eq!(m.count_and_ordinal(text, Some(2)), (3, 0));
        assert_eq!(m.count_and_ordinal(text, Some(3)), (3, 0));
    }

    #[test]
    fn resume_after_an_empty_match_lands_on_a_char_boundary() {
        // The next test has only ASCII, where `start + 1` is always a boundary.
        // With a character of several bytes it may not be. An offset inside a
        // character would be moved back to `start` by `find_from`, and the same
        // empty match would be found forever.
        //
        // "xéx" = 78 | C3 A9 | 78. The boundaries are 0, 1, 3 and 4; byte 2 is
        // inside 'é'.
        let text = "xéx";
        assert!(!text.is_char_boundary(2), "byte 2 is mid-'é'");

        let empty_at_1 = Match { start: 1, end: 1 };
        assert_eq!(
            resume_after(text, empty_at_1),
            3,
            "must skip 'é' whole, not stop at the continuation byte"
        );

        // After a match that is not empty, the search goes on at its end.
        assert_eq!(resume_after(text, Match { start: 1, end: 3 }), 3);

        // Stepping through the text comes to an end and does not get stuck on 'é'.
        // `a*` matches at every boundary, so `find_from` always finds something.
        // The loop ends at the end of the text, where stepping no longer gets any
        // further.
        let m = Matcher::new("a*", opts(false, false, true)).unwrap();
        let mut cursor = 0;
        let mut seen = Vec::new();
        for _ in 0..20 {
            let hit = m.find_from(text, cursor).expect("`a*` always matches");
            seen.push(hit.start);
            let next = resume_after(text, hit);
            if next == cursor {
                break; // the empty match at the end of the text
            }
            cursor = next;
        }
        assert_eq!(seen, vec![0, 1, 3, 4], "each boundary visited exactly once");
    }

    #[test]
    fn empty_match_navigation_makes_progress() {
        // `a*` matches "aa", and gives an empty match at every other place. Going
        // forwards must visit each place once and stop at the end, and not get
        // stuck on an empty match.
        let m = Matcher::new("a*", opts(false, false, true)).unwrap();
        let text = "xaax";
        let mut cursor = 0;
        let mut starts = Vec::new();
        for _ in 0..20 {
            let Some(hit) = m.find_from(text, cursor) else {
                break;
            };
            starts.push(hit.start);
            let next = resume_after(text, hit);
            if next == cursor {
                break; // the empty match at the end of the text
            }
            assert!(next > cursor, "cursor must advance: {cursor} -> {next}");
            cursor = next;
        }
        assert_eq!(starts, vec![0, 1, 3, 4]);
    }

    #[test]
    fn regex_anchors_are_per_line() {
        // multi_line(true): `^` matches at the start of every line.
        let m = Matcher::new("^b", opts(false, false, true)).unwrap();
        assert_eq!(
            find_all(&m, "a\nb\nb"),
            vec![Match { start: 2, end: 3 }, Match { start: 4, end: 5 },]
        );
    }

    #[test]
    fn a_single_cr_ends_a_line_in_a_regex() {
        let find = |pattern, text| {
            let m = Matcher::new(pattern, opts(false, false, true)).unwrap();
            let hits = find_all(&m, text);
            hits.iter().map(|h| (h.start, h.end)).collect::<Vec<_>>()
        };
        let cr = "one\rtwo\rthree";
        assert_eq!(find("^two", cr), [(4, 7)]);
        assert_eq!(find("one$", cr), [(0, 3)]);
        assert_eq!(find("o.*", cr), [(0, 3), (6, 7)]);
        // `\r\n` is one ending: nothing is between the two.
        assert_eq!(find("one$", "one\r\ntwo"), [(0, 3)]);
        assert_eq!(find("^|$", "a\r\nb"), [(0, 0), (1, 1), (3, 3), (4, 4)]);
    }

    /// The starts of the matches of `^$`, after checking that all ways to search agree.
    fn empty_lines(text: &str) -> Vec<usize> {
        let m = Matcher::new("^$", opts(false, false, true)).unwrap();
        let starts: Vec<_> = find_all(&m, text).iter().map(|h| h.start).collect();
        for from in 0..=text.len() {
            let next = starts.iter().copied().find(|&start| start >= from);
            assert_eq!(m.find_from(text, from).map(|h| h.start), next, "{from}");
        }
        for (i, &start) in starts.iter().enumerate() {
            let want = (starts.len(), i + 1);
            assert_eq!(m.count_and_ordinal(text, Some(start)), want);
        }
        let (out, n) = m.replace_all(text, "X", &mut (0, 0));
        assert_eq!(n, starts.len());
        let mut want = text.to_string();
        for &start in starts.iter().rev() {
            want.insert(start, 'X');
        }
        assert_eq!(out, want);
        starts
    }

    #[test]
    fn an_lf_cr_is_one_line_ending_in_a_regex() {
        // The file of the issue has one empty line, the last.
        assert_eq!(empty_lines("one\n\rtwo\n\r"), [10]);
        // Two endings have an empty line between them, and `\r\n` goes first.
        assert_eq!(empty_lines("\r\n\r\n\r\n"), [0, 2, 4, 6]);
        // Twice `\n\r`, which no opened file holds, because opening turns `\r\n` into `\n`.
        // The editor has an empty line at 2 too. The engine takes the `\r` and the `\n` around
        // that place for one ending, and finds nothing there.
        assert_eq!(empty_lines("\n\r\n\r"), [0, 4]);
        // `\n\r`, then `\n`, as after Enter at the start of a line. Here too the engine does
        // not see the empty line between them.
        assert!(empty_lines("a\n\r\nb").is_empty());
        // `\r\n`, then `\r`.
        assert_eq!(empty_lines("a\r\n\rb"), [3]);
        // `\n`, then `\n\r`.
        assert_eq!(empty_lines("a\n\n\rb"), [2]);
        // `\r`, `\r`, and no ending before or behind them.
        assert_eq!(empty_lines("\r\r"), [0, 1, 2]);
    }

    #[test]
    fn a_match_that_is_not_empty_stays_inside_an_lf_cr() {
        let m = Matcher::new("\r", opts(false, false, true)).unwrap();
        assert_eq!(find_all(&m, "a\n\rb"), [Match { start: 2, end: 3 }]);
        // An end of the selection behind the place that is left out moves along as before.
        let m = Matcher::new("^", opts(false, false, true)).unwrap();
        let mut selection = (3, 4);
        let (out, n) = m.replace_all("a\n\rb\n", "> ", &mut selection);
        assert_eq!((&*out, n), ("> a\n\r> b\n> ", 3));
        assert_eq!(selection, (5, 8));
    }

    #[test]
    fn replace_next_passes_over_the_middle_of_an_lf_cr() {
        let m = Matcher::new("^", opts(false, false, true)).unwrap();
        let rep = m.replace_next("a\n\rb", 2, "> ").unwrap();
        let new = replaced("a\n\rb", &rep);
        assert_eq!((&*new, rep.range.start), ("a\n\r> b", 3));
        let m = Matcher::new("^$", opts(false, false, true)).unwrap();
        assert_eq!(m.replace_next("a\n\rb", 0, "X"), None);
    }

    #[test]
    fn unicode_matches_on_char_boundaries() {
        let m = literal("é");
        let text = "café éclair"; // 'é' is two bytes
        let hits = find_all(&m, text);
        assert_eq!(hits.len(), 2);
        for h in hits {
            assert!(text.is_char_boundary(h.start) && text.is_char_boundary(h.end));
        }
    }

    // ---- replacing -----------------------------------------------------------

    #[test]
    fn replace_all_counts_and_rewrites() {
        let m = literal("cat");
        let (out, n) = m.replace_all("cat cat dog", "dog", &mut (0, 0));
        assert_eq!(out, "dog dog dog");
        assert_eq!(n, 2);
    }

    #[test]
    fn replace_all_without_a_match_changes_nothing() {
        let m = literal("zzz");
        let (out, n) = m.replace_all("abc", "x", &mut (0, 0));
        assert_eq!(out, "abc");
        assert_eq!(n, 0);
    }

    #[test]
    fn replace_all_moves_the_selection_along() {
        // "cat" is at 0..3, 7..10 and 17..20.
        let text = "cat é cat is no cat";
        let m = literal("cat");
        for (selection, replacement, want) in [
            // Beside the matches, both ends move along, in either order.
            ((3, 7), "ox", (2, 6)),
            ((11, 13), "tiger", (15, 17)),
            ((13, 11), "tiger", (17, 15)),
            // Around matches, it covers what took their place.
            ((0, 20), "ox", (0, 17)),
            ((3, 10), "ox", (2, 8)),
            // An end inside a match goes behind its replacement.
            ((4, 9), "ox", (3, 8)),
            ((18, 11), "ox", (17, 9)),
            // Of a match alone, or a part of one, nothing stays selected.
            ((7, 10), "ox", (8, 8)),
            ((10, 7), "ox", (8, 8)),
            ((7, 8), "ox", (8, 8)),
            // A caret beside a match stays on its side.
            ((7, 7), "ox", (6, 6)),
            ((10, 10), "ox", (8, 8)),
            // Any offset is allowed, also inside the "é" and past the end.
            ((5, 999), "ox", (3, 17)),
        ] {
            let mut moved = selection;
            let (out, _) = m.replace_all(text, replacement, &mut moved);
            assert_eq!(moved, want, "{selection:?} in {out:?}");
        }
    }

    #[test]
    fn regex_replace_expands_groups() {
        let m = Matcher::new(r"(\w+)@(\w+)", opts(false, false, true)).unwrap();
        let (out, n) = m.replace_all("a@b c@d", "$2.$1", &mut (0, 0));
        assert_eq!(out, "b.a d.c");
        assert_eq!(n, 2);
    }

    #[test]
    fn literal_replace_does_not_expand_dollar() {
        // In a plain text search, `$1` must be inserted as it is.
        let m = literal("x");
        let (out, _) = m.replace_all("x", "$1", &mut (0, 0));
        assert_eq!(out, "$1");
    }

    #[test]
    fn replace_next_replaces_one_and_reports_range() {
        let m = literal("ab");
        let r = m.replace_next("ab_ab", 0, "Z").unwrap();
        let new = replaced("ab_ab", &r);
        assert_eq!(new, "Z_ab");
        assert_eq!(r.range, Match { start: 0, end: 1 });
        // Going on from the reported range finds the second one.
        let r2 = m.replace_next(&new, r.range.end, "Z").unwrap();
        assert_eq!(replaced(&new, &r2), "Z_Z");
    }

    #[test]
    fn replace_next_leaves_out_only_the_start_that_the_replacement_shares() {
        // A match over many lines must not be coloured and stored anew for one letter at its
        // end (#520). What the ends share stays, and no character is split.
        for (text, query, replacement, at, removed, inserted) in [
            ("a\nb\n", "(?s).+", "$0;", 4, "", ";"),
            ("a\nb", "(?s).+", ";$0", 0, "a\nb", ";a\nb"),
            ("xab", "(a)(b)", "$1$1", 2, "b", "a"),
            ("xé", "é", "è", 1, "é", "è"),
            ("xab", "ab", "$0", 3, "", ""),
        ] {
            let m = Matcher::new(query, opts(true, false, true)).unwrap();
            let edit = m.replace_next(text, 0, replacement).unwrap().edit;
            assert_eq!(
                (edit.at, &*edit.removed, &*edit.inserted),
                (at, removed, inserted),
                "{text:?} {query} {replacement}"
            );
        }
    }

    #[test]
    fn replace_next_wraps_to_the_top() {
        let m = literal("ab");
        // Starting after the only match, the search wraps around and still replaces
        // it.
        let r = m.replace_next("ab", 10, "Z").unwrap();
        assert_eq!(replaced("ab", &r), "Z");
    }

    #[test]
    fn replace_next_no_match_is_none() {
        let m = literal("zzz");
        assert!(m.replace_next("abc", 0, "x").is_none());
    }

    // ---- go-to-line & line counting -----------------------------------------

    #[test]
    fn goto_line_clamps_both_ends() {
        let text = "one\ntwo\nthree";
        assert_eq!(goto_line_offset(text, 1), 0);
        assert_eq!(goto_line_offset(text, 2), 4);
        assert_eq!(goto_line_offset(text, 3), 8);
        assert_eq!(goto_line_offset(text, 0), 0); // too small: first line
        assert_eq!(goto_line_offset(text, 999), 8); // too large: start of the last line
    }

    #[test]
    fn goto_and_line_count_treat_trailing_newline_as_a_line() {
        assert_eq!(line_count(""), 1);
        assert_eq!(line_count("a"), 1);
        assert_eq!(line_count("a\n"), 2);
        assert_eq!(line_count("a\nb\n"), 3);
        // The empty last line starts at the end of the text.
        assert_eq!(goto_line_offset("a\n", 2), 2);
    }

    /// The simple versions that the faster ones are compared with (ADR-0137).
    mod reference {
        use super::super::Matcher;

        /// Which match starts at byte `start`, counted from 1, or `0` (#126).
        pub fn ordinal_of(m: &Matcher, text: &str, start: usize) -> usize {
            let found = m.matches(text).position(|hit| hit.start == start);
            found.map_or(0, |i| i + 1)
        }

        /// The matches of the engine, without the empty ones inside a `\n\r`. The line
        /// endings are read from the start of the text, one after the other.
        pub fn matches(m: &Matcher, text: &str) -> Vec<super::super::Match> {
            let mut inside = Vec::new();
            let mut at = 0;
            while at < text.len() {
                let rest = &text.as_bytes()[at..];
                if rest.starts_with(b"\n\r") {
                    inside.push(at + 1);
                }
                let two = rest.starts_with(b"\r\n") || rest.starts_with(b"\n\r");
                at += if two { 2 } else { 1 };
            }
            let all = super::linear(m).find_iter(text).map(super::super::to_match);
            all.filter(|h| !(h.is_empty() && inside.contains(&h.start)))
                .collect()
        }

        pub fn line_count(text: &str) -> usize {
            text.bytes().filter(|&b| b == b'\n').count() + 1
        }

        pub fn goto_line_offset(text: &str, line: usize) -> usize {
            let line = line.max(1);
            if line == 1 {
                return 0;
            }
            let mut newlines = 0usize;
            let mut last_line_start = 0usize;
            for (i, b) in text.bytes().enumerate() {
                if b == b'\n' {
                    newlines += 1;
                    last_line_start = i + 1;
                    if newlines == line - 1 {
                        return i + 1;
                    }
                }
            }
            last_line_start
        }
    }

    #[test]
    fn block_wise_line_maths_crosses_block_boundaries_correctly() {
        // The wanted `\n` is in the first block, right at the edge of a block, in a
        // later block, and missing. For the missing one, the last `\n` is in an
        // earlier block than the end of the text, so the block remembered for that
        // case matters.
        let mut text = String::new();
        for i in 0..40 {
            text.push_str(&format!("{i:0>19}\n")); // 20-byte lines, 800 bytes
        }
        text.push_str(&"x".repeat(3 * NEWLINE_BLOCK)); // a long last line without `\n`
        for line in [1, 2, 6, 7, 8, 13, 14, 39, 40, 41, 42, 1_000] {
            assert_eq!(
                goto_line_offset(&text, line),
                reference::goto_line_offset(&text, line),
                "line {line}"
            );
        }
        assert_eq!(line_count(&text), reference::line_count(&text));
        assert_eq!(line_count(&text), 41);
        // A `\n` right at the edge of a block belongs to the right block.
        let edge = format!("{}\n{}\n", "a".repeat(NEWLINE_BLOCK - 1), "b");
        assert_eq!(goto_line_offset(&edge, 2), NEWLINE_BLOCK);
        assert_eq!(goto_line_offset(&edge, 3), NEWLINE_BLOCK + 2);
        assert_eq!(goto_line_offset(&edge, 99), NEWLINE_BLOCK + 2);
        // Without any `\n`, every line number gives the start of the only line.
        assert_eq!(goto_line_offset("no newline here", 7), 0);
    }

    #[test]
    fn line_col_maps_offsets_to_editor_positions() {
        let text = "ab\ncdé\nx"; // 'é' is two bytes at line 1
        assert_eq!(line_col_of(text, 0), (0, 0)); // start
        assert_eq!(line_col_of(text, 2), (0, 2)); // end of line 0
        assert_eq!(line_col_of(text, 3), (1, 0)); // start of line 1
        assert_eq!(line_col_of(text, 5), (1, 2)); // before 'é'
        assert_eq!(line_col_of(text, 7), (1, 4)); // after 'é' (2 bytes)
        // Offsets past the end or inside a character are moved to a boundary, no
        // panic.
        assert_eq!(line_col_of(text, 999), (2, 1));
        assert_eq!(line_col_of(text, 6), (1, 2)); // inside 'é': moved to its start
    }

    #[test]
    fn offset_at_inverts_line_col_of() {
        let text = "ab\ncdé\nx"; // 'é' is two bytes on line 1
        // Every boundary survives the way there and back: offset, line and column,
        // offset.
        for off in [0usize, 1, 2, 3, 4, 5, 7, 8] {
            let (l, c) = line_col_of(text, off);
            assert_eq!(
                offset_at(text, l, c),
                off,
                "offset {off} did not round-trip"
            );
        }
        // A column past the end of its line gives the end of that line, not the
        // next line.
        assert_eq!(offset_at(text, 0, 99), 2); // end of "ab"
        // A line past the end gives the start of the last line.
        assert_eq!(offset_at(text, 999, 0), 8);
        // Huge numbers give the end of the text and do not overflow.
        assert_eq!(offset_at(text, usize::MAX, usize::MAX), text.len());
    }

    #[test]
    fn a_match_is_empty_if_it_ends_where_it_starts() {
        let m = Match { start: 3, end: 3 };
        assert!(m.is_empty());
        let n = Match { start: 3, end: 6 };
        assert!(!n.is_empty());
    }

    // ---- property-based invariants (ADR-0103) -------------------------------

    proptest! {
        #[test]
        fn both_engines_agree_without_backreferences(
            text in "[ab é\\n\\r]{0,40}",
            pattern in proptest::sample::select(&FOR_BOTH[..]),
        ) {
            prop_assert_eq!(results(&text, pattern, true), results(&text, pattern, false));
        }

        /// No pattern and no text may cause a panic, and every match must be a
        /// valid range of the text, on character boundaries.
        #[test]
        fn matches_are_always_valid_ranges(
            pattern in ".{0,12}",
            text in ".{0,200}",
            case_sensitive in any::<bool>(),
            whole_word in any::<bool>(),
            regex in any::<bool>(),
        ) {
            if let Ok(m) = Matcher::new(&pattern, opts(case_sensitive, whole_word, regex)) {
                for hit in find_all(&m, &text) {
                    prop_assert!(hit.start <= hit.end);
                    prop_assert!(hit.end <= text.len());
                    prop_assert!(text.is_char_boundary(hit.start));
                    prop_assert!(text.is_char_boundary(hit.end));
                    // Searching again from the start of the match finds the same
                    // match.
                    prop_assert_eq!(m.find_from(&text, hit.start), Some(hit));
                }
            }
        }

        /// Going forwards with `find_from` and `resume_after` never goes back,
        /// moves on with every step until the end of the text, and always stops.
        #[test]
        fn forward_walk_strictly_progresses(
            pattern in ".{1,6}",
            text in ".{0,150}",
            regex in any::<bool>(),
        ) {
            if let Ok(m) = Matcher::new(&pattern, opts(false, false, regex)) {
                let mut cursor = 0usize;
                let mut prev_start: Option<usize> = None;
                let mut steps = 0usize;
                while let Some(hit) = m.find_from(&text, cursor) {
                    if let Some(p) = prev_start {
                        prop_assert!(hit.start >= p, "start went backwards: {} < {p}", hit.start);
                    }
                    prev_start = Some(hit.start);
                    let next = resume_after(&text, hit);
                    prop_assert!(next <= text.len());
                    if next == cursor {
                        break; // an empty match at the end of the text
                    }
                    prop_assert!(next > cursor);
                    cursor = next;
                    steps += 1;
                    prop_assert!(steps <= text.len() + 2, "walk did not terminate");
                }
            }
        }

        /// `replace_all` leaves the text alone when nothing matches, and its count
        /// is the number of matches.
        #[test]
        fn replace_all_count_matches_find_count(
            needle in "[a-c]{1,3}",
            text in "[a-c ]{0,120}",
        ) {
            let m = literal(&needle);
            let expected = m.matches(&text).count();
            let (out, n) = m.replace_all(&text, "X", &mut (0, 0));
            prop_assert_eq!(n, expected);
            if expected == 0 {
                prop_assert_eq!(out, text);
            }
        }

        /// `replace_all` gives the same as replacing each match by hand, for plain
        /// text (`$` stays) and for a regex (`$1`, `$0` and `$$` are expanded).
        /// `replace_next` must agree with its first step.
        #[test]
        fn replace_all_matches_a_per_match_splice(
            text in "[ab@ ]{0,80}",
            replacement in "[xy$01 ]{0,6}",
            regex in any::<bool>(),
        ) {
            let m = Matcher::new("(a)|(b)@", opts(false, false, regex)).unwrap();
            // The reference: build the text by hand from all matches.
            let mut expected = String::new();
            let mut last = 0;
            let hits = find_all(&m, &text);
            for hit in &hits {
                expected.push_str(&text[last..hit.start]);
                let caps = linear(&m).captures_at(&text, hit.start).unwrap();
                m.expand_into(&caps, &replacement, &mut expected);
                last = hit.end;
            }
            expected.push_str(&text[last..]);
            prop_assert_eq!(
                m.replace_all(&text, &replacement, &mut (0, 0)),
                (expected, hits.len())
            );
            if let Some(first) = hits.first() {
                let rep = m.replace_next(&text, 0, &replacement).unwrap();
                let caps = linear(&m).captures_at(&text, first.start).unwrap();
                let mut new = String::new();
                m.expand_into(&caps, &replacement, &mut new);
                let end = first.start + new.len();
                prop_assert_eq!(rep.range, Match { start: first.start, end });
                prop_assert_eq!(
                    replaced(&text, &rep),
                    format!("{}{new}{}", &text[..first.start], &text[first.end..])
                );
            }
        }

        /// `replace_all` keeps a place beside the same text. A `|` that is written there
        /// and is part of no match ends up at the same place.
        #[test]
        fn replace_all_moves_a_place_as_the_text_around_it(
            text in "[ab ]{0,40}",
            replacement in "[xy$0 ]{0,4}",
            place in 0usize..=40,
        ) {
            let m = Matcher::new("ba*", opts(false, false, true)).unwrap();
            let mut place = place.min(text.len());
            // Inside a match, it is moved as the match's end.
            if let Some(hit) = find_all(&m, &text).iter().find(|m| m.start < place && place < m.end) {
                let mut moved = (hit.end, place);
                m.replace_all(&text, &replacement, &mut moved);
                prop_assert_eq!(moved.0, moved.1);
                place = hit.end;
            }
            let mut marked = text.clone();
            marked.insert(place, '|');
            let (marked, _) = m.replace_all(&marked, &replacement, &mut (0, 0));
            let mut moved = (place, 0);
            m.replace_all(&text, &replacement, &mut moved);
            prop_assert_eq!(Some(moved.0), marked.find('|'));
        }

        /// With any mix of line endings, the matches are those of the simple version, and
        /// the count and `replace_all` go by them.
        #[test]
        fn matches_around_line_endings_match_the_reference(
            pattern in prop::sample::select(vec!["^", "$", "^$", "a*", "\r|$", "$|\n"]),
            text in "[a\n\r]{0,40}",
        ) {
            let m = Matcher::new(pattern, opts(false, false, true)).unwrap();
            let want = reference::matches(&m, &text);
            prop_assert_eq!(&find_all(&m, &text), &want);
            prop_assert_eq!(m.count_and_ordinal(&text, None), (want.len(), 0));
            let mut replaced = text.clone();
            for hit in want.iter().rev() {
                replaced.replace_range(hit.start..hit.end, "x");
            }
            prop_assert_eq!(
                m.replace_all(&text, "x", &mut (0, 0)),
                (replaced, want.len())
            );
            for hit in want {
                prop_assert_eq!(m.find_from(&text, hit.start), Some(hit));
            }
        }

        /// Going to a line always gives a character boundary inside the text.
        #[test]
        fn goto_line_is_always_in_bounds(text in ".{0,200}", line in 0usize..500) {
            let off = goto_line_offset(&text, line);
            prop_assert!(off <= text.len());
            prop_assert!(text.is_char_boundary(off));
        }

        /// Counting lines and going to a line in blocks agrees with going byte by
        /// byte, for texts of several blocks, with anything from no `\n` to nothing
        /// but `\n`.
        #[test]
        fn block_wise_line_maths_matches_the_per_byte_reference(
            text in "[a\n]{0,600}",
            line in 0usize..40,
        ) {
            prop_assert_eq!(line_count(&text), reference::line_count(&text));
            prop_assert_eq!(
                goto_line_offset(&text, line),
                reference::goto_line_offset(&text, line)
            );
            prop_assert_eq!(
                goto_line_offset(&text, usize::MAX),
                reference::goto_line_offset(&text, usize::MAX)
            );
        }

        /// One pass gives the same as two, whether a match starts at `start`, none
        /// does, or there is no `start`. Every case checks both `None` and `Some`,
        /// so that the coverage does not depend on what was drawn (ADR-0105).
        #[test]
        fn count_and_ordinal_matches_the_two_pass_form(
            pattern in "[ab]{1,2}|a\\*",
            text in "[abc]{0,60}",
            start in 0usize..64,
        ) {
            let m = Matcher::new(&pattern, opts(false, false, true)).unwrap();
            prop_assert_eq!(m.count_and_ordinal(&text, None), (m.matches(&text).count(), 0));
            prop_assert_eq!(
                m.count_and_ordinal(&text, Some(start)),
                (m.matches(&text).count(), reference::ordinal_of(&m, &text, start))
            );
        }

        /// `offset_at` gives a character boundary inside the text for any line and
        /// column, and never panics.
        #[test]
        fn offset_at_is_always_a_valid_boundary(
            text in ".{0,200}",
            line in 0usize..300,
            column in 0usize..300,
        ) {
            let off = offset_at(&text, line, column);
            prop_assert!(off <= text.len());
            prop_assert!(text.is_char_boundary(off));
        }
    }
}
