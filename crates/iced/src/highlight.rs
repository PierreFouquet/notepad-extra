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
//! A long line gets its colours in a thread, and is shown without them until they are there
//! (ADR-0310), or after an edit with the old ones (ADR-0311).
//!
//! It sets colours only, no bold or italic (ADR-0173). The colours follow the app's
//! light or dark theme (#36).

use crate::text_editor::{Reading, ViewHighlighter};
use std::borrow::Cow;
use std::collections::VecDeque;
use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::LazyLock;
use std::sync::mpsc::{Receiver, RecvTimeoutError, SendError, Sender, channel};
use std::time::{Duration, Instant};

use iced::{Color, Font};
use iced_core::text::highlighter::{self, Format};
use notepad_core as core;
use notepad_syntax::ThemeMode;

use syntect::highlighting::{
    HighlightState, Highlighter as SyntectInner, RangedHighlightIterator, Style,
};
use syntect::parsing::{ParseState, ScopeStack};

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

/// A line with more bytes than this has no colours. The parser cannot stop inside a line, so each
/// key in a longer one could keep the thread busy for seconds (ADR-0304).
const LONGEST_LINE: usize = 16 * 1024;

/// A line with more bytes than this gets its colours in the thread (ADR-0310).
const LONG_LINE: usize = 1024;

/// While several long lines wait for their colours, new ones are shown this often, because the
/// whole window is painted each time (ADR-0072). If that takes long, as in a very large window, the
/// pause is three times as long as the painting took (ADR-0317).
const SHOW_COLOURS: Duration = Duration::from_millis(100);
/// But it is never longer than this.
const LONGEST_PAUSE: Duration = Duration::from_secs(2);

/// What the parser reads of `line`: nothing if it is too long.
fn readable(line: &str) -> &str {
    if line.len() > LONGEST_LINE { "" } else { line }
}

fn is_long(line: &str) -> bool {
    readable(line).len() > LONG_LINE
}

/// Where the parser is at the start of a line. A theme changes nothing here (ADR-0300).
#[derive(Debug, Clone, PartialEq)]
struct LineState {
    parser: ParseState,
    scopes: ScopeStack,
}

/// A part of a line and its colour.
type Span = (Range<usize>, Highlight);

/// A line that was coloured. Wherever the same text comes after the same state, it has the
/// same colours and leads to the same state.
struct Remembered {
    text: String,
    before: LineState,
    after: LineState,
    spans: Box<[Span]>,
}

/// The colour of all of `line` while it has no others. It is that of ordinary text.
fn plain(theme: &SyntectInner<'_>, line: &str) -> Span {
    (0..line.len(), Highlight(theme.get_default()))
}

/// Colours `line`. `styles` are those of the scopes at the end of the line that was coloured last,
/// in the same theme. If `line` goes on from there, they need not be made anew. Making them takes
/// time by the square of their number, and in some made-up texts that grows without an end (#138).
fn colour(
    theme: &SyntectInner<'_>,
    styles: &mut Option<HighlightState>,
    line: String,
    before: LineState,
) -> Remembered {
    #[cfg(test)]
    assert!(!line.contains(tests::PANIC), "a test asks for this panic");
    let mut parser = before.parser.clone();
    let ops = parser.parse_line(&line, notepad_syntax::syntax_set());
    let ops = ops.unwrap_or_default();
    let last = styles.take().filter(|last| last.path == before.scopes);
    let mut colours = last.unwrap_or_else(|| HighlightState::new(theme, before.scopes.clone()));
    // The iterator moves the scopes past the line, but only if it runs to its end.
    let mut spans: Vec<Span> = Vec::new();
    for (style, _text, range) in RangedHighlightIterator::new(&mut colours, &ops, &line, theme) {
        match spans.last_mut() {
            Some((last, Highlight(same))) if *same == style => last.end = range.end,
            _ => spans.push((range, Highlight(style))),
        }
    }
    let scopes = colours.path.clone();
    *styles = Some(colours);
    Remembered {
        text: line,
        before,
        after: LineState { parser, scopes },
        spans: spans.into(),
    }
}

/// A long line that needs its colours.
struct Errand {
    theme: ThemeMode,
    line: String,
    before: LineState,
    answer: Sender<Remembered>,
}

impl Errand {
    fn run(self) {
        let theme = SyntectInner::new(notepad_syntax::highlight_theme(self.theme));
        // Do not let a panic of the parser out. It would end the thread, and the window would then
        // read the same line itself.
        let work = || colour(&theme, &mut None, self.line.clone(), self.before.clone());
        let coloured = catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|_| Remembered {
            spans: Box::default(),
            text: self.line,
            before: self.before.clone(),
            after: self.before,
        });
        // Nobody may want the colours any more.
        let _ = self.answer.send(coloured);
    }
}

/// The thread for the long lines of all tabs. Do not start one for each line: the regex engine
/// keeps up to eight sets of its caches for threads that come and go (ADR-0310).
static THREAD: LazyLock<Sender<Errand>> = LazyLock::new(|| {
    let (thread, errands) = channel::<Errand>();
    // If there can be no thread, `errands` is dropped, and `send` says so.
    let _ = std::thread::Builder::new()
        .name("colours".to_owned())
        .spawn(move || errands.into_iter().for_each(Errand::run));
    thread
});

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
    inner: SyntectInner<'static>,
    /// For [`colour`].
    styles: Option<HighlightState>,
    /// The right states, from line 0 on.
    exact: States,
    /// While the view is further down than those: states that begin near the view, as if
    /// the text did (ADR-0300). The lines on screen then have their colours from here.
    guess: Option<States>,
    /// The lines that have their colours. It ends past the last known state only if one of them
    /// is `behind`.
    coloured: Range<usize>,
    /// The first of the coloured lines that the thread is not done with, and the state at its
    /// start. It has no colours yet, or those from before an edit (ADR-0311), and the lines after
    /// it have theirs as if it was not there, or as before the edit.
    behind: Option<(usize, LineState)>,
    /// Where the thread sends its answer. It gets only one line at a time, so no line has to
    /// wait for several that have changed since.
    asked: Option<Receiver<Remembered>>,
    /// When colours from the thread were shown for the last time.
    shown: Option<Instant>,
    /// When the last frame began, if another one was due right after it, and whether it has painted
    /// lines that got their colours in it.
    frame: Option<Instant>,
    painted: bool,
    /// How long the slowest of the frames that did so took since `shown`. The others may have
    /// painted nothing, and can seem long because the user was in another tab. If they leave during
    /// one that counts, the next colours can come up to 1.3 s late.
    slowest: Duration,
    /// The state at the start of line `coloured.end`, which gets its colours next.
    state: LineState,
    /// The lines that were coloured last, in the colours of this theme.
    remembered: VecDeque<Remembered>,
    /// How many lines the view had when [`ViewHighlighter::read_on`] was called last.
    rows: usize,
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
            inner: SyntectInner::new(theme),
            styles: None,
            exact: States::new(0, state.clone()),
            guess: None,
            coloured: 0..0,
            behind: None,
            asked: None,
            shown: None,
            frame: None,
            painted: false,
            slowest: Duration::ZERO,
            state,
            remembered: VecDeque::new(),
            rows: 0,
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
        self.behind = None;
    }

    /// The place in `remembered` of a line that comes after the state `before`.
    fn find(&self, line: &str, before: &LineState) -> Option<usize> {
        let same = |old: &Remembered| old.text == line && old.before == *before;
        self.remembered.iter().position(same)
    }

    /// Takes such a line out. Every caller remembers it again, which puts it behind the others.
    /// Where it was, it could be dropped right before its next turn.
    fn take(&mut self, line: &str, before: &LineState) -> Option<Remembered> {
        let known = self.find(line, before)?;
        self.remembered.remove(known)
    }

    /// What a long line shows until the thread is done with it: the colours of the remembered line
    /// that is most like it, moved along with their letters, and the state after that one. There
    /// are none if less than half of the line is the same (ADR-0311).
    fn old_colours(&self, line: &str) -> Option<(Vec<Span>, LineState)> {
        let enough = line.len().div_ceil(2);
        let long = self.remembered.iter().filter(|r| r.text.len() >= enough);
        let like = long.filter_map(|old| {
            let edit = core::diff(&old.text, line).unwrap_or_default();
            let same = old.text.len() - edit.removed.len();
            (same >= enough).then_some((same, old, edit))
        });
        let (_, old, edit) = like.max_by_key(|(same, ..)| *same)?;
        let (start, end) = (edit.at, edit.at + edit.removed.len());
        let moved = |place: usize| {
            if place < start {
                place
            } else {
                place.max(end) - end + start + edit.inserted.len()
            }
        };
        let spans = old.spans.iter();
        let spans = spans.map(|(range, colour)| (moved(range.start)..moved(range.end), *colour));
        Some((spans.collect(), old.after.clone()))
    }

    /// Remembers `line`, and at most twice as many lines as the view needs. After an edit, those
    /// on screen and the up to 31 above them are gone through in their order. With less room,
    /// each would be dropped right before its turn, and there would be no end (ADR-0313).
    fn remember(&mut self, line: Remembered) {
        self.remembered.push_back(line);
        let most = 2 * (self.rows + CHECKPOINT_INTERVAL);
        let too_many = self.remembered.len().saturating_sub(most);
        self.remembered.drain(..too_many);
    }

    /// The colours of a long line, from the thread, or `None` if they are not there when `stop`
    /// says so.
    fn ask(
        &mut self,
        line: &str,
        before: &LineState,
        mut stop: impl FnMut() -> bool,
    ) -> Option<Remembered> {
        loop {
            let asked = self.asked.get_or_insert_with(|| {
                let (answer, asked) = channel();
                let errand = Errand {
                    theme: self.settings.theme,
                    line: line.to_owned(),
                    before: before.clone(),
                    answer,
                };
                if let Err(SendError(errand)) = THREAD.send(errand) {
                    errand.run();
                }
                asked
            });
            match asked.recv_timeout(Duration::from_millis(1)) {
                Ok(answer) => {
                    self.asked = None;
                    if answer.text == line && answer.before == *before {
                        return Some(answer);
                    }
                    // It is about an older text, or another line. That one may come again.
                    self.remember(answer);
                }
                Err(RecvTimeoutError::Timeout) if stop() => return None,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => self.asked = None,
            }
        }
    }

    /// Remembers the colours of the lines that the next frame shows, up to the last long one
    /// before line `end`. Says whether it came that far before `stop` said so.
    fn prepare<'a>(
        &mut self,
        end: usize,
        line: impl Fn(usize) -> Cow<'a, str>,
        mut stop: impl FnMut() -> bool,
    ) -> bool {
        let next = (self.coloured.end, self.state.clone());
        let (start, mut state) = self.behind.clone().unwrap_or(next);
        let Some(last) = (start..end).rfind(|&i| is_long(&line(i))) else {
            return true;
        };
        for i in start..=last {
            let text = line(i);
            let text = readable(&text);
            let coloured = match self.take(text, &state) {
                None if is_long(text) => self.ask(text, &state, &mut stop),
                None => {
                    let text = text.to_owned();
                    Some(colour(&self.inner, &mut self.styles, text, state.clone()))
                }
                known => known,
            };
            let Some(coloured) = coloured else {
                return false;
            };
            state = coloured.after.clone();
            self.remember(coloured);
        }
        true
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
        // From a long line that still waits to the end of the view, there must not be more lines
        // than are remembered (ADR-0313). One further up has to wait until it is in view again.
        let far_up = self.behind.as_ref().is_some_and(|(i, _)| *i < start);
        let coloured = self.coloured.start..=self.coloured.end;
        if other_states || far_up || !coloured.contains(&top) {
            self.start_at(top);
        }
    }

    fn colour_again(&mut self) {
        self.coloured.start = self.coloured.end;
    }

    fn read_on<'a>(
        &mut self,
        view: Range<usize>,
        line: impl Fn(usize) -> Cow<'a, str>,
        mut stop: impl FnMut() -> bool,
    ) -> Reading {
        self.rows = view.len();
        let now = Instant::now();
        let last = self.frame.replace(now);
        if let Some(last) = last.filter(|_| self.painted) {
            self.slowest = self.slowest.max(now - last);
        }
        self.painted = false;
        // What is on screen comes first.
        self.look_at(view.start);
        let all = self.prepare(view.end, &line, &mut stop);
        let pause = (3 * self.slowest).clamp(SHOW_COLOURS, LONGEST_PAUSE);
        let show = all || self.shown.is_none_or(|at| at.elapsed() >= pause);
        if show
            && let Some((i, state)) = self.behind.clone()
            && (all || self.find(readable(&line(i)), &state).is_some())
        {
            (self.coloured.end, self.state) = (i, state);
            self.behind = None;
            self.shown = Some(Instant::now());
            self.slowest = Duration::ZERO;
            return Reading::Arrived;
        }
        if !all {
            return Reading::More;
        }

        let start = checkpoint_line(view.start);
        while self.exact.line < start {
            if stop() {
                return Reading::More;
            }
            let mut state = self.exact.state.clone();
            let text = line(self.exact.line);
            let text = readable(&text);
            if !is_long(text) {
                let ops = state.parser.parse_line(text, notepad_syntax::syntax_set());
                for (_, op) in ops.unwrap_or_default() {
                    // It fails only if the language takes away more scopes than there are.
                    let _ = state.scopes.apply(&op);
                }
            } else if let Some(known) = self.find(text, &state) {
                state = self.remembered[known].after.clone();
            } else if let Some(coloured) = self.ask(text, &state, &mut stop) {
                state = coloured.after;
            } else {
                return Reading::More;
            }
            self.exact.push(state);
        }
        if self.guess.take().is_none() {
            self.frame = None;
            return Reading::Done;
        }
        self.start_at(view.start);
        Reading::Arrived
    }
}

impl highlighter::Highlighter for SyntectHighlighter {
    type Settings = Settings;
    type Highlight = Highlight;
    type Iterator<'a> = std::vec::IntoIter<Span>;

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
            self.styles = None;
            self.remembered.clear();
            self.asked = None;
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
        let plain = plain(&self.inner, line);
        let line = readable(line);
        let state = self.state.clone();
        let coloured = match self.take(line, &state) {
            None if !is_long(line) => {
                let line = line.to_owned();
                Some(colour(&self.inner, &mut self.styles, line, state))
            }
            known => known,
        };
        let (mut spans, after) = if let Some(coloured) = coloured {
            let shown = (coloured.spans.to_vec(), coloured.after.clone());
            self.remember(coloured);
            shown
        } else {
            if self.behind.is_none() {
                self.behind = Some((self.coloured.end, self.state.clone()));
            }
            let old = self.old_colours(line);
            old.unwrap_or_else(|| (Vec::new(), self.state.clone()))
        };
        // One without colours looks like ordinary text.
        if spans.is_empty() && !plain.0.is_empty() {
            spans.push(plain);
        }
        self.state = after;

        let states = self.guess.as_mut().unwrap_or(&mut self.exact);
        if self.behind.is_none() && self.coloured.end == states.line {
            states.push(self.state.clone());
        }
        self.coloured.end += 1;
        self.painted = true;

        spans.into_iter()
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

    /// The parser panics in a line with this.
    pub(super) const PANIC: &str = "\u{0}panic";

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

    /// A line without colours in the light theme.
    fn no_colours(line: &str) -> Spans {
        let theme = SyntectInner::new(notepad_syntax::highlight_theme(ThemeMode::Light));
        let (range, colour) = plain(&theme, line);
        vec![(range, colour.0)]
    }

    /// The spans of every line, one after the other from the top.
    fn fresh_run(lines: &[String]) -> Vec<Spans> {
        fresh_run_with(&settings("Rust"), lines)
    }

    fn fresh_run_with(settings: &Settings, lines: &[String]) -> Vec<Spans> {
        let mut state = SyntectHighlighter::new(settings).state;
        let theme = SyntectInner::new(notepad_syntax::highlight_theme(settings.theme));
        let spans = lines.iter().map(|line| {
            let coloured = colour(&theme, &mut None, readable(line).to_owned(), state.clone());
            state = coloured.after;
            coloured
                .spans
                .iter()
                .map(|(r, h)| (r.clone(), h.0))
                .collect()
        });
        spans.collect()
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
        /// The colours of each line, or none if it was never on screen or has lost them.
        shown: Vec<Spans>,
        top: usize,
        rows: usize,
        /// How many lines got colours, those above the view too.
        coloured: usize,
    }

    impl Editor {
        /// How many lines the view has, if a test sets no other number.
        const ROWS: usize = 12;

        fn new(lines: Vec<String>) -> Self {
            Self {
                shown: vec![Vec::new(); lines.len()],
                lines,
                top: 0,
                rows: Self::ROWS,
                coloured: 0,
            }
        }

        fn on_screen(&self) -> Range<usize> {
            self.top..(self.top + self.rows).min(self.lines.len())
        }

        /// Puts `new` in the place of `old`, as after an edit.
        fn replace(&mut self, hl: &mut SyntectHighlighter, old: Range<usize>, new: Vec<String>) {
            hl.change_line(old.start);
            self.shown.splice(old.clone(), vec![Vec::new(); new.len()]);
            self.lines.splice(old, new);
        }

        /// The lines out of sight lose their colours, as after some pages (ADR-0318).
        fn forget(&mut self) {
            let view = self.on_screen();
            let lines = self.shown.iter_mut().enumerate();
            let lines = lines.filter(|(i, _)| !view.contains(i));
            lines.for_each(|(_, spans)| spans.clear());
        }

        /// Lets the highlighter read no more than `most` lines, and draws a frame. It waits about
        /// `most` milliseconds for a long line.
        fn frame(&mut self, hl: &mut SyntectHighlighter, most: usize) -> Reading {
            let reading = self.read_on(hl, most);
            self.draw(hl);
            reading
        }

        fn read_on(&mut self, hl: &mut SyntectHighlighter, most: usize) -> Reading {
            // The widget looks at this after each layout.
            let mut known = self.on_screen().take_while(|&i| i < hl.current_line());
            if known.any(|i| self.shown[i].is_empty() && !self.lines[i].is_empty()) {
                hl.colour_again();
            }
            let mut read = 0;
            let stop = || {
                read += 1;
                read > most
            };
            let line = |i: usize| Cow::Borrowed(self.lines[i].as_str());
            hl.read_on(self.on_screen(), line, stop)
        }

        fn draw(&mut self, hl: &mut SyntectHighlighter) {
            hl.look_at(self.top);
            for i in hl.current_line()..self.on_screen().end {
                self.shown[i] = spans_of(hl, &self.lines[i]);
                self.coloured += 1;
            }
        }

        /// Draws frames until none is due.
        fn finish(&mut self, hl: &mut SyntectHighlighter) {
            let rests = (0..100).any(|_| self.frame(hl, usize::MAX) == Reading::Done);
            assert!(rests, "it still asks for frames");
        }

        /// The lines on screen have the right colours, or those of a text that begins with
        /// the guess. If the thread is not done with one, this looks only at those before it.
        fn check(&self, hl: &SyntectHighlighter) {
            let mut view = self.on_screen();
            if let Some((behind, _)) = hl.behind {
                view.end = behind.max(view.start);
            }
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

        // Twice as many as the view needs are kept. A third of these lines have a number, so
        // there are more different ones.
        for top in (0..1_000).step_by(10) {
            editor.top = top;
            editor.frame(&mut hl, usize::MAX);
        }
        let needed = editor.on_screen().len() + CHECKPOINT_INTERVAL;
        assert_eq!(hl.remembered.len(), 2 * needed);
    }

    /// The first line that the view needs is still known when the last one is. When only 256 lines
    /// were kept, a window with more than 225 rows was painted again and again, and never came to
    /// rest.
    #[test]
    fn a_tall_view_comes_to_rest() {
        let mut lines: Vec<_> = (0..500).map(|i| format!("let x{i} = {i};")).collect();
        let (top, rows) = (63, 400);
        for i in [32, top + rows - 1] {
            lines[i] = format!("let x{i} = [{}];", "1, ".repeat(LONG_LINE / 3 + 1));
        }
        let mut editor = Editor {
            top,
            rows,
            ..Editor::new(lines)
        };
        let mut hl = SyntectHighlighter::new(&settings("Rust"));
        editor.finish(&mut hl);
        editor.check(&hl);

        // And a key at the top reads only its own line again.
        let before = hl.remembered.len();
        editor.replace(&mut hl, top..top + 1, vec!["let y = 1;".to_owned()]);
        editor.frame(&mut hl, usize::MAX);
        assert_eq!(hl.remembered.len(), before + 1);
    }

    /// Cost pin: a line does not pay for the scopes that those before it have opened. Those of `new `
    /// never end. If the styles of all of them are made anew for each line, `rest` is 10 to 30 times
    /// `nest`, and otherwise about a third of it.
    #[test]
    fn deep_nesting_is_paid_for_once() {
        let mut hl = SyntectHighlighter::new(&settings("JavaScript"));
        let mut time = |line: &str, times: usize| {
            let start = Instant::now();
            for _ in 0..times {
                let _ = hl.highlight_line(line).count();
            }
            start.elapsed()
        };
        let nest = time(&"new ".repeat(250), 8);
        let rest = time("new ", 100);
        assert!(hl.state.scopes.len() > 2_000, "it does not nest any more");
        assert!(rest < 2 * nest, "{rest:?} after {nest:?}");
    }

    /// Some of the lines that the view needs are still known, but as the oldest of all. Those that
    /// are missing must not push them out in the same frame, or some would have wrong colours until
    /// the next.
    #[test]
    fn a_known_line_is_not_dropped_before_its_turn() {
        let mut lines: Vec<_> = (0..300).map(|i| format!("let x{i} = {i};")).collect();
        // Line 0 opens a comment and line 19 ends it. Both are long.
        lines[0] = format!("/*{}", "9".repeat(LONG_LINE));
        lines[19] = format!("*/ let y = [{}];", "1, ".repeat(LONG_LINE / 3 + 1));
        let mut editor = Editor::new(lines);
        let mut hl = SyntectHighlighter::new(&settings("Rust"));
        for top in [0, 32, 44, 56, 68, 80, 92] {
            editor.top = top;
            editor.finish(&mut hl);
        }
        editor.top = 8;
        assert_eq!(editor.frame(&mut hl, usize::MAX), Reading::Done);
        assert!(hl.behind.is_none(), "line 0 was dropped");
        editor.check(&hl);
    }

    /// A long line of TypeScript, which takes the thread some tenths of a second.
    fn slow_line(end: &str) -> String {
        let code = "function f(a,b){if(a>0){return b[a]+`x${a}`}else{c.push(b[1])}}";
        code.repeat((LONGEST_LINE - end.len()) / code.len()) + end
    }

    /// A long line can go out of sight before it has its colours. When it kept the ones below it
    /// waiting, more lines were gone through in each frame than are remembered, and there was no
    /// end (ADR-0313).
    #[test]
    fn a_long_line_that_went_out_of_sight_holds_nothing_up() {
        let mut lines: Vec<_> = (0..1_000).map(|i| format!("let x{i} = {i};")).collect();
        let (first, second) = (5, 155);
        lines[first] = slow_line("");
        lines[second] = slow_line("1");
        let mut editor = Editor::new(lines);
        let mut hl = SyntectHighlighter::new(&settings("TypeScript"));
        // It has read the whole text, and does not remember the first lines any more.
        editor.top = 900;
        editor.finish(&mut hl);
        for top in (0..=second).step_by(10) {
            editor.top = top;
            editor.frame(&mut hl, 0);
        }
        let start = Instant::now();
        while editor.frame(&mut hl, 8) != Reading::Done {
            assert!(start.elapsed() < Duration::from_secs(60), "never done");
        }
        editor.check(&hl);
    }

    /// The pause between new colours depends on how long the frames take (ADR-0317), and not on
    /// how long nobody touched the app.
    #[test]
    fn a_rest_is_no_slow_frame() {
        let mut lines = vec!["let x = 1;".to_owned(); 200];
        lines[100] = slow_line("");
        let mut editor = Editor::new(lines);
        let mut hl = SyntectHighlighter::new(&settings("TypeScript"));
        editor.top = 95;
        assert_eq!(editor.frame(&mut hl, 0), Reading::More);
        editor.top = 0;
        assert_eq!(editor.frame(&mut hl, 0), Reading::Done);
        hl.slowest = Duration::ZERO;
        std::thread::sleep(Duration::from_millis(5));
        editor.frame(&mut hl, 0);
        assert_eq!(hl.slowest, Duration::ZERO);
    }

    /// Nor does it depend on how long the user was in another tab while a long line had to wait.
    #[test]
    fn the_time_in_another_tab_is_no_slow_frame() {
        let mut editor = Editor::new(vec![slow_line("")]);
        let mut hl = SyntectHighlighter::new(&settings("TypeScript"));
        for _ in 0..3 {
            assert_eq!(editor.frame(&mut hl, 0), Reading::More);
        }
        let slowest = hl.slowest;
        std::thread::sleep(Duration::from_millis(50));
        editor.frame(&mut hl, 0);
        assert!(hl.slowest <= slowest, "{:?}", hl.slowest);
    }

    /// Cost pin for #710.
    #[test]
    fn the_window_does_not_wait_for_long_lines() {
        let lines: Vec<_> = (0..Editor::ROWS)
            .map(|i| slow_line(&i.to_string()))
            .collect();
        let start = Instant::now();
        assert!(fresh_run_with(&settings("TypeScript"), &lines[..1])[0].len() > 1_000);
        let one_line = start.elapsed();

        let mut hl = SyntectHighlighter::new(&settings("TypeScript"));
        let mut editor = Editor::new(lines);
        let start = Instant::now();
        for _ in 0..3 {
            assert_eq!(editor.frame(&mut hl, 0), Reading::More);
        }
        let all_lines = start.elapsed();
        assert!(
            all_lines < one_line,
            "{all_lines:?}, one takes {one_line:?}"
        );
    }

    /// Cost pin for #710. The whole window is painted each time that there are new colours, so
    /// those of several lines are shown together. But the first ones do not wait for the last.
    /// In a window that needs long to paint them, there are more lines each time (ADR-0317).
    #[test]
    fn many_long_lines_are_painted_a_few_times() {
        let items = r#"{"a":1.5,"b":"c"},"#.repeat(200);
        let lines: Vec<_> = (0..40).map(|i| format!("[{items}{i}]")).collect();
        let slow = Duration::from_millis(60);
        // After a message, iced asks again before it paints, and more often with the wheel and keys.
        for (painting, asks) in [(Duration::ZERO, 1), (slow, 1), (slow, 2)] {
            let pause = SHOW_COLOURS.max(3 * painting);
            let mut editor = Editor::new(lines.clone());
            editor.rows = lines.len();
            let mut hl = SyntectHighlighter::new(&settings("JSON"));
            let (start, mut painted, mut last) = (Instant::now(), 0, None);
            loop {
                assert!(start.elapsed() < Duration::from_secs(60), "never done");
                let before = Instant::now();
                let reading = editor.read_on(&mut hl, 0);
                if reading == Reading::Arrived {
                    // Or one slow picture would hold up the colours until the file is closed.
                    assert_eq!(hl.slowest, Duration::ZERO);
                    for _ in 0..asks {
                        editor.read_on(&mut hl, 0);
                    }
                }
                editor.draw(&mut hl);
                if reading == Reading::Arrived {
                    let all = hl.behind.is_none();
                    let early = last.is_some_and(|last: Instant| last.elapsed() < pause);
                    assert!(all || !early, "painted twice in {pause:?}");
                    last = Some(before);
                    painted += 1;
                    std::thread::sleep(painting);
                }
                if reading == Reading::Done {
                    break;
                }
            }
            assert!(painted > 2, "no colours before the last line had them");
            editor.check(&hl);
        }
    }

    /// We know of no real text that makes the parser panic, so the test asks for it.
    #[test]
    fn a_panic_of_the_parser_in_a_long_line_costs_only_its_colours() {
        let bad = format!("let x = 1;{PANIC}{}", " ".repeat(LONG_LINE));
        let good = format!("let x = [{}];", "1, ".repeat(LONG_LINE / 3 + 1));
        let mut editor = Editor::new(vec![bad.clone(), good.clone()]);
        let mut hl = SyntectHighlighter::new(&settings("Rust"));
        editor.finish(&mut hl);
        assert_eq!(editor.shown[0], no_colours(&bad));
        // The thread goes on after it.
        assert_eq!(editor.shown[1], fresh_run(&[good])[0]);
    }

    /// The lines after a long one have their colours at once, as if it was not there. When the
    /// thread is done with it, they get the right ones.
    #[test]
    fn a_long_line_gets_its_colours_later() {
        let code = "let x = 1;".to_string();
        let mut lines = vec![code.clone(), slow_line("/*"), code.clone()];
        let typescript = settings("TypeScript");
        let fresh = fresh_run_with(&typescript, &lines);
        lines[1] = slow_line("");
        lines.resize(100, code);
        let mut hl = SyntectHighlighter::new(&typescript);
        let mut editor = Editor::new(lines);
        assert_eq!(editor.frame(&mut hl, 0), Reading::More);
        assert_eq!(editor.shown[0], fresh[0]);
        assert_eq!(editor.shown[1], no_colours(&editor.lines[1]));
        assert_eq!(
            hl.exact.line, 1,
            "nobody knows the state after the long line"
        );

        // The line changes before the thread is done, and then the view moves away from it.
        editor.replace(&mut hl, 1..2, vec![slow_line("/*")]);
        assert_eq!(editor.frame(&mut hl, 0), Reading::More);
        assert_eq!(editor.shown[1], no_colours(&editor.lines[1]));
        assert_eq!(editor.shown[2], fresh[0]);
        editor.top = 80;
        assert_eq!(editor.frame(&mut hl, 0), Reading::More);
        assert_eq!(editor.shown[80], fresh[0], "a guess");
        editor.finish(&mut hl);
        assert_eq!(editor.shown[80], fresh[2]);
        editor.top = 0;
        editor.finish(&mut hl);
        editor.check(&hl);
        assert_eq!(editor.shown[2], fresh[2]);
        assert!(editor.shown[1].len() > 1_000);
    }

    /// The line opens a comment, and the lines after it stay in its colour too.
    #[test]
    fn an_edited_long_line_keeps_its_colours_until_the_new_ones_are_there() {
        let line = slow_line("/*");
        let mut hl = SyntectHighlighter::new(&settings("TypeScript"));
        let mut editor = Editor::new(vec![line.clone(), "let x = 1;".to_string()]);
        editor.finish(&mut hl);
        let before = editor.shown.clone();
        assert!(before[0].len() > 1_000);

        // Two keys, one after the other, in the name of the first function.
        for typed in ["g", "gh"] {
            let new = line.replacen("function f", &format!("function f{typed}"), 1);
            editor.replace(&mut hl, 0..1, vec![new.clone()]);
            assert_eq!(editor.frame(&mut hl, 0), Reading::More);
            assert_eq!(
                colours(&new[10 + typed.len()..], &editor.shown[0], 10 + typed.len()),
                colours(&line[10..], &before[0], 10),
            );
            let name = colours(&new[9..10 + typed.len()], &editor.shown[0], 9);
            assert_eq!(
                name,
                vec![name[0]; 1 + typed.len()],
                "one colour for the name"
            );
            assert_eq!(editor.shown[1], before[1]);
        }
        editor.finish(&mut hl);
        editor.check(&hl);
    }

    /// The colour of each letter of `part`, which begins at byte `at` of its line.
    fn colours(part: &str, spans: &Spans, at: usize) -> Vec<Option<Style>> {
        let mut spans = spans.iter().peekable();
        let colour = |(i, _)| {
            while spans.next_if(|(r, _)| r.end <= at + i).is_some() {}
            let span = spans.peek().filter(|(r, _)| r.start <= at + i);
            span.map(|(_, style)| *style)
        };
        part.char_indices().map(colour).collect()
    }

    fn highlighter_that_knows(lines: &[&str]) -> SyntectHighlighter {
        let mut hl = SyntectHighlighter::new(&settings("Rust"));
        for line in lines {
            hl.remember(colour(
                &hl.inner,
                &mut None,
                line.to_string(),
                hl.state.clone(),
            ));
        }
        hl
    }

    /// The highlighter knows `known` and then shows `line`, before the thread has seen it.
    fn shown_after(known: &[&str], line: &str) -> Spans {
        spans_of(&mut highlighter_that_knows(known), line)
    }

    #[test]
    fn a_long_line_takes_the_colours_of_the_line_that_is_most_like_it() {
        let line = |name: &str| format!("let {name} = \"{}\"; // {name}", "é".repeat(LONG_LINE));
        let (one, two) = (line("one"), line("two"));
        let expected = colours(&two, &shown_after(&[&two], &two), 0);
        assert!(expected.iter().all(Option::is_some));
        let now = two.replace(" = ", "2 = ");
        for known in [[&*one, &two], [&two, &one]] {
            let mut shown = colours(&now, &shown_after(&known, &now), 0);
            assert_eq!(shown.remove(7), expected[6], "the new letter");
            assert_eq!(shown, expected);
        }
        // Less than half of it is the same, whatever the length of the old one.
        for other in [
            one.clone() + &"x".repeat(one.len() + 1),
            "x".repeat(one.len()),
        ] {
            assert_eq!(shown_after(&[&one], &other), no_colours(&other));
        }
    }

    proptest! {
        /// Each letter outside the changed part keeps its colour, and the new ones have that of
        /// the letter before them. No colour begins or ends inside a letter.
        #[test]
        fn old_colours_move_with_their_letters(
            at in 0usize..1_400,
            removed in 0usize..100,
            inserted in "[a-c\"/* éè😀🎉]{0,12}",
        ) {
            let old = "let é = \"😀\"; f(b); ".repeat(70);
            let mut new: Vec<char> = old.chars().collect();
            let at = at.min(new.len());
            new.splice(at..(at + removed).min(new.len()), inserted.chars());
            let new: String = new.into_iter().collect();
            let mut hl = highlighter_that_knows(&[&old]);
            let before = colours(&old, &spans_of(&mut hl, &old), 0);

            hl.start_at(0);
            let shown = spans_of(&mut hl, &new);
            for (range, _) in &shown {
                prop_assert!(new.get(range.clone()).is_some(), "{range:?}");
            }
            let mut expected = before;
            if let Some(edit) = core::diff(&old, &new) {
                let start = old[..edit.at].chars().count();
                let end = start + edit.removed.chars().count();
                let colour = start.checked_sub(1).and_then(|i| expected[i]);
                expected.splice(start..end, edit.inserted.chars().map(|_| colour));
            }
            prop_assert_eq!(colours(&new, &shown, 0), expected);
        }
    }

    /// The theme changes while the thread has the line, so its answer has the colours of the old
    /// one.
    #[test]
    fn a_long_line_has_the_colours_of_the_theme() {
        for (before, theme) in [
            (ThemeMode::Light, ThemeMode::Dark),
            (ThemeMode::Dark, ThemeMode::Light),
        ] {
            let mut hl = SyntectHighlighter::new(&Settings {
                theme: before,
                ..settings("TypeScript")
            });
            let mut editor = Editor::new(vec![slow_line("")]);
            assert_eq!(editor.frame(&mut hl, 0), Reading::More);
            hl.update(&Settings {
                theme,
                ..settings("TypeScript")
            });
            editor.finish(&mut hl);
            editor.check(&hl);
            assert!(editor.shown[0].len() > 1_000);
        }
    }

    #[derive(Debug, Clone)]
    enum Step {
        GoTo(usize),
        Scroll(isize),
        Edit(usize, usize, Vec<String>),
        Theme,
        Language,
        /// iced takes all colours away and says that line 0 has changed.
        Font,
        /// The view has this many lines, after a new size of the window or with wrapping.
        Rows(usize),
    }

    fn step() -> impl Strategy<Value = Step> {
        let short = [
            "/* open",
            "*/ let x = 1;",
            "let s = \"open",
            "fn f() {}",
            "}",
            "",
        ];
        let long = |start: &str| start.to_owned() + &"9".repeat(LONG_LINE);
        let long = [long("/*"), long("*/"), long("let x = ")];
        let line = prop::sample::select([&short.map(String::from)[..], &long].concat());
        let lines = prop::collection::vec(line, 0..30);
        prop_oneof![
            3 => (0usize..200).prop_map(Step::GoTo),
            2 => (-40isize..20).prop_map(Step::Scroll),
            4 => (0usize..200, 0usize..30, lines).prop_map(|(at, n, new)| Step::Edit(at, n, new)),
            1 => Just(Step::Theme),
            1 => Just(Step::Language),
            1 => Just(Step::Font),
            1 => (1usize..60).prop_map(Step::Rows),
        ]
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(16))]
        /// Invalidation pin for what the highlighter keeps (#126, #138, #721). After each step the
        /// colours on screen are those of a new highlighter, also while it only guesses, and
        /// they are no guess any more once it has read on for as long as it wants. If something
        /// is not right yet, another frame is due. Any step can cost the lines out of sight their
        /// colours.
        #[test]
        fn random_steps_end_in_the_colours_of_a_new_highlighter(
            steps in prop::collection::vec(
                (step(), prop::sample::select(vec![0usize, 7, 60, 1_000]), any::<bool>()),
                1..30,
            ),
        ) {
            let mut now = settings("Rust");
            let mut hl = SyntectHighlighter::new(&now);
            let mut editor = Editor::new(stateful_corpus(200));
            for (step, most, forgets) in steps {
                let last = editor.lines.len() - 1;
                match step {
                    Step::GoTo(line) => editor.top = line,
                    Step::Scroll(lines) => editor.top = editor.top.saturating_add_signed(lines),
                    Step::Edit(at, n, new) => {
                        // The last line stays, because no text is without one.
                        let at = at.min(last);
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
                    Step::Rows(rows) => editor.rows = rows,
                }
                editor.top = editor.top.min(editor.lines.len() - 1);
                if forgets {
                    editor.forget();
                }
                hl.update(&now);
                let reading = editor.frame(&mut hl, most);
                let all_right = hl.guess.is_none() && hl.behind.is_none();
                prop_assert!(all_right || reading != Reading::Done);
                editor.check(&hl);
            }
            editor.finish(&mut hl);
            prop_assert!(hl.guess.is_none() && hl.behind.is_none());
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
        let mut editor = Editor::new(vec!["a+".repeat(LONGEST_LINE / 2)]);
        editor.finish(&mut hl);
        assert!(editor.shown[0].len() > 1);
    }

    /// A line that is too long looks like ordinary text, and those after it have the same colours
    /// as after an empty one, also when the highlighter only reads it (ADR-0304).
    #[test]
    fn a_very_long_line_has_no_colours() {
        let code = || "let x = 1;".to_string();
        let comment = |bytes: usize| format!("/*{}", "x".repeat(bytes - 2));
        let mut lines = vec![code(), comment(LONGEST_LINE + 1), code()];
        let shown = fresh_run(&lines);
        assert_eq!(shown[2], shown[0]);
        let mut hl = SyntectHighlighter::new(&settings("Rust"));
        assert_eq!(spans_of(&mut hl, &lines[1]), no_colours(&lines[1]));
        for theme in [ThemeMode::Light, ThemeMode::Dark] {
            let text = ["x".to_owned(), "x".repeat(LONGEST_LINE + 1)];
            let [short, long] = text.map(|line| line_colors("Plain Text", theme, &line));
            assert_eq!(short, long, "{theme:?}");
            assert_eq!(short.len(), 1, "{theme:?}");
        }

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
    use crate::keyboard::tests::App;
    use crate::test_support::open_file;
    use crate::test_support::other_theme;
    use crate::text_editor::{Action, Cursor, Edit, Motion, Position};
    use crate::{Message, core};
    use iced_core::text::highlighter::Highlighter as _;

    impl App {
        /// Opens a file in a tab of its own, and draws it.
        fn open(&mut self, path: &str, text: &str) {
            open_file(&mut self.shell, path, text);
            self.paints(usize::MAX);
        }

        fn shows(&mut self, message: Message) {
            self.carry_out(vec![message]);
            self.paints(usize::MAX);
        }

        /// How many lines of the active tab have been read.
        fn lines_read(&self) -> usize {
            let id = self.shell.core.active_doc().id;
            self.shell.buffers.highlighter(id).borrow().exact.line
        }

        /// The lines on screen that do not have the colours they get if all lines are coloured
        /// one after the other from the top.
        fn wrong_lines(&self) -> Vec<usize> {
            let doc = self.shell.core.active_doc();
            let theme = self.shell.mode();
            let syntax = doc.language();
            let mut state = SyntectHighlighter::new(&Settings { syntax, theme }).state;
            let theme = SyntectInner::new(notepad_syntax::highlight_theme(theme));
            let editor = self.shell.active_editor();
            let on_screen = editor.lines_on_screen();
            let mut wrong = Vec::new();
            let lines = doc.content().split('\n').enumerate();
            for (i, line) in lines.take(on_screen.end) {
                let coloured = colour(&theme, &mut None, readable(line).to_owned(), state.clone());
                state = coloured.after;
                let spans = if coloured.spans.is_empty() {
                    [plain(&theme, line)].into()
                } else {
                    coloured.spans
                };
                let spans = spans.into_iter().map(|(range, h)| (range, rgba(h)));
                let expected = letters(line, spans);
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
        let mut window = App::start();
        window.open("/tmp/code.rs", &"let x = 1;\n".repeat(200));
        window.open("/tmp/comment.rs", &format!("/*\n{}", "text\n".repeat(200)));
        window.check("the comment");

        window.shows(Message::Core(core::Message::TabSelected(0)));
        window.check("the code");
        window.shows(Message::Edit(Action::Scroll { lines: 100 }));
        assert!(window.shell.active_editor().lines_on_screen().start > 90);
        window.check("code that was not on screen yet");
        window.shows(other_theme(&window.shell));
        window.check("a new theme");
        window.shows(Message::Edit(Action::Scroll { lines: -60 }));
        window.check("code above it, which had the colours of the old theme");
    }

    /// iced tells the highlighter only about the last edit before a frame. The lines between
    /// two of them used to keep their old colours (#144).
    #[test]
    fn two_edits_before_a_frame_are_both_coloured() {
        let mut window = App::start();
        window.open("/tmp/code.rs", &"let x = 1;\n".repeat(200));
        window.shows(Message::Edit(Action::Scroll { lines: 45 }));
        let paste_at = |window: &mut App, line, text: &str| {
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
        window.paints(usize::MAX);
        assert!(window.shell.active_editor().lines_on_screen().contains(&55));
        window.check("after both edits");

        // The next colours come from that state, so it must know about the first edit.
        window.shows(Message::Edit(Action::Scroll { lines: 25 }));
        assert!(window.shell.active_editor().lines_on_screen().start > 64);
        paste_at(&mut window, 75, "z");
        window.paints(usize::MAX);
        window.check("after an edit further down");
    }

    /// Opens a long text that ends inside a comment, and goes to its end. Without the text
    /// above it, the comment looks like code.
    fn open_a_jump(window: &mut App) {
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
        let mut window = App::start();
        open_a_jump(&mut window);
        window.paints(1);
        let last = window.shell.active_editor().lines_on_screen().end - 2;
        assert!(!window.shell.active_editor().colours(last).is_empty());
        assert!(
            window.wrong_lines().contains(&last),
            "this guess has to be wrong"
        );

        let nudge = window.shell.repaint_nudge;
        assert_eq!(window.paints(usize::MAX), 1, "frames that painted the text");
        assert_eq!(window.shell.repaint_nudge, nudge.wrapping_add(1));
        window.check("after reading on");
        // Colours need no layout of the lines that nobody saw (#162).
        let laid_out = window.shell.active_editor().lines_laid_out();
        assert!(laid_out < 200, "{laid_out} lines are laid out");
    }

    /// The text of a long line does not wait for its colours (#710). When they come, the whole
    /// window is drawn again, and after that no frame is due any more.
    #[test]
    fn a_long_line_is_on_screen_before_its_colours() {
        let mut window = App::start();
        let code = "function f(a,b){if(a>0){return b[a]+`x${a}`}else{c.push(b[1])}}";
        let line = code.repeat(LONGEST_LINE / code.len());
        open_file(
            &mut window.shell,
            "/tmp/long.ts",
            &format!("{line}/*\nlet x;\n"),
        );
        window.paints(1);
        let editor = window.shell.active_editor();
        assert_eq!(editor.lines_on_screen(), 0..3);
        assert_eq!(editor.colours(0).len(), 1);
        assert_eq!(window.wrong_lines(), [0, 1]);

        let nudge = window.shell.repaint_nudge;
        assert_eq!(window.paints(usize::MAX), 1, "frames that painted the text");
        assert_eq!(window.shell.repaint_nudge, nudge.wrapping_add(1));
        window.check("after the thread was done");
    }

    /// Lines out of sight give back the memory of their colours together with that of their layout
    /// (#721, ADR-0318). They used to keep it until the file was closed. When they come back into
    /// view, the first frame already shows them in their colours.
    #[test]
    fn paging_through_a_text_does_not_keep_all_colours() {
        let mut window = App::start();
        // Few letters, but almost 1 KB, and it is the bytes that count.
        let words = "😀😀😀 ".repeat(75);
        let lines = (0..350).map(|i| format!("let x{i} = 1; // {words}"));
        window.open("/tmp/code.rs", &Vec::from_iter(lines).join("\n"));
        let mut most = 0;
        for _ in 0..9 {
            window.shows(Message::Edit(Action::Move(Motion::PageDown)));
            most = most.max(window.shell.active_editor().lines_with_colours());
        }
        let last = window.shell.active_editor().lines_on_screen().end;
        assert!(last > 280, "only {last} lines were on screen");
        assert!(most < 220, "{most} lines have colours");

        let back = Message::Edit(Action::Move(Motion::DocumentStart));
        window.carry_out(vec![back]);
        window.paints(1);
        window.check("the first frame at the top");
    }

    /// What was read of a text stays known while another tab is shown (#144).
    #[test]
    fn a_tab_goes_on_reading_where_it_was() {
        let mut window = App::start();
        window.open("/tmp/other.rs", "fn main() {}\n");
        open_a_jump(&mut window);
        window.paints(3);
        let read = window.lines_read();
        window.shows(Message::Core(core::Message::TabSelected(0)));
        window.check("the other tab");
        let _ = window
            .shell
            .update(Message::Core(core::Message::TabSelected(1)));
        assert_eq!(window.lines_read(), read);
        window.paints(usize::MAX);
        window.check("the first tab");
    }
}
