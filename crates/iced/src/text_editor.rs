// SPDX-License-Identifier: MIT
//
// Vendored from iced 0.14 (`iced_widget::text_editor`) — https://github.com/iced-rs/iced
// — with local extensions; see the VENDORED FORK note below and
// `crates/iced/VENDORED.md` for the divergence set. The MIT license requires
// this notice to be preserved (#77); the repo-level record of all vendored
// third-party code is `THIRD-PARTY.md`.
//
// Copyright 2019 Héctor Ramón, Iced contributors
//
// Permission is hereby granted, free of charge, to any person obtaining a copy of
// this software and associated documentation files (the "Software"), to deal in
// the Software without restriction, including without limitation the rights to
// use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of
// the Software, and to permit persons to whom the Software is furnished to do so,
// subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS
// FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
// COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER
// IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN
// CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

//! Text editors display a multi-line text input for text editing.
//!
//! # Example
//! ```no_run
//! # mod iced { pub mod widget { pub use iced_widget::*; } pub use iced_widget::Renderer; pub use iced_widget::core::*; }
//! # pub type Element<'a, Message> = iced_widget::core::Element<'a, Message, iced_widget::Theme, iced_widget::Renderer>;
//! #
//! use iced::widget::text_editor;
//!
//! struct State {
//!    content: text_editor::Content,
//! }
//!
//! #[derive(Debug, Clone)]
//! enum Message {
//!     Edit(text_editor::Action)
//! }
//!
//! fn view(state: &State) -> Element<'_, Message> {
//!     text_editor(&state.content)
//!         .placeholder("Type something here...")
//!         .on_action(Message::Edit)
//!         .into()
//! }
//!
//! fn update(state: &mut State, message: Message) {
//!     match message {
//!         Message::Edit(action) => {
//!             state.content.perform(action);
//!         }
//!     }
//! }
//! ```
//!
//! ---
//!
//! **VENDORED FORK.** This is our changed copy of iced 0.14's `text_editor` (ADR-0068).
//! Local changes are marked `// NOTEPAD-EXTRA(#NN)` with the number of their issue.
//! `crates/iced/VENDORED.md` says for each issue what was changed, where and why, and
//! how to move the copy to a newer iced.
use iced_core::alignment;
use iced_core::clipboard::{self, Clipboard};
use iced_core::input_method;
use iced_core::keyboard;
use iced_core::keyboard::key;
use iced_core::layout::{self, Layout};
use iced_core::mouse;
use iced_core::renderer;
use iced_core::text::editor::Editor as _;
use iced_core::text::highlighter::{self, Highlighter};
use iced_core::text::{self, LineHeight, Text, Wrapping};
use iced_core::theme;
use iced_core::time::{Duration, Instant};
use iced_core::widget::operation;
use iced_core::widget::{self, Widget};
use iced_core::window;
use iced_core::{
    Background, Border, Color, Element, Event, InputMethod, Length, Padding, Pixels, Point,
    Rectangle, Shell, Size, SmolStr, Theme, Vector,
};

use std::borrow::Cow;
use std::cell::RefCell;
use std::fmt;
use std::ops;
use std::ops::DerefMut;
use std::sync::Arc;

// NOTEPAD-EXTRA(#79)
use notepad_core::geometry;

pub use text::editor::{Action, Cursor, Edit, Line, LineEnding, Motion, Position, Selection};

/// Creates a new [`TextEditor`] with the given [`Content`], like
/// `iced::widget::text_editor`. It is here so that our copy of the widget is used in
/// the same way as iced's (#34).
pub fn text_editor<Message>(content: &Content) -> TextEditor<'_, highlighter::PlainText, Message> {
    TextEditor::new(content)
}

/// How far the text is scrolled and where its lines are. The scrollbars (#34), the line
/// numbers and the boxes around brackets (#41) need this. iced's own
/// [`text::editor::Editor`] trait does not tell, but the editor of the software renderer
/// has it in its cosmic-text buffer.
// NOTEPAD-EXTRA(#34)
pub trait ScrollOffset {
    /// How far the text is scrolled down, in pixels. If you also need the height, call
    /// [`ScrollOffset::vertical_extent`] once instead (#126).
    fn scroll_top(&self) -> f32 {
        self.vertical_extent().scroll_top
    }
    /// The height of the whole text in pixels, on screen or not. See
    /// [`ScrollOffset::scroll_top`] if you need both (#126).
    fn content_height(&self) -> f32 {
        self.vertical_extent().content_height
    }
    // NOTEPAD-EXTRA(#126)
    /// `scroll_top` and `content_height` together. With wrapping on, each call walks
    /// every line of the text, so call it once and use both numbers. With wrapping off
    /// it is O(1).
    fn vertical_extent(&self) -> VerticalExtent;
    /// The height of a row in pixels. Dragging the vertical scrollbar needs it, because
    /// `Action::Scroll` counts in lines (#34).
    fn line_height(&self) -> f32;
    /// The lines on screen, each with its index and the y of its top. Like the caret's
    /// y, it is counted from the top of the view, which is `viewport_height` high. A
    /// wrapped line appears once, with its first row, so it gets one number (#41).
    fn visible_line_tops(&self, viewport_height: f32) -> Vec<(usize, f32)>;
    /// Where the character at byte `byte_col` of `line` is, as `(x, y, width)`, for the
    /// box around a bracket (#41). The y is counted from the top of the view. `None` if
    /// the character is not on screen, or if the line ends there.
    fn glyph_bounds(&self, line: usize, byte_col: usize) -> Option<(f32, f32, f32)>;
    /// Whether right-to-left text is on screen (#126). cosmic-text puts it at the right
    /// edge of the width it was given, so `layout` must then not leave that width larger
    /// than what is visible (ADR-0071). It looks only at the lines on screen.
    fn visible_runs_include_rtl(&self) -> bool;
}

/// What the vertical scrollbar needs to know (#34), from
/// [`ScrollOffset::vertical_extent`].
#[derive(Debug, Clone, Copy, PartialEq)]
// NOTEPAD-EXTRA(#126)
pub struct VerticalExtent {
    /// The height of the whole text in pixels, on screen or not.
    pub content_height: f32,
    /// How far the text is scrolled down, in pixels.
    pub scroll_top: f32,
}

// NOTEPAD-EXTRA(#34)
impl ScrollOffset for iced_graphics::text::Editor {
    fn vertical_extent(&self) -> VerticalExtent {
        // The scroll position is not `scroll.vertical` alone. That only says how far the
        // view has moved into `scroll.line`, the first line on screen, so the thumb
        // would jump back to the top with every new line (#34). The height of all rows
        // above that line has to be added.
        //
        // The height is not `min_bounds().height`. That covers only what is on screen,
        // so the thumb would fill almost the whole bar and never move (#34). Here all
        // lines count, and one that is not laid out yet counts as one row.
        //
        // Without wrapping, every line is one row, even an empty one, so there is
        // nothing to count (#126). The buffer's own `wrap()` is asked, because changing
        // it lays out all lines again at once, so it always fits them.
        //
        // With wrapping, one pass over the lines gives both numbers. Why the total is
        // not kept: ADR-0176.
        let buffer = self.buffer();
        let scroll = buffer.scroll();
        let line_height = buffer.metrics().line_height;
        let line_count = buffer.lines.len();
        let top_line = scroll.line.min(line_count);

        let (rows_above, rows) = if buffer.wrap() == iced_graphics::text::cosmic_text::Wrap::None {
            (top_line, line_count)
        } else {
            let rows_of = |line: &iced_graphics::text::cosmic_text::BufferLine| {
                line.layout_opt().map_or(1, Vec::len)
            };
            let (above, rest) = buffer.lines.split_at(top_line);
            let rows_above: usize = above.iter().map(rows_of).sum();
            let rows = rows_above + rest.iter().map(rows_of).sum::<usize>();
            (rows_above, rows)
        };

        VerticalExtent {
            content_height: rows as f32 * line_height,
            scroll_top: rows_above as f32 * line_height + scroll.vertical,
        }
    }

    fn line_height(&self) -> f32 {
        self.buffer().metrics().line_height
    }

    fn visible_line_tops(&self, viewport_height: f32) -> Vec<(usize, f32)> {
        let buffer = self.buffer();
        let line_height = buffer.metrics().line_height;
        let scroll = buffer.scroll();
        // The first line on screen, `scroll.line`, starts at `-scroll.vertical`, and
        // each line takes as many rows as it wraps into. One that is not laid out yet
        // counts as one row, as in `vertical_extent`.
        //
        // Do not use `layout_runs` for this. It stops at the first line that is not laid
        // out yet, so the line numbers would lag behind an edit or a scroll.
        let mut tops = Vec::new();
        let mut y = -scroll.vertical;
        for (i, line) in buffer.lines.iter().enumerate().skip(scroll.line) {
            if y > viewport_height {
                break;
            }
            tops.push((i, y));
            y += line.layout_opt().map_or(1, Vec::len) as f32 * line_height;
        }
        tops
    }

    fn visible_runs_include_rtl(&self) -> bool {
        self.buffer().layout_runs().any(|run| run.rtl)
    }

    fn glyph_bounds(&self, line: usize, byte_col: usize) -> Option<(f32, f32, f32)> {
        for run in self.buffer().layout_runs() {
            if run.line_i != line {
                continue;
            }
            for glyph in run.glyphs {
                // `start..end` is the glyph's byte range within its line.
                if byte_col >= glyph.start && byte_col < glyph.end {
                    return Some((glyph.x, run.line_top, glyph.w));
                }
            }
        }
        None
    }
}

/// The brackets to highlight (#41). Like iced's `Cursor`, a position is a line and a byte
/// column in it. The shell gets it from the core's byte offset with `editor_position`
/// (#153).
#[derive(Debug, Clone, Copy, PartialEq)]
// NOTEPAD-EXTRA(#41)
pub struct BracketHighlight {
    /// The bracket next to the caret.
    pub here: Position,
    /// The bracket that belongs to it. `None` if there is none, which gives `here`
    /// another colour.
    pub partner: Option<Position>,
}

// NOTEPAD-EXTRA(#79)
/// `rect` without the strip of `gutter` pixels at its left edge (#41). If the strip is
/// wider than `rect`, the width is 0.
fn inset_left(rect: Rectangle, gutter: f32) -> Rectangle {
    Rectangle {
        x: rect.x + gutter,
        width: geometry::inset_width(rect.width, gutter),
        ..rect
    }
}

/// `color`, but partly transparent. For the line numbers, the band on the caret's line
/// and the boxes around brackets (#41), which must not distract from the text. Made from
/// the theme's own colours, it fits light and dark themes.
fn faint(color: Color, alpha: f32) -> Color {
    Color { a: alpha, ..color }
}

/// A multi-line text input.
///
/// # Example
/// ```no_run
/// # mod iced { pub mod widget { pub use iced_widget::*; } pub use iced_widget::Renderer; pub use iced_widget::core::*; }
/// # pub type Element<'a, Message> = iced_widget::core::Element<'a, Message, iced_widget::Theme, iced_widget::Renderer>;
/// #
/// use iced::widget::text_editor;
///
/// struct State {
///    content: text_editor::Content,
/// }
///
/// #[derive(Debug, Clone)]
/// enum Message {
///     Edit(text_editor::Action)
/// }
///
/// fn view(state: &State) -> Element<'_, Message> {
///     text_editor(&state.content)
///         .placeholder("Type something here...")
///         .on_action(Message::Edit)
///         .into()
/// }
///
/// fn update(state: &mut State, message: Message) {
///     match message {
///         Message::Edit(action) => {
///             state.content.perform(action);
///         }
///     }
/// }
/// ```
pub struct TextEditor<'a, Highlighter, Message, Theme = iced::Theme, Renderer = iced::Renderer>
where
    Highlighter: text::Highlighter,
    Theme: Catalog,
    Renderer: text::Renderer,
{
    id: Option<widget::Id>,
    content: &'a Content<Renderer>,
    placeholder: Option<text::Fragment<'a>>,
    font: Option<Renderer::Font>,
    text_size: Option<Pixels>,
    line_height: LineHeight,
    width: Length,
    height: Length,
    min_height: f32,
    max_height: f32,
    padding: Padding,
    wrapping: Wrapping,
    class: Theme::Class<'a>,
    // The type stays as iced has it (ADR-0068). Our clippy job would reject it.
    #[allow(clippy::type_complexity)]
    key_binding: Option<Box<dyn Fn(KeyPress) -> Option<Binding<Message>> + 'a>>,
    on_edit: Option<Box<dyn Fn(Action) -> Message + 'a>>,
    highlighter_settings: Highlighter::Settings,
    highlighter_format: fn(&Highlighter::Highlight, &Theme) -> highlighter::Format<Renderer::Font>,
    last_status: Option<Status>,
    // NOTEPAD-EXTRA(#41)
    /// Whether to draw the line-number gutter (#41).
    line_numbers: bool,
    /// Whether to highlight the caret's line (#41).
    active_line: bool,
    /// A bracket pair to highlight, if any (#41).
    bracket: Option<BracketHighlight>,
}

impl<'a, Message, Theme, Renderer> TextEditor<'a, highlighter::PlainText, Message, Theme, Renderer>
where
    Theme: Catalog,
    Renderer: text::Renderer,
{
    /// Creates new [`TextEditor`] with the given [`Content`].
    pub fn new(content: &'a Content<Renderer>) -> Self {
        Self {
            id: None,
            content,
            placeholder: None,
            font: None,
            text_size: None,
            line_height: LineHeight::default(),
            width: Length::Fill,
            height: Length::Shrink,
            min_height: 0.0,
            max_height: f32::INFINITY,
            padding: Padding::new(5.0),
            wrapping: Wrapping::default(),
            class: <Theme as Catalog>::default(),
            key_binding: None,
            on_edit: None,
            highlighter_settings: (),
            highlighter_format: |_highlight, _theme| highlighter::Format::default(),
            last_status: None,
            line_numbers: false,
            active_line: false,
            bracket: None,
        }
    }

    /// Sets the [`Id`](widget::Id) of the [`TextEditor`].
    pub fn id(mut self, id: impl Into<widget::Id>) -> Self {
        self.id = Some(id.into());
        self
    }
}

impl<'a, Highlighter, Message, Theme, Renderer>
    TextEditor<'a, Highlighter, Message, Theme, Renderer>
where
    Highlighter: text::Highlighter,
    Theme: Catalog,
    Renderer: text::Renderer,
{
    /// Sets the placeholder of the [`TextEditor`].
    pub fn placeholder(mut self, placeholder: impl text::IntoFragment<'a>) -> Self {
        self.placeholder = Some(placeholder.into_fragment());
        self
    }

    /// Sets the width of the [`TextEditor`].
    pub fn width(mut self, width: impl Into<Pixels>) -> Self {
        self.width = Length::from(width.into());
        self
    }

    /// Sets the height of the [`TextEditor`].
    pub fn height(mut self, height: impl Into<Length>) -> Self {
        self.height = height.into();
        self
    }

    /// Sets the minimum height of the [`TextEditor`].
    pub fn min_height(mut self, min_height: impl Into<Pixels>) -> Self {
        self.min_height = min_height.into().0;
        self
    }

    /// Sets the maximum height of the [`TextEditor`].
    pub fn max_height(mut self, max_height: impl Into<Pixels>) -> Self {
        self.max_height = max_height.into().0;
        self
    }

    /// Sets the message that should be produced when some action is performed in
    /// the [`TextEditor`].
    ///
    /// If this method is not called, the [`TextEditor`] will be disabled.
    pub fn on_action(mut self, on_edit: impl Fn(Action) -> Message + 'a) -> Self {
        self.on_edit = Some(Box::new(on_edit));
        self
    }

    /// Sets the [`Font`] of the [`TextEditor`].
    ///
    /// [`Font`]: text::Renderer::Font
    pub fn font(mut self, font: impl Into<Renderer::Font>) -> Self {
        self.font = Some(font.into());
        self
    }

    /// Sets the text size of the [`TextEditor`].
    pub fn size(mut self, size: impl Into<Pixels>) -> Self {
        self.text_size = Some(size.into());
        self
    }

    /// Sets the [`text::LineHeight`] of the [`TextEditor`].
    pub fn line_height(mut self, line_height: impl Into<text::LineHeight>) -> Self {
        self.line_height = line_height.into();
        self
    }

    /// Sets the [`Padding`] of the [`TextEditor`].
    pub fn padding(mut self, padding: impl Into<Padding>) -> Self {
        self.padding = padding.into();
        self
    }

    /// Sets the [`Wrapping`] strategy of the [`TextEditor`].
    pub fn wrapping(mut self, wrapping: Wrapping) -> Self {
        self.wrapping = wrapping;
        self
    }

    // NOTEPAD-EXTRA(#41)
    /// Shows or hides the line-number gutter down the left edge (#41).
    pub fn line_numbers(mut self, show: bool) -> Self {
        self.line_numbers = show;
        self
    }

    /// Enables or disables highlighting the line the caret is on (#41).
    pub fn active_line(mut self, show: bool) -> Self {
        self.active_line = show;
        self
    }

    /// Sets the bracket pair to highlight, or `None` for no highlight (#41).
    pub fn bracket_match(mut self, bracket: Option<BracketHighlight>) -> Self {
        self.bracket = bracket;
        self
    }

    /// The width of the strip with the line numbers, or `0.0` when they are off (#41).
    /// All code that converts between the screen and the text must leave out this same
    /// strip, or a click lands on the wrong character. Do not call this while `content`
    /// is mutably borrowed: it borrows it too, and would panic.
    fn gutter(&self, renderer: &Renderer) -> f32 {
        let line_count = self.content.0.borrow().editor.line_count();
        let text_size = self.text_size.unwrap_or_else(|| renderer.default_size());
        geometry::gutter_width(self.line_numbers, line_count, text_size.0)
    }

    /// Highlights the [`TextEditor`] using the given syntax and theme.
    // NOTEPAD-EXTRA(#25)
    // This cfg must never be set, nor become a Cargo feature: `iced_highlighter` is
    // not linked, so the method would not compile. Why: ADR-0069.
    #[cfg(notepad_extra_upstream_highlighter)]
    pub fn highlight(
        self,
        syntax: &str,
        theme: iced_highlighter::Theme,
    ) -> TextEditor<'a, iced_highlighter::Highlighter, Message, Theme, Renderer>
    where
        Renderer: text::Renderer<Font = iced_core::Font>,
    {
        self.highlight_with::<iced_highlighter::Highlighter>(
            iced_highlighter::Settings {
                theme,
                token: syntax.to_owned(),
            },
            |highlight, _theme| highlight.to_format(),
        )
    }

    /// Highlights the [`TextEditor`] with the given [`Highlighter`] and
    /// a strategy to turn its highlights into some text format.
    pub fn highlight_with<H: text::Highlighter>(
        self,
        settings: H::Settings,
        to_format: fn(&H::Highlight, &Theme) -> highlighter::Format<Renderer::Font>,
    ) -> TextEditor<'a, H, Message, Theme, Renderer> {
        TextEditor {
            id: self.id,
            content: self.content,
            placeholder: self.placeholder,
            font: self.font,
            text_size: self.text_size,
            line_height: self.line_height,
            width: self.width,
            height: self.height,
            min_height: self.min_height,
            max_height: self.max_height,
            padding: self.padding,
            wrapping: self.wrapping,
            class: self.class,
            key_binding: self.key_binding,
            on_edit: self.on_edit,
            highlighter_settings: settings,
            highlighter_format: to_format,
            last_status: self.last_status,
            line_numbers: self.line_numbers,
            active_line: self.active_line,
            bracket: self.bracket,
        }
    }

    /// Sets the closure to produce key bindings on key presses.
    ///
    /// See [`Binding`] for the list of available bindings.
    pub fn key_binding(
        mut self,
        key_binding: impl Fn(KeyPress) -> Option<Binding<Message>> + 'a,
    ) -> Self {
        self.key_binding = Some(Box::new(key_binding));
        self
    }

    /// Sets the style of the [`TextEditor`].
    #[must_use]
    pub fn style(mut self, style: impl Fn(&Theme, Status) -> Style + 'a) -> Self
    where
        Theme::Class<'a>: From<StyleFn<'a, Theme>>,
    {
        self.class = (Box::new(style) as StyleFn<'a, Theme>).into();
        self
    }

    /// Sets the style class of the [`TextEditor`].
    // NOTEPAD-EXTRA(#25)
    // Compiled out by a cfg that is never set. Why: ADR-0069.
    #[cfg(notepad_extra_upstream_advanced)]
    #[must_use]
    pub fn class(mut self, class: impl Into<Theme::Class<'a>>) -> Self {
        self.class = class.into();
        self
    }

    fn input_method<'b>(
        &self,
        state: &'b State<Highlighter>,
        renderer: &Renderer,
        layout: Layout<'_>,
    ) -> InputMethod<&'b str> {
        let Some(Focus {
            is_window_focused: true,
            ..
        }) = &state.focus
        else {
            return InputMethod::Disabled;
        };

        let bounds = layout.bounds();
        let internal = self.content.0.borrow_mut();

        // Leave out the strip with the line numbers (#41), so that the input method
        // appears at the caret. `self.gutter()` would panic here, because `content` is
        // already borrowed.
        let text_size = self.text_size.unwrap_or_else(|| renderer.default_size());
        let gutter =
            geometry::gutter_width(self.line_numbers, internal.editor.line_count(), text_size.0);
        let text_bounds = inset_left(bounds.shrink(self.padding), gutter);
        let translation = text_bounds.position() - Point::ORIGIN;

        let cursor = match internal.editor.selection() {
            Selection::Caret(position) => position,
            Selection::Range(ranges) => ranges.first().cloned().unwrap_or_default().position(),
        };

        let line_height = self.line_height.to_absolute(text_size);

        let position = cursor + translation;

        InputMethod::Enabled {
            cursor: Rectangle::new(position, Size::new(1.0, f32::from(line_height))),
            purpose: input_method::Purpose::Normal,
            preedit: state.preedit.as_ref().map(input_method::Preedit::as_ref),
        }
    }
}

/// The content of a [`TextEditor`].
pub struct Content<R = iced::Renderer>(RefCell<Internal<R>>)
where
    R: text::Renderer;

struct Internal<R>
where
    R: text::Renderer,
{
    editor: R::Editor,
    // NOTEPAD-EXTRA(#220)
    /// What the editor selects at present, if anything is selected. The editor knows it
    /// too, but does not say.
    selection_unit: SelectionUnit,
}

// NOTEPAD-EXTRA(#220)
/// What a selection is made of. The editor keeps to it until nothing is selected any
/// more, so Shift and an arrow key after a double-click go on selecting whole words.
#[derive(Clone, Copy)]
enum SelectionUnit {
    /// Just the text between the caret and the other end.
    Character,
    /// Every word that this text touches, after [`Action::SelectWord`].
    Word,
    /// Every line that this text touches, after [`Action::SelectLine`].
    Line,
}

impl<R> Content<R>
where
    R: text::Renderer,
{
    /// Creates an empty [`Content`].
    pub fn new() -> Self {
        Self::with_text("")
    }

    /// Creates a [`Content`] with the given text.
    pub fn with_text(text: &str) -> Self {
        Self(RefCell::new(Internal {
            editor: R::Editor::with_text(text),
            // NOTEPAD-EXTRA(#220)
            selection_unit: SelectionUnit::Character,
        }))
    }

    /// Performs an [`Action`] on the [`Content`].
    pub fn perform(&mut self, action: Action) {
        let internal = self.0.get_mut();

        // NOTEPAD-EXTRA(#220)
        match action {
            Action::SelectWord => internal.selection_unit = SelectionUnit::Word,
            Action::SelectLine => internal.selection_unit = SelectionUnit::Line,
            Action::SelectAll => internal.selection_unit = SelectionUnit::Character,
            _ => {}
        }

        internal.editor.perform(action);

        // NOTEPAD-EXTRA(#220)
        // Without this, the next selection would still count as whole words or lines.
        if internal.editor.cursor().selection.is_none() {
            internal.selection_unit = SelectionUnit::Character;
        }
    }

    /// Moves the current cursor to reflect the given one.
    pub fn move_to(&mut self, cursor: Cursor) {
        let internal = self.0.get_mut();

        // NOTEPAD-EXTRA(#137)
        // The editor's own `move_to` keeps the other end of an old selection, and the
        // next paste would then replace the text between that and the new caret. A move
        // to the left only drops the selection. It also puts the caret at its start,
        // but the `move_to` below sets the caret anyway.
        if cursor.selection.is_none() && internal.editor.cursor().selection.is_some() {
            internal.editor.perform(Action::Move(Motion::Left));
        }

        internal.editor.move_to(cursor);
        // NOTEPAD-EXTRA(#220)
        internal.selection_unit = SelectionUnit::Character;
    }

    /// Returns the current cursor position of the [`Content`].
    pub fn cursor(&self) -> Cursor {
        self.0.borrow().editor.cursor()
    }

    /// Returns the amount of lines of the [`Content`].
    pub fn line_count(&self) -> usize {
        self.0.borrow().editor.line_count()
    }

    /// Returns the text of the line at the given index, if it exists.
    pub fn line(&self, index: usize) -> Option<Line<'_>> {
        let internal = self.0.borrow();
        let line = internal.editor.line(index)?;

        Some(Line {
            text: Cow::Owned(line.text.into_owned()),
            ending: line.ending,
        })
    }

    /// Returns an iterator of the text of the lines in the [`Content`].
    pub fn lines(&self) -> impl Iterator<Item = Line<'_>> {
        (0..)
            .map(|i| self.line(i))
            .take_while(Option::is_some)
            .flatten()
    }

    /// Returns the text of the [`Content`].
    // NOTEPAD-EXTRA(#126)
    pub fn text(&self) -> String {
        // The shell calls this on every keystroke, so it must stay at one borrow and one
        // allocation. `self.line()` would copy each line, while `editor.line()` only
        // borrows it.
        //
        // As in upstream, each line is followed by its own ending, or by `\n` if it has
        // none. Nothing follows the last line.
        let internal = self.0.borrow();
        let editor = &internal.editor;
        let count = editor.line_count();

        let capacity = (0..count)
            .map_while(|i| editor.line(i))
            .enumerate()
            .map(|(i, line)| {
                line.text.len()
                    + if i + 1 < count {
                        separator(line.ending).len()
                    } else {
                        0
                    }
            })
            .sum();

        let mut contents = String::with_capacity(capacity);
        for i in 0..count {
            let Some(line) = editor.line(i) else {
                break;
            };
            contents.push_str(&line.text);
            if i + 1 < count {
                contents.push_str(separator(line.ending));
            }
        }

        contents
    }

    // NOTEPAD-EXTRA(#153)
    /// The byte offset of `position` in [`Content::text`]. A column past the end of its
    /// line gives the end of that line, and a line past the last one gives the end of
    /// the text.
    ///
    /// It is right in every text, even in one holding a `\r`, where the core's line index
    /// is not (ADR-0027). But it walks the lines up to `position`, so it is slower.
    pub fn offset_of(&self, position: Position) -> usize {
        let internal = self.0.borrow();
        let editor = &internal.editor;
        let count = editor.line_count();
        let mut start = 0;
        for i in 0..count {
            let Some(line) = editor.line(i) else {
                break;
            };
            if i == position.line {
                return start + position.column.min(line.text.len());
            }
            start += line.text.len();
            if i + 1 < count {
                start += separator(line.ending).len();
            }
        }
        start
    }

    /// The cursor position for byte `offset` of [`Content::text`], as `(position, into)`.
    /// `into` is 0 if a cursor can stand there. It cannot stand inside a two-byte line
    /// ending (`\r\n` or `\n\r`). Then `position` is the end of that line, and `into` says
    /// how many bytes `offset` lies past it. An offset past the end of the text gives the
    /// end. This walks the lines, like [`Content::offset_of`].
    pub fn position_of(&self, offset: usize) -> (Position, usize) {
        let internal = self.0.borrow();
        let editor = &internal.editor;
        let count = editor.line_count();
        let mut start = 0;
        let mut end_of_text = Position { line: 0, column: 0 };
        for i in 0..count {
            let Some(line) = editor.line(i) else {
                break;
            };
            let end = start + line.text.len();
            if offset <= end {
                return (
                    Position {
                        line: i,
                        column: offset - start,
                    },
                    0,
                );
            }
            end_of_text = Position {
                line: i,
                column: line.text.len(),
            };
            if i + 1 == count {
                break;
            }
            let next = end + separator(line.ending).len();
            if offset < next {
                return (end_of_text, offset - end);
            }
            start = next;
        }
        (end_of_text, 0)
    }

    /// Returns the selected text of the [`Content`].
    pub fn selection(&self) -> Option<String> {
        self.0.borrow().editor.copy()
    }

    // NOTEPAD-EXTRA(#220)
    /// Where the selected text starts and ends, or `None` if nothing is selected.
    ///
    /// [`Content::cursor`] does not tell. After a double- or triple-click it gives the
    /// clicked place as both ends, although a whole word or line is selected.
    ///
    /// It does not read the selected text, only its first and last line if whole words
    /// are selected.
    pub fn selection_bounds(&self) -> Option<(Position, Position)> {
        let internal = self.0.borrow();
        let editor = &internal.editor;
        let cursor = editor.cursor();
        let (caret, other) = (cursor.position, cursor.selection?);
        let (mut start, mut end) = if (caret.line, caret.column) < (other.line, other.column) {
            (caret, other)
        } else {
            (other, caret)
        };
        match internal.selection_unit {
            SelectionUnit::Character => {}
            SelectionUnit::Word => {
                (start.column, end.column) = word_bounds(
                    (&editor.line(start.line)?.text, start.column),
                    (&editor.line(end.line)?.text, end.column),
                );
            }
            SelectionUnit::Line => {
                start.column = 0;
                end.column = editor.line(end.line)?.text.len();
            }
        }
        (start != end).then_some((start, end))
    }

    /// Returns the kind of [`LineEnding`] used for separating lines in the [`Content`].
    pub fn line_ending(&self) -> Option<LineEnding> {
        Some(self.line(0)?.ending)
    }

    /// Returns whether or not the the [`Content`] is empty.
    pub fn is_empty(&self) -> bool {
        self.0.borrow().editor.is_empty()
    }
}

// NOTEPAD-EXTRA(#153)
// `text()`, `offset_of` and `position_of` must all use this. Otherwise the offsets do not
// fit the text that the core holds.
/// What [`Content::text`] writes after each line but the last: the line's own ending, or
/// `\n` if it has none. The rule is upstream's.
fn separator(ending: LineEnding) -> &'static str {
    if ending == LineEnding::None {
        LineEnding::default().as_str()
    } else {
        ending.as_str()
    }
}

// NOTEPAD-EXTRA(#220)
/// The columns where a selection of whole words starts and ends that touches the text
/// from `start` to `end`, each given as its line and a byte column in it.
///
/// This asks cosmic-text, with a small editor that holds just these two lines. So the
/// answer is always what the real editor copies and draws.
fn word_bounds(start: (&str, usize), end: (&str, usize)) -> (usize, usize) {
    use iced_graphics::text::cosmic_text::{self as ct, Edit as _};

    let line = |text: &str| {
        let attributes = ct::AttrsList::new(&ct::Attrs::new());
        ct::BufferLine::new(text, ct::LineEnding::None, attributes, ct::Shaping::Basic)
    };
    let mut buffer = ct::Buffer::new_empty(ct::Metrics::new(1.0, 1.0));
    buffer.lines = vec![line(start.0), line(end.0)];
    let mut editor = ct::Editor::new(buffer);
    editor.set_selection(ct::Selection::Word(ct::Cursor::new(0, start.1)));
    editor.set_cursor(ct::Cursor::new(1, end.1));
    let bounds = editor.selection_bounds();
    bounds.map_or((start.1, end.1), |(start, end)| (start.index, end.index))
}

impl<Renderer> Clone for Content<Renderer>
where
    Renderer: text::Renderer,
{
    fn clone(&self) -> Self {
        Self::with_text(&self.text())
    }
}

impl<Renderer> Default for Content<Renderer>
where
    Renderer: text::Renderer,
{
    fn default() -> Self {
        Self::new()
    }
}

impl<Renderer> fmt::Debug for Content<Renderer>
where
    Renderer: text::Renderer,
    Renderer::Editor: fmt::Debug,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let internal = self.0.borrow();

        f.debug_struct("Content")
            .field("editor", &internal.editor)
            .finish()
    }
}

/// The state of a [`TextEditor`].
#[derive(Debug)]
pub struct State<Highlighter: text::Highlighter> {
    focus: Option<Focus>,
    preedit: Option<input_method::Preedit>,
    last_click: Option<mouse::Click>,
    drag_click: Option<mouse::click::Kind>,
    partial_scroll: f32,
    /// How far the text is scrolled sideways, in pixels (#34). Drawing and clicks are
    /// shifted by it. It stays 0 while wrapping is on, because then no line is too long.
    /// Why not cosmic-text's own `scroll.horizontal`: ADR-0175.
    horizontal_offset: f32,
    /// The scrollbar thumb that is being dragged, if any.
    thumb_drag: Option<ThumbDrag>,
    /// The caret's x in the last frame. If it is another one now, the caret has moved
    /// and the view follows it sideways. If it is the same, the view stays, so that you
    /// can drag the scrollbar away from the caret (#34).
    last_caret_x: f32,
    last_theme: RefCell<Option<String>>,
    highlighter: RefCell<Highlighter>,
    highlighter_settings: Highlighter::Settings,
    highlighter_format_address: usize,
}

/// The scrollbar thumb that the pointer holds. `grab` is how far from the start of the
/// thumb it took hold, so that the thumb does not jump.
#[derive(Debug, Clone, Copy)]
enum ThumbDrag {
    Horizontal { grab: f32 },
    Vertical { grab: f32 },
}

/// Where a scrollbar and its thumb are, and how far it can scroll. Drawing and clicking
/// both use this, so the thumb is always where it looks to be.
#[derive(Clone, Copy)]
// NOTEPAD-EXTRA(#34)
struct BarGeometry {
    track: Rectangle,
    thumb: Rectangle,
    max_offset: f32,
}

/// The scrollbar along the bottom of `text_bounds`, for text that is scrolled sideways
/// by `offset`.
fn horizontal_bar(text_bounds: Rectangle, content_width: f32, offset: f32) -> BarGeometry {
    let thickness = 6.0;
    let track = Rectangle {
        x: text_bounds.x,
        y: text_bounds.y + text_bounds.height - thickness,
        width: text_bounds.width,
        height: thickness,
    };
    // NOTEPAD-EXTRA(#79)
    let thumb = geometry::scroll_thumb(text_bounds.width, content_width, offset, track.width);
    BarGeometry {
        track,
        thumb: Rectangle {
            x: track.x + thumb.offset_along_track,
            y: track.y,
            width: thumb.length,
            height: thickness,
        },
        max_offset: thumb.max_scroll,
    }
}

/// The scrollbar along the right edge of `bounds`, in the padding just inside the
/// border, for text that is scrolled down by `scroll_top`.
fn vertical_bar(
    bounds: Rectangle,
    text_bounds: Rectangle,
    content_height: f32,
    scroll_top: f32,
) -> BarGeometry {
    let thickness = 6.0;
    let track = Rectangle {
        x: bounds.x + bounds.width - thickness - 1.0,
        y: text_bounds.y,
        width: thickness,
        height: text_bounds.height,
    };
    // NOTEPAD-EXTRA(#79)
    let thumb =
        geometry::scroll_thumb(text_bounds.height, content_height, scroll_top, track.height);
    BarGeometry {
        track,
        thumb: Rectangle {
            x: track.x,
            y: track.y + thumb.offset_along_track,
            width: thickness,
            height: thumb.length,
        },
        max_offset: thumb.max_scroll,
    }
}

#[derive(Debug, Clone)]
struct Focus {
    updated_at: Instant,
    now: Instant,
    is_window_focused: bool,
}

impl Focus {
    const CURSOR_BLINK_INTERVAL_MILLIS: u128 = 500;

    fn now() -> Self {
        let now = Instant::now();

        Self {
            updated_at: now,
            now,
            is_window_focused: true,
        }
    }

    fn is_cursor_visible(&self) -> bool {
        self.is_window_focused
            && ((self.now - self.updated_at).as_millis() / Self::CURSOR_BLINK_INTERVAL_MILLIS)
                .is_multiple_of(2)
    }
}

impl<Highlighter: text::Highlighter> operation::Focusable for State<Highlighter> {
    fn is_focused(&self) -> bool {
        self.focus.is_some()
    }

    fn focus(&mut self) {
        self.focus = Some(Focus::now());
    }

    fn unfocus(&mut self) {
        self.focus = None;
    }
}

impl<Highlighter, Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for TextEditor<'_, Highlighter, Message, Theme, Renderer>
where
    Highlighter: text::Highlighter,
    Theme: Catalog,
    Renderer: text::Renderer,
    Renderer::Editor: ScrollOffset,
{
    fn tag(&self) -> widget::tree::Tag {
        widget::tree::Tag::of::<State<Highlighter>>()
    }

    fn state(&self) -> widget::tree::State {
        widget::tree::State::new(State {
            focus: None,
            preedit: None,
            last_click: None,
            drag_click: None,
            partial_scroll: 0.0,
            horizontal_offset: 0.0,
            thumb_drag: None,
            last_caret_x: 0.0,
            last_theme: RefCell::default(),
            highlighter: RefCell::new(Highlighter::new(&self.highlighter_settings)),
            highlighter_settings: self.highlighter_settings.clone(),
            highlighter_format_address: self.highlighter_format as usize,
        })
    }

    fn size(&self) -> Size<Length> {
        Size {
            width: self.width,
            height: self.height,
        }
    }

    fn layout(
        &mut self,
        tree: &mut widget::Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> iced_core::layout::Node {
        let mut internal = self.content.0.borrow_mut();
        let state = tree.state.downcast_mut::<State<Highlighter>>();

        if state.highlighter_format_address != self.highlighter_format as usize {
            state.highlighter.borrow_mut().change_line(0);

            state.highlighter_format_address = self.highlighter_format as usize;
        }

        if state.highlighter_settings != self.highlighter_settings {
            state
                .highlighter
                .borrow_mut()
                .update(&self.highlighter_settings);

            state.highlighter_settings = self.highlighter_settings.clone();
        }

        let limits = limits
            .width(self.width)
            .height(self.height)
            .min_height(self.min_height)
            .max_height(self.max_height);

        let font = self.font.unwrap_or_else(|| renderer.default_font());
        let text_size = self.text_size.unwrap_or_else(|| renderer.default_size());
        // The line numbers take their space from the text (#41). The editor must wrap at
        // the width that is left, or the end of each line would be out of sight.
        let gutter =
            geometry::gutter_width(self.line_numbers, internal.editor.line_count(), text_size.0);
        let viewport = {
            let v = limits.shrink(self.padding).max();
            Size::new((v.width - gutter).max(0.0), v.height)
        };

        // Without wrapping, the editor must get the width of the text, not of the window
        // (#34). iced repaints only the area it was given here. With a smaller one, what
        // comes into view when scrolling sideways stays smeared (ADR-0175).
        //
        // NOTEPAD-EXTRA(#126)
        // Without wrapping, do not make the width smaller again. Whenever the size
        // changes, cosmic-text lays out every line of the document again. With the same
        // size, `update` does nothing. The exception is right-to-left text, in the last
        // branch below: cosmic-text puts it at the right edge, so with too much width it
        // would lie out of sight, with no scrollbar to reach it (ADR-0071).
        let bounds_width = if self.wrapping == Wrapping::None {
            viewport.width.max(internal.editor.bounds().width)
        } else {
            viewport.width
        };

        internal.editor.update(
            Size::new(bounds_width, viewport.height),
            font,
            text_size,
            self.line_height,
            self.wrapping,
            state.highlighter.borrow_mut().deref_mut(),
        );

        if self.wrapping == Wrapping::None {
            let content_width = internal.editor.min_bounds().width;
            let visible_extent = viewport.width.max(content_width);
            if content_width > bounds_width {
                // A line wider than all before it has come into view.
                internal.editor.update(
                    Size::new(content_width, viewport.height),
                    font,
                    text_size,
                    self.line_height,
                    self.wrapping,
                    state.highlighter.borrow_mut().deref_mut(),
                );
            } else if bounds_width > visible_extent && internal.editor.visible_runs_include_rtl() {
                // Right-to-left text is on screen, and the width is larger than what is
                // visible (see above).
                internal.editor.update(
                    Size::new(visible_extent, viewport.height),
                    font,
                    text_size,
                    self.line_height,
                    self.wrapping,
                    state.highlighter.borrow_mut().deref_mut(),
                );
            }
        }

        match self.height {
            Length::Fill | Length::FillPortion(_) | Length::Fixed(_) => {
                layout::Node::new(limits.max())
            }
            Length::Shrink => {
                let min_bounds = internal.editor.min_bounds();

                layout::Node::new(
                    limits
                        .height(min_bounds.height)
                        .max()
                        .expand(Size::new(0.0, self.padding.y())),
                )
            }
        }
    }

    fn update(
        &mut self,
        tree: &mut widget::Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let Some(on_edit) = self.on_edit.as_ref() else {
            return;
        };

        let state = tree.state.downcast_mut::<State<Highlighter>>();
        let is_redraw = matches!(event, Event::Window(window::Event::RedrawRequested(_now)),);

        match event {
            Event::Window(window::Event::Unfocused) => {
                if let Some(focus) = &mut state.focus {
                    focus.is_window_focused = false;
                }
            }
            Event::Window(window::Event::Focused) => {
                if let Some(focus) = &mut state.focus {
                    focus.is_window_focused = true;
                    focus.updated_at = Instant::now();

                    shell.request_redraw();
                }
            }
            Event::Window(window::Event::RedrawRequested(now)) => {
                // Follow the caret sideways (#34), just far enough to show it.
                // cosmic-text does not do this, because `layout` gives it the full width
                // of the text (ADR-0175). Follow only when the caret has moved, and not
                // on every frame. Otherwise nobody could drag the scrollbar away from
                // the caret.
                let text_bounds_width = layout.bounds().shrink(self.padding).width;
                let (caret_x, content_width) = {
                    let internal = self.content.0.borrow();
                    let caret_x = match internal.editor.selection() {
                        Selection::Caret(caret) => Some(caret.x),
                        _ => None,
                    };
                    (caret_x, internal.editor.min_bounds().width)
                };
                if let Some(caret_x) = caret_x {
                    if (caret_x - state.last_caret_x).abs() > 0.5 {
                        let max_offset = (content_width - text_bounds_width).max(0.0);
                        let margin = 6.0;
                        let mut offset = state.horizontal_offset.clamp(0.0, max_offset);
                        if caret_x < offset + margin {
                            offset = (caret_x - margin).max(0.0);
                        } else if caret_x > offset + text_bounds_width - margin {
                            offset = caret_x - text_bounds_width + margin;
                        }
                        state.horizontal_offset = offset.clamp(0.0, max_offset);
                    }
                    state.last_caret_x = caret_x;
                }

                if let Some(focus) = &mut state.focus
                    && focus.is_window_focused
                {
                    focus.now = *now;

                    let millis_until_redraw = Focus::CURSOR_BLINK_INTERVAL_MILLIS
                        - (focus.now - focus.updated_at).as_millis()
                            % Focus::CURSOR_BLINK_INTERVAL_MILLIS;

                    shell.request_redraw_at(
                        focus.now + Duration::from_millis(millis_until_redraw as u64),
                    );
                }
            }
            _ => {}
        }

        // --- Dragging a scrollbar (#34) ---
        // This must come before the editor gets the event, or a click on a thumb would
        // move the caret. The two thumbs work differently: the editor scrolls up and
        // down itself, by whole lines (`Action::Scroll`), and we scroll sideways, by
        // changing `horizontal_offset`.
        //
        // NOTEPAD-EXTRA(#126)
        // With wrapping on, `vertical_extent()` walks every line. So work out the bars
        // only for events that need them: a press over the widget, and a movement while
        // a thumb is held. Letting go of a thumb does not need them.
        {
            let bounds = layout.bounds();
            if let Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) = event
                && state.thumb_drag.is_some()
            {
                state.thumb_drag = None;
                shell.request_redraw();
                return;
            }
            let may_touch_thumb = match event {
                Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                    cursor.is_over(bounds)
                }
                Event::Mouse(mouse::Event::CursorMoved { .. }) => state.thumb_drag.is_some(),
                _ => false,
            };
            if may_touch_thumb {
                let (content_width, extent, line_height, gutter) = {
                    let internal = self.content.0.borrow();
                    let text_size = self.text_size.unwrap_or_else(|| renderer.default_size());
                    (
                        internal.editor.min_bounds().width,
                        internal.editor.vertical_extent(),
                        internal.editor.line_height(),
                        geometry::gutter_width(
                            self.line_numbers,
                            internal.editor.line_count(),
                            text_size.0,
                        ),
                    )
                };
                let VerticalExtent {
                    content_height,
                    scroll_top,
                } = extent;
                // The horizontal bar starts to the right of the line numbers (#41).
                let text_bounds = inset_left(bounds.shrink(self.padding), gutter);
                let has_h_bar = content_width > text_bounds.width + 1.0;
                let has_v_bar = content_height > text_bounds.height + 1.0;

                match event {
                    Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                        if let Some(position) = cursor.position() {
                            if has_v_bar {
                                let bar =
                                    vertical_bar(bounds, text_bounds, content_height, scroll_top);
                                if bar.thumb.contains(position) {
                                    state.thumb_drag = Some(ThumbDrag::Vertical {
                                        grab: position.y - bar.thumb.y,
                                    });
                                    shell.request_redraw();
                                    return;
                                }
                            }
                            if has_h_bar {
                                let bar = horizontal_bar(
                                    text_bounds,
                                    content_width,
                                    state.horizontal_offset,
                                );
                                if bar.thumb.contains(position) {
                                    state.thumb_drag = Some(ThumbDrag::Horizontal {
                                        grab: position.x - bar.thumb.x,
                                    });
                                    shell.request_redraw();
                                    return;
                                }
                            }
                        }
                    }
                    Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                        match (cursor.position(), state.thumb_drag) {
                            (Some(position), Some(ThumbDrag::Horizontal { grab })) => {
                                let bar = horizontal_bar(
                                    text_bounds,
                                    content_width,
                                    state.horizontal_offset,
                                );
                                let travel = bar.track.width - bar.thumb.width;
                                let ratio = if travel > 0.0 {
                                    ((position.x - grab - bar.track.x) / travel).clamp(0.0, 1.0)
                                } else {
                                    0.0
                                };
                                state.horizontal_offset = ratio * bar.max_offset;
                                shell.request_redraw();
                                return;
                            }
                            (Some(position), Some(ThumbDrag::Vertical { grab })) => {
                                let bar =
                                    vertical_bar(bounds, text_bounds, content_height, scroll_top);
                                let travel = bar.track.height - bar.thumb.height;
                                let ratio = if travel > 0.0 {
                                    ((position.y - grab - bar.track.y) / travel).clamp(0.0, 1.0)
                                } else {
                                    0.0
                                };
                                // The editor scrolls by whole lines, so turn the wanted
                                // position into a number of lines from here.
                                let desired = ratio * bar.max_offset;
                                let delta_lines =
                                    ((desired - scroll_top) / line_height).round() as i32;
                                if delta_lines != 0 {
                                    shell.publish(on_edit(Action::Scroll { lines: delta_lines }));
                                }
                                shell.request_redraw();
                                return;
                            }
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
        }

        // The text starts to the right of the line numbers (#41). `from_event` has to
        // take their width off, or a click lands on the wrong character.
        let gutter = self.gutter(renderer);
        if let Some(update) = Update::from_event(
            event,
            state,
            layout.bounds(),
            self.padding,
            gutter,
            cursor,
            self.key_binding.as_deref(),
        ) {
            match update {
                Update::Click(click) => {
                    let action = match click.kind() {
                        mouse::click::Kind::Single => Action::Click(click.position()),
                        mouse::click::Kind::Double => Action::SelectWord,
                        mouse::click::Kind::Triple => Action::SelectLine,
                    };

                    state.focus = Some(Focus::now());
                    state.last_click = Some(click);
                    state.drag_click = Some(click.kind());

                    shell.publish(on_edit(action));
                    shell.capture_event();
                }
                Update::Drag(position) => {
                    shell.publish(on_edit(Action::Drag(position)));
                }
                Update::Release => {
                    state.drag_click = None;
                }
                Update::Scroll(lines) => {
                    let bounds = self.content.0.borrow().editor.bounds();

                    if bounds.height >= i32::MAX as f32 {
                        return;
                    }

                    let lines = lines + state.partial_scroll;
                    state.partial_scroll = lines.fract();

                    shell.publish(on_edit(Action::Scroll {
                        lines: lines as i32,
                    }));
                    shell.capture_event();
                }
                Update::InputMethod(update) => match update {
                    Ime::Toggle(is_open) => {
                        state.preedit = is_open.then(input_method::Preedit::new);

                        shell.request_redraw();
                    }
                    Ime::Preedit { content, selection } => {
                        state.preedit = Some(input_method::Preedit {
                            content,
                            selection,
                            text_size: self.text_size,
                        });

                        shell.request_redraw();
                    }
                    Ime::Commit(text) => {
                        shell.publish(on_edit(Action::Edit(Edit::Paste(Arc::new(text)))));
                    }
                },
                Update::Binding(binding) => {
                    fn apply_binding<H: text::Highlighter, R: text::Renderer, Message>(
                        binding: Binding<Message>,
                        content: &Content<R>,
                        state: &mut State<H>,
                        on_edit: &dyn Fn(Action) -> Message,
                        clipboard: &mut dyn Clipboard,
                        shell: &mut Shell<'_, Message>,
                    ) {
                        let mut publish = |action| shell.publish(on_edit(action));

                        match binding {
                            Binding::Unfocus => {
                                state.focus = None;
                                state.drag_click = None;
                            }
                            Binding::Copy => {
                                if let Some(selection) = content.selection() {
                                    clipboard.write(clipboard::Kind::Standard, selection);
                                }
                            }
                            Binding::Cut => {
                                if let Some(selection) = content.selection() {
                                    clipboard.write(clipboard::Kind::Standard, selection);

                                    publish(Action::Edit(Edit::Delete));
                                }
                            }
                            Binding::Paste => {
                                if let Some(contents) = clipboard.read(clipboard::Kind::Standard) {
                                    publish(Action::Edit(Edit::Paste(Arc::new(contents))));
                                }
                            }
                            Binding::Move(motion) => {
                                publish(Action::Move(motion));
                            }
                            Binding::Select(motion) => {
                                publish(Action::Select(motion));
                            }
                            Binding::SelectWord => {
                                publish(Action::SelectWord);
                            }
                            Binding::SelectLine => {
                                publish(Action::SelectLine);
                            }
                            Binding::SelectAll => {
                                publish(Action::SelectAll);
                            }
                            Binding::Insert(c) => {
                                publish(Action::Edit(Edit::Insert(c)));
                            }
                            Binding::Enter => {
                                publish(Action::Edit(Edit::Enter));
                            }
                            Binding::Backspace => {
                                publish(Action::Edit(Edit::Backspace));
                            }
                            Binding::Delete => {
                                publish(Action::Edit(Edit::Delete));
                            }
                            Binding::Sequence(sequence) => {
                                for binding in sequence {
                                    apply_binding(
                                        binding, content, state, on_edit, clipboard, shell,
                                    );
                                }
                            }
                            Binding::Custom(message) => {
                                shell.publish(message);
                            }
                        }
                    }

                    if !matches!(binding, Binding::Unfocus) {
                        shell.capture_event();
                    }

                    apply_binding(binding, self.content, state, on_edit, clipboard, shell);

                    if let Some(focus) = &mut state.focus {
                        focus.updated_at = Instant::now();
                    }
                }
            }
        }

        let status = {
            let is_disabled = self.on_edit.is_none();
            let is_hovered = cursor.is_over(layout.bounds());

            if is_disabled {
                Status::Disabled
            } else if state.focus.is_some() {
                Status::Focused { is_hovered }
            } else if is_hovered {
                Status::Hovered
            } else {
                Status::Active
            }
        };

        if is_redraw {
            self.last_status = Some(status);

            shell.request_input_method(&self.input_method(state, renderer, layout));
        } else if self
            .last_status
            .is_some_and(|last_status| status != last_status)
        {
            shell.request_redraw();
        }
    }

    fn draw(
        &self,
        tree: &widget::Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        _defaults: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();

        let mut internal = self.content.0.borrow_mut();
        let state = tree.state.downcast_ref::<State<Highlighter>>();

        let font = self.font.unwrap_or_else(|| renderer.default_font());

        let theme_name = theme.name();

        if state
            .last_theme
            .borrow()
            .as_ref()
            .is_none_or(|last_theme| last_theme != theme_name)
        {
            state.highlighter.borrow_mut().change_line(0);
            let _ = state.last_theme.borrow_mut().replace(theme_name.to_owned());
        }

        internal.editor.highlight(
            font,
            state.highlighter.borrow_mut().deref_mut(),
            |highlight| (self.highlighter_format)(highlight, theme),
        );

        let style = theme.style(&self.class, self.last_status.unwrap_or(Status::Active));

        renderer.fill_quad(
            renderer::Quad {
                bounds,
                border: style.border,
                ..renderer::Quad::default()
            },
            style.background,
        );

        // `base` holds the line numbers (#41) and the text, `text_bounds` only the text.
        // Everything below is placed relative to `text_bounds`, so that caret,
        // selection and line numbers stay in line with the text.
        let text_size = self.text_size.unwrap_or_else(|| renderer.default_size());
        let base = bounds.shrink(self.padding);
        let gutter =
            geometry::gutter_width(self.line_numbers, internal.editor.line_count(), text_size.0);
        let text_bounds = inset_left(base, gutter);
        let line_h = f32::from(self.line_height.to_absolute(text_size));

        // Scroll sideways (#34) no further than the widest visible line reaches.
        // `min_bounds()` knows only the visible lines, and the scrollbar shows just that.
        let content_width = internal.editor.min_bounds().width;
        let h_offset = state
            .horizontal_offset
            .clamp(0.0, (content_width - text_bounds.width).max(0.0));
        let translation = text_bounds.position() - Point::ORIGIN - Vector::new(h_offset, 0.0);

        // --- The caret's line (#41), behind the text ---
        // A faint band across the text area. There is none while text is selected,
        // because the selection has its own colour.
        if self.active_line
            && let Selection::Caret(caret) = internal.editor.selection()
        {
            let band = Rectangle {
                x: text_bounds.x,
                y: text_bounds.y + caret.y,
                width: text_bounds.width,
                height: line_h,
            };
            if let Some(clipped) = text_bounds.intersection(&band) {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: clipped,
                        ..renderer::Quad::default()
                    },
                    faint(style.value, 0.08),
                );
            }
        }

        // --- Matching brackets (#41), behind the text ---
        // A faint box behind the bracket next to the caret, and one behind its partner.
        // A bracket that is not on screen gets none.
        if let Some(bracket) = self.bracket {
            // The theme's colour for success, or the one for danger if the bracket has
            // no partner. A theme without a palette gets the text colour or a red.
            let (matched, unmatched) = match theme.palette() {
                Some(p) => (faint(p.success, 0.30), faint(p.danger, 0.30)),
                None => (
                    faint(style.value, 0.25),
                    Color::from_rgba(0.9, 0.3, 0.3, 0.3),
                ),
            };
            let color = if bracket.partner.is_some() {
                matched
            } else {
                unmatched
            };
            for pos in std::iter::once(bracket.here).chain(bracket.partner) {
                if let Some((gx, top, w)) = internal.editor.glyph_bounds(pos.line, pos.column) {
                    let box_bounds = Rectangle {
                        x: text_bounds.x + gx - h_offset,
                        y: text_bounds.y + top,
                        width: w,
                        height: line_h,
                    };
                    if let Some(clipped) = text_bounds.intersection(&box_bounds) {
                        renderer.fill_quad(
                            renderer::Quad {
                                bounds: clipped,
                                border: Border::default().rounded(2.0),
                                ..renderer::Quad::default()
                            },
                            color,
                        );
                    }
                }
            }
        }

        if internal.editor.is_empty() {
            if let Some(placeholder) = self.placeholder.clone() {
                renderer.fill_text(
                    Text {
                        content: placeholder.into_owned(),
                        bounds: text_bounds.size(),
                        size: text_size,
                        line_height: self.line_height,
                        font,
                        align_x: text::Alignment::Default,
                        align_y: alignment::Vertical::Top,
                        shaping: text::Shaping::Advanced,
                        wrapping: self.wrapping,
                    },
                    text_bounds.position(),
                    style.placeholder,
                    text_bounds,
                );
            }
        } else {
            renderer.fill_editor(
                &internal.editor,
                text_bounds.position() - Vector::new(h_offset, 0.0),
                style.value,
                text_bounds,
            );
        }

        // NOTEPAD-EXTRA(#33)
        // The selection must be drawn without focus too. A match of the search is a
        // selection, and it would vanish while you type in the find field. The caret is
        // drawn only with focus, and blinks.
        match internal.editor.selection() {
            Selection::Range(ranges) => {
                for range in ranges
                    .into_iter()
                    .filter_map(|range| text_bounds.intersection(&(range + translation)))
                {
                    renderer.fill_quad(
                        renderer::Quad {
                            bounds: range,
                            ..renderer::Quad::default()
                        },
                        style.selection,
                    );
                }
            }
            Selection::Caret(position) => {
                if let Some(focus) = state.focus.as_ref()
                    && focus.is_cursor_visible()
                {
                    let cursor = Rectangle::new(
                        position + translation,
                        Size::new(
                            1.0,
                            self.line_height
                                .to_absolute(
                                    self.text_size.unwrap_or_else(|| renderer.default_size()),
                                )
                                .into(),
                        ),
                    );

                    if let Some(clipped_cursor) = text_bounds.intersection(&cursor) {
                        renderer.fill_quad(
                            renderer::Quad {
                                bounds: clipped_cursor,
                                ..renderer::Quad::default()
                            },
                            style.value,
                        );
                    }
                }
            }
        }

        // --- Vertical scrollbar (#34) ---
        // NOTEPAD-EXTRA(#126)
        // One `vertical_extent()` per frame: with wrapping on it walks every line.
        let VerticalExtent {
            content_height,
            scroll_top,
        } = internal.editor.vertical_extent();
        if content_height > text_bounds.height + 1.0 {
            let bar = vertical_bar(bounds, text_bounds, content_height, scroll_top);
            let radius = bar.track.width / 2.0;
            renderer.fill_quad(
                renderer::Quad {
                    bounds: bar.track,
                    border: Border::default().rounded(radius),
                    ..renderer::Quad::default()
                },
                Color {
                    a: 0.06,
                    ..style.value
                },
            );
            renderer.fill_quad(
                renderer::Quad {
                    bounds: bar.thumb,
                    border: Border::default().rounded(radius),
                    ..renderer::Quad::default()
                },
                Color {
                    a: 0.35,
                    ..style.value
                },
            );
        }

        // --- Horizontal scrollbar (#34) ---
        // We scroll sideways ourselves (ADR-0175), so the bar must use the same
        // `h_offset` as the text above.
        if content_width > text_bounds.width + 1.0 {
            let bar = horizontal_bar(text_bounds, content_width, h_offset);
            let radius = bar.track.height / 2.0;
            renderer.fill_quad(
                renderer::Quad {
                    bounds: bar.track,
                    border: Border::default().rounded(radius),
                    ..renderer::Quad::default()
                },
                Color {
                    a: 0.06,
                    ..style.value
                },
            );
            renderer.fill_quad(
                renderer::Quad {
                    bounds: bar.thumb,
                    border: Border::default().rounded(radius),
                    ..renderer::Quad::default()
                },
                Color {
                    a: 0.35,
                    ..style.value
                },
            );
        }

        // --- Line numbers (#41) ---
        // One number per line, aligned to the right. A wrapped line has it at its first
        // row. The caret's line has the full text colour, the others a faint one.
        if gutter > 0.0 {
            let active = internal.editor.cursor().position.line;
            let right = base.x + gutter - geometry::GUTTER_PAD;
            let clip = Rectangle {
                x: base.x,
                y: text_bounds.y,
                width: gutter,
                height: text_bounds.height,
            };
            // A thin line between the numbers and the text.
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle {
                        x: base.x + gutter - 1.0,
                        y: text_bounds.y,
                        width: 1.0,
                        height: text_bounds.height,
                    },
                    ..renderer::Quad::default()
                },
                faint(style.value, 0.1),
            );
            for (line_i, top) in internal.editor.visible_line_tops(text_bounds.height) {
                let color = if line_i == active {
                    style.value
                } else {
                    faint(style.value, 0.5)
                };
                let label = (line_i + 1).to_string();
                // Do not use `Alignment::Right`. iced would draw the number to the left
                // of the position, but repaint the area to the right of it. So the
                // numbers would change only when the whole window is drawn again.
                // Instead, start further left, by the estimated width of the number. The
                // estimate is 0.6 em per digit, as for the width of the strip.
                let est_w = label.len() as f32 * text_size.0 * 0.6;
                let left = (right - est_w).max(base.x + 1.0);
                renderer.fill_text(
                    Text {
                        content: label,
                        bounds: Size::new(gutter, line_h),
                        size: text_size,
                        line_height: self.line_height,
                        font,
                        align_x: text::Alignment::Default,
                        align_y: alignment::Vertical::Top,
                        shaping: text::Shaping::Basic,
                        wrapping: Wrapping::None,
                    },
                    Point::new(left, text_bounds.y + top),
                    color,
                    clip,
                );
            }
        }
    }

    fn mouse_interaction(
        &self,
        tree: &widget::Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let is_disabled = self.on_edit.is_none();
        let state = tree.state.downcast_ref::<State<Highlighter>>();

        // Over a scrollbar thumb the pointer is a hand and not the text cursor, which
        // shows that the thumb can be dragged (#34).
        if state.thumb_drag.is_some() {
            return mouse::Interaction::Grabbing;
        }
        // NOTEPAD-EXTRA(#126)
        // Do this only for a pointer over the widget. With wrapping on, working out the
        // bars walks every line.
        let bounds = layout.bounds();
        if let Some(position) = cursor.position_over(bounds) {
            let (content_width, extent, gutter) = {
                let internal = self.content.0.borrow();
                let text_size = self.text_size.unwrap_or_else(|| renderer.default_size());
                (
                    internal.editor.min_bounds().width,
                    internal.editor.vertical_extent(),
                    geometry::gutter_width(
                        self.line_numbers,
                        internal.editor.line_count(),
                        text_size.0,
                    ),
                )
            };
            let VerticalExtent {
                content_height,
                scroll_top,
            } = extent;
            // The horizontal bar starts to the right of the line numbers (#41).
            let text_bounds = inset_left(bounds.shrink(self.padding), gutter);
            let over_h = content_width > text_bounds.width + 1.0
                && horizontal_bar(text_bounds, content_width, state.horizontal_offset)
                    .thumb
                    .contains(position);
            let over_v = content_height > text_bounds.height + 1.0
                && vertical_bar(bounds, text_bounds, content_height, scroll_top)
                    .thumb
                    .contains(position);
            if over_h || over_v {
                return mouse::Interaction::Grab;
            }
        }

        if cursor.is_over(layout.bounds()) {
            if is_disabled {
                mouse::Interaction::NotAllowed
            } else {
                mouse::Interaction::Text
            }
        } else {
            mouse::Interaction::default()
        }
    }

    fn operate(
        &mut self,
        tree: &mut widget::Tree,
        layout: Layout<'_>,
        _renderer: &Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        let state = tree.state.downcast_mut::<State<Highlighter>>();

        operation.focusable(self.id.as_ref(), layout.bounds(), state);
    }
}

impl<'a, Highlighter, Message, Theme, Renderer>
    From<TextEditor<'a, Highlighter, Message, Theme, Renderer>>
    for Element<'a, Message, Theme, Renderer>
where
    Highlighter: text::Highlighter,
    Message: 'a,
    Theme: Catalog + 'a,
    Renderer: text::Renderer,
    Renderer::Editor: ScrollOffset,
{
    fn from(text_editor: TextEditor<'a, Highlighter, Message, Theme, Renderer>) -> Self {
        Self::new(text_editor)
    }
}

/// A binding to an action in the [`TextEditor`].
#[derive(Debug, Clone, PartialEq)]
pub enum Binding<Message> {
    /// Unfocus the [`TextEditor`].
    Unfocus,
    /// Copy the selection of the [`TextEditor`].
    Copy,
    /// Cut the selection of the [`TextEditor`].
    Cut,
    /// Paste the clipboard contents in the [`TextEditor`].
    Paste,
    /// Apply a [`Motion`].
    Move(Motion),
    /// Select text with a given [`Motion`].
    Select(Motion),
    /// Select the word at the current cursor.
    SelectWord,
    /// Select the line at the current cursor.
    SelectLine,
    /// Select the entire buffer.
    SelectAll,
    /// Insert the given character.
    Insert(char),
    /// Break the current line.
    Enter,
    /// Delete the previous character.
    Backspace,
    /// Delete the next character.
    Delete,
    /// A sequence of bindings to execute.
    Sequence(Vec<Self>),
    /// Produce the given message.
    Custom(Message),
}

/// A key press.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyPress {
    /// The original key pressed without modifiers applied to it.
    ///
    /// You should use this key for combinations (e.g. Ctrl+C).
    pub key: keyboard::Key,
    /// The key pressed with modifiers applied to it.
    ///
    /// You should use this key for any single key bindings (e.g. motions).
    pub modified_key: keyboard::Key,
    /// The physical key pressed.
    ///
    /// You should use this key for layout-independent bindings.
    pub physical_key: keyboard::key::Physical,
    /// The state of the keyboard modifiers.
    pub modifiers: keyboard::Modifiers,
    /// The text produced by the key press.
    pub text: Option<SmolStr>,
    /// The current [`Status`] of the [`TextEditor`].
    pub status: Status,
}

impl<Message> Binding<Message> {
    /// Returns the default [`Binding`] for the given key press.
    pub fn from_key_press(event: KeyPress) -> Option<Self> {
        let KeyPress {
            key,
            modified_key,
            physical_key,
            modifiers,
            text,
            status,
        } = event;

        if !matches!(status, Status::Focused { .. }) {
            return None;
        }

        let combination = match key.to_latin(physical_key) {
            Some('c') if modifiers.command() => Some(Self::Copy),
            Some('x') if modifiers.command() => Some(Self::Cut),
            Some('v') if modifiers.command() && !modifiers.alt() => Some(Self::Paste),
            Some('a') if modifiers.command() => Some(Self::SelectAll),
            _ => None,
        };

        if let Some(binding) = combination {
            return Some(binding);
        }

        #[cfg(target_os = "macos")]
        let modified_key = convert_macos_shortcut(&key, modifiers).unwrap_or(modified_key);

        match modified_key.as_ref() {
            keyboard::Key::Named(key::Named::Enter) => Some(Self::Enter),
            keyboard::Key::Named(key::Named::Backspace) => Some(Self::Backspace),
            keyboard::Key::Named(key::Named::Delete)
                if text.is_none() || text.as_deref() == Some("\u{7f}") =>
            {
                Some(Self::Delete)
            }
            keyboard::Key::Named(key::Named::Escape) => Some(Self::Unfocus),
            _ => {
                if let Some(text) = text {
                    let c = text.chars().find(|c| !c.is_control())?;

                    Some(Self::Insert(c))
                } else if let keyboard::Key::Named(named_key) = key.as_ref() {
                    let motion = motion(named_key)?;

                    let motion = if modifiers.macos_command() {
                        match motion {
                            Motion::Left => Motion::Home,
                            Motion::Right => Motion::End,
                            _ => motion,
                        }
                    } else {
                        motion
                    };

                    let motion = if modifiers.jump() {
                        motion.widen()
                    } else {
                        motion
                    };

                    Some(if modifiers.shift() {
                        Self::Select(motion)
                    } else {
                        Self::Move(motion)
                    })
                } else {
                    None
                }
            }
        }
    }
}

enum Update<Message> {
    Click(mouse::Click),
    Drag(Point),
    Release,
    Scroll(f32),
    InputMethod(Ime),
    Binding(Binding<Message>),
}

enum Ime {
    Toggle(bool),
    Preedit {
        content: String,
        selection: Option<ops::Range<usize>>,
    },
    Commit(String),
}

impl<Message> Update<Message> {
    fn from_event<H: Highlighter>(
        event: &Event,
        state: &State<H>,
        bounds: Rectangle,
        padding: Padding,
        gutter: f32,
        cursor: mouse::Cursor,
        key_binding: Option<&dyn Fn(KeyPress) -> Option<Binding<Message>>>,
    ) -> Option<Self> {
        let binding = |binding| Some(Update::Binding(binding));

        match event {
            Event::Mouse(event) => match event {
                mouse::Event::ButtonPressed(mouse::Button::Left) => {
                    if let Some(cursor_position) = cursor.position_in(bounds) {
                        let cursor_position = cursor_position
                            - Vector::new(padding.left + gutter, padding.top)
                            + Vector::new(state.horizontal_offset, 0.0);

                        let click = mouse::Click::new(
                            cursor_position,
                            mouse::Button::Left,
                            state.last_click,
                        );

                        Some(Update::Click(click))
                    } else if state.focus.is_some() {
                        binding(Binding::Unfocus)
                    } else {
                        None
                    }
                }
                mouse::Event::ButtonReleased(mouse::Button::Left) => Some(Update::Release),
                mouse::Event::CursorMoved { .. } => match state.drag_click {
                    Some(mouse::click::Kind::Single) => {
                        let cursor_position = cursor.position_in(bounds)?
                            - Vector::new(padding.left + gutter, padding.top)
                            + Vector::new(state.horizontal_offset, 0.0);

                        Some(Update::Drag(cursor_position))
                    }
                    _ => None,
                },
                mouse::Event::WheelScrolled { delta } if cursor.is_over(bounds) => {
                    Some(Update::Scroll(match delta {
                        mouse::ScrollDelta::Lines { y, .. } => {
                            if y.abs() > 0.0 {
                                y.signum() * -(y.abs() * 4.0).max(1.0)
                            } else {
                                0.0
                            }
                        }
                        mouse::ScrollDelta::Pixels { y, .. } => -y / 4.0,
                    }))
                }
                _ => None,
            },
            Event::InputMethod(event) => match event {
                input_method::Event::Opened | input_method::Event::Closed => Some(
                    Update::InputMethod(Ime::Toggle(matches!(event, input_method::Event::Opened))),
                ),
                input_method::Event::Preedit(content, selection) if state.focus.is_some() => {
                    Some(Update::InputMethod(Ime::Preedit {
                        content: content.clone(),
                        selection: selection.clone(),
                    }))
                }
                input_method::Event::Commit(content) if state.focus.is_some() => {
                    Some(Update::InputMethod(Ime::Commit(content.clone())))
                }
                _ => None,
            },
            Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                modified_key,
                physical_key,
                modifiers,
                text,
                ..
            }) => {
                let status = if state.focus.is_some() {
                    Status::Focused {
                        is_hovered: cursor.is_over(bounds),
                    }
                } else {
                    Status::Active
                };

                let key_press = KeyPress {
                    key: key.clone(),
                    modified_key: modified_key.clone(),
                    physical_key: *physical_key,
                    modifiers: *modifiers,
                    text: text.clone(),
                    status,
                };

                if let Some(key_binding) = key_binding {
                    key_binding(key_press)
                } else {
                    Binding::from_key_press(key_press)
                }
                .map(Self::Binding)
            }
            _ => None,
        }
    }
}

fn motion(key: key::Named) -> Option<Motion> {
    match key {
        key::Named::ArrowLeft => Some(Motion::Left),
        key::Named::ArrowRight => Some(Motion::Right),
        key::Named::ArrowUp => Some(Motion::Up),
        key::Named::ArrowDown => Some(Motion::Down),
        key::Named::Home => Some(Motion::Home),
        key::Named::End => Some(Motion::End),
        key::Named::PageUp => Some(Motion::PageUp),
        key::Named::PageDown => Some(Motion::PageDown),
        _ => None,
    }
}

/// The possible status of a [`TextEditor`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// The [`TextEditor`] can be interacted with.
    Active,
    /// The [`TextEditor`] is being hovered.
    Hovered,
    /// The [`TextEditor`] is focused.
    Focused {
        /// Whether the [`TextEditor`] is hovered, while focused.
        is_hovered: bool,
    },
    /// The [`TextEditor`] cannot be interacted with.
    Disabled,
}

/// The appearance of a text input.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    /// The [`Background`] of the text input.
    pub background: Background,
    /// The [`Border`] of the text input.
    pub border: Border,
    /// The [`Color`] of the placeholder of the text input.
    pub placeholder: Color,
    /// The [`Color`] of the value of the text input.
    pub value: Color,
    /// The [`Color`] of the selection of the text input.
    pub selection: Color,
}

/// The theme catalog of a [`TextEditor`].
pub trait Catalog: theme::Base {
    /// The item class of the [`Catalog`].
    type Class<'a>;

    /// The default class produced by the [`Catalog`].
    fn default<'a>() -> Self::Class<'a>;

    /// The [`Style`] of a class with the given status.
    fn style(&self, class: &Self::Class<'_>, status: Status) -> Style;
}

/// A styling function for a [`TextEditor`].
pub type StyleFn<'a, Theme> = Box<dyn Fn(&Theme, Status) -> Style + 'a>;

impl Catalog for Theme {
    type Class<'a> = StyleFn<'a, Self>;

    fn default<'a>() -> Self::Class<'a> {
        Box::new(default)
    }

    fn style(&self, class: &Self::Class<'_>, status: Status) -> Style {
        class(self, status)
    }
}

/// The default style of a [`TextEditor`].
pub fn default(theme: &Theme, status: Status) -> Style {
    let palette = theme.extended_palette();

    let active = Style {
        background: Background::Color(palette.background.base.color),
        border: Border {
            radius: 2.0.into(),
            width: 1.0,
            color: palette.background.strong.color,
        },
        placeholder: palette.secondary.base.color,
        value: palette.background.base.text,
        selection: palette.primary.weak.color,
    };

    match status {
        Status::Active => active,
        Status::Hovered => Style {
            border: Border {
                color: palette.background.base.text,
                ..active.border
            },
            ..active
        },
        Status::Focused { .. } => Style {
            border: Border {
                color: palette.primary.strong.color,
                ..active.border
            },
            ..active
        },
        Status::Disabled => Style {
            background: Background::Color(palette.background.weak.color),
            value: active.placeholder,
            placeholder: palette.background.strongest.color,
            ..active
        },
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn convert_macos_shortcut(
    key: &keyboard::Key,
    modifiers: keyboard::Modifiers,
) -> Option<keyboard::Key> {
    if modifiers != keyboard::Modifiers::CTRL {
        return None;
    }

    let key = match key.as_ref() {
        keyboard::Key::Character("b") => key::Named::ArrowLeft,
        keyboard::Key::Character("f") => key::Named::ArrowRight,
        keyboard::Key::Character("a") => key::Named::Home,
        keyboard::Key::Character("e") => key::Named::End,
        keyboard::Key::Character("h") => key::Named::Backspace,
        keyboard::Key::Character("d") => key::Named::Delete,
        _ => return None,
    };

    Some(keyboard::Key::Named(key))
}

#[cfg(test)]
mod tests {
    //! Tests of the widget without a window. The sums for the line numbers and the
    //! scrollbars are tested in `notepad_core::geometry` (#79).
    //!
    //! The first tests guard the `// NOTEPAD-EXTRA(#NN)` markers (#78), which say what
    //! to change again after a move to a newer iced (ADR-0068). They fail if a marker is
    //! malformed, if a known change or an issue has lost its marker, or if a marker's
    //! issue has no row in VENDORED.md.
    use super::*;

    /// The issue number of a `// NOTEPAD-EXTRA(#NN)` line, or `None` if the line is not a
    /// correct marker. Nothing may follow the `)`, because the reason belongs in the
    /// issue's row in VENDORED.md.
    fn marker_issue(line: &str) -> Option<u32> {
        let digits = line
            .trim_start()
            .strip_prefix("// NOTEPAD-EXTRA(#")?
            .strip_suffix(')')?;
        if !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        digits.parse::<u32>().ok()
    }

    /// This file.
    const SOURCE: &str = include_str!("text_editor.rs");

    #[test]
    fn every_marker_line_is_well_formed() {
        assert_eq!(marker_issue("    // NOTEPAD-EXTRA(#34)"), Some(34));
        for malformed in [
            "// NOTEPAD-EXTRA(#34): a reason",
            "// NOTEPAD-EXTRA(#34) a reason",
            "// NOTEPAD-EXTRA(34)",
            "// NOTEPAD-EXTRA(#)",
            "// NOTEPAD-EXTRA(#+34)",
        ] {
            assert_eq!(marker_issue(malformed), None, "{malformed:?}");
        }
        for (i, line) in SOURCE.lines().enumerate() {
            if line.trim_start().starts_with("// NOTEPAD-EXTRA") {
                assert!(
                    marker_issue(line).is_some(),
                    "malformed NOTEPAD-EXTRA marker on line {}: {line:?}\n\
                     expected `// NOTEPAD-EXTRA(#<issue>)` and nothing after it",
                    i + 1,
                );
            }
        }
    }

    #[test]
    fn each_key_divergence_keeps_its_marker() {
        let lines: Vec<&str> = SOURCE.lines().collect();
        // An issue and the first line of something changed for it. The nearest marker
        // above that line must have the number of the issue.
        let anchors: &[(u32, &str)] = &[
            (33, "Selection::Range(ranges) => {"),
            (34, "pub trait ScrollOffset {"),
            (34, "impl ScrollOffset for iced_graphics::text::Editor {"),
            (34, "struct BarGeometry {"),
            (41, "pub struct BracketHighlight {"),
            (41, "    line_numbers: bool,"),
            (
                41,
                "    pub fn line_numbers(mut self, show: bool) -> Self {",
            ),
            (79, "use notepad_core::geometry;"),
            (
                79,
                "fn inset_left(rect: Rectangle, gutter: f32) -> Rectangle {",
            ),
            (126, "    pub fn text(&self) -> String {"),
            (126, "pub struct VerticalExtent {"),
            (
                153,
                "    pub fn offset_of(&self, position: Position) -> usize {",
            ),
            (
                153,
                "    pub fn position_of(&self, offset: usize) -> (Position, usize) {",
            ),
            (153, "fn separator(ending: LineEnding) -> &'static str {"),
            (220, "    selection_unit: SelectionUnit,"),
            (
                220,
                "    pub fn selection_bounds(&self) -> Option<(Position, Position)> {",
            ),
            (
                220,
                "fn word_bounds(start: (&str, usize), end: (&str, usize)) -> (usize, usize) {",
            ),
        ];
        for &(issue, anchor) in anchors {
            let idx = lines
                .iter()
                .position(|l| l.contains(anchor))
                .unwrap_or_else(|| {
                    panic!("divergence anchor vanished (moved/renamed?): {anchor:?}")
                });
            let nearest = (0..idx).rev().find_map(|j| marker_issue(lines[j]));
            assert_eq!(
                nearest,
                Some(issue),
                "the nearest NOTEPAD-EXTRA marker above {anchor:?} (line {}) is {nearest:?}, \
                 not #{issue}",
                idx + 1,
            );
        }
    }

    #[test]
    fn every_documented_divergence_issue_has_a_marker() {
        let issues: std::collections::BTreeSet<u32> =
            SOURCE.lines().filter_map(marker_issue).collect();
        // The issues with a row in VENDORED.md: the two methods that are left out (#25),
        // the selection without focus (#33), the scrollbars (#34), line numbers, the
        // caret's line and brackets (#41), the maths in the core (#79), speed in large
        // documents (#126), `move_to` (#137), positions in text with a `\r` (#153) and
        // where the selection starts and ends (#220).
        for expected in [25u32, 33, 34, 41, 79, 126, 137, 153, 220] {
            assert!(
                issues.contains(&expected),
                "no NOTEPAD-EXTRA(#{expected}) marker remains — a documented divergence lost its tag",
            );
        }
    }

    #[test]
    fn every_marker_issue_has_a_row_in_vendored_md() {
        // Without a `| #NN |` row, nobody knows what the change is for (#126). Whether
        // the row is right is something only a reader can tell.
        const CATALOGUE: &str = include_str!("../VENDORED.md");
        let issues: std::collections::BTreeSet<u32> =
            SOURCE.lines().filter_map(marker_issue).collect();
        assert!(!issues.is_empty(), "no NOTEPAD-EXTRA markers found at all");
        for issue in issues {
            assert!(
                CATALOGUE.contains(&format!("| #{issue} |")),
                "crates/iced/VENDORED.md has no `| #{issue} |` row for the \
                 NOTEPAD-EXTRA(#{issue}) markers in text_editor.rs"
            );
        }
    }

    #[test]
    fn inset_left_applies_the_core_clamp_to_a_rectangle() {
        let rect = Rectangle {
            x: 10.0,
            y: 0.0,
            width: 20.0,
            height: 5.0,
        };
        let inset = inset_left(rect, 50.0); // wider than the rectangle
        // The width stops at zero, while x moves by the full 50.
        assert_eq!(inset.width, 0.0);
        assert_eq!(inset.x, 60.0);
        assert_eq!(inset.y, rect.y, "other fields are preserved");
        assert_eq!(inset.height, rect.height);
    }

    // --- Large files in the widget (#80) ---
    //
    // The stress tests of the core and of the highlighter do not reach the widget's own
    // editor, which lays out every line when a text is opened. The tests here do that
    // with many lines, and `single_enormous_line_opens_edits_and_stays_one_line` with
    // one very long line.
    //
    // The texts are much smaller than in the core's tests. Opening takes time for every
    // line (ADR-0048), and a debug build needs about 0.3 ms per line, so a million lines
    // would take minutes here. Making it faster: #162.

    /// A text of 8,000 lines can be opened, scrolled, edited at its end, selected and
    /// copied, and the widget gives back exactly that text.
    #[test]
    fn huge_multiline_buffer_opens_scrolls_edits_and_round_trips() {
        let text = "let value = 0;\n".repeat(8_000);
        let mut content = Content::<iced::Renderer>::with_text(&text);
        // The text ends with a line break, so there is one more line, an empty one.
        assert_eq!(content.line_count(), 8_001);

        // Scroll to the bottom, and then up by more than there is.
        content.perform(Action::Scroll { lines: 8_000 });
        content.perform(Action::Scroll { lines: -16_000 });

        // Type something at the end.
        content.perform(Action::Move(Motion::DocumentEnd));
        content.perform(Action::Edit(Edit::Insert('X')));
        assert_eq!(content.line_count(), 8_001, "a single insert adds no line");

        // Selecting and copying everything includes what was typed.
        content.perform(Action::SelectAll);
        let selection = content.selection().expect("select-all yields a selection");
        assert!(selection.contains("let value = 0;"));
        assert!(
            selection.ends_with('X'),
            "the trailing edit survives the copy"
        );

        // The shell hands `text()` to the core on every keystroke (#126), so it must be
        // exact and fast. It takes well under a millisecond here. The limit is much
        // higher, so that a slow machine does not fail it (ADR-0158).
        let started = Instant::now();
        let round_trip = content.text();
        let elapsed = started.elapsed();
        assert_eq!(
            round_trip,
            format!("{text}X"),
            "text() round-trips the buffer"
        );
        assert!(
            elapsed < Duration::from_secs(2),
            "text() on 8k lines took {elapsed:?}; it should be a single cheap pass"
        );
    }

    /// Replacing, undoing and redoing something on screen does not move the view
    /// (#137). If the shell rebuilt the editor's text instead of changing it in place,
    /// the view would jump to the top.
    #[test]
    fn rewrites_in_place_keep_the_scroll_position() {
        use crate::{Message, Shell};
        let text: String = (0..2_000).map(|i| format!("line {i}\n")).collect();
        let (mut shell, _) = Shell::new();
        let _ = shell.update(Message::FileRead {
            path: std::path::PathBuf::from("/tmp/scroll.txt"),
            result: Ok(text.into_bytes()),
        });
        let id = shell.core.active_doc().id;
        // What a frame does: the editor scrolls until a moved caret is visible.
        let frame = |shell: &mut Shell| {
            let editor = &mut shell.editors.get_mut(&id).unwrap().0.get_mut().editor;
            editor.update(
                Size::new(400.0, 200.0),
                iced_core::Font::default(),
                Pixels(14.0),
                LineHeight::default(),
                Wrapping::None,
                &mut highlighter::PlainText,
            );
            editor.scroll_top()
        };
        frame(&mut shell);
        let caret = Position {
            line: 1_000,
            column: 0,
        };
        shell.editors.get_mut(&id).unwrap().move_to(Cursor {
            position: caret,
            selection: None,
        });
        let scrolled = frame(&mut shell);
        assert!(scrolled > 0.0, "the caret at line 1000 scrolled the view");

        // "line 995" is on screen, five lines above the caret.
        let _ = shell.update(Message::FindQueryChanged("line 995\n".into()));
        let _ = shell.update(Message::ReplaceQueryChanged("LINE 995\n".into()));
        for step in [Message::ReplaceAll, Message::Undo, Message::Redo] {
            let shown = format!("{step:?}");
            let _ = shell.update(step);
            assert_eq!(frame(&mut shell), scrolled, "the view moved after {shown}");
        }

        // Every line changes, so the edit goes from the first line to the last (#281, #344).
        let _ = shell.update(Message::FindQueryChanged("line".into()));
        let _ = shell.update(Message::ReplaceQueryChanged("row  ".into()));
        shell.editors.get_mut(&id).unwrap().move_to(Cursor {
            position: caret,
            selection: None,
        });
        let scrolled = frame(&mut shell);
        for step in [
            Message::ReplaceAll,
            Message::SelectTextOp("UPPERCASE".into()),
            Message::SelectTextOp("Reverse Lines".into()),
        ] {
            let shown = format!("{step:?}");
            let _ = shell.update(step);
            assert_eq!(frame(&mut shell), scrolled, "the view moved after {shown}");
        }
        assert_eq!(shell.editors[&id].text(), shell.core.active_doc().content());
    }

    // --- Scrollbar inputs (#126) ---

    /// `vertical_extent()` gives the same numbers as counting the rows of every line one
    /// by one, with and without wrapping and wherever the text is scrolled to. So do
    /// `scroll_top()` and `content_height()`.
    #[test]
    fn vertical_extent_matches_the_per_line_walk_in_both_wrap_modes() {
        fn walk(editor: &iced_graphics::text::Editor) -> VerticalExtent {
            let buffer = editor.buffer();
            let scroll = buffer.scroll();
            let line_height = buffer.metrics().line_height;
            let rows = |line: &iced_graphics::text::cosmic_text::BufferLine| {
                line.layout_opt().map_or(1, Vec::len)
            };
            let top = scroll.line.min(buffer.lines.len());
            let above: usize = buffer.lines[..top].iter().map(rows).sum();
            let all: usize = buffer.lines.iter().map(rows).sum();
            VerticalExtent {
                content_height: all as f32 * line_height,
                scroll_top: above as f32 * line_height + scroll.vertical,
            }
        }
        let relayout = |editor: &mut iced_graphics::text::Editor, wrapping: Wrapping| {
            editor.update(
                Size::new(120.0, 200.0),
                iced_core::Font::default(),
                Pixels(14.0),
                LineHeight::default(),
                wrapping,
                &mut highlighter::PlainText,
            );
        };

        // Lines of different lengths, some empty, so that they wrap into different
        // numbers of rows.
        let text: String = (0..300)
            .map(|i| format!("{}\n", "word ".repeat(i % 13)))
            .collect();
        let content = Content::<iced::Renderer>::with_text(&text);
        let mut internal = content.0.borrow_mut();
        let line_count = internal.editor.line_count();

        for wrapping in [Wrapping::None, Wrapping::Word, Wrapping::None] {
            relayout(&mut internal.editor, wrapping);
            for lines in [0, 7, 50, 1000, -30, -5000] {
                internal.editor.perform(Action::Scroll { lines });
                // Bring the scroll position into range, as the layout of a frame does.
                relayout(&mut internal.editor, wrapping);
                let want = walk(&internal.editor);
                assert_eq!(
                    internal.editor.vertical_extent(),
                    want,
                    "{wrapping:?} after scrolling {lines}"
                );
                assert_eq!(internal.editor.scroll_top(), want.scroll_top);
                assert_eq!(internal.editor.content_height(), want.content_height);
            }
            let rows = internal.editor.content_height() / internal.editor.line_height();
            if wrapping == Wrapping::None {
                assert_eq!(
                    rows as usize, line_count,
                    "one row per line without wrapping"
                );
            } else {
                assert!(
                    rows as usize > line_count,
                    "the 120-px viewport must actually wrap something ({rows} rows)"
                );
            }
        }
    }

    // --- The width without wrapping (#126, ADR-0071) ---

    /// Without wrapping, the editor's width only grows. It stays as wide as the longest
    /// line seen so far, even when that line is no longer on screen. Otherwise
    /// cosmic-text would lay out the whole document again on every layout. Turning
    /// wrapping on gives the editor the width of the window again.
    #[test]
    fn no_wrap_layout_width_ratchets_and_wrapping_restores_the_viewport() {
        // One line far wider than the simulator's window of 1024 px, and enough short
        // lines to scroll it out of view.
        let text = format!("{}\n{}", "x".repeat(400), "short\n".repeat(200));
        let mut content = Content::<iced::Renderer>::with_text(&text);
        let lay_out = |content: &Content<iced::Renderer>, wrapping: Wrapping| {
            let element: Element<'_, (), iced::Theme, iced::Renderer> = text_editor(content)
                .wrapping(wrapping)
                .height(Length::Fill)
                .into();
            // Making the simulator already lays out the widget.
            let _ui = iced_test::simulator(element);
        };
        let measure = |content: &Content<iced::Renderer>| {
            let internal = content.0.borrow();
            (internal.editor.bounds(), internal.editor.min_bounds().width)
        };

        lay_out(&content, Wrapping::None);
        let (first, content_width) = measure(&content);
        assert!(
            content_width > 1024.0,
            "the long line must overflow the window ({content_width})"
        );
        assert!(
            first.width >= content_width,
            "bounds widen to the content: {first:?} vs {content_width}"
        );

        // Scroll the long line out of view. What is visible is narrow now, but the width
        // must stay.
        content.perform(Action::Scroll { lines: 100 });
        lay_out(&content, Wrapping::None);
        let (second, visible_width) = measure(&content);
        assert!(
            visible_width < 1024.0,
            "only short lines are visible now ({visible_width})"
        );
        assert_eq!(second, first, "the no-wrap width never ratchets down");

        // With wrapping, the lines have to fit into the window.
        lay_out(&content, Wrapping::Word);
        let (wrapped, _) = measure(&content);
        assert!(
            wrapped.width < first.width && wrapped.width <= 1024.0,
            "wrapping restores the viewport width: {wrapped:?}"
        );
    }

    /// While right-to-left text is on screen, the width goes back to what is visible
    /// (#126, ADR-0071). cosmic-text puts such text at the right edge, so with the width
    /// left over from a long line it would lie out of sight, with no scrollbar to reach
    /// it. Here a long line makes the width large. Then it is scrolled away, and a Hebrew
    /// line comes into view, which must lie completely inside the window.
    #[test]
    fn no_wrap_width_yields_to_the_visible_extent_while_rtl_text_is_on_screen() {
        // Line 0 is far wider than the simulator's window of 1024 px. The Hebrew line is
        // among short lines, well below the first screen.
        let text = format!(
            "{}\n{}\u{5e9}\u{5dc}\u{5d5}\u{5dd} \u{5e2}\u{5d5}\u{5dc}\u{5dd}\n{}",
            "x".repeat(400),
            "short\n".repeat(150),
            "short\n".repeat(60)
        );
        let mut content = Content::<iced::Renderer>::with_text(&text);
        let lay_out = |content: &Content<iced::Renderer>| {
            let element: Element<'_, (), iced::Theme, iced::Renderer> = text_editor(content)
                .wrapping(Wrapping::None)
                .height(Length::Fill)
                .into();
            let _ui = iced_test::simulator(element);
        };

        lay_out(&content);
        let ratcheted = content.0.borrow().editor.bounds().width;
        assert!(
            ratcheted > 1024.0,
            "the long LTR line must ratchet the width past the window ({ratcheted})"
        );

        // Scroll until the long line is gone and the Hebrew line is on screen.
        content.perform(Action::Scroll { lines: 140 });
        lay_out(&content);

        let internal = content.0.borrow();
        let bounds = internal.editor.bounds();
        let runs: Vec<_> = internal.editor.buffer().layout_runs().collect();
        let rtl_runs: Vec<_> = runs.iter().filter(|run| run.rtl).collect();
        assert!(
            !rtl_runs.is_empty(),
            "the Hebrew line must be visible and laid out right-to-left"
        );
        assert!(
            bounds.width <= 1024.0,
            "with RTL text on screen the width falls back to the visible extent, got {bounds:?}"
        );
        for run in rtl_runs {
            for glyph in run.glyphs {
                assert!(
                    glyph.x >= -0.5 && glyph.x + glyph.w <= bounds.width + 0.5,
                    "RTL glyph at x={} w={} lies outside the {}-px bounds",
                    glyph.x,
                    glyph.w,
                    bounds.width
                );
            }
        }
    }

    // --- `Content::text()` (#126) ---

    /// `text()` gives back exactly the text the editor was made from, with every kind of
    /// line ending that cosmic-text knows and with or without one at the end. The shell
    /// hands it to the core on every keystroke, so any difference would damage the user's
    /// document, and nobody would notice.
    #[test]
    fn text_round_trips_every_line_ending_shape() {
        for input in [
            "",
            "one line",
            "trailing newline\n",
            "two\nlines",
            "two\nlines\n",
            "crlf\r\nlines\r\n",
            "mixed\r\nendings\nhere\rand\n\rthere",
            "\n",
            "\r\n",
            "\r\n\r\n",
            "blank\n\nlines\n\n",
            "unicode ✓ 🙂\r\nsecond ✓",
        ] {
            let content = Content::<iced::Renderer>::with_text(input);
            assert_eq!(content.text(), input, "round-trip of {input:?}");
            // `Clone` uses `text()`.
            assert_eq!(content.clone().text(), input, "clone of {input:?}");
        }
    }

    /// What [`Content::position_of`] must return for a text that has just been opened
    /// (#153). This goes by cosmic-text's rule and not by the editor's lines: from left
    /// to right, `\r\n` and `\n\r` are one ending each, and so is a single `\n` or `\r`.
    fn fresh_position(text: &str, offset: usize) -> (Position, usize) {
        let bytes = text.as_bytes();
        let (mut line, mut start, mut i) = (0, 0, 0);
        while i < bytes.len() {
            let ending = match (bytes[i], bytes.get(i + 1)) {
                (b'\r', Some(b'\n')) | (b'\n', Some(b'\r')) => 2,
                (b'\r' | b'\n', _) => 1,
                _ => {
                    i += 1;
                    continue;
                }
            };
            if offset <= i {
                break;
            }
            if offset < i + ending {
                let column = i - start;
                return (Position { line, column }, offset - i);
            }
            line += 1;
            i += ending;
            start = i;
        }
        let column = offset - start;
        (Position { line, column }, 0)
    }

    #[test]
    fn offsets_and_positions_follow_the_buffers_lines() {
        let at = |line, column| Position { line, column };
        for text in [
            "",
            "one line",
            "two\nlines\n",
            "crlf\r\nlines\r\n",
            "mixed\r\nendings\nhere\rand\n\rthere",
            "\r\n\r\n",
            "\n\r\n\r",
            "\r\r\n\n",
            "unicode ✓ 🙂\r\nsecond ✓\rשלום",
        ] {
            let content = Content::<iced::Renderer>::with_text(text);
            for offset in (0..=text.len()).filter(|&o| text.is_char_boundary(o)) {
                let (position, into) = content.position_of(offset);
                assert_eq!(
                    (position, into),
                    fresh_position(text, offset),
                    "offset {offset} of {text:?}"
                );
                assert_eq!(
                    content.offset_of(position) + into,
                    offset,
                    "offset {offset} of {text:?}"
                );
            }
        }

        // Out of range. A column gives the end of its line, a line or an offset gives
        // the end of the text.
        let content = Content::<iced::Renderer>::with_text("ab\rc");
        assert_eq!(content.offset_of(at(0, 99)), 2);
        assert_eq!(content.offset_of(at(9, 0)), 4);
        assert_eq!(content.position_of(99), (at(1, 1), 0));

        // The editor's lines depend on how the text came about. After Enter at the start
        // of "c", the `\r` and the new `\n` are two endings, and a line starts at offset
        // 3. If the same text is opened, they are one ending, and offset 3 is inside it.
        let mut content = Content::<iced::Renderer>::with_text("ab\rc");
        content.move_to(Cursor {
            position: at(1, 0),
            selection: None,
        });
        content.perform(Action::Edit(Edit::Enter));
        assert_eq!(content.text(), "ab\r\nc");
        assert_eq!(fresh_position("ab\r\nc", 3), (at(0, 2), 1));
        assert_eq!(content.position_of(3), (at(1, 0), 0));
        assert_eq!(content.position_of(4), (at(2, 0), 0));
        assert_eq!(content.offset_of(at(2, 1)), 5);
    }

    mod offsets {
        //! After any series of edits, [`Content::offset_of`] and
        //! [`Content::position_of`] fit the text that [`Content::text`] returns (#153).
        use super::*;
        use proptest::prelude::*;

        #[derive(Debug, Clone)]
        enum Op {
            Paste(String),
            Enter,
            Backspace,
            Delete,
            Move(Motion),
        }

        fn op() -> impl Strategy<Value = Op> {
            prop_oneof![
                "[ab\r\n]{0,4}".prop_map(Op::Paste),
                Just(Op::Enter),
                Just(Op::Backspace),
                Just(Op::Delete),
                prop_oneof![
                    Just(Motion::Left),
                    Just(Motion::Right),
                    Just(Motion::Up),
                    Just(Motion::Down),
                    Just(Motion::Home),
                    Just(Motion::End),
                ]
                .prop_map(Op::Move),
            ]
        }

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(64))]
            #[test]
            fn conversions_index_the_text_after_any_edits(
                start in "[ab\r\n]{0,6}",
                ops in prop::collection::vec(op(), 0..16),
            ) {
                let mut content = Content::<iced::Renderer>::with_text(&start);
                for op in ops {
                    content.perform(match op {
                        Op::Paste(s) => Action::Edit(Edit::Paste(Arc::new(s))),
                        Op::Enter => Action::Edit(Edit::Enter),
                        Op::Backspace => Action::Edit(Edit::Backspace),
                        Op::Delete => Action::Edit(Edit::Delete),
                        Op::Move(m) => Action::Move(m),
                    });
                }
                let text = content.text();
                // The text before and after the offset of a position is the same as on
                // its line, and the offset leads back to the position.
                let mut previous = None;
                for line in 0..content.line_count() {
                    let line_text = content.line(line).unwrap().text.into_owned();
                    for column in (0..=line_text.len()).filter(|&c| line_text.is_char_boundary(c)) {
                        let position = Position { line, column };
                        let offset = content.offset_of(position);
                        prop_assert!(text[..offset].ends_with(&line_text[..column]));
                        prop_assert!(text[offset..].starts_with(&line_text[column..]));
                        prop_assert!(previous.is_none_or(|p| p < offset), "offsets increase");
                        previous = Some(offset);
                        prop_assert_eq!(content.position_of(offset), (position, 0));
                    }
                }
                // The only offsets without a cursor position are those inside a two-byte
                // line ending.
                for offset in (0..=text.len()).filter(|&o| text.is_char_boundary(o)) {
                    let (position, into) = content.position_of(offset);
                    prop_assert_eq!(content.offset_of(position) + into, offset);
                    if into > 0 {
                        let line = content.line(position.line).unwrap();
                        prop_assert_eq!(position.column, line.text.len());
                        prop_assert!(matches!(line.ending, LineEnding::CrLf | LineEnding::LfCr));
                        prop_assert_eq!(into, 1);
                    }
                }
            }
        }
    }

    /// After `move_to` without a selection nothing is selected, however the old selection
    /// was made (#137). iced's own version keeps one end of it, and the next paste would
    /// replace the text from there to the new caret.
    #[test]
    fn move_to_without_a_selection_drops_the_old_one() {
        let at = |line, column| Position { line, column };
        let caret = |content: &Content<iced::Renderer>| {
            let c = content.cursor();
            (c.position, c.selection)
        };
        type Select = fn(&mut Content<iced::Renderer>);
        let selections: [(&str, Select); 3] = [
            ("move_to", |c| {
                c.move_to(Cursor {
                    position: Position { line: 0, column: 4 },
                    selection: Some(Position { line: 0, column: 1 }),
                });
            }),
            ("keyboard", |c| c.perform(Action::Select(Motion::Right))),
            ("select all", |c| c.perform(Action::SelectAll)),
        ];
        for (how, select) in selections {
            let mut content = Content::<iced::Renderer>::with_text("abcdef\nghi");
            select(&mut content);
            assert!(
                content.cursor().selection.is_some(),
                "{how}: set up a selection"
            );
            content.move_to(Cursor {
                position: at(1, 2),
                selection: None,
            });
            assert_eq!(caret(&content), (at(1, 2), None), "{how}: a bare caret");
            assert_eq!(content.selection(), None, "{how}: nothing selected");
            content.perform(Action::Edit(Edit::Paste(Arc::new("X".to_owned()))));
            assert_eq!(
                content.text(),
                "abcdef\nghXi",
                "{how}: the paste only inserts"
            );
        }
        // `move_to` with a selection still sets it.
        let mut content = Content::<iced::Renderer>::with_text("abcdef");
        content.move_to(Cursor {
            position: at(0, 3),
            selection: Some(at(0, 1)),
        });
        assert_eq!(caret(&content), (at(0, 3), Some(at(0, 1))));
        assert_eq!(content.selection().as_deref(), Some("bc"));
    }

    /// `selection_bounds()` covers what the editor copies, for each kind of selection and
    /// after one kind has followed another (#220). The clicks are on the "a" of "bar".
    #[test]
    fn selection_bounds_cover_what_is_selected_and_not_where_the_click_was() {
        use Action::{Move, Select, SelectAll, SelectLine, SelectWord};
        let cases: [(&[Action], Option<&str>); 9] = [
            (&[], None),
            (&[Select(Motion::Right)], Some("a")),
            (&[SelectWord], Some("bar")),
            (&[SelectLine], Some("foo bar baz")),
            // Shift and an arrow key go on by whole words and lines.
            (&[SelectWord, Select(Motion::End)], Some("bar baz")),
            (
                &[SelectLine, Select(Motion::Down)],
                Some("foo bar baz\nqux quux"),
            ),
            // A new selection starts again with single characters.
            (
                &[
                    SelectWord,
                    Move(Motion::Left),
                    Select(Motion::Right),
                    Select(Motion::Right),
                ],
                Some("ba"),
            ),
            (
                &[
                    SelectWord,
                    SelectAll,
                    Select(Motion::Left),
                    Select(Motion::Left),
                ],
                Some("foo bar baz\nqux quu"),
            ),
            // On an empty line there is nothing to select.
            (&[Move(Motion::DocumentEnd), SelectLine], None),
        ];
        let at = |line, column| Position { line, column };
        for (actions, selected) in cases {
            let mut content = Content::<iced::Renderer>::with_text("foo bar baz\nqux quux\n");
            content.move_to(Cursor {
                position: at(0, 5),
                selection: None,
            });
            for action in actions {
                content.perform(action.clone());
            }
            let text = content.text();
            let bounds = content.selection_bounds();
            let covered =
                bounds.map(|(start, end)| &text[content.offset_of(start)..content.offset_of(end)]);
            assert_eq!(covered, selected, "{actions:?}");
            assert_eq!(
                content.selection().unwrap_or_default(),
                covered.unwrap_or_default()
            );
        }

        // A selection that is set by its two ends has exactly these.
        let mut content = Content::<iced::Renderer>::with_text("foo bar");
        content.perform(SelectWord);
        content.move_to(Cursor {
            position: at(0, 1),
            selection: Some(at(0, 5)),
        });
        assert_eq!(content.selection_bounds(), Some((at(0, 1), at(0, 5))));
    }

    /// `selection_bounds()` does not read the selected text (#220). The shell calls it
    /// after almost every message, also while the whole of a long document is selected.
    #[test]
    fn selection_bounds_cost_nothing_with_everything_selected() {
        let text = "some words\n".repeat(2_000);
        let mut content = Content::<iced::Renderer>::with_text(&text);
        content.perform(Action::SelectAll);
        let end = Position {
            line: 2_000,
            column: 0,
        };
        let started = Instant::now();
        for _ in 0..100_000 {
            assert_eq!(content.selection_bounds().map(|(_, end)| end), Some(end));
        }
        let elapsed = started.elapsed();
        assert!(
            elapsed < Duration::from_secs(2),
            "100,000 calls took {elapsed:?}: selection_bounds() reads the selected text"
        );
    }

    /// `text()` gives the same as iced's own version, `upstream` here, which is slower. It
    /// is checked for a text that was just opened and after edits.
    #[test]
    fn text_matches_the_upstream_lines_formulation_after_edits() {
        fn upstream(content: &Content<iced::Renderer>) -> String {
            let mut out = String::new();
            let mut lines = content.lines().peekable();
            while let Some(line) = lines.next() {
                out.push_str(&line.text);
                if lines.peek().is_some() {
                    out.push_str(if line.ending == LineEnding::None {
                        LineEnding::default().as_str()
                    } else {
                        line.ending.as_str()
                    });
                }
            }
            out
        }

        let mut content = Content::<iced::Renderer>::with_text("alpha\r\nbeta");
        assert_eq!(content.text(), upstream(&content));

        content.perform(Action::Move(Motion::DocumentEnd));
        content.perform(Action::Edit(Edit::Enter));
        content.perform(Action::Edit(Edit::Insert('x')));
        content.perform(Action::Move(Motion::DocumentStart));
        content.perform(Action::Edit(Edit::Enter));
        assert_eq!(content.text(), upstream(&content));
        assert!(content.text().ends_with("beta\nx"), "{:?}", content.text());
        assert_eq!(content.line_count(), 4);
    }

    /// A single line of 250,000 characters can be opened and edited, and stays one line
    /// (#80).
    #[test]
    fn single_enormous_line_opens_edits_and_stays_one_line() {
        let text = "a".repeat(250_000);
        let mut content = Content::<iced::Renderer>::with_text(&text);
        assert_eq!(
            content.line_count(),
            1,
            "no newlines means exactly one line"
        );

        content.perform(Action::Move(Motion::DocumentEnd));
        content.perform(Action::Edit(Edit::Insert('Z')));
        assert_eq!(content.line_count(), 1, "editing keeps it a single line");

        content.perform(Action::SelectAll);
        let selection = content.selection().expect("select-all yields a selection");
        assert_eq!(selection.len(), 250_001, "every character round-trips");
        assert!(selection.ends_with('Z'));
    }

    // --- Lines that hold text of both directions (#149) ---

    /// The Hebrew word "shalom", four letters written from right to left.
    const HEB: &str = "\u{5e9}\u{5dc}\u{5d5}\u{5dd}";

    /// Lines that hold several paragraphs of different directions, each with a name and
    /// whether its first paragraph runs from right to left. cosmic-text breaks lines only
    /// at `\r` and `\n`, but for the Unicode rules on direction a paragraph also ends at
    /// U+2029, U+0085 and U+001C to U+001E. cosmic-text 0.15.0 panics on every one of
    /// these lines. Our patched copy in `vendor/cosmic-text` lays out the whole line in
    /// the direction of its first paragraph (ADR-0099).
    fn mixed_direction_lines() -> Vec<(&'static str, String, bool)> {
        vec![
            ("LTR PS RTL", format!("abc\u{2029}{HEB}"), false),
            ("RTL PS LTR", format!("{HEB}\u{2029}abc"), true),
            ("PS RTL", format!("\u{2029}{HEB}"), false),
            ("RTL PS PS", format!("{HEB}\u{2029}\u{2029}"), true),
            ("RTL PS digits", format!("{HEB}\u{2029}123"), true),
            ("RTL PS space", format!("{HEB}\u{2029} "), true),
            ("LTR NEL RTL", format!("abc\u{85}{HEB}"), false),
            ("LTR FS RTL", format!("abc\u{1c}{HEB}"), false),
            ("LTR GS RTL", format!("abc\u{1d}{HEB}"), false),
            ("LTR RS RTL", format!("abc\u{1e}{HEB}"), false),
            (
                "LTR PS Arabic",
                "abc\u{2029}\u{645}\u{631}\u{62d}\u{628}\u{627}".to_string(),
                false,
            ),
            ("RLM PS PS", "\u{200f}\u{2029}\u{2029}".to_string(), true),
            (
                "RTL PS isolated RTL",
                format!("{HEB}\u{2029}\u{2067}{HEB}\u{2069}"),
                true,
            ),
        ]
    }

    /// The stretches of `line` that read in one direction, as byte ranges, each with
    /// whether it reads from right to left. Hebrew and Arabic letters do, ASCII letters
    /// and digits do not, and any other character ends a stretch. That is enough for the
    /// lines above.
    fn strong_runs(line: &str) -> Vec<(ops::Range<usize>, bool)> {
        let class = |c: char| match c {
            '\u{590}'..='\u{6ff}' => Some(true),
            c if c.is_ascii_alphanumeric() => Some(false),
            _ => None,
        };
        let mut runs: Vec<(ops::Range<usize>, bool)> = Vec::new();
        let mut open = false;
        for (i, c) in line.char_indices() {
            let end = i + c.len_utf8();
            match (class(c), runs.last_mut()) {
                (Some(rtl), Some((range, last))) if open && *last == rtl => range.end = end,
                (Some(rtl), _) => runs.push((i..end, rtl)),
                (None, _) => {}
            }
            open = class(c).is_some();
        }
        runs
    }

    #[test]
    fn a_line_of_mixed_direction_bidi_paragraphs_shapes_and_every_run_reads_its_own_way() {
        // This calls cosmic-text directly, with its own font system. A panic with
        // the shared one would make the other tests fail too.
        //
        // The order of the letters on screen is checked as well. If somebody only
        // removed the assert that panics (upstream's fix, 1e0074c, does more), the words
        // of the second paragraph would come out backwards.
        //
        // The editor uses Advanced shaping. Basic shaping does not reorder text, so for
        // that only the direction of the line is checked.
        use iced_graphics::text::cosmic_text as ct;
        let mut font_system = ct::FontSystem::new();
        let attrs = ct::AttrsList::new(&ct::Attrs::new());
        for (label, line, rtl) in mixed_direction_lines() {
            for shaping in [ct::Shaping::Advanced, ct::Shaping::Basic] {
                let shaped = ct::ShapeLine::new(&mut font_system, &line, &attrs, shaping, 8);
                assert_eq!(shaped.rtl, rtl, "{label} ({shaping:?})");
            }

            let shaped =
                ct::ShapeLine::new(&mut font_system, &line, &attrs, ct::Shaping::Advanced, 8);
            let mut glyphs: Vec<(f32, usize)> = shaped
                .layout(14.0, None, ct::Wrap::None, None, None)
                .iter()
                .flat_map(|run| run.glyphs.iter().map(|g| (g.x, g.start)))
                .collect();
            glyphs.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (range, run_rtl) in strong_runs(&line) {
                let shown: Vec<usize> = glyphs
                    .iter()
                    .map(|&(_, start)| start)
                    .filter(|start| range.contains(start))
                    .collect();
                let mut reading = shown.clone();
                reading.sort_unstable();
                if run_rtl {
                    reading.reverse();
                }
                assert_eq!(
                    shown,
                    reading,
                    "{label}: the run at {range:?} must read {} on screen",
                    if run_rtl {
                        "right to left"
                    } else {
                        "left to right"
                    }
                );
            }
        }
    }

    #[test]
    fn mixed_direction_paragraph_lines_open_lay_out_draw_and_round_trip() {
        // What happens when a file is opened: the widget gets the text, lays it out and
        // draws it (#149). With wrapping and without, because `layout` treats
        // right-to-left text differently without it (ADR-0071).
        for (label, line, _) in mixed_direction_lines() {
            for wrapping in [Wrapping::None, Wrapping::Word] {
                let document = format!("first line\n{line}\nlast line");
                let content = Content::<iced::Renderer>::with_text(&document);
                let element: Element<'_, (), iced::Theme, iced::Renderer> = text_editor(&content)
                    .wrapping(wrapping)
                    .height(Length::Fill)
                    .into();
                let mut ui = iced_test::simulator(element);
                let _ = ui
                    .snapshot(&iced::Theme::Light)
                    .unwrap_or_else(|e| panic!("{label} ({wrapping:?}): {e:?}"));
                drop(ui);
                assert_eq!(content.text(), document, "{label} ({wrapping:?})");
            }
        }
    }

    #[test]
    fn pasting_or_inserting_a_paragraph_separator_before_rtl_text_lays_out() {
        // An edit only changes the text. The panic came with the next layout, so there is
        // one after every edit (#149). Real key presses are tested in `main.rs`, by
        // `typing_a_paragraph_separator_then_hebrew_lays_out`.
        let lay_out = |content: &Content<iced::Renderer>| {
            let element: Element<'_, (), iced::Theme, iced::Renderer> =
                text_editor(content).height(Length::Fill).into();
            let _ui = iced_test::simulator(element);
        };

        let mut pasted = Content::<iced::Renderer>::with_text("abc");
        lay_out(&pasted);
        pasted.perform(Action::Move(Motion::DocumentEnd));
        pasted.perform(Action::Edit(Edit::Paste(Arc::new(format!(
            "\u{2029}{HEB}"
        )))));
        lay_out(&pasted);
        assert_eq!(pasted.text(), format!("abc\u{2029}{HEB}"));

        let mut typed = Content::<iced::Renderer>::with_text("abc");
        typed.perform(Action::Move(Motion::DocumentEnd));
        typed.perform(Action::Edit(Edit::Insert('\u{2029}')));
        lay_out(&typed);
        typed.perform(Action::Edit(Edit::Insert('\u{5e9}')));
        lay_out(&typed);
        assert_eq!(typed.text(), "abc\u{2029}\u{5e9}");
    }
}
