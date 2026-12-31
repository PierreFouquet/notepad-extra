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
//! change of theme only the lines on screen get theirs again (ADR-0300).
//!
//! It sets colours only, no bold or italic (ADR-0173). The colours follow the app's
//! light or dark theme (#36).

use crate::text_editor::ViewHighlighter;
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

/// Where the parser is at the start of a line. A theme changes nothing here (ADR-0300).
#[derive(Debug, Clone)]
struct LineState {
    parser: ParseState,
    scopes: ScopeStack,
}

/// The states of a text, as far as it has been read.
struct States {
    /// `checkpoints[k]` is the state at the start of line `k * CHECKPOINT_INTERVAL`
    /// (#126). There is one for every such line up to `line`, line 0 included, so the
    /// list is never empty.
    checkpoints: Vec<LineState>,
    /// The next line to read, and the state at its start.
    line: usize,
    state: LineState,
}

impl States {
    fn new(state: LineState) -> Self {
        Self {
            checkpoints: vec![state.clone()],
            line: 0,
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

    /// The last checkpoint at or before `line`, and the line it belongs to.
    fn before(&self, line: usize) -> (usize, &LineState) {
        let k = (line / CHECKPOINT_INTERVAL).min(self.checkpoints.len() - 1);
        (k * CHECKPOINT_INTERVAL, &self.checkpoints[k])
    }

    /// The text has changed from `line` on, which can be past the last line that was read.
    fn go_back(&mut self, line: usize) {
        if line < self.line {
            let k = line / CHECKPOINT_INTERVAL;
            self.checkpoints.truncate(k + 1);
            self.state = self.checkpoints[k].clone();
            self.line = k * CHECKPOINT_INTERVAL;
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
    exact: States,
    /// The lines that have their colours. It never ends past `exact.line`.
    coloured: Range<usize>,
    /// The state at the start of line `coloured.end`, which gets its colours next.
    state: LineState,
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
            exact: States::new(state.clone()),
            coloured: 0..0,
            state,
            spans: Vec::new(),
        }
    }

    /// Colour the lines again from the last checkpoint at or before `line`.
    fn start_at(&mut self, line: usize) {
        let (start, state) = self.exact.before(line);
        self.state = state.clone();
        self.coloured = start..start;
    }
}

impl ViewHighlighter for SyntectHighlighter {
    fn look_at(&mut self, top: usize) {
        if !(self.coloured.start..=self.coloured.end).contains(&top) {
            self.start_at(top);
        }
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
            self.start_at(0);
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
        if self.coloured.end > self.exact.line {
            self.start_at(line);
        }
    }

    fn highlight_line(&mut self, line: &str) -> Self::Iterator<'_> {
        // `parse_line` moves the parser past this line. The iterator below does the
        // same for the scopes, but only if it runs to its end. After that, `state` is
        // the one at the start of the next line.
        let state = &mut self.state;
        let ops = state
            .parser
            .parse_line(line, self.syntaxes)
            .unwrap_or_default();
        let mut colours = HighlightState::new(&self.inner, std::mem::take(&mut state.scopes));

        self.spans.clear();
        self.spans.extend(
            RangedHighlightIterator::new(&mut colours, &ops, line, &self.inner)
                .map(|(style, _text, range)| (range, Highlight(style))),
        );
        state.scopes = colours.path;
        // After a very long line, give its memory back at the next ordinary one
        // (ADR-0174).
        if self.spans.capacity() > SPANS_SHRINK_ABOVE && self.spans.len() <= SPANS_KEEP {
            self.spans.shrink_to(SPANS_KEEP);
        }

        if self.coloured.end == self.exact.line {
            self.exact.push(self.state.clone());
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
        let mut fresh = SyntectHighlighter::new(&dark);
        let fresh: Vec<_> = lines.iter().map(|l| spans_of(&mut fresh, l)).collect();

        let mut hl = SyntectHighlighter::new(&settings("Rust"));
        for l in &lines {
            let _ = hl.highlight_line(l).count();
        }
        hl.update(&dark);
        let top = 4 * CHECKPOINT_INTERVAL + 5;
        hl.look_at(top);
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
        let mut hl = SyntectHighlighter::new(&settings("Rust"));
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
        // One very long line.
        let mut hl = SyntectHighlighter::new(&settings("Rust"));
        let long = "a+".repeat(40_000);
        let _ = hl.highlight_line(&long).count();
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
    use crate::text_editor::Action;
    use crate::{Message, Shell, core};
    use iced_core::text::highlighter::Highlighter as _;
    use iced_test::runtime::{UserInterface, user_interface::Cache};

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
            self.frame();
        }

        fn send(&mut self, message: Message) {
            let _ = self.shell.update(message);
            self.frame();
        }

        fn frame(&mut self) {
            let mut messages = Vec::new();
            let mut ui = UserInterface::build(
                self.shell.view(),
                iced::Size::new(1000.0, 800.0),
                std::mem::take(&mut self.cache),
                &mut self.renderer,
            );
            let now = std::time::Instant::now();
            let redraw = iced::Event::Window(iced::window::Event::RedrawRequested(now));
            let cursor = iced::mouse::Cursor::Unavailable;
            let _ = ui.update(
                &[redraw],
                cursor,
                &mut self.renderer,
                &mut iced::advanced::clipboard::Null,
                &mut messages,
            );
            let style = iced::advanced::renderer::Style::default();
            ui.draw(&mut self.renderer, &self.shell.theme(), &style, cursor);
            self.cache = ui.into_cache();
            for message in messages {
                let _ = self.shell.update(message);
            }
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
}
