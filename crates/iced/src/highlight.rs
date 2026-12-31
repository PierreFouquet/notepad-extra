//! Syntax highlighting for the editor widget (#32).
//!
//! [`SyntectHighlighter`] is an [`iced_core::text::Highlighter`] built on syntect and
//! the languages and themes of [`notepad_syntax`]. The editor gets it through
//! `highlight_with`. iced's own `highlighter` feature must stay off, because it would
//! bring in oniguruma, a C library (ADR-0062).
//!
//! What colours a line gets depends on the lines before it. So the highlighter goes
//! through the text line by line and keeps its state at every
//! `CHECKPOINT_INTERVAL`th line. After an edit it goes on from the last kept state at
//! or before the changed line (ADR-0067). The kept states hold no colours, so after a
//! change of theme only the lines on screen get theirs again.
//!
//! After a jump far down, the state there is not known yet. The lines on screen then get
//! their colours as if the text began with them, and the highlighter reads on in the
//! frames after that, until it knows the right ones (ADR-0300).
//!
//! It sets colours only, no bold or italic (ADR-0173). The colours follow the app's
//! light or dark theme (#36).

use crate::text_editor::{Reading, ViewHighlighter};
use std::borrow::Cow;
use std::collections::VecDeque;
use std::ops::Range;

use iced::{Color, Font};
use iced_core::text::highlighter::{self, Format};
use notepad_syntax::ThemeMode;

use syntect::highlighting::{
    HighlightState, Highlighter as SyntectInner, RangedHighlightIterator, Style,
};
use syntect::parsing::{ParseState, ScopeStack, SyntaxSet};

/// The language and the theme to highlight with. The language is the name that
/// [`notepad_core::Document::language`] returns. When either one changes, the widget
/// highlights the text again (#36).
///
/// `syntax` must stay a `&'static str` (#126). The shell makes a `Settings` for every
/// frame, and the widget copies and compares it on every layout. A `String` would
/// allocate memory each time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    pub syntax: &'static str,
    pub theme: ThemeMode,
}

/// The style of one piece of a line. [`to_format`] turns it into an iced [`Format`].
#[derive(Debug, Clone, Copy)]
pub struct Highlight(Style);

/// The iced [`Format`] for a highlighted piece of text, for `highlight_with`. It sets
/// the colour only. The font stays the editor's own (ADR-0173).
pub fn to_format(highlight: &Highlight, _theme: &iced::Theme) -> Format<Font> {
    Format {
        color: Some(convert_color(highlight.0.foreground)),
        font: None,
    }
}

fn convert_color(c: syntect::highlighting::Color) -> Color {
    Color::from_rgba8(c.r, c.g, c.b, f32::from(c.a) / 255.0)
}

/// How many lines lie between two kept states (#126). A larger number needs less
/// memory (one state is about 0.35 KB for Rust code), but an edit then highlights more
/// lines again, up to `CHECKPOINT_INTERVAL - 1` too many. Why 32: ADR-0067.
const CHECKPOINT_INTERVAL: usize = 32;

/// A very long line leaves a large buffer behind. If it has room for more than
/// `SPANS_SHRINK_ABOVE` spans, it is cut to `SPANS_KEEP` after the next ordinary line
/// (#126). A span is about 32 bytes. Why these sizes: ADR-0174.
const SPANS_SHRINK_ABOVE: usize = 4096;
const SPANS_KEEP: usize = 1024;

/// How many lines are remembered with their colours (#700). It has to be more than a view
/// has rows, and the up to 31 lines above it. After each edit they are gone through in
/// their order, and with less room each would be dropped right before its turn.
const REMEMBERED_LINES: usize = 256;

/// A line of more bytes has no colours. The parser cannot stop inside a line, so each key in a
/// longer one would have to wait for all of it (ADR-0304).
const LONGEST_LINE: usize = 16 * 1024;

/// What the parser reads of `line`: nothing if it is too long.
fn readable(line: &str) -> &str {
    if line.len() > LONGEST_LINE { "" } else { line }
}

/// Where the parser is at the start of a line. A theme changes nothing here (ADR-0300).
#[derive(Debug, Clone, PartialEq)]
struct LineState {
    parser: ParseState,
    scopes: ScopeStack,
}

/// A line that was coloured. Wherever the same text comes after the same state, it has the
/// same colours and leads to the same state.
struct Remembered {
    text: String,
    before: LineState,
    after: LineState,
    spans: Vec<(Range<usize>, Highlight)>,
}

/// The states of a text from line `first` on, as far as it has been read.
struct States {
    /// A multiple of `CHECKPOINT_INTERVAL`.
    first: usize,
    /// `checkpoints[k]` is the state at the start of line `first + k * CHECKPOINT_INTERVAL`
    /// (#126). There is one for every such line up to `line`, `first` included, so the
    /// list is never empty.
    checkpoints: Vec<LineState>,
    /// The next line to read, and the state at its start.
    line: usize,
    state: LineState,
}

impl States {
    fn new(first: usize, state: LineState) -> Self {
        Self {
            first,
            checkpoints: vec![state.clone()],
            line: first,
            state,
        }
    }

    /// The next line has been read, and `state` is the one after it.
    fn push(&mut self, state: LineState) {
        self.line += 1;
        if self.line.is_multiple_of(CHECKPOINT_INTERVAL) {
            self.checkpoints.push(state.clone());
        }
        self.state = state;
    }

    /// The last checkpoint at or before `line`, and the line it belongs to. `line` must not
    /// be before `first`.
    fn before(&self, line: usize) -> (usize, &LineState) {
        let k = ((line - self.first) / CHECKPOINT_INTERVAL).min(self.checkpoints.len() - 1);
        (self.first + k * CHECKPOINT_INTERVAL, &self.checkpoints[k])
    }

    /// The text has changed from `line` on. That must not be before `first`, but it can be
    /// past the last line that was read.
    fn go_back(&mut self, line: usize) {
        if line < self.line {
            let k = (line - self.first) / CHECKPOINT_INTERVAL;
            self.checkpoints.truncate(k + 1);
            self.state = self.checkpoints[k].clone();
            self.line = self.first + k * CHECKPOINT_INTERVAL;
        }
    }
}

/// The editor's [`Highlighter`](highlighter::Highlighter). Each tab has its own
/// (ADR-0301). It uses the languages and themes that the whole program shares, so making
/// one loads nothing.
pub struct SyntectHighlighter {
    settings: Settings,
    syntaxes: &'static SyntaxSet,
    inner: SyntectInner<'static>,
    /// The right states, from line 0 on.
    exact: States,
    /// While the view is further down than those: states that begin near the view, as if
    /// the text did (ADR-0300). The lines on screen then have their colours from here.
    guess: Option<States>,
    /// The lines that have their colours. It never ends past the last known state.
    coloured: Range<usize>,
    /// The state at the start of line `coloured.end`, which gets its colours next.
    state: LineState,
    /// The lines that were coloured last, in the colours of this theme.
    remembered: VecDeque<Remembered>,
    /// The spans of the line highlighted last. Every line uses this same buffer
    /// (ADR-0174).
    spans: Vec<(Range<usize>, Highlight)>,
}

impl SyntectHighlighter {
    fn build(settings: &Settings) -> Self {
        let syntaxes = notepad_syntax::syntax_set();
        // Plain text is a language like the others, whose spans all have the default
        // colour. An unknown name is treated as plain text too.
        let syntax = syntaxes
            .find_syntax_by_name(settings.syntax)
            .unwrap_or_else(|| syntaxes.find_syntax_plain_text());

        // The theme is made once and lives as long as the program (#36).
        let theme = notepad_syntax::highlight_theme(settings.theme);

        let state = LineState {
            parser: ParseState::new(syntax),
            scopes: ScopeStack::new(),
        };

        Self {
            settings: *settings,
            syntaxes,
            inner: SyntectInner::new(theme),
            exact: States::new(0, state.clone()),
            guess: None,
            coloured: 0..0,
            state,
            remembered: VecDeque::new(),
            spans: Vec::new(),
        }
    }

    /// The states that the colours on screen come from.
    fn states(&self) -> &States {
        self.guess.as_ref().unwrap_or(&self.exact)
    }

    /// Colour the lines again from the last checkpoint at or before `line`.
    fn start_at(&mut self, line: usize) {
        let (start, state) = self.states().before(line);
        self.state = state.clone();
        self.coloured = start..start;
    }

    /// Reads `line`, adds its colours to `spans`, and goes to the state after it.
    fn colour(&mut self, line: &str) {
        // `parse_line` moves the parser past this line. The iterator below does the
        // same for the scopes, but only if it runs to its end. After that, `state` is
        // the one at the start of the next line.
        let state = &mut self.state;
        let ops = state
            .parser
            .parse_line(line, self.syntaxes)
            .unwrap_or_default();
        let mut colours = HighlightState::new(&self.inner, std::mem::take(&mut state.scopes));

        self.spans.extend(
            RangedHighlightIterator::new(&mut colours, &ops, line, &self.inner)
                .map(|(style, _text, range)| (range, Highlight(style))),
        );
        state.scopes = colours.path;
    }
}

/// The last line at or before `line` that can have a checkpoint.
fn checkpoint_line(line: usize) -> usize {
    line - line % CHECKPOINT_INTERVAL
}

impl ViewHighlighter for SyntectHighlighter {
    fn look_at(&mut self, top: usize) {
        let start = checkpoint_line(top);
        let other_states = if start <= self.exact.line {
            self.guess.take().is_some()
        } else {
            let guess = self.guess.as_ref();
            let fits = guess.is_some_and(|guess| (guess.first..=guess.line).contains(&start));
            if !fits {
                let beginning = self.exact.checkpoints[0].clone();
                self.guess = Some(States::new(start, beginning));
            }
            !fits
        };
        if other_states || !(self.coloured.start..=self.coloured.end).contains(&top) {
            self.start_at(top);
        }
    }

    fn read_on<'a>(
        &mut self,
        top: usize,
        line: impl Fn(usize) -> Cow<'a, str>,
        mut stop: impl FnMut() -> bool,
    ) -> Reading {
        while self.exact.line < checkpoint_line(top) {
            if stop() {
                return Reading::More;
            }
            let mut state = self.exact.state.clone();
            let text = line(self.exact.line);
            let ops = state.parser.parse_line(readable(&text), self.syntaxes);
            for (_, op) in ops.unwrap_or_default() {
                // It fails only if the language takes away more scopes than there are.
                let _ = state.scopes.apply(&op);
            }
            self.exact.push(state);
        }
        if self.guess.take().is_none() {
            return Reading::Done;
        }
        self.start_at(top);
        Reading::Arrived
    }
}

impl highlighter::Highlighter for SyntectHighlighter {
    type Settings = Settings;
    type Highlight = Highlight;
    type Iterator<'a> = std::iter::Cloned<std::slice::Iter<'a, (Range<usize>, Highlight)>>;

    fn new(settings: &Self::Settings) -> Self {
        Self::build(settings)
    }

    /// The widget calls this in every layout, so the usual case is that nothing is new.
    fn update(&mut self, new_settings: &Self::Settings) {
        if new_settings.syntax != self.settings.syntax {
            *self = Self::build(new_settings);
        } else if new_settings.theme != self.settings.theme {
            self.settings = *new_settings;
            self.inner = SyntectInner::new(notepad_syntax::highlight_theme(new_settings.theme));
            self.remembered.clear();
            self.start_at(self.states().first);
        }
    }

    fn change_line(&mut self, line: usize) {
        // After this call, `iced_graphics::text::Editor::highlight` starts at
        // `current_line()` and highlights every line up to the last visible one. So
        // we may go back further than `line`: the lines in between get the same
        // colours again, which changes nothing (#126).
        //
        // If `line` has not been read yet, nothing we keep depends on it. The same goes
        // for a number past the end of the text.
        self.exact.go_back(line);
        // Above the guess, lines may have come or gone, and it would begin elsewhere.
        self.guess.take_if(|guess| line < guess.first);
        if let Some(guess) = &mut self.guess {
            guess.go_back(line);
        }
        if self.coloured.end > self.states().line {
            self.start_at(line);
        }
    }

    fn highlight_line(&mut self, line: &str) -> Self::Iterator<'_> {
        let line = readable(line);
        self.spans.clear();
        let same = |old: &Remembered| old.text == line && old.before == self.state;
        let same = self.remembered.iter().position(same);
        let remembered = if let Some(old) = same.and_then(|i| self.remembered.remove(i)) {
            self.state = old.after.clone();
            self.spans.extend_from_slice(&old.spans);
            old
        } else {
            let before = self.state.clone();
            self.colour(line);
            Remembered {
                text: line.to_owned(),
                before,
                after: self.state.clone(),
                spans: self.spans.clone(),
            }
        };
        self.remembered.push_back(remembered);
        if self.remembered.len() > REMEMBERED_LINES {
            self.remembered.pop_front();
        }
        // After a very long line, give its memory back at the next ordinary one
        // (ADR-0174).
        if self.spans.capacity() > SPANS_SHRINK_ABOVE && self.spans.len() <= SPANS_KEEP {
            self.spans.shrink_to(SPANS_KEEP);
        }

        let states = self.guess.as_mut().unwrap_or(&mut self.exact);
        if self.coloured.end == states.line {
            states.push(self.state.clone());
        }
        self.coloured.end += 1;

        self.spans.iter().cloned()
    }

    fn current_line(&self) -> usize {
        self.coloured.end
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced_core::text::highlighter::Highlighter as _;
    use proptest::prelude::*;

    fn settings(syntax: &'static str) -> Settings {
        Settings {
            syntax,
            theme: ThemeMode::Light,
        }
    }

    /// The text colours that one line gets in the given language and theme.
    fn line_colors(
        syntax: &'static str,
        theme: ThemeMode,
        line: &str,
    ) -> std::collections::BTreeSet<[u8; 4]> {
        let mut hl = SyntectHighlighter::new(&Settings { syntax, theme });
        hl.highlight_line(line)
            .map(|(_, h)| {
                let c = h.0.foreground;
                [c.r, c.g, c.b, c.a]
            })
            .collect()
    }

    /// The same line has other colours in the dark theme than in the light one (#36).
    /// The two [`Settings`] must differ too, because the widget highlights again only
    /// when they change.
    #[test]
    fn theme_mode_changes_the_palette() {
        let light = line_colors("Rust", ThemeMode::Light, "fn main() {}");
        let dark = line_colors("Rust", ThemeMode::Dark, "fn main() {}");
        assert!(!light.is_empty() && !dark.is_empty());
        assert_ne!(light, dark, "light and dark themes must colour differently");
        assert_ne!(
            settings("Rust"),
            Settings {
                syntax: "Rust",
                theme: ThemeMode::Dark,
            },
            "a theme change must make Settings compare unequal so the widget rebuilds"
        );
    }

    /// Every piece of a Rust line has a colour, and the keyword has another one than
    /// the text around it.
    #[test]
    fn rust_keyword_is_coloured_distinctly() {
        let mut hl = SyntectHighlighter::new(&settings("Rust"));
        let spans: Vec<_> = hl.highlight_line("fn main() {}").collect();
        assert!(!spans.is_empty(), "a Rust line should produce spans");

        // The `fn` keyword occupies bytes 0..2.
        let kw = spans
            .iter()
            .find(|(range, _)| range.start == 0 && range.end >= 2)
            .expect("a span covering the `fn` keyword");
        let kw_color = to_format(&kw.1, &iced::Theme::Light).color.unwrap();

        // A later span (the identifier `main`) should differ in colour.
        let differs = spans
            .iter()
            .any(|(_, h)| to_format(h, &iced::Theme::Light).color.unwrap() != kw_color);
        assert!(differs, "highlighting should use more than one colour");
    }

    /// After a line of several megabytes, the span buffer gives its memory back at the
    /// next ordinary line (#126). Otherwise it would hold tens of MB for as long as
    /// the highlighter lives.
    #[test]
    fn the_span_buffer_gives_back_the_capacity_of_an_enormous_line() {
        let mut hl = SyntectHighlighter::new(&settings("Rust"));
        let enormous = "1 + ".repeat(4_000);
        let spans = hl.highlight_line(&enormous).count();
        assert!(
            spans > SPANS_SHRINK_ABOVE,
            "the line needs more than {SPANS_SHRINK_ABOVE} spans for this test, but has {spans}"
        );
        let pinned = hl.spans.capacity();
        assert!(
            pinned >= spans,
            "the buffer holds the enormous line's spans"
        );

        let short: Vec<_> = hl.highlight_line("fn main() {}").collect();
        assert!(!short.is_empty() && short.len() <= SPANS_KEEP);
        assert!(
            hl.spans.capacity() <= SPANS_SHRINK_ABOVE,
            "capacity {} is still the enormous line's ({pinned}) after a short line",
            hl.spans.capacity()
        );
        assert!(
            hl.spans.capacity() >= SPANS_KEEP,
            "the trim keeps room for ordinary lines, not just this one"
        );
        // Making the buffer smaller did not cut off the short line's spans.
        assert_eq!(short.last().map(|(r, _)| r.end), Some("fn main() {}".len()));
    }

    /// TOML is highlighted. It is not one of syntect's own languages and comes from
    /// two-face (ADR-0063).
    #[test]
    fn toml_highlights_with_multiple_colours() {
        let mut hl = SyntectHighlighter::new(&settings("TOML"));
        let spans: Vec<_> = hl.highlight_line("name = \"notepad-extra\"").collect();
        assert!(!spans.is_empty(), "a TOML line should produce spans");
        let colors: std::collections::BTreeSet<[u8; 4]> = spans
            .iter()
            .map(|(_, h)| {
                let c = h.0.foreground;
                [c.r, c.g, c.b, c.a]
            })
            .collect();
        assert!(
            colors.len() > 1,
            "TOML should be syntax-highlighted, not flat"
        );
    }

    /// In a Markdown line such as `- - -`, the blanks have a colour that is too faint to
    /// read, so nothing else may have it (ADR-0284).
    #[test]
    fn only_blanks_have_the_faint_colour_of_a_markdown_line() {
        let is_faint = |h: &Highlight| {
            let c = h.0.foreground;
            [c.r, c.g, c.b] == [0xb3; 3]
        };
        for line in ["- - -", "* * *", "_ _ _", "  -  -  -  "] {
            let mut hl = SyntectHighlighter::new(&settings("Markdown"));
            let faint: String = hl
                .highlight_line(line)
                .filter(|(_, h)| is_faint(h))
                .map(|(range, _)| &line[range])
                .collect();
            assert!(!faint.is_empty(), "{line}");
            assert_eq!(faint.trim(), "", "{line}");
        }
    }

    /// Plain text is all in one colour, even if it looks like code.
    #[test]
    fn plain_text_is_single_coloured() {
        let mut hl = SyntectHighlighter::new(&settings(notepad_syntax::PLAIN_TEXT));
        let spans: Vec<_> = hl.highlight_line("fn main() {}").collect();
        let colors: std::collections::BTreeSet<[u8; 4]> = spans
            .iter()
            .map(|(_, h)| {
                let c = h.0.foreground;
                [c.r, c.g, c.b, c.a]
            })
            .collect();
        assert!(colors.len() <= 1, "plain text must not colour tokens");
    }

    /// A language nobody knows is shown as plain text.
    #[test]
    fn unknown_syntax_falls_back_to_plain_text() {
        // One colour for the whole line, as in `plain_text_is_single_coloured`. As Rust,
        // for example, it would have several.
        let mut hl = SyntectHighlighter::new(&settings("Not A Real Syntax"));
        let spans: Vec<_> = hl.highlight_line("fn main() {}").collect();
        assert!(!spans.is_empty(), "the line still yields spans");
        let colors: std::collections::BTreeSet<[u8; 4]> = spans
            .iter()
            .map(|(_, h)| {
                let c = h.0.foreground;
                [c.r, c.g, c.b, c.a]
            })
            .collect();
        assert!(
            colors.len() <= 1,
            "an unknown syntax must render like plain text, not like code"
        );
    }

    // --- Checkpoints (#126) ---

    /// The kept states hold no colours, so a new theme colours the lines on screen and reads
    /// nothing above them again (#138).
    #[test]
    fn a_new_theme_starts_at_the_view() {
        let lines = stateful_corpus(6 * CHECKPOINT_INTERVAL);
        let dark = Settings {
            theme: ThemeMode::Dark,
            ..settings("Rust")
        };
        let fresh = fresh_run_with(&dark, &lines);

        let mut hl = SyntectHighlighter::new(&settings("Rust"));
        for l in &lines {
            let _ = hl.highlight_line(l).count();
        }
        hl.update(&dark);
        let top = 4 * CHECKPOINT_INTERVAL + 5;
        hl.look_at(top);
        assert!(hl.guess.is_none(), "the states are gone");
        assert_eq!(hl.current_line(), 4 * CHECKPOINT_INTERVAL);
        let on_screen = lines.iter().enumerate().take(top + 20);
        for (i, line) in on_screen.skip(hl.current_line()) {
            assert_eq!(spans_of(&mut hl, line), fresh[i], "line {i}");
        }
        // Further up, the lines still have the colours of the light theme.
        hl.look_at(CHECKPOINT_INTERVAL);
        assert_eq!(hl.current_line(), CHECKPOINT_INTERVAL);
    }

    /// `n` lines of Rust with comments and raw strings that run over several lines. If
    /// the highlighter goes on from a wrong state, these lines get wrong colours. The
    /// first checkpoint, at line 32, is inside a comment.
    fn stateful_corpus(n: usize) -> Vec<String> {
        (0..n)
            .map(|i| match i % 9 {
                0 => format!("/// doc comment {i}"),
                1 => format!("fn f{i}(x: &str) -> Option<u32> {{"),
                2 => format!("    if x.len() > {i} {{ return Some({i}); }}"),
                3 => "    // trailing comment".to_string(),
                4 => "    let s = \"a string with {} braces\"; /* open".to_string(),
                5 => "       still in the block comment */".to_string(),
                6 => "    let raw = r#\"raw string".to_string(),
                7 => "    continues\"#;".to_string(),
                _ => "}".to_string(),
            })
            .collect()
    }

    type Spans = Vec<(Range<usize>, Style)>;

    fn spans_of(hl: &mut SyntectHighlighter, line: &str) -> Spans {
        hl.highlight_line(line).map(|(r, h)| (r, h.0)).collect()
    }

    /// The spans of every line, from a new highlighter that starts at the top.
    fn fresh_run(lines: &[String]) -> Vec<Spans> {
        fresh_run_with(&settings("Rust"), lines)
    }

    fn fresh_run_with(settings: &Settings, lines: &[String]) -> Vec<Spans> {
        let mut hl = SyntectHighlighter::new(settings);
        lines.iter().map(|l| spans_of(&mut hl, l)).collect()
    }

    /// After the whole text is highlighted, a change is reported for each line `k` in
    /// turn. The highlighter must go back to a checkpoint at most 31 lines before `k`,
    /// and from there to the end give the same spans as a new one. It is the same
    /// highlighter every time, so going back often is tested too.
    #[test]
    fn resuming_from_a_checkpoint_reproduces_a_fresh_run_for_every_line() {
        let lines = stateful_corpus(3 * CHECKPOINT_INTERVAL + 7);
        let fresh = fresh_run(&lines);
        let mut hl = SyntectHighlighter::new(&settings("Rust"));
        assert_ne!(
            fresh[CHECKPOINT_INTERVAL],
            spans_of(&mut hl, &lines[CHECKPOINT_INTERVAL]),
            "a line inside a comment has the same colours as on its own"
        );

        let mut hl = SyntectHighlighter::new(&settings("Rust"));
        for l in &lines {
            let _ = hl.highlight_line(l).count();
        }
        assert_eq!(hl.current_line(), lines.len());

        for k in 0..lines.len() {
            hl.change_line(k);
            let from = hl.current_line();
            assert!(from <= k, "resume point {from} must not be after line {k}");
            assert!(
                k - from < CHECKPOINT_INTERVAL,
                "resume point {from} is more than an interval before {k}"
            );
            assert!(from.is_multiple_of(CHECKPOINT_INTERVAL));
            for (i, line) in lines.iter().enumerate().skip(from) {
                assert_eq!(
                    spans_of(&mut hl, line),
                    fresh[i],
                    "line {i} after change_line({k}) differs from a fresh run"
                );
            }
            assert_eq!(hl.current_line(), lines.len());
        }
    }

    /// Line `k` is replaced by the start of a comment, which changes the colours of all
    /// that follows, and is then put back. Both times the highlighter must give the
    /// same spans as a new one. It would not if it used an outdated checkpoint.
    #[test]
    fn resuming_after_an_edit_matches_a_fresh_run_of_the_edited_buffer() {
        let lines = stateful_corpus(2 * CHECKPOINT_INTERVAL + 5);
        let fresh = fresh_run(&lines);
        let mut hl = SyntectHighlighter::new(&settings("Rust"));
        for l in &lines {
            let _ = hl.highlight_line(l).count();
        }

        for k in 0..lines.len() {
            let mut edited = lines.clone();
            edited[k] = "/* an edit that opens a comment".to_string();
            let fresh_edited = fresh_run(&edited);

            hl.change_line(k);
            let from = hl.current_line();
            for (i, line) in edited.iter().enumerate().skip(from) {
                assert_eq!(
                    spans_of(&mut hl, line),
                    fresh_edited[i],
                    "edited buffer, line {i}, after change_line({k})"
                );
            }

            // Put the line back. The checkpoints from the edited text are now out of
            // date.
            hl.change_line(k);
            let from = hl.current_line();
            for (i, line) in lines.iter().enumerate().skip(from) {
                assert_eq!(
                    spans_of(&mut hl, line),
                    fresh[i],
                    "restored buffer, line {i}, after change_line({k})"
                );
            }
        }
    }

    // --- After a jump (#138) ---

    /// What iced does with the highlighter, without a window.
    struct Editor {
        lines: Vec<String>,
        /// The colours of each line, or none if it was never on screen.
        shown: Vec<Spans>,
        top: usize,
        /// How many lines got colours, those above the view too.
        coloured: usize,
    }

    impl Editor {
        const ROWS: usize = 12;

        fn new(lines: Vec<String>) -> Self {
            Self {
                shown: vec![Vec::new(); lines.len()],
                lines,
                top: 0,
                coloured: 0,
            }
        }

        fn on_screen(&self) -> Range<usize> {
            self.top..(self.top + Self::ROWS).min(self.lines.len())
        }

        /// Puts `new` in the place of `old`, as after an edit.
        fn replace(&mut self, hl: &mut SyntectHighlighter, old: Range<usize>, new: Vec<String>) {
            hl.change_line(old.start);
            self.shown.splice(old.clone(), vec![Vec::new(); new.len()]);
            self.lines.splice(old, new);
        }

        /// Lets the highlighter read no more than `most` lines, and draws a frame.
        fn frame(&mut self, hl: &mut SyntectHighlighter, most: usize) -> Reading {
            let mut read = 0;
            let stop = || {
                read += 1;
                read > most
            };
            let line = |i: usize| Cow::Borrowed(self.lines[i].as_str());
            let reading = hl.read_on(self.top, line, stop);
            hl.look_at(self.top);
            for i in hl.current_line()..self.on_screen().end {
                self.shown[i] = spans_of(hl, &self.lines[i]);
                self.coloured += 1;
            }
            reading
        }

        /// The lines on screen have the right colours, or those of a text that begins with
        /// the guess.
        fn check(&self, hl: &SyntectHighlighter) {
            let view = self.on_screen();
            let first = hl.states().first;
            let expected = fresh_run_with(&hl.settings, &self.lines[first..view.end]);
            for i in view {
                assert_eq!(self.shown[i], expected[i - first], "line {i}, from {first}");
            }
        }
    }

    #[test]
    fn a_jump_colours_what_is_on_screen_and_then_reads_on() {
        let mut lines = vec!["/* open".to_string()];
        lines.resize(1_100, "let x = 1;".to_string());
        let fresh = fresh_run(&lines);
        let mut editor = Editor::new(lines);
        let mut hl = SyntectHighlighter::new(&settings("Rust"));
        assert_eq!(editor.frame(&mut hl, 0), Reading::Done);
        assert_eq!(hl.exact.line, Editor::ROWS);

        editor.top = 1_000;
        editor.coloured = 0;
        assert_eq!(editor.frame(&mut hl, 0), Reading::More);
        editor.check(&hl);
        assert_ne!(
            editor.shown[1_000], fresh[1_000],
            "this guess has to be wrong"
        );
        // It reads as much as it may, and colours nothing for that.
        assert_eq!(editor.frame(&mut hl, 5), Reading::More);
        assert_eq!(hl.exact.line, Editor::ROWS + 5);
        let once = Editor::ROWS + CHECKPOINT_INTERVAL;
        assert!(editor.coloured < once, "{} lines", editor.coloured);

        assert_eq!(editor.frame(&mut hl, usize::MAX), Reading::Arrived);
        assert_eq!(editor.shown[1_000], fresh[1_000]);
        editor.check(&hl);
        assert_eq!(editor.frame(&mut hl, usize::MAX), Reading::Done);
        assert!(editor.coloured < 2 * once, "{} lines", editor.coloured);
    }

    /// Lines that go above the view bring others into it, and they need colours too.
    #[test]
    fn an_edit_above_a_guess_starts_it_again() {
        let mut editor = Editor::new(stateful_corpus(500));
        let mut hl = SyntectHighlighter::new(&settings("Rust"));
        editor.top = 400;
        assert_eq!(editor.frame(&mut hl, 0), Reading::More);
        editor.replace(&mut hl, 200..207, Vec::new());
        assert_eq!(editor.frame(&mut hl, 0), Reading::More);
        editor.check(&hl);
        assert_eq!(editor.frame(&mut hl, usize::MAX), Reading::Arrived);
        editor.check(&hl);
    }

    /// Cost pin for #700. A line that is not read again keeps its entry, so there is a new one
    /// for each line that is.
    #[test]
    fn a_key_reads_one_line_again() {
        let mut editor = Editor::new(stateful_corpus(1_000));
        let mut hl = SyntectHighlighter::new(&settings("Rust"));
        editor.top = 90;
        editor.frame(&mut hl, usize::MAX);
        let before = hl.remembered.len();
        // One more digit in this line changes nothing after it.
        let edited = editor.lines[92].replacen("92", "921", 1);
        assert_ne!(edited, editor.lines[92]);
        editor.replace(&mut hl, 92..93, vec![edited]);
        editor.frame(&mut hl, usize::MAX);
        editor.check(&hl);
        assert_eq!(hl.remembered.len(), before + 1);

        // A third of these lines have a number, so more than 256 are different.
        for top in (0..1_000).step_by(10) {
            editor.top = top;
            editor.frame(&mut hl, usize::MAX);
        }
        assert_eq!(hl.remembered.len(), REMEMBERED_LINES);
    }

    #[derive(Debug, Clone)]
    enum Step {
        GoTo(usize),
        Scroll(isize),
        Edit(usize, usize, Vec<&'static str>),
        Theme,
        Language,
        /// iced takes all colours away and says that line 0 has changed.
        Font,
    }

    fn step() -> impl Strategy<Value = Step> {
        let line = prop::sample::select(vec![
            "/* open",
            "*/ let x = 1;",
            "let s = \"open",
            "fn f() {}",
            "}",
            "",
        ]);
        let lines = prop::collection::vec(line, 0..30);
        prop_oneof![
            3 => (0usize..200).prop_map(Step::GoTo),
            2 => (-40isize..20).prop_map(Step::Scroll),
            4 => (0usize..200, 0usize..30, lines).prop_map(|(at, n, new)| Step::Edit(at, n, new)),
            1 => Just(Step::Theme),
            1 => Just(Step::Language),
            1 => Just(Step::Font),
        ]
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(16))]
        /// Invalidation pin for what the highlighter keeps (#126, #138). After each step the
        /// colours on screen are those of a new highlighter, also while it only guesses, and
        /// they are no guess any more once it has read on for as long as it wants.
        #[test]
        fn random_steps_end_in_the_colours_of_a_new_highlighter(
            steps in prop::collection::vec(
                (step(), prop::sample::select(vec![0usize, 7, 60, 1_000])),
                1..30,
            ),
        ) {
            let mut now = settings("Rust");
            let mut hl = SyntectHighlighter::new(&now);
            let mut editor = Editor::new(stateful_corpus(200));
            for (step, most) in steps {
                let last = editor.lines.len() - 1;
                match step {
                    Step::GoTo(line) => editor.top = line,
                    Step::Scroll(lines) => editor.top = editor.top.saturating_add_signed(lines),
                    Step::Edit(at, n, new) => {
                        // The last line stays, because no text is without one.
                        let at = at.min(last);
                        let new = new.into_iter().map(String::from).collect();
                        editor.replace(&mut hl, at..(at + n).min(last), new);
                    }
                    Step::Theme if now.theme == ThemeMode::Light => now.theme = ThemeMode::Dark,
                    Step::Theme => now.theme = ThemeMode::Light,
                    Step::Language if now.syntax == "Rust" => now.syntax = "C",
                    Step::Language => now.syntax = "Rust",
                    Step::Font => {
                        editor.shown.fill(Vec::new());
                        hl.change_line(0);
                    }
                }
                editor.top = editor.top.min(editor.lines.len() - 1);
                hl.update(&now);
                let reading = editor.frame(&mut hl, most);
                prop_assert_eq!(reading == Reading::More, hl.guess.is_some());
                editor.check(&hl);
            }
            editor.frame(&mut hl, usize::MAX);
            prop_assert!(hl.guess.is_none());
            editor.check(&hl);
        }
    }

    /// There is one checkpoint per `CHECKPOINT_INTERVAL` lines, plus one at the start
    /// (ADR-0067).
    #[test]
    fn checkpoints_are_one_per_interval() {
        let lines = stateful_corpus(5 * CHECKPOINT_INTERVAL + 3);
        let mut hl = SyntectHighlighter::new(&settings("Rust"));
        for (i, l) in lines.iter().enumerate() {
            assert_eq!(hl.exact.checkpoints.len(), i / CHECKPOINT_INTERVAL + 1);
            let _ = hl.highlight_line(l).count();
        }
        assert_eq!(
            hl.exact.checkpoints.len(),
            lines.len() / CHECKPOINT_INTERVAL + 1
        );
        // Going back drops the checkpoints after that point.
        hl.change_line(CHECKPOINT_INTERVAL + 1);
        assert_eq!(hl.current_line(), CHECKPOINT_INTERVAL);
        assert_eq!(hl.exact.checkpoints.len(), 2);
        // The widget hands over the settings in every layout, mostly the same ones.
        hl.update(&settings("Rust"));
        assert_eq!(hl.current_line(), CHECKPOINT_INTERVAL);
        // New settings start again at the top.
        hl.update(&settings("TOML"));
        assert_eq!(hl.current_line(), 0);
        assert_eq!(hl.exact.checkpoints.len(), 1);
    }

    /// A change at or after the current line does nothing, however large its number,
    /// because the highlighter has not come that far yet.
    #[test]
    fn change_line_never_goes_past_the_next_line_to_highlight() {
        let mut hl = SyntectHighlighter::new(&settings("Rust"));
        for i in 0..5 {
            let _ = hl.highlight_line(&format!("let x{i} = {i};")).count();
        }
        hl.change_line(2);
        assert!(hl.current_line() <= 2);
        assert!(!hl.exact.checkpoints.is_empty());
        for i in 0..40 {
            let _ = hl.highlight_line(&format!("let y{i} = {i};")).count();
        }
        let at = hl.current_line();
        hl.change_line(at); // the next line to highlight
        assert_eq!(hl.current_line(), at);
        hl.change_line(9999); // far past the end
        assert_eq!(hl.current_line(), at);
        assert!(hl.exact.checkpoints.len() == at / CHECKPOINT_INTERVAL + 1);
        hl.change_line(0);
        assert_eq!(hl.current_line(), 0);
        assert_eq!(hl.exact.checkpoints.len(), 1);
    }

    /// A very large text and a very long line are highlighted without a panic (#32).
    /// The same for the whole widget is #80.
    #[test]
    fn huge_input_highlights_without_panic() {
        let mut hl = SyntectHighlighter::new(&settings("Rust"));
        for i in 0..15_000 {
            let _ = hl
                .highlight_line(&format!("let v{} = {};", i % 97, i))
                .count();
        }
        // One state per interval is kept, not one per line (#126).
        assert_eq!(hl.exact.checkpoints.len(), 15_000 / CHECKPOINT_INTERVAL + 1);
        // The longest line that has colours.
        let mut hl = SyntectHighlighter::new(&settings("Rust"));
        let long = "a+".repeat(LONGEST_LINE / 2);
        assert!(hl.highlight_line(&long).count() > 1);
    }

    /// A line that is too long has no colours, and those after it have the same as after an empty
    /// one, also when the highlighter only reads it (ADR-0304).
    #[test]
    fn a_very_long_line_has_no_colours() {
        let code = || "let x = 1;".to_string();
        let comment = |bytes: usize| format!("/*{}", "x".repeat(bytes - 2));
        let mut lines = vec![code(), comment(LONGEST_LINE + 1), code()];
        let shown = fresh_run(&lines);
        assert!(shown[1].iter().all(|(range, _)| range.is_empty()));
        assert_eq!(shown[2], shown[0]);

        lines.resize_with(100, code);
        let mut editor = Editor::new(lines.clone());
        let mut hl = SyntectHighlighter::new(&settings("Rust"));
        editor.top = 80;
        editor.frame(&mut hl, usize::MAX);
        editor.check(&hl);
        assert_eq!(editor.shown[80], shown[0]);

        // One byte less, and it opens a comment.
        lines[1] = comment(LONGEST_LINE);
        assert_ne!(fresh_run(&lines[..3])[2], shown[0]);
    }

    /// Control characters and unfinished code do not make the parser panic.
    #[test]
    fn malformed_input_does_not_panic() {
        let mut hl = SyntectHighlighter::new(&settings("Rust"));
        for line in ["\u{0}\u{1}\u{2}", "```", "\"unterminated", "🙂🙂🙂", ""] {
            let _ = hl.highlight_line(line).count();
        }
    }
}

#[cfg(test)]
mod in_the_window {
    //! The colours that the editor of the app has, one frame after the other.
    use super::*;
    use crate::test_support::open_file;
    use crate::text_editor::{Action, Cursor, Edit, Motion, Position};
    use crate::{Message, Shell, core};
    use iced::window::RedrawRequest;
    use iced_core::text::highlighter::Highlighter as _;
    use iced_test::runtime::user_interface::{Cache, State, UserInterface};

    /// The app in a window, whose state is kept from one frame to the next.
    struct Window {
        shell: Shell,
        cache: Cache,
        renderer: iced::Renderer,
    }

    impl Window {
        fn new() -> Self {
            Self {
                shell: Shell::new().0,
                cache: Cache::default(),
                renderer: iced::Renderer::new(Font::DEFAULT, iced::Pixels(16.0)),
            }
        }

        /// Opens a file in a tab of its own, and draws it.
        fn open(&mut self, path: &str, text: &str) {
            open_file(&mut self.shell, path, text);
            self.draw(usize::MAX);
        }

        fn send(&mut self, message: Message) {
            let _ = self.shell.update(message);
            self.draw(usize::MAX);
        }

        /// Draws frames until none is due at once, but no more than `most`. As in iced, the
        /// widgets are built again only after a message. Returns how many frames changed the
        /// colours of the text, because iced paints all of it in those.
        fn draw(&mut self, most: usize) -> usize {
            let (mut frames, mut painted, mut due) = (0, 0, true);
            while due && frames < most {
                let mut messages = Vec::new();
                let mut ui = UserInterface::build(
                    self.shell.view(),
                    iced::Size::new(1000.0, 800.0),
                    std::mem::take(&mut self.cache),
                    &mut self.renderer,
                );
                while due && frames < most && messages.is_empty() {
                    frames += 1;
                    let text = self.shell.active_editor().drawn_text();
                    let now = std::time::Instant::now();
                    let redraw = iced::Event::Window(iced::window::Event::RedrawRequested(now));
                    let cursor = iced::mouse::Cursor::Unavailable;
                    let (state, _) = ui.update(
                        &[redraw],
                        cursor,
                        &mut self.renderer,
                        &mut iced::advanced::clipboard::Null,
                        &mut messages,
                    );
                    due = matches!(
                        state,
                        State::Updated {
                            redraw_request: RedrawRequest::NextFrame,
                            ..
                        }
                    );
                    let style = iced::advanced::renderer::Style::default();
                    ui.draw(&mut self.renderer, &self.shell.theme(), &style, cursor);
                    painted += usize::from(text.upgrade().is_none());
                }
                self.cache = ui.into_cache();
                for message in messages {
                    let _ = self.shell.update(message);
                    due = true;
                }
            }
            painted
        }

        /// How many lines of the active tab have been read.
        fn lines_read(&self) -> usize {
            let id = self.shell.core.active_doc().id;
            self.shell.buffers.highlighter(id).borrow().exact.line
        }

        /// The lines on screen that do not have the colours of a highlighter that starts at
        /// the top of the text.
        fn wrong_lines(&self) -> Vec<usize> {
            let doc = self.shell.core.active_doc();
            let mut from_the_top = SyntectHighlighter::new(&Settings {
                syntax: doc.language(),
                theme: self.shell.core.preferences().theme,
            });
            let editor = self.shell.active_editor();
            let on_screen = editor.lines_on_screen();
            let mut wrong = Vec::new();
            let lines = doc.content().split('\n').enumerate();
            for (i, line) in lines.take(on_screen.end) {
                let spans = from_the_top.highlight_line(line);
                let expected = letters(line, spans.map(|(range, h)| (range, rgba(h))));
                if on_screen.contains(&i) && letters(line, editor.colours(i)) != expected {
                    wrong.push(i);
                }
            }
            wrong
        }

        fn check(&self, what: &str) {
            let wrong = self.wrong_lines();
            assert!(wrong.is_empty(), "{what}: {wrong:?} have wrong colours");
        }
    }

    fn rgba(highlight: Highlight) -> [u8; 4] {
        let format = to_format(&highlight, &iced::Theme::Light);
        format.color.expect("every piece has a colour").into_rgba8()
    }

    /// The colour of each character of `line` that is not a blank.
    fn letters(
        line: &str,
        spans: impl IntoIterator<Item = (Range<usize>, [u8; 4])>,
    ) -> Vec<(usize, [u8; 4])> {
        let mut letters = Vec::new();
        for (range, colour) in spans {
            let start = range.start;
            let shown = line[range]
                .char_indices()
                .filter(|(_, c)| !c.is_whitespace());
            letters.extend(shown.map(|(i, _)| (start + i, colour)));
        }
        letters
    }

    /// An open comment in one tab used to colour the code in another one of the same
    /// language (#144).
    #[test]
    fn two_tabs_of_one_language_do_not_share_their_colours() {
        let mut window = Window::new();
        window.open("/tmp/code.rs", &"let x = 1;\n".repeat(200));
        window.open("/tmp/comment.rs", &format!("/*\n{}", "text\n".repeat(200)));
        window.check("the comment");

        window.send(Message::Core(core::Message::TabSelected(0)));
        window.check("the code");
        window.send(Message::Edit(Action::Scroll { lines: 100 }));
        assert!(window.shell.active_editor().lines_on_screen().start > 90);
        window.check("code that was not on screen yet");
        window.send(Message::Core(core::Message::ToggleTheme));
        window.check("a new theme");
        window.send(Message::Edit(Action::Scroll { lines: -60 }));
        window.check("code above it, which had the colours of the old theme");
    }

    /// iced tells the highlighter only about the last edit before a frame. The lines between
    /// two of them used to keep their old colours (#144).
    #[test]
    fn two_edits_before_a_frame_are_both_coloured() {
        let mut window = Window::new();
        window.open("/tmp/code.rs", &"let x = 1;\n".repeat(200));
        window.send(Message::Edit(Action::Scroll { lines: 45 }));
        let paste_at = |window: &mut Window, line, text: &str| {
            let position = Position { line, column: 0 };
            window.shell.active_editor_mut().move_to(Cursor {
                position,
                selection: None,
            });
            let paste = Edit::Paste(std::sync::Arc::new(text.to_string()));
            let _ = window.shell.update(Message::Edit(Action::Edit(paste)));
        };
        // The second edit is behind the state that is kept for line 64.
        paste_at(&mut window, 50, "/*");
        paste_at(&mut window, 70, "y");
        window.draw(usize::MAX);
        assert!(window.shell.active_editor().lines_on_screen().contains(&55));
        window.check("after both edits");

        // The next colours come from that state, so it must know about the first edit.
        window.send(Message::Edit(Action::Scroll { lines: 25 }));
        assert!(window.shell.active_editor().lines_on_screen().start > 64);
        paste_at(&mut window, 75, "z");
        window.draw(usize::MAX);
        window.check("after an edit further down");
    }

    /// Opens a long text that ends inside a comment, and goes to its end. Without the text
    /// above it, the comment looks like code.
    fn open_a_jump(window: &mut Window) {
        let code = "fn f(x: &str) -> Option<u32> { return Some(x.len()); }\n".repeat(1_000);
        let comment = "let x = 1;\n".repeat(100);
        window.open("/tmp/long.rs", &format!("{code}/*\n{comment}"));
        let end = Message::Edit(Action::Move(Motion::DocumentEnd));
        let _ = window.shell.update(end);
    }

    /// The lines on screen have colours at once, as a guess. While the app reads on, nothing
    /// is painted. When it knows the right colours, the whole window is drawn again, once
    /// (#138, ADR-0072).
    #[test]
    fn a_jump_shows_a_guess_and_paints_again_only_when_it_is_right() {
        let mut window = Window::new();
        open_a_jump(&mut window);
        window.draw(1);
        let last = window.shell.active_editor().lines_on_screen().end - 2;
        assert!(!window.shell.active_editor().colours(last).is_empty());
        assert!(
            window.wrong_lines().contains(&last),
            "this guess has to be wrong"
        );

        let nudge = window.shell.repaint_nudge;
        assert_eq!(window.draw(usize::MAX), 1, "frames that painted the text");
        assert_eq!(window.shell.repaint_nudge, nudge.wrapping_add(1));
        window.check("after reading on");
        // Colours need no layout of the lines that nobody saw (#162).
        let laid_out = window.shell.active_editor().lines_laid_out();
        assert!(laid_out < 200, "{laid_out} lines are laid out");
    }

    /// What was read of a text stays known while another tab is shown (#144).
    #[test]
    fn a_tab_goes_on_reading_where_it_was() {
        let mut window = Window::new();
        window.open("/tmp/other.rs", "fn main() {}\n");
        open_a_jump(&mut window);
        window.draw(3);
        let read = window.lines_read();
        window.send(Message::Core(core::Message::TabSelected(0)));
        window.check("the other tab");
        let _ = window
            .shell
            .update(Message::Core(core::Message::TabSelected(1)));
        assert_eq!(window.lines_read(), read);
        window.draw(usize::MAX);
        window.check("the first tab");
    }
}
