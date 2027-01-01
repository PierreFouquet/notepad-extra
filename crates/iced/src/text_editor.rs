// SPDX-License-Identifier: MIT
// NOTEPAD-EXTRA(#77)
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
// NOTEPAD-EXTRA(#34)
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
// NOTEPAD-EXTRA(#254)
use crate::measure;
use iced_core::{
    Background, Border, Color, Element, Event, InputMethod, Length, Padding, Pixels, Point,
    Rectangle, Shell, Size, SmolStr, Theme, Vector,
};

use std::borrow::Cow;
// NOTEPAD-EXTRA(#254)
use std::cell::Cell;
use std::cell::RefCell;
use std::fmt;
use std::ops;
use std::ops::DerefMut;
use std::sync::Arc;

// NOTEPAD-EXTRA(#358)
use crate::clipboard_text::for_clipboard;
// NOTEPAD-EXTRA(#381)
use iced_graphics::text::cosmic_text::{BufferLine, LayoutGlyph, LayoutLine, LayoutRun, ShapeLine};
// NOTEPAD-EXTRA(#79)
use notepad_core::geometry;
// NOTEPAD-EXTRA(#307)
use notepad_core::text::word_at;

pub use text::editor::{Action, Cursor, Edit, Line, LineEnding, Motion, Position, Selection};

// NOTEPAD-EXTRA(#229)
/// How many pixels the caret keeps from the left and the right edge when the view follows
/// it. Right at the edge, the vertical scrollbar would cover it.
const CARET_MARGIN: f32 = 6.0;

// NOTEPAD-EXTRA(#381)
/// The width of the caret. On the right of a letter in right-to-left text it is drawn inside
/// the letter, or it would be outside the text area at the start of a line.
const CARET_WIDTH: f32 = 1.0;

// NOTEPAD-EXTRA(#34)
/// Creates a new [`TextEditor`] with the given [`Content`], like
/// `iced::widget::text_editor`. It is here so that our copy of the widget is used in
/// the same way as iced's (#34).
pub fn text_editor<Message>(content: &Content) -> TextEditor<'_, highlighter::PlainText, Message> {
    TextEditor::new(content)
}

/// How far the text is scrolled and where its lines are. The scrollbars (#34), the line
/// numbers and the boxes behind brackets (#41) need this. iced's own
/// [`text::editor::Editor`] trait does not tell, but the editor of the software renderer
/// has it in its cosmic-text buffer.
// NOTEPAD-EXTRA(#34)
pub trait ScrollOffset {
    // NOTEPAD-EXTRA(#126)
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
    // NOTEPAD-EXTRA(#34)
    /// The height of a row in pixels. Dragging the vertical scrollbar needs it, because
    /// `Action::Scroll` counts in lines (#34).
    fn line_height(&self) -> f32;
    // NOTEPAD-EXTRA(#41)
    /// The lines on screen, each with its index and the y of its top. Like the caret's
    /// y, it is counted from the top of the view, which is `viewport_height` high. A
    /// wrapped line appears once, with its first row, so it gets one number (#41).
    // NOTEPAD-EXTRA(#381)
    fn visible_line_tops(&self, viewport_height: f32) -> impl Iterator<Item = (usize, f32)>;
    // NOTEPAD-EXTRA(#724)
    /// Where the last row of the text ends, if that is in a view `height` high. Like the
    /// caret's y, it is counted from the top of the view. It looks only at the lines on screen.
    fn end_in_view(&self, height: f32) -> Option<f32>;
    // NOTEPAD-EXTRA(#710)
    /// The lines on screen, as iced's `highlight` counts them. It colours no line after these.
    fn coloured_lines(&self) -> ops::Range<usize>;
    // NOTEPAD-EXTRA(#721)
    /// Whether a line on screen that comes before line `end` has no colours. A line loses them
    /// some time after it went out of sight (ADR-0318).
    fn lacks_colours(&self, end: usize) -> bool;
    // NOTEPAD-EXTRA(#41)
    /// Where the character at byte `byte_col` of `line` is, as `(x, y, width)`, for the
    /// box around a bracket (#41). The y is counted from the top of the view. `None` if
    /// the character is not on screen, or if the line ends there.
    fn glyph_bounds(&self, line: usize, byte_col: usize) -> Option<(f32, f32, f32)>;
    // NOTEPAD-EXTRA(#229)
    /// How much width the lines on screen need. Without wrapping, that includes the caret
    /// behind the last character. With wrapping on, it does not, and neither does it include
    /// a space or a tab at the end of a row, which cosmic-text lets hang over the edge when
    /// the row is full. Otherwise the text would move sideways whenever a row is full.
    ///
    /// With `row`, only the row at that y counts. Like the caret's y, it is counted from the
    /// top of the view.
    fn visible_width(&self, row: Option<f32>) -> f32;
    // NOTEPAD-EXTRA(#126)
    /// Whether right-to-left text is on screen (#126). cosmic-text puts it at the right
    /// edge of the width it was given, so `layout` must then not leave that width larger
    /// than what is visible (ADR-0071). It looks only at the lines on screen.
    fn visible_runs_include_rtl(&self) -> bool;
    // NOTEPAD-EXTRA(#381)
    /// Where the caret is. `None` if something is selected, or if the caret is in a line that is
    /// not on screen. The y is counted from the top of the view.
    ///
    /// Use this instead of iced's `selection()`. That one panics when the caret is before the
    /// first character of its first row, or in a line that is not laid out.
    fn caret(&self) -> Option<Point>;
    // NOTEPAD-EXTRA(#325)
    /// A rectangle for each selected row on screen, without the line breaks, which
    /// [`ScrollOffset::selected_line_breaks`] gives. The y is counted from the top of the view.
    /// `ends` are those of [`Content::selection_bounds`].
    ///
    /// It goes through the glyphs of a row only if a part of the row is selected and its line has
    /// text that runs from right to left. iced's `selection()` goes through all selected lines.
    fn selected_rows(&self, ends: (Position, Position)) -> impl Iterator<Item = Rectangle>;
    // NOTEPAD-EXTRA(#284)
    /// How many rows the view has to go down until the row of the caret is in it, or up if it
    /// is less than 0. It is 0 if the row is in view. While something is selected, the caret is
    /// at the end of the selection that moves.
    ///
    /// This walks the lines between the view and the caret, so do not call it in every frame.
    fn rows_to_caret(&self) -> i32;
    // NOTEPAD-EXTRA(#374)
    /// A block `width` wide for each selected line break on screen, at the end of its line. The
    /// y is counted from the top of the view.
    fn selected_line_breaks(&self, width: f32) -> impl Iterator<Item = Rectangle>;
    // NOTEPAD-EXTRA(#658)
    /// The place of each of `brackets` that is on screen and between the left and the right edge
    /// in `across`, but not of list numbers that are to be spared. The y is counted from the top
    /// of the view.
    ///
    /// It goes through the glyphs of a row only if its line has such a bracket, and once for
    /// all of them.
    fn lone_brackets(
        &self,
        brackets: LoneBrackets<'_>,
        across: ops::Range<f32>,
    ) -> impl Iterator<Item = Rectangle>;
}

// NOTEPAD-EXTRA(#138)
/// A highlighter that knows which lines are on screen. iced's own trait colours every line
/// between the last one that was coloured and the view (ADR-0300).
pub trait ViewHighlighter: text::Highlighter {
    /// The next frame shows the text from line `top` on. After this, `current_line` may be any
    /// line up to `top`, or the one after those that have their colours. If the highlighter does
    /// not know enough of the text above for the right colours, it may guess.
    fn look_at(&mut self, _top: usize) {}

    /// Some lines on screen have lost their colours, so the next [`ViewHighlighter::look_at`]
    /// starts at the view again (ADR-0318).
    fn colour_again(&mut self) {}

    /// Goes on with what the lines `view` need for the right colours, until that is done or
    /// `stop` says so. `line` gives the text of a line. This runs before each frame, and the
    /// view may have moved since the last [`ViewHighlighter::look_at`].
    fn read_on<'a>(
        &mut self,
        _view: ops::Range<usize>,
        _line: impl Fn(usize) -> Cow<'a, str>,
        _stop: impl FnMut() -> bool,
    ) -> Reading {
        Reading::Done
    }
}

impl ViewHighlighter for highlighter::PlainText {}

/// What came out of [`ViewHighlighter::read_on`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reading {
    /// There is more to do in the next frame.
    More,
    /// The highlighter knows more than in the frame before, so some colours change.
    Arrived,
    /// All colours on screen are right.
    Done,
}

/// For how long the highlighter may read on in each frame, half a frame at 60 Hz (ADR-0300).
/// It waits for its thread for at most as long (ADR-0310).
const READ_ON: Duration = Duration::from_millis(8);

// NOTEPAD-EXTRA(#126)
/// What the vertical scrollbar needs to know (#34), from
/// [`ScrollOffset::vertical_extent`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VerticalExtent {
    /// The height of the whole text in pixels, on screen or not.
    pub content_height: f32,
    /// How far the text is scrolled down, in pixels.
    pub scroll_top: f32,
}

// NOTEPAD-EXTRA(#34)
impl ScrollOffset for iced_graphics::text::Editor {
    // NOTEPAD-EXTRA(#126)
    fn vertical_extent(&self) -> VerticalExtent {
        // The scroll position is not `scroll.vertical` alone. That only says how far the
        // view has moved into `scroll.line`, the first line on screen, so the thumb
        // would jump back to the top with every new line (#34). The height of all rows
        // above that line has to be added.
        //
        // The height is not `min_bounds().height`. That covers only what is on screen,
        // so the thumb would fill almost the whole bar and never move (#34). Here all
        // lines count, and one that is not laid out yet counts with an estimate (ADR-0297).
        //
        // Without wrapping, every line is one row, even an empty one, so there is
        // nothing to count (#126). The buffer's own `wrap()` is asked, because changing
        // it takes the layout from all lines at once, so it always fits them.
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
            // NOTEPAD-EXTRA(#461)
            let rows_of = buffer.rows_of();
            let (above, rest) = buffer.lines.split_at(top_line);
            let rows_above: usize = above.iter().map(&rows_of).sum();
            let rows = rows_above + rest.iter().map(&rows_of).sum::<usize>();
            (rows_above, rows)
        };

        VerticalExtent {
            content_height: rows as f32 * line_height,
            scroll_top: rows_above as f32 * line_height + scroll.vertical,
        }
    }

    // NOTEPAD-EXTRA(#34)
    fn line_height(&self) -> f32 {
        self.buffer().metrics().line_height
    }

    // NOTEPAD-EXTRA(#724)
    fn end_in_view(&self, height: f32) -> Option<f32> {
        let (line, top) = self.visible_line_tops(height).last()?;
        let lines = &self.buffer().lines;
        let rows = lines[line].layout_opt().map_or(1, Vec::len);
        let end = top + rows as f32 * self.line_height();
        (line + 1 == lines.len() && end <= height + 0.5).then_some(end)
    }

    // NOTEPAD-EXTRA(#41)
    // NOTEPAD-EXTRA(#381)
    fn visible_line_tops(&self, viewport_height: f32) -> impl Iterator<Item = (usize, f32)> {
        // NOTEPAD-EXTRA(#41)
        let buffer = self.buffer();
        let line_height = buffer.metrics().line_height;
        let scroll = buffer.scroll();
        // The first line on screen, `scroll.line`, starts at `-scroll.vertical`, and
        // each line takes as many rows as it wraps into. After `layout`, all lines on screen
        // are laid out. Before it, one that is not counts as one row.
        //
        // Do not use `layout_runs` for this. It stops at the first line that is not laid
        // out yet, so the line numbers would lag behind an edit or a scroll.
        let mut y = -scroll.vertical;
        // NOTEPAD-EXTRA(#381)
        let lines = buffer.lines.iter().enumerate().skip(scroll.line);
        lines
            .map(move |(i, line)| {
                let top = y;
                y += line.layout_opt().map_or(1, Vec::len) as f32 * line_height;
                (i, top)
            })
            .take_while(move |(_, top)| *top <= viewport_height)
    }

    // NOTEPAD-EXTRA(#710)
    fn coloured_lines(&self) -> ops::Range<usize> {
        let buffer = self.buffer();
        let rows = (self.bounds().height / buffer.metrics().line_height).ceil() as usize;
        // iced colours the first line even if there is no room for any.
        let mut rows = rows.max(1);
        let first = buffer.scroll().line;
        let on_screen = buffer.lines.iter().skip(first).take_while(|line| {
            let fits = rows > 0;
            rows = rows.saturating_sub(line.layout_opt().map_or(1, Vec::len));
            fits
        });
        first..first + on_screen.count()
    }

    // NOTEPAD-EXTRA(#721)
    fn lacks_colours(&self, end: usize) -> bool {
        let lines = &self.buffer().lines;
        let on_screen = self.coloured_lines().take_while(|&i| i < end);
        let mut lines = on_screen.map(|i| &lines[i]);
        lines.any(|line| !line.text().is_empty() && line.attrs_list().spans_iter().next().is_none())
    }

    // NOTEPAD-EXTRA(#229)
    fn visible_width(&self, row: Option<f32>) -> f32 {
        use iced_graphics::text::cosmic_text::Wrap;
        let buffer = self.buffer();
        let wraps = buffer.wrap() != Wrap::None;
        let width = |run: LayoutRun<'_>| {
            let last = run.glyphs.last();
            // NOTEPAD-EXTRA(#420)
            if !wraps {
                // cosmic-text adds up the words for `line_w`, but the letters one by one for their
                // places. Because of rounding, the last of 12,000 is about 9 px further right.
                let end = last.filter(|_| !run.rtl);
                let end = end.map_or(0.0, |last| last.x + last.w);
                return end.max(run.line_w) + CARET_WIDTH;
            }
            let blank = last.filter(|last| run.text[last.start..last.end].trim().is_empty());
            run.line_w - blank.map_or(0.0, |blank| blank.w)
        };
        let counts = |run: &LayoutRun<'_>| {
            row.is_none_or(|y| (run.line_top - y).abs() < run.line_height / 2.0)
        };
        let runs = buffer.layout_runs().filter(counts);
        runs.map(width).fold(0.0, f32::max)
    }

    // NOTEPAD-EXTRA(#126)
    fn visible_runs_include_rtl(&self) -> bool {
        self.buffer().layout_runs().any(|run| run.rtl)
    }

    // NOTEPAD-EXTRA(#41)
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

    // NOTEPAD-EXTRA(#381)
    fn caret(&self) -> Option<Point> {
        let cursor = self.cursor();
        if cursor.selection.is_some() {
            return None;
        }
        let Position { line, column } = cursor.position;
        let mut tops = self.visible_line_tops(self.bounds().height);
        let (_, top) = tops.find(|(i, _)| *i == line)?;
        let line = &self.buffer().lines[line];
        let (shape, rows) = (line.shape_opt()?, line.layout_opt()?);

        // In a line that runs from left to right throughout, what follows this block would give
        // the same place. But iced keeps its result, and we would read a long line again in every
        // frame. Do not ask iced for the caret before a blank at which the line wraps. That blank
        // is in no row, and iced panics.
        if is_left_to_right(shape) {
            let first = rows.first()?.glyphs.first();
            if first.is_none_or(|first| first.start <= column)
                && let Selection::Caret(caret) = self.selection()
            {
                return Some(caret);
            }
            return Some(Point::new(0.0, top));
        }

        let row = caret_row(self, rows);
        Some(Point::new(
            caret_x(&rows[row].glyphs, shape.rtl, column, line.text().len()),
            top + row as f32 * self.line_height(),
        ))
    }

    // NOTEPAD-EXTRA(#325)
    fn selected_rows(&self, (start, end): (Position, Position)) -> impl Iterator<Item = Rectangle> {
        let (height, view) = (self.line_height(), self.bounds().height);
        self.visible_line_tops(view)
            .filter(move |(i, _)| (start.line..=end.line).contains(i))
            .flat_map(move |(i, top)| {
                let line = &self.buffer().lines[i];
                let from = if i == start.line { start.column } else { 0 };
                let to = if i == end.line {
                    end.column
                } else {
                    usize::MAX
                };
                let rows = line.layout_opt().map_or(&[][..], Vec::as_slice);
                let rows = rows.iter().enumerate();
                rows.map(move |(row, glyphs)| (top + row as f32 * height, glyphs))
                    .filter(move |(y, _)| y + height > 0.0 && *y < view)
                    .filter_map(move |(y, row)| {
                        let (x, width) = selected_part(line, row, from..to)?;
                        Some(Rectangle {
                            x,
                            y,
                            width,
                            height,
                        })
                    })
            })
    }

    // NOTEPAD-EXTRA(#284)
    fn rows_to_caret(&self) -> i32 {
        let buffer = self.buffer();
        let scroll = buffer.scroll();
        let line = self.cursor().position.line;
        // NOTEPAD-EXTRA(#461)
        let rows_in = buffer.rows_of();
        let rows_of = |lines: ops::Range<usize>| {
            buffer.lines[lines].iter().map(&rows_in).sum::<usize>() as f32
        };
        // NOTEPAD-EXTRA(#284)
        let row = buffer.lines[line].layout_opt();
        let row = row.map_or(0, |rows| caret_row(self, rows)) as f32;
        let above =
            rows_of(scroll.line..line.max(scroll.line)) - rows_of(line..scroll.line.max(line));
        // All in rows, counted from the top of the view. If the view is lower than a row, it is
        // enough that the row fills it.
        let top = above + row - scroll.vertical / self.line_height();
        let room = self.bounds().height / self.line_height() - 1.0;
        let (highest, lowest) = (room.min(0.0), room.max(0.0));
        const ROUNDING: f32 = 0.05;
        let down = (top - lowest - ROUNDING).ceil().max(0.0);
        let up = (top - highest + ROUNDING).floor().min(0.0);
        (down + up) as i32
    }

    // NOTEPAD-EXTRA(#374)
    fn selected_line_breaks(&self, width: f32) -> impl Iterator<Item = Rectangle> {
        let Cursor {
            position,
            selection,
        } = self.cursor();
        let other = selection.unwrap_or(position);
        let selected = position.line.min(other.line)..position.line.max(other.line);
        let height = self.line_height();
        self.visible_line_tops(self.bounds().height)
            .filter(move |(i, _)| selected.contains(i))
            .filter_map(move |(i, top)| {
                let line = &self.buffer().lines[i];
                let (rtl, rows) = (line.shape_opt()?.rtl, line.layout_opt()?);
                let end = line.text().len();
                let x = caret_x(&rows.last()?.glyphs, rtl, end, end);
                Some(Rectangle {
                    x: if rtl { x - width } else { x },
                    y: top + (rows.len() - 1) as f32 * height,
                    width,
                    height,
                })
            })
    }

    // NOTEPAD-EXTRA(#658)
    fn lone_brackets(
        &self,
        brackets: LoneBrackets<'_>,
        across: ops::Range<f32>,
    ) -> impl Iterator<Item = Rectangle> {
        self.buffer().layout_runs().flat_map(move |run| {
            let (line_start, mut offsets) = brackets.in_line(run.line_i);
            // NOTEPAD-EXTRA(#667)
            // There is no bracket before a list number, so it can only be the first of them.
            if brackets.spare_list_numbers
                && let [first, rest @ ..] = offsets
                && notepad_core::is_list_number(run.text, first - line_start)
            {
                offsets = rest;
            }
            let glyphs = if offsets.is_empty() { &[] } else { run.glyphs };
            // The x first: a line without wrapping can have far more glyphs than fit.
            let is_visible = move |glyph: &&LayoutGlyph| {
                glyph.x < across.end && glyph.x + glyph.w > across.start
            };
            let is_lone = move |glyph: &&LayoutGlyph| {
                let next = offsets.partition_point(|&at| at < line_start + glyph.start);
                offsets
                    .get(next)
                    .is_some_and(|&at| at < line_start + glyph.end)
            };
            let glyphs = glyphs.iter().filter(is_visible).filter(is_lone);
            glyphs.map(move |glyph| Rectangle {
                x: glyph.x,
                y: run.line_top,
                width: glyph.w,
                height: run.line_height,
            })
        })
    }
}

// NOTEPAD-EXTRA(#381)
/// Whether a line runs from left to right throughout. Then its glyphs are in the order of the
/// text.
fn is_left_to_right(line: &ShapeLine) -> bool {
    !line.rtl && line.spans.iter().all(|span| span.level.is_ltr())
}

// NOTEPAD-EXTRA(#325)
/// The x and the width of the glyphs in `row` that are selected if the bytes `selected` of its
/// `line` are, or `None` if there are none. The result is the one of iced's `selection()`.
fn selected_part(
    line: &BufferLine,
    row: &LayoutLine,
    selected: ops::Range<usize>,
) -> Option<(f32, f32)> {
    let glyphs = &row.glyphs;
    let (start, end) = (glyphs.first()?.start, glyphs.last()?.end);
    let selected = start.max(selected.start)..end.min(selected.end);
    if selected.is_empty() {
        return None;
    }
    // This is a rule and not a shortcut. In a row with text of both directions, what follows
    // would stop too early.
    if selected == (start..end) {
        return (row.w > 0.0).then_some((0.0, row.w));
    }
    let is_before = |glyph: &LayoutGlyph| glyph.start < selected.start;
    let is_up_to_the_end = |glyph: &LayoutGlyph| glyph.start < selected.end;
    // A line without wrapping can be very long, and this is asked in every frame. So the glyphs
    // are looked up if they are in order.
    let is_in_order = line.shape_opt().is_some_and(is_left_to_right);
    let first = if is_in_order {
        Some(glyphs.partition_point(is_before)).filter(|&first| first < glyphs.len())
    } else {
        glyphs.iter().position(|glyph| !is_before(glyph))
    };
    let (before, rest) = glyphs.split_at(first.unwrap_or(0));
    let (x, width) = if is_in_order {
        let rest = &rest[..rest.partition_point(is_up_to_the_end)];
        let (first, last) = (rest.first()?, rest.last()?);
        (first.x, last.x + last.w - first.x)
    } else {
        let width = |glyph: &LayoutGlyph| glyph.w;
        let rest = rest.iter().take_while(|glyph| is_up_to_the_end(glyph));
        (before.iter().map(width).sum(), rest.map(width).sum())
    };
    (width > 0.0).then_some((x, width))
}

// NOTEPAD-EXTRA(#381)
/// In which of the `rows` of its line the caret of `editor` is.
fn caret_row(editor: &iced_graphics::text::Editor, rows: &[LayoutLine]) -> usize {
    let Cursor {
        position,
        selection,
    } = editor.cursor();
    let Position { line, column } = position;
    // The rows follow each other in the text, so the caret is in the last one that has a
    // character before or at it, or else in the first one.
    let begins = |row: &LayoutLine| row.glyphs.iter().any(|glyph| glyph.start <= column);
    let row = rows.partition_point(begins).saturating_sub(1);
    let Some(above) = row.checked_sub(1) else {
        return row;
    };
    // Where a row ends without a blank, such as after a hyphen, the caret can be at its
    // end or at the start of the next one. iced does not say which, but its own x does:
    // it is 0 at the start of a row. In text that runs against its line it says nothing.
    // There the caret is before the next character, also after a click behind the last one.
    //
    // NOTEPAD-EXTRA(#284)
    // While something is selected, there is no caret to see. Then it is the row in which the
    // selection ends.
    let is_at_the_end = || match selection {
        Some(other) => (other.line, other.column) < (line, column),
        None => matches!(editor.selection(), Selection::Caret(caret) if caret.x > 0.0),
    };
    let ends_here = |last: &LayoutGlyph| last.end == column;
    if rows[above].glyphs.last().is_some_and(ends_here) && is_at_the_end() {
        above
    } else {
        row
    }
}

// NOTEPAD-EXTRA(#381)
/// The x of the caret before byte `column` in a row with these `glyphs`, of a line that ends
/// at `line_end`. At the start and the end of the line it is the edge of the row, which is on
/// the right at the start if the line runs from right to left (`rtl`). Anywhere else, it is
/// where the next character begins, so before a letter that is read from right to left it is
/// on the letter's right. If that character is in the next row, it is behind the one before.
fn caret_x(glyphs: &[LayoutGlyph], rtl: bool, column: usize, line_end: usize) -> f32 {
    let (Some(first), Some(last)) = (glyphs.first(), glyphs.last()) else {
        return 0.0;
    };
    let next = |glyph: &LayoutGlyph| (glyph.start..glyph.end).contains(&column);
    // Between this character and the caret there can be blanks that were dropped at the wrap.
    let before = || {
        let ends = glyphs.iter().map(|glyph| glyph.end);
        let last = ends.filter(|end| *end <= column).max()?;
        glyphs.iter().position(|glyph| glyph.end == last)
    };
    // Do not search at the ends of the line. A line without wrapping can be very long.
    let found = if column == 0 || column == line_end {
        None
    } else {
        glyphs.iter().position(next).or_else(before)
    };
    let Some(found) = found else {
        // Behind a blank that was dropped at the start of the line, it is the edge too.
        let at_start = column != line_end;
        return match (at_start, rtl) {
            (true, true) => first.x + first.w - CARET_WIDTH,
            (true, false) => first.x,
            (false, true) => last.x,
            (false, false) => last.x + last.w,
        };
    };
    // A character can have more than one glyph, such as a letter and its accent.
    let glyph = &glyphs[found];
    let same = glyphs[found..]
        .iter()
        .take_while(|other| other.start == glyph.start);
    let (left, right) = same.fold((f32::MAX, f32::MIN), |(left, right), glyph| {
        (left.min(glyph.x), right.max(glyph.x + glyph.w))
    });
    // One glyph can also stand for several characters, such as the Arabic lam and alef, with
    // the caret between them.
    let passed = (column.min(glyph.end) - glyph.start) as f32 / (glyph.end - glyph.start) as f32;
    if glyph.level.is_rtl() {
        (right - (right - left) * passed - CARET_WIDTH).max(left)
    } else {
        left + (right - left) * passed
    }
}

// NOTEPAD-EXTRA(#41)
/// The pair of brackets beside the caret (#41). Like iced's `Cursor`, a position is a line
/// and a byte column in it. The shell gets it from the core's byte offsets
/// ([`crate::buffers`], #153).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BracketHighlight {
    /// The bracket next to the caret.
    pub here: Position,
    /// The bracket that belongs to it.
    pub partner: Position,
}

// NOTEPAD-EXTRA(#658)
/// The brackets without a partner, which get a box behind them and a line under them.
#[derive(Debug, Clone, Copy, Default)]
pub struct LoneBrackets<'a> {
    /// Their byte offsets in the text, in order.
    pub offsets: &'a [usize],
    /// The byte offset in the text where each line of the editor starts.
    pub line_starts: &'a [usize],
    // NOTEPAD-EXTRA(#667)
    /// Whether the `)` of a list number, as in `1) milk`, gets no mark.
    pub spare_list_numbers: bool,
}

impl<'a> LoneBrackets<'a> {
    /// Where `line` starts, and which of the offsets are in it.
    fn in_line(&self, line: usize) -> (usize, &'a [usize]) {
        let before = |line| match self.line_starts.get(line) {
            Some(start) => self.offsets.partition_point(|at| at < start),
            None => self.offsets.len(),
        };
        let start = self.line_starts.get(line).copied().unwrap_or_default();
        (start, &self.offsets[before(line)..before(line + 1)])
    }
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

// NOTEPAD-EXTRA(#41)
/// `color`, but partly transparent. For the band on the caret's line, the thin line beside
/// the line numbers and the boxes behind brackets (#41), which must not distract from the
/// text. Made from the theme's own colours, it fits light and dark themes. Text would be
/// too hard to read in it (#239).
fn faint(color: Color, alpha: f32) -> Color {
    Color { a: alpha, ..color }
}

// NOTEPAD-EXTRA(#41)
/// How strong the band behind the line of the caret is.
pub const CARET_BAND: f32 = 0.08;

// NOTEPAD-EXTRA(#666)
/// How strong the colour of the box behind a bracket is. A stronger one makes a bracket in a
/// faint colour harder to read, and a weaker one is hard to see (ADR-0289).
pub const BRACKET_BOX: f32 = 0.20;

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
// NOTEPAD-EXTRA(#34)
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
    // NOTEPAD-EXTRA(#34)
    // The type stays as iced has it (ADR-0068). Our clippy job would reject it.
    #[allow(clippy::type_complexity)]
    key_binding: Option<Box<dyn Fn(KeyPress) -> Option<Binding<Message>> + 'a>>,
    on_edit: Option<Box<dyn Fn(Action) -> Message + 'a>>,
    highlighter_settings: Highlighter::Settings,
    highlighter_format: fn(&Highlighter::Highlight, &Theme) -> highlighter::Format<Renderer::Font>,
    // NOTEPAD-EXTRA(#144)
    highlighter: Option<&'a RefCell<Highlighter>>,
    last_status: Option<Status>,
    // NOTEPAD-EXTRA(#41)
    /// Whether to draw the line-number gutter (#41).
    line_numbers: bool,
    /// Whether to highlight the caret's line (#41).
    active_line: bool,
    /// A bracket pair to highlight, if any (#41).
    bracket: Option<BracketHighlight>,
    // NOTEPAD-EXTRA(#658)
    lone_brackets: LoneBrackets<'a>,
    // NOTEPAD-EXTRA(#670)
    on_right_press: Option<Box<dyn Fn(Point) -> Message + 'a>>,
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
            // NOTEPAD-EXTRA(#144)
            highlighter: None,
            last_status: None,
            // NOTEPAD-EXTRA(#41)
            line_numbers: false,
            active_line: false,
            bracket: None,
            // NOTEPAD-EXTRA(#658)
            lone_brackets: LoneBrackets::default(),
            // NOTEPAD-EXTRA(#670)
            on_right_press: None,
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

    // NOTEPAD-EXTRA(#658)
    /// Sets the brackets that are marked as those without a partner, wherever the caret is.
    pub fn lone_brackets(mut self, brackets: LoneBrackets<'a>) -> Self {
        self.lone_brackets = brackets;
        self
    }

    // NOTEPAD-EXTRA(#670)
    /// Sets the message for a press of the right button anywhere in the widget, also on a line
    /// number (ADR-0302). It gets the place of the pointer, counted from the top left corner.
    pub fn on_right_press(mut self, on_right_press: impl Fn(Point) -> Message + 'a) -> Self {
        self.on_right_press = Some(Box::new(on_right_press));
        self
    }

    /// The width of the strip with the line numbers, or `0.0` when they are off (#41).
    fn gutter_width(&self, internal: &Internal<Renderer>, renderer: &Renderer) -> f32 {
        // NOTEPAD-EXTRA(#254)
        let digit = self.digit_width(internal, renderer);
        // NOTEPAD-EXTRA(#79)
        geometry::gutter_width(self.line_numbers, internal.editor.line_count(), digit)
    }

    // NOTEPAD-EXTRA(#254)
    /// How wide a digit of the line numbers is. It is needed with every event, so it is
    /// measured once for each font and size. Ten digits are measured, so that rounding up
    /// to a whole pixel does not add up over the digits of a number.
    fn digit_width(&self, internal: &Internal<Renderer>, renderer: &Renderer) -> f32 {
        let font = self.font.unwrap_or_else(|| renderer.default_font());
        let size = self.text_size.unwrap_or_else(|| renderer.default_size()).0;
        match internal.digit.get() {
            Some((of, at, width)) if of == font && at == size => width,
            _ => {
                let width =
                    measure::text_width::<Renderer::Paragraph>("0000000000", font, size) / 10.0;
                internal.digit.set(Some((font, size, width)));
                width
            }
        }
    }

    // NOTEPAD-EXTRA(#228)
    /// Where everything is in a widget at `bounds`. Of [`Internal::horizontal_offset`] it
    /// uses no more than the lines on screen need. Those are the only lines it looks at.
    fn geometry(
        &self,
        internal: &Internal<Renderer>,
        renderer: &Renderer,
        bounds: Rectangle,
    ) -> EditorGeometry
    where
        Renderer::Editor: ScrollOffset,
    {
        let editor = &internal.editor;
        let inner = bounds.shrink(self.padding);
        let gutter = Rectangle {
            width: self.gutter_width(internal, renderer),
            ..inner
        };
        let text_bounds = inset_left(inner, gutter.width);
        // NOTEPAD-EXTRA(#229)
        // `visible_width()` knows only the visible lines, and the scrollbar shows just that.
        let mut content_width = editor.visible_width(None);
        // A line that does not fit gets room for the caret behind its last character.
        if content_width > text_bounds.width {
            content_width += CARET_MARGIN;
        }
        // NOTEPAD-EXTRA(#228)
        let max_offset = (content_width - text_bounds.width).max(0.0);
        let offset = internal.horizontal_offset.clamp(0.0, max_offset);

        EditorGeometry {
            gutter,
            text_bounds,
            text_origin: text_bounds.position() - Vector::new(offset, 0.0),
            // NOTEPAD-EXTRA(#285)
            horizontal_bar: horizontal_bar(bounds, text_bounds, content_width, offset),
        }
    }

    // NOTEPAD-EXTRA(#229)
    /// If the caret has moved since the last frame, or [`Content::show_caret`] asks for it,
    /// scrolls sideways (#34), just far enough to show it. Of a new selection, such as a
    /// search result, it shows both ends if they fit, and otherwise the caret and as much of
    /// the rest as fits. cosmic-text does not follow the caret sideways, because `layout`
    /// gives it the full width of the text (ADR-0175).
    // NOTEPAD-EXTRA(#348)
    /// It also does this if the room for the text or the place of the caret in it has
    /// changed, and the caret was in view in the last frame.
    // NOTEPAD-EXTRA(#229)
    fn follow_caret(&self, renderer: &Renderer, bounds: Rectangle)
    where
        Renderer::Editor: ScrollOffset,
    {
        let internal = &mut *self.content.0.borrow_mut();
        // NOTEPAD-EXTRA(#284)
        let show_caret = std::mem::take(&mut internal.show_caret);
        // NOTEPAD-EXTRA(#348)
        // NOTEPAD-EXTRA(#228)
        let EditorGeometry {
            text_bounds,
            text_origin,
            horizontal_bar,
            ..
        } = self.geometry(internal, renderer, bounds);
        // NOTEPAD-EXTRA(#229)
        let editor = &internal.editor;
        let cursor = editor.cursor();
        // An end of a selection is at the right edge of the character before it.
        let place_of = |end: Position| match end.column.checked_sub(1) {
            Some(before) => {
                let glyph = editor.glyph_bounds(end.line, before);
                glyph.map(|(x, y, width)| Point::new(x + width, y))
            }
            None => Some(Point::ORIGIN),
        };
        // NOTEPAD-EXTRA(#381)
        let caret = editor.caret().or_else(|| place_of(cursor.position));
        // Out of sight, the caret keeps its last x. Otherwise the text would move sideways
        // when you scroll down and back up.
        // NOTEPAD-EXTRA(#348)
        let seen = internal.seen;
        let x = caret.map(|caret| caret.x).or(seen.x);
        let scrolled = std::mem::take(&mut internal.scrolled);
        let mut offset = text_bounds.x - text_origin.x;
        let now = |offset: f32| Seen {
            x,
            width: Some(text_bounds.width),
            in_view: x.is_some_and(|x| (offset..=offset + text_bounds.width).contains(&x)),
        };
        internal.seen = now(offset);
        // NOTEPAD-EXTRA(#229)
        let Some(last) = internal.last_caret.replace(cursor) else {
            return;
        };
        // NOTEPAD-EXTRA(#284)
        let has_moved = last != cursor;
        // NOTEPAD-EXTRA(#348)
        let has_shifted = !scrolled
            && seen.in_view
            && (seen.x != x || seen.width.is_some_and(|width| width != text_bounds.width));
        if !has_moved && !show_caret && !has_shifted {
            return;
        }
        // NOTEPAD-EXTRA(#229)
        let Some(caret) = caret else {
            return;
        };

        // NOTEPAD-EXTRA(#229)
        // With wrapping on, a row that fits is shown from its start. Only the caret in a word
        // wider than the window needs scrolling.
        if self.wrapping != Wrapping::None
            && editor.visible_width(Some(caret.y)) <= text_bounds.width
        {
            internal.horizontal_offset = 0.0;
            // NOTEPAD-EXTRA(#348)
            internal.seen = now(0.0);
            return;
        }

        // Scrolls from `offset` just far enough to show `x`.
        let show = |offset: f32, x: f32| {
            offset
                .max(x + CARET_WIDTH + CARET_MARGIN - text_bounds.width)
                .min(x - CARET_MARGIN)
        };
        // The other end counts only when it is new, or when nothing has moved. If it did while
        // a selection shrinks, the view would jump back to it as soon as both ends fit. The
        // caret comes last, so that it is in view if they do not.
        // NOTEPAD-EXTRA(#284)
        if (cursor.selection != last.selection || !has_moved)
            // NOTEPAD-EXTRA(#229)
            && let Some(other) = cursor.selection.and_then(place_of)
        {
            offset = show(offset, other.x);
        }
        let max_offset = horizontal_bar.map_or(0.0, |bar| bar.max_offset);
        internal.horizontal_offset = show(offset, caret.x).clamp(0.0, max_offset);
        // NOTEPAD-EXTRA(#348)
        internal.seen = now(internal.horizontal_offset);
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
        // NOTEPAD-EXTRA(#34)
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
            // NOTEPAD-EXTRA(#144)
            highlighter: None,
            last_status: self.last_status,
            // NOTEPAD-EXTRA(#41)
            line_numbers: self.line_numbers,
            active_line: self.active_line,
            bracket: self.bracket,
            // NOTEPAD-EXTRA(#658)
            lone_brackets: self.lone_brackets,
            // NOTEPAD-EXTRA(#670)
            on_right_press: self.on_right_press,
        }
    }

    // NOTEPAD-EXTRA(#144)
    /// Highlights with `highlighter`, and not with one that the widget makes for itself. It
    /// belongs to the [`Content`], and each `Content` needs its own (ADR-0301).
    ///
    /// Call this after [`TextEditor::highlight_with`]. The highlighter's `update` runs in each
    /// layout, so it has to do nothing if it has these settings already. Its formats must not
    /// depend on iced's theme.
    pub fn highlighter(mut self, highlighter: &'a RefCell<Highlighter>) -> Self {
        self.highlighter = Some(highlighter);
        self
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
        // NOTEPAD-EXTRA(#228)
        text_origin: Point,
        // NOTEPAD-EXTRA(#381)
    ) -> InputMethod<&'b str>
    where
        Renderer::Editor: ScrollOffset,
    {
        let Some(Focus {
            is_window_focused: true,
            ..
        }) = &state.focus
        else {
            return InputMethod::Disabled;
        };

        // NOTEPAD-EXTRA(#228)
        let internal = self.content.0.borrow_mut();

        // NOTEPAD-EXTRA(#228)
        let translation = text_origin - Point::ORIGIN;

        // NOTEPAD-EXTRA(#381)
        // NOTEPAD-EXTRA(#325)
        let selected = || {
            let ends = internal.selection_bounds()?;
            let first = internal.editor.selected_rows(ends).next()?;
            Some(first.position())
        };
        // NOTEPAD-EXTRA(#325)
        let cursor = internal.editor.caret().or_else(selected);
        let cursor = cursor.unwrap_or(Point::ORIGIN);

        let line_height = self
            .line_height
            .to_absolute(self.text_size.unwrap_or_else(|| renderer.default_size()));

        let position = cursor + translation;

        InputMethod::Enabled {
            cursor: Rectangle::new(position, Size::new(1.0, f32::from(line_height))),
            purpose: input_method::Purpose::Normal,
            preedit: state.preedit.as_ref().map(input_method::Preedit::as_ref),
        }
    }
}

/// The content of a [`TextEditor`].
// NOTEPAD-EXTRA(#34)
pub struct Content<R = iced::Renderer>(RefCell<Internal<R>>)
where
    R: text::Renderer;

// NOTEPAD-EXTRA(#348)
/// How a frame showed the caret, or the end of the selection that moves.
#[derive(Clone, Copy)]
struct Seen {
    /// Where it was in the text. While it is out of sight above or below, where it was last.
    x: Option<f32>,
    /// The width of the text area, or `None` before the first frame.
    width: Option<f32>,
    /// Whether it was between the left and the right edge of the text area.
    in_view: bool,
}

// NOTEPAD-EXTRA(#34)
struct Internal<R>
where
    R: text::Renderer,
{
    editor: R::Editor,
    // NOTEPAD-EXTRA(#284)
    /// Set by [`Content::show_caret`] until the next frame.
    show_caret: bool,
    // NOTEPAD-EXTRA(#254)
    /// The width of a digit of the line numbers, with the font and size it was measured in.
    digit: Cell<Option<(R::Font, f32, f32)>>,
    // NOTEPAD-EXTRA(#220)
    /// Whether the editor selects whole lines, as after [`Action::SelectLine`]. It goes on
    /// like that until nothing is selected any more, also with Shift and an arrow key. The
    /// editor knows it too, but does not say.
    selects_lines: bool,
    // NOTEPAD-EXTRA(#144)
    /// The topmost line that was edited since the last layout.
    edited_from: Option<usize>,
    // NOTEPAD-EXTRA(#290)
    // How the text is scrolled sideways is not in `State`, because all tabs share that one
    // (ADR-0301).
    /// How far the text was last scrolled sideways, in pixels. It can be more than
    /// the lines now on screen need, so only [`TextEditor::geometry`] knows where the
    /// text is drawn (#228). Why not cosmic-text's own `scroll.horizontal`: ADR-0175.
    horizontal_offset: f32,
    // NOTEPAD-EXTRA(#229)
    /// The caret in the last frame. If it has moved since, the view follows it sideways.
    /// Otherwise it stays, so that you can drag the scrollbar away from the caret (#34).
    /// `None` after a click or a drag: the text under the pointer must not move. It does not
    /// begin as `None`, but as the start of the text, so that the first frame shows a caret
    /// that is elsewhere.
    last_caret: Option<Cursor>,
    // NOTEPAD-EXTRA(#348)
    /// What [`TextEditor::follow_caret`] saw in the last frame.
    seen: Seen,
    // NOTEPAD-EXTRA(#381)
    /// Whether the text was scrolled up or down after the last frame. When that brings a wider
    /// line into view, a line that runs from right to left moves to the right, and the caret
    /// with it. The view does not follow the caret for that.
    scrolled: bool,
    // NOTEPAD-EXTRA(#532)
    /// The lines that the scrollbar on the right has asked for and the editor has not
    /// scrolled yet.
    asked: i32,
    // NOTEPAD-EXTRA(#704)
    /// What [`Content::line_starts`] gives, from the first call until the next edit.
    line_starts: Option<Arc<[usize]>>,
}

// NOTEPAD-EXTRA(#220)
impl<R> Internal<R>
where
    R: text::Renderer,
{
    /// The same as [`Content::selection_bounds`], for code that has borrowed the content already.
    fn selection_bounds(&self) -> Option<(Position, Position)> {
        let cursor = self.editor.cursor();
        let (caret, other) = (cursor.position, cursor.selection?);
        let (mut start, mut end) = if (caret.line, caret.column) < (other.line, other.column) {
            (caret, other)
        } else {
            (other, caret)
        };
        if self.selects_lines {
            start.column = 0;
            end.column = self.editor.line(end.line)?.text.len();
        }
        (start != end).then_some((start, end))
    }

    // NOTEPAD-EXTRA(#144)
    /// The line where the selection starts, or else the one of the caret.
    fn first_line(&self) -> usize {
        let cursor = self.editor.cursor();
        let caret = cursor.position.line;
        cursor.selection.map_or(caret, |end| caret.min(end.line))
    }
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
            // NOTEPAD-EXTRA(#284)
            show_caret: false,
            // NOTEPAD-EXTRA(#220)
            // NOTEPAD-EXTRA(#254)
            digit: Cell::new(None),
            // NOTEPAD-EXTRA(#220)
            selects_lines: false,
            // NOTEPAD-EXTRA(#144)
            edited_from: None,
            // NOTEPAD-EXTRA(#290)
            horizontal_offset: 0.0,
            last_caret: Some(Cursor {
                position: Position { line: 0, column: 0 },
                selection: None,
            }),
            // NOTEPAD-EXTRA(#348)
            seen: Seen {
                x: Some(0.0),
                width: None,
                in_view: true,
            },
            // NOTEPAD-EXTRA(#290)
            scrolled: false,
            // NOTEPAD-EXTRA(#532)
            asked: 0,
            // NOTEPAD-EXTRA(#704)
            line_starts: None,
        }))
    }

    /// Performs an [`Action`] on the [`Content`].
    pub fn perform(&mut self, action: Action) {
        let internal = self.0.get_mut();

        // NOTEPAD-EXTRA(#322)
        if matches!(action, Action::SelectWord | Action::SelectLine) {
            let Position { line, column } = internal.editor.cursor().position;
            let text = internal
                .editor
                .line(line)
                .map_or("".into(), |line| line.text);
            // In an empty line there is nothing to select. The editor would keep an empty
            // selection, and Copy would then empty the clipboard.
            if text.is_empty() {
                return;
            }
            // NOTEPAD-EXTRA(#307)
            // At the edge of a word, the editor would also select the word next to it, and
            // Shift with an arrow key would go on by whole words.
            if matches!(action, Action::SelectWord) {
                let (start, end) = word_at(&text, column);
                let place = |column| Position { line, column };
                self.move_to(Cursor {
                    position: place(end),
                    selection: Some(place(start)),
                });
                return;
            }
        }
        // NOTEPAD-EXTRA(#220)
        match action {
            Action::SelectLine => internal.selects_lines = true,
            Action::SelectAll => internal.selects_lines = false,
            // NOTEPAD-EXTRA(#704)
            Action::Edit(_) => internal.line_starts = None,
            // NOTEPAD-EXTRA(#532)
            Action::Scroll { .. } => internal.asked = 0,
            _ => {}
        }

        // NOTEPAD-EXTRA(#144)
        let edited = action.is_edit().then(|| internal.first_line());

        internal.editor.perform(action);

        // NOTEPAD-EXTRA(#144)
        // The editor tells the highlighter only about the last edit before a layout, and there
        // can be several.
        if let Some(line) = edited {
            let line = line.min(internal.first_line());
            let above = internal.edited_from.unwrap_or(line);
            internal.edited_from = Some(line.min(above));
        }

        // NOTEPAD-EXTRA(#220)
        // Without this, the next selection would still count as whole lines.
        if internal.editor.cursor().selection.is_none() {
            internal.selects_lines = false;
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
        internal.selects_lines = false;
    }

    // NOTEPAD-EXTRA(#284)
    /// Makes the next frame show the caret, or what is selected, also if the caret stays where
    /// it is. When the caret moves, the view follows it anyway.
    pub fn show_caret(&self) {
        self.0.borrow_mut().show_caret = true;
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
        // NOTEPAD-EXTRA(#161)
        self.text_of(0..self.line_count())
    }

    // NOTEPAD-EXTRA(#161)
    /// The text of `lines`, with the line breaks between them, but not the one behind them.
    pub fn text_of(&self, lines: ops::Range<usize>) -> String {
        // NOTEPAD-EXTRA(#126)
        // One borrow and one allocation, however many lines there are. `self.line()` would
        // copy each line, while `editor.line()` only borrows it.
        let internal = self.0.borrow();
        let all = || pieces(&internal.editor, lines.clone());
        let mut contents = String::with_capacity(all().map(|piece| piece.len()).sum());
        contents.extend(all());

        contents
    }

    // NOTEPAD-EXTRA(#161)
    /// Whether [`Content::text`] would give `text`. This goes through both once and copies
    /// neither.
    pub fn holds(&self, text: &str) -> bool {
        let internal = self.0.borrow();
        let mut rest = text;
        let lines = 0..internal.editor.line_count();
        let fits = pieces(&internal.editor, lines).all(|piece| match rest.strip_prefix(&*piece) {
            Some(behind) => {
                rest = behind;
                true
            }
            None => false,
        });
        fits && rest.is_empty()
    }

    // NOTEPAD-EXTRA(#153)
    /// The byte offset of `position` in [`Content::text`]. A column past the end of its
    /// line gives the end of that line, and a line past the last one gives the end of
    /// the text.
    ///
    /// It is right in every text, even in one holding a `\r`, where the core's line index
    /// is not (ADR-0027). What it costs: [`Content::line_starts`].
    pub fn offset_of(&self, position: Position) -> usize {
        let starts = self.line_starts();
        let line = position.line.min(starts.len() - 1);
        let length = self.length_of(line);
        let column = if line == position.line {
            position.column.min(length)
        } else {
            length
        };
        starts[line] + column
    }

    // NOTEPAD-EXTRA(#704)
    /// The byte offset in [`Content::text`] where each line starts. Like
    /// [`Content::offset_of`], it is right in every text. The first call after an edit walks
    /// all the lines, and the others cost nothing.
    pub fn line_starts(&self) -> Arc<[usize]> {
        let mut internal = self.0.borrow_mut();
        let Internal {
            editor,
            line_starts,
            ..
        } = &mut *internal;
        let list = || {
            let mut next = 0;
            let lines = (0..editor.line_count()).map_while(|i| editor.line(i));
            lines
                .map(|line| {
                    let start = next;
                    next += line.text.len() + separator(line.ending).len();
                    start
                })
                .collect()
        };
        Arc::clone(line_starts.get_or_insert_with(list))
    }

    // NOTEPAD-EXTRA(#704)
    /// How many bytes the text of `line` has.
    fn length_of(&self, line: usize) -> usize {
        let internal = self.0.borrow();
        internal.editor.line(line).map_or(0, |line| line.text.len())
    }

    // NOTEPAD-EXTRA(#153)
    /// The cursor position for byte `offset` of [`Content::text`], as `(position, into)`.
    /// `into` is 0 if a cursor can stand there. It cannot stand inside a two-byte line
    /// ending (`\r\n` or `\n\r`). Then `position` is the end of that line, and `into` says
    /// how many bytes `offset` lies past it. An offset past the end of the text gives the
    /// end. What it costs: [`Content::line_starts`].
    pub fn position_of(&self, offset: usize) -> (Position, usize) {
        let starts = self.line_starts();
        // The first line starts at 0, so at least one is not after `offset`.
        let line = starts.partition_point(|&start| start <= offset) - 1;
        let column = offset - starts[line];
        let end = self.length_of(line);
        let into = if line + 1 < starts.len() {
            column.saturating_sub(end)
        } else {
            0
        };
        let column = column.min(end);
        (Position { line, column }, into)
    }

    /// Returns the selected text of the [`Content`].
    pub fn selection(&self) -> Option<String> {
        self.0.borrow().editor.copy()
    }

    // NOTEPAD-EXTRA(#220)
    /// Where the selected text starts and ends, or `None` if nothing is selected.
    ///
    /// [`Content::cursor`] does not tell. After a triple-click it gives the clicked place
    /// as both ends, although a whole line is selected. This does not read the selected
    /// text.
    pub fn selection_bounds(&self) -> Option<(Position, Position)> {
        self.0.borrow().selection_bounds()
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

// NOTEPAD-EXTRA(#161)
/// What [`Content::text_of`] is made of: each line, and what stands between it and the next.
fn pieces(
    editor: &impl text::Editor,
    lines: ops::Range<usize>,
) -> impl Iterator<Item = Cow<'_, str>> {
    let end = lines.end;
    let lines = lines.map_while(move |i| Some((i + 1 == end, editor.line(i)?)));
    lines.flat_map(|(is_last, line)| {
        let behind = if is_last { "" } else { separator(line.ending) };
        [line.text, Cow::Borrowed(behind)]
    })
}

// NOTEPAD-EXTRA(#153)
// `text()` and `line_starts` must both use this. Otherwise the offsets do not fit the text
// that the core holds.
/// What [`Content::text`] writes after each line but the last: the line's own ending, or
/// `\n` if it has none. The rule is upstream's.
fn separator(ending: LineEnding) -> &'static str {
    if ending == LineEnding::None {
        LineEnding::default().as_str()
    } else {
        ending.as_str()
    }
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
    // NOTEPAD-EXTRA(#34)
    /// The scrollbar thumb that is being dragged, if any.
    thumb_drag: Option<ThumbDrag>,
    // NOTEPAD-EXTRA(#249)
    /// The modifier keys that are held down. The events of the mouse do not say.
    modifiers: keyboard::Modifiers,
    // NOTEPAD-EXTRA(#249)
    /// The drag of a selection while the pointer is past an edge of the text.
    past_edge: Option<PastEdge>,
    // NOTEPAD-EXTRA(#34)
    last_theme: RefCell<Option<String>>,
    highlighter: RefCell<Highlighter>,
    highlighter_settings: Highlighter::Settings,
    highlighter_format_address: usize,
}

// NOTEPAD-EXTRA(#249)
/// Where the pointer is past an edge of the text, and what scrolling on does next.
#[derive(Debug, Clone, Copy)]
struct PastEdge {
    at: Point,
    /// When to scroll on. `None` right after a scroll: then the selection is extended, as
    /// soon as the lines that came into view are laid out.
    scroll_at: Option<Instant>,
}

// NOTEPAD-EXTRA(#249)
/// How long a drag past an edge waits before it scrolls on.
const SCROLL_ON: Duration = Duration::from_millis(50);

// NOTEPAD-EXTRA(#249)
/// The place in `area` that is closest to `at`.
fn closest_in(area: Rectangle, at: Point) -> Point {
    // The right and the bottom edge are not part of it.
    let last = |start: f32, length: f32| start + (length - 0.5).max(0.0);
    Point::new(
        at.x.clamp(area.x, last(area.x, area.width)),
        at.y.clamp(area.y, last(area.y, area.height)),
    )
}

// NOTEPAD-EXTRA(#34)
/// The scrollbar thumb that the pointer holds. `grab` is how far from the start of the
/// thumb it took hold, so that the thumb does not jump.
#[derive(Debug, Clone, Copy)]
enum ThumbDrag {
    Horizontal { grab: f32 },
    Vertical { grab: f32 },
}

/// Where the parts of the widget are in the window. Drawing, clicks and the popup of an
/// input method all go by it, or a click would land on another character than the one
/// under the pointer. The vertical scrollbar is not in here, because finding out how far
/// it goes can take long ([`ScrollOffset::vertical_extent`]).
// NOTEPAD-EXTRA(#228)
struct EditorGeometry {
    /// The strip with the line numbers (#41). Its width is 0 when they are off.
    gutter: Rectangle,
    /// The part in which the text is visible.
    text_bounds: Rectangle,
    /// The point from which the editor counts its positions. It lies to the left of
    /// `text_bounds` when the text is scrolled sideways.
    text_origin: Point,
    /// `None` if all lines on screen fit into `text_bounds`.
    horizontal_bar: Option<BarGeometry>,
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

/// The scrollbar along the bottom edge of `bounds`, for text that is scrolled sideways by
/// `offset`. `None` if the text fits.
fn horizontal_bar(
    bounds: Rectangle,
    text_bounds: Rectangle,
    content_width: f32,
    offset: f32,
) -> Option<BarGeometry> {
    if content_width <= text_bounds.width + 1.0 {
        return None;
    }
    let thickness = 6.0;
    let track = Rectangle {
        x: text_bounds.x,
        // NOTEPAD-EXTRA(#285)
        // In the padding, just inside the border, like the one on the right. Further up, it
        // would lie over the last row.
        y: bounds.y + bounds.height - thickness - 1.0,
        // NOTEPAD-EXTRA(#34)
        width: text_bounds.width,
        height: thickness,
    };
    // NOTEPAD-EXTRA(#79)
    let thumb = geometry::scroll_thumb(text_bounds.width, content_width, offset, track.width);
    // NOTEPAD-EXTRA(#34)
    Some(BarGeometry {
        track,
        thumb: Rectangle {
            x: track.x + thumb.offset_along_track,
            y: track.y,
            width: thumb.length,
            height: thickness,
        },
        max_offset: thumb.max_scroll,
    })
}

// NOTEPAD-EXTRA(#670)
/// The width of the vertical scrollbar.
const VERTICAL_BAR_WIDTH: f32 = 6.0;

/// The left edge of the vertical scrollbar in a widget at `bounds`.
fn vertical_bar_left(bounds: Rectangle) -> f32 {
    bounds.x + bounds.width - VERTICAL_BAR_WIDTH - 1.0
}

// NOTEPAD-EXTRA(#34)
/// The scrollbar along the right edge of `bounds`, in the padding just inside the
/// border. `None` if the text fits.
fn vertical_bar(
    bounds: Rectangle,
    text_bounds: Rectangle,
    extent: VerticalExtent,
) -> Option<BarGeometry> {
    // NOTEPAD-EXTRA(#126)
    let VerticalExtent {
        content_height,
        scroll_top,
    } = extent;
    // NOTEPAD-EXTRA(#34)
    if content_height <= text_bounds.height + 1.0 {
        return None;
    }
    let track = Rectangle {
        x: vertical_bar_left(bounds),
        y: text_bounds.y,
        width: VERTICAL_BAR_WIDTH,
        height: text_bounds.height,
    };
    // NOTEPAD-EXTRA(#79)
    let thumb =
        geometry::scroll_thumb(text_bounds.height, content_height, scroll_top, track.height);
    // NOTEPAD-EXTRA(#34)
    Some(BarGeometry {
        track,
        thumb: Rectangle {
            x: track.x,
            y: track.y + thumb.offset_along_track,
            width: VERTICAL_BAR_WIDTH,
            height: thumb.length,
        },
        max_offset: thumb.max_scroll,
    })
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

// NOTEPAD-EXTRA(#34)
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
    // NOTEPAD-EXTRA(#138)
    Highlighter: ViewHighlighter,
    Theme: Catalog,
    Renderer: text::Renderer,
    // NOTEPAD-EXTRA(#34)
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
            // NOTEPAD-EXTRA(#34)
            thumb_drag: None,
            // NOTEPAD-EXTRA(#249)
            modifiers: keyboard::Modifiers::default(),
            past_edge: None,
            // NOTEPAD-EXTRA(#34)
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
        // NOTEPAD-EXTRA(#34)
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

        // NOTEPAD-EXTRA(#144)
        if let Some(highlighter) = self.highlighter {
            highlighter.borrow_mut().update(&self.highlighter_settings);
        }
        let highlighter = self.highlighter.unwrap_or(&state.highlighter);
        if let Some(line) = internal.edited_from.take() {
            highlighter.borrow_mut().change_line(line);
        }

        let limits = limits
            .width(self.width)
            .height(self.height)
            .min_height(self.min_height)
            .max_height(self.max_height);

        // NOTEPAD-EXTRA(#34)
        let font = self.font.unwrap_or_else(|| renderer.default_font());
        let text_size = self.text_size.unwrap_or_else(|| renderer.default_size());
        // NOTEPAD-EXTRA(#41)
        // The line numbers take their space from the text. The editor must wrap at
        // the width that is left, or the end of each line would be out of sight.
        let gutter = self.gutter_width(&internal, renderer);
        let viewport = {
            let v = limits.shrink(self.padding).max();
            // NOTEPAD-EXTRA(#162)
            // At least 1 px wide. iced keeps a size of 0 x 0 to itself, and `highlight` panics
            // in a text that has no size, because nothing is laid out there (ADR-0296).
            Size::new((v.width - gutter).max(1.0), v.height)
        };

        // NOTEPAD-EXTRA(#34)
        // Without wrapping, the editor must get the width of the text, not of the window.
        // iced repaints only the area it was given here. With a smaller one, what
        // comes into view when scrolling sideways stays smeared (ADR-0175).
        //
        // NOTEPAD-EXTRA(#126)
        // Without wrapping, do not make the width smaller again. Whenever the size
        // changes, cosmic-text forgets the layout of all lines, and those on screen are laid
        // out again. With the same size, `update` does nothing. The exception is right-to-left
        // text, in the last branch below: cosmic-text puts it at the right edge, so with too
        // much width it would lie out of sight, with no scrollbar to reach it (ADR-0071).
        let bounds_width = if self.wrapping == Wrapping::None {
            viewport.width.max(internal.editor.bounds().width)
        } else {
            viewport.width
        };

        // NOTEPAD-EXTRA(#724)
        // Where the text ends, if the area is getting lower and the end is in view.
        let old_height = internal.editor.bounds().height;
        let end = (viewport.height < old_height)
            .then(|| internal.editor.end_in_view(old_height))
            .flatten();
        // A caret that is in view must stay there.
        let keep_caret = end.is_some() && internal.editor.rows_to_caret() == 0;

        // NOTEPAD-EXTRA(#34)
        internal.editor.update(
            // NOTEPAD-EXTRA(#126)
            Size::new(bounds_width, viewport.height),
            // NOTEPAD-EXTRA(#34)
            font,
            text_size,
            self.line_height,
            self.wrapping,
            // NOTEPAD-EXTRA(#144)
            highlighter.borrow_mut().deref_mut(),
        );

        // NOTEPAD-EXTRA(#724)
        // Then keep it in view, by whole rows. The editor stops at the end of the text.
        if let Some(end) = end
            && end > viewport.height
        {
            let lines = ((end - viewport.height) / internal.editor.line_height()).ceil() as i32;
            internal.editor.perform(Action::Scroll { lines });
            internal.editor.update(
                Size::new(bounds_width, viewport.height),
                font,
                text_size,
                self.line_height,
                self.wrapping,
                highlighter.borrow_mut().deref_mut(),
            );
        }

        // NOTEPAD-EXTRA(#284)
        // cosmic-text scrolls up or down to the caret only after it has moved. How many rows a
        // line has is known only once it is laid out, and until then it is estimated (ADR-0297).
        // The first time brings the caret's line on screen, and the second time its row.
        // NOTEPAD-EXTRA(#724)
        // The same takes back what would push out a caret that was in view.
        if internal.show_caret || keep_caret {
            for _ in 0..2 {
                let lines = internal.editor.rows_to_caret();
                if lines == 0 {
                    break;
                }
                // Only a way longer than the view skips the lines that are not laid out. Upwards,
                // it ends at the caret's line, so start one view further down to make it long
                // enough. Downwards, it would end as many paragraphs above that line as the view
                // has rows, so go one view past the line and then back up. Then nothing is laid
                // out that is not on screen in the end.
                let view = (viewport.height / internal.editor.line_height()) as i32;
                let there_and_back = if lines < 0 {
                    [view, lines - view]
                } else {
                    [lines + view, -view]
                };
                for lines in there_and_back {
                    internal.editor.perform(Action::Scroll { lines });
                }
                internal.editor.update(
                    Size::new(bounds_width, viewport.height),
                    font,
                    text_size,
                    self.line_height,
                    self.wrapping,
                    highlighter.borrow_mut().deref_mut(),
                );
            }
        }

        // NOTEPAD-EXTRA(#34)
        if self.wrapping == Wrapping::None {
            // NOTEPAD-EXTRA(#420)
            let content_width = internal.editor.visible_width(None);
            // NOTEPAD-EXTRA(#126)
            let visible_extent = viewport.width.max(content_width);
            if content_width > bounds_width {
                // NOTEPAD-EXTRA(#34)
                // A line wider than all before it has come into view.
                internal.editor.update(
                    Size::new(content_width, viewport.height),
                    font,
                    text_size,
                    self.line_height,
                    self.wrapping,
                    highlighter.borrow_mut().deref_mut(),
                );
                // NOTEPAD-EXTRA(#126)
            } else if bounds_width > visible_extent && internal.editor.visible_runs_include_rtl() {
                // Right-to-left text is on screen, and the width is larger than what is
                // visible (see above).
                internal.editor.update(
                    Size::new(visible_extent, viewport.height),
                    font,
                    text_size,
                    self.line_height,
                    self.wrapping,
                    highlighter.borrow_mut().deref_mut(),
                );
            }
        }

        // NOTEPAD-EXTRA(#721)
        // Do this here and not in `draw`, because `read_on` comes before it and has to know.
        let mut highlighter = highlighter.borrow_mut();
        if internal.editor.lacks_colours(highlighter.current_line()) {
            highlighter.colour_again();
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
            // NOTEPAD-EXTRA(#249)
            Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) => {
                state.modifiers = *modifiers;
            }
            Event::Window(window::Event::Unfocused) => {
                // NOTEPAD-EXTRA(#249)
                state.past_edge = None;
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
                // NOTEPAD-EXTRA(#229)
                self.follow_caret(renderer, layout.bounds());

                // NOTEPAD-EXTRA(#138)
                let start = Instant::now();
                let editor = &self.content.0.borrow().editor;
                let line = |i| editor.line(i).map(|line| line.text).unwrap_or_default();
                let highlighter = self.highlighter.unwrap_or(&state.highlighter);
                let reading =
                    highlighter
                        .borrow_mut()
                        .read_on(editor.coloured_lines(), line, || start.elapsed() >= READ_ON);
                match reading {
                    Reading::More => shell.request_redraw(),
                    // Any message makes the app draw the whole window again, which it has to
                    // when colours change (ADR-0072). This one does nothing else.
                    Reading::Arrived => shell.publish(on_edit(Action::Scroll { lines: 0 })),
                    Reading::Done => {}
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
            // NOTEPAD-EXTRA(#670)
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) => {
                if let Some(on_right_press) = &self.on_right_press
                    && let Some(position) = cursor.position_in(layout.bounds())
                {
                    shell.publish(on_right_press(position));
                    shell.capture_event();
                }
            }
            _ => {}
        }

        // NOTEPAD-EXTRA(#228)
        // Do not move this up: following the caret above changes `horizontal_offset`.
        let bounds = layout.bounds();
        let EditorGeometry {
            text_bounds,
            text_origin,
            horizontal_bar,
            ..
        } = self.geometry(&self.content.0.borrow(), renderer, bounds);

        // NOTEPAD-EXTRA(#34)
        // --- Dragging a scrollbar ---
        // This must come before the editor gets the event, or a click on a thumb would
        // move the caret. The two thumbs work differently: the editor scrolls up and
        // down itself, by whole lines (`Action::Scroll`), and we scroll sideways, by
        // changing `horizontal_offset`.
        //
        // NOTEPAD-EXTRA(#126)
        // With wrapping on, `vertical_extent()` walks every line. So call it only for
        // events that need it: a press over the widget, and a movement while a thumb is
        // held. Letting go of a thumb does not need it.
        {
            // NOTEPAD-EXTRA(#34)
            if let Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) = event
                && state.thumb_drag.is_some()
            {
                state.thumb_drag = None;
                shell.request_redraw();
                return;
            }
            // NOTEPAD-EXTRA(#126)
            let may_touch_thumb = match event {
                Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                    cursor.is_over(bounds)
                }
                Event::Mouse(mouse::Event::CursorMoved { .. }) => state.thumb_drag.is_some(),
                _ => false,
            };
            if may_touch_thumb {
                let (extent, line_height) = {
                    let internal = self.content.0.borrow();
                    (
                        internal.editor.vertical_extent(),
                        internal.editor.line_height(),
                    )
                };
                let vertical_bar = vertical_bar(bounds, text_bounds, extent);

                // NOTEPAD-EXTRA(#34)
                match event {
                    Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                        if let Some(position) = cursor.position() {
                            if let Some(bar) = vertical_bar
                                && bar.thumb.contains(position)
                            {
                                state.thumb_drag = Some(ThumbDrag::Vertical {
                                    grab: position.y - bar.thumb.y,
                                });
                                shell.request_redraw();
                                return;
                            }
                            if let Some(bar) = horizontal_bar
                                && bar.thumb.contains(position)
                            {
                                state.thumb_drag = Some(ThumbDrag::Horizontal {
                                    grab: position.x - bar.thumb.x,
                                });
                                shell.request_redraw();
                                return;
                            }
                        }
                    }
                    Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                        match (cursor.position(), state.thumb_drag) {
                            (Some(position), Some(ThumbDrag::Horizontal { grab })) => {
                                let Some(bar) = horizontal_bar else {
                                    return;
                                };
                                let along = position.x - grab - bar.track.x;
                                let travel = bar.track.width - bar.thumb.width;
                                self.content.0.borrow_mut().horizontal_offset =
                                    // NOTEPAD-EXTRA(#79)
                                    geometry::scroll_offset(along, travel, bar.max_offset);
                                // NOTEPAD-EXTRA(#34)
                                shell.request_redraw();
                                return;
                            }
                            (Some(position), Some(ThumbDrag::Vertical { grab })) => {
                                let Some(bar) = vertical_bar else {
                                    return;
                                };
                                let along = position.y - grab - bar.track.y;
                                let travel = bar.track.height - bar.thumb.height;
                                let desired =
                                    // NOTEPAD-EXTRA(#79)
                                    geometry::scroll_offset(along, travel, bar.max_offset);
                                // NOTEPAD-EXTRA(#34)
                                // The editor scrolls by whole lines, so turn the wanted
                                // position into a number of lines from here.
                                // NOTEPAD-EXTRA(#532)
                                // "Here" is where the movements before this one will have led.
                                let asked = self.content.0.borrow().asked;
                                let from = extent.scroll_top + asked as f32 * line_height;
                                let lines = (desired - from) / line_height;
                                // NOTEPAD-EXTRA(#715)
                                // Round up with the handle at the bottom, or the last row can
                                // stay cut in half. The editor stops at the end of the text.
                                let delta_lines = if desired >= bar.max_offset {
                                    lines.ceil() as i32
                                } else {
                                    lines.round() as i32
                                };
                                // NOTEPAD-EXTRA(#34)
                                if delta_lines != 0 {
                                    // NOTEPAD-EXTRA(#532)
                                    self.content.0.borrow_mut().asked += delta_lines;
                                    // NOTEPAD-EXTRA(#381)
                                    self.content.0.borrow_mut().scrolled = true;
                                    // NOTEPAD-EXTRA(#34)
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

        // NOTEPAD-EXTRA(#249)
        // --- Scrolling on while a drag is past an edge of the text ---
        // Every other time it scrolls, by more the further the pointer is away, and the
        // other times it extends the selection to the edge.
        if let Event::Window(window::Event::RedrawRequested(now)) = event
            && let Some(past) = state.past_edge
        {
            let inside = closest_in(text_bounds, past.at);
            match past.scroll_at {
                Some(when) if *now >= when => {
                    let line_height = self.content.0.borrow().editor.line_height();
                    let steps = |away: f32, most: f32| {
                        if away == 0.0 {
                            0.0
                        } else {
                            away.signum() * (1.0 + away.abs() / line_height).min(most)
                        }
                    };
                    let (x, y) = (past.at.x - inside.x, past.at.y - inside.y);
                    if let Some(bar) = horizontal_bar {
                        let offset = text_bounds.x - text_origin.x;
                        let offset = offset + steps(x, 10.0) * line_height;
                        self.content.0.borrow_mut().horizontal_offset =
                            offset.clamp(0.0, bar.max_offset);
                    }
                    let lines = steps(y, 20.0) as i32;
                    if lines != 0 {
                        self.content.0.borrow_mut().scrolled = true;
                        shell.publish(on_edit(Action::Scroll { lines }));
                    }
                    state.past_edge = Some(PastEdge {
                        scroll_at: None,
                        ..past
                    });
                    shell.request_redraw();
                }
                Some(when) => shell.request_redraw_at(when),
                None => {
                    let scroll_at = *now + SCROLL_ON;
                    state.past_edge = Some(PastEdge {
                        scroll_at: Some(scroll_at),
                        ..past
                    });
                    self.content.0.borrow_mut().last_caret = None;
                    let position = Point::ORIGIN + (inside - text_origin);
                    shell.publish(on_edit(Action::Drag(position)));
                    shell.request_redraw_at(scroll_at);
                }
            }
        }

        // NOTEPAD-EXTRA(#318)
        // A line number stands for the start of its row, so a click on one scrolls there first.
        let is_on_a_number = self.line_numbers
            && matches!(
                event,
                Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            )
            && cursor
                .position_over(bounds)
                .is_some_and(|at| at.x < text_bounds.x);
        let text_origin = if is_on_a_number {
            self.content.0.borrow_mut().horizontal_offset = 0.0;
            text_bounds.position()
        } else {
            text_origin
        };

        if let Some(update) = Update::from_event(
            event,
            state,
            // NOTEPAD-EXTRA(#228)
            bounds,
            text_origin,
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
                    // NOTEPAD-EXTRA(#229)
                    self.content.0.borrow_mut().last_caret = None;

                    shell.publish(on_edit(action));
                    shell.capture_event();
                }
                // NOTEPAD-EXTRA(#249)
                // Shift and a click: the selection goes on to the pointer.
                Update::Extend(position) => {
                    state.focus = Some(Focus::now());
                    state.drag_click = Some(mouse::click::Kind::Single);
                    self.content.0.borrow_mut().last_caret = None;

                    shell.publish(on_edit(Action::Drag(position)));
                    shell.capture_event();
                }
                Update::Drag(at) => {
                    // NOTEPAD-EXTRA(#229)
                    self.content.0.borrow_mut().last_caret = None;
                    // NOTEPAD-EXTRA(#249)
                    let inside = closest_in(text_bounds, at);
                    let scroll_at = state.past_edge.and_then(|past| past.scroll_at);
                    state.past_edge = (!text_bounds.contains(at)).then(|| PastEdge {
                        at,
                        scroll_at: Some(scroll_at.unwrap_or_else(|| Instant::now() + SCROLL_ON)),
                    });
                    if state.past_edge.is_some() {
                        shell.request_redraw();
                    }
                    let position = Point::ORIGIN + (inside - text_origin);
                    // NOTEPAD-EXTRA(#229)
                    shell.publish(on_edit(Action::Drag(position)));
                }
                Update::Release => {
                    state.drag_click = None;
                    // NOTEPAD-EXTRA(#249)
                    state.past_edge = None;
                }
                // NOTEPAD-EXTRA(#249)
                Update::Scroll(lines, sideways) => {
                    if sideways != 0.0
                        && let Some(bar) = horizontal_bar
                    {
                        let mut internal = self.content.0.borrow_mut();
                        let offset = text_bounds.x - text_origin.x;
                        let offset = offset + sideways * internal.editor.line_height();
                        internal.horizontal_offset = offset.clamp(0.0, bar.max_offset);
                        shell.request_redraw();
                    }
                    if lines == 0.0 {
                        shell.capture_event();
                        return;
                    }
                    let bounds = self.content.0.borrow().editor.bounds();

                    if bounds.height >= i32::MAX as f32 {
                        return;
                    }

                    let lines = lines + state.partial_scroll;
                    state.partial_scroll = lines.fract();
                    // NOTEPAD-EXTRA(#381)
                    self.content.0.borrow_mut().scrolled = true;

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
                        // NOTEPAD-EXTRA(#677)
                        if let Some(focus) = &mut state.focus {
                            focus.updated_at = Instant::now();
                        }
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
                        // NOTEPAD-EXTRA(#284)
                        let mut publish = |action| {
                            if matches!(
                                action,
                                Action::Move(_) | Action::Select(_) | Action::Edit(_)
                            ) {
                                content.show_caret();
                            }
                            shell.publish(on_edit(action));
                        };

                        match binding {
                            Binding::Unfocus => {
                                state.focus = None;
                                state.drag_click = None;
                            }
                            Binding::Copy => {
                                if let Some(selection) = content.selection() {
                                    // NOTEPAD-EXTRA(#358)
                                    let selection = for_clipboard(selection, cfg!(windows));
                                    clipboard.write(clipboard::Kind::Standard, selection);
                                }
                            }
                            Binding::Cut => {
                                if let Some(selection) = content.selection() {
                                    // NOTEPAD-EXTRA(#358)
                                    let selection = for_clipboard(selection, cfg!(windows));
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

            // NOTEPAD-EXTRA(#228)
            shell.request_input_method(&self.input_method(state, renderer, text_origin));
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

        // NOTEPAD-EXTRA(#144)
        let highlighter = self.highlighter.unwrap_or(&state.highlighter);
        // NOTEPAD-EXTRA(#138)
        let mut highlighter = highlighter.borrow_mut();
        highlighter.look_at(internal.editor.coloured_lines().start);
        internal
            .editor
            .highlight(font, highlighter.deref_mut(), |highlight| {
                (self.highlighter_format)(highlight, theme)
            });

        let style = theme.style(&self.class, self.last_status.unwrap_or(Status::Active));

        // NOTEPAD-EXTRA(#658)
        // The editor has a layer of its own. Otherwise a rectangle that comes or goes in the bars
        // around it would make iced draw every mark of a bracket again
        // (`docs/native-rendering.md`, trap 5).
        renderer.start_layer(bounds);

        renderer.fill_quad(
            renderer::Quad {
                bounds,
                border: style.border,
                ..renderer::Quad::default()
            },
            style.background,
        );

        // NOTEPAD-EXTRA(#228)
        // Everything below is placed relative to the strip with the line numbers (#41) and
        // to the text, which can be scrolled sideways (#34). So the caret, the selection
        // and the line numbers stay in line with the text.
        let EditorGeometry {
            gutter,
            text_bounds,
            text_origin,
            horizontal_bar,
        } = self.geometry(&internal, renderer, bounds);
        // NOTEPAD-EXTRA(#41)
        let text_size = self.text_size.unwrap_or_else(|| renderer.default_size());
        let line_h = f32::from(self.line_height.to_absolute(text_size));
        // NOTEPAD-EXTRA(#228)
        let translation = text_origin - Point::ORIGIN;

        // NOTEPAD-EXTRA(#381)
        let caret = internal.editor.caret();

        // NOTEPAD-EXTRA(#382)
        // With wrapping on, a space at the end of a full row hangs over the edge. Draw what
        // stands there, `width` wide, just inside the edge. Only a row that fits has such a
        // space; in a wider one, the view scrolls to it instead.
        let inside = |mut rect: Rectangle| {
            let right = text_bounds.x - text_origin.x + text_bounds.width;
            if self.wrapping != Wrapping::None
                && rect.x + rect.width > right
                && internal.editor.visible_width(Some(rect.y)) <= text_bounds.width
            {
                rect.x = right - rect.width;
            }
            rect
        };

        // NOTEPAD-EXTRA(#41)
        // --- The caret's line, behind the text ---
        // A faint band across the text area. There is none while text is selected,
        // because the selection has its own colour.
        if self.active_line
            && let Some(caret) = caret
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
                    faint(style.value, CARET_BAND),
                );
            }
        }

        // NOTEPAD-EXTRA(#658)
        // The brackets without a partner that are on screen.
        let left = text_bounds.x - text_origin.x;
        let across = left..left + text_bounds.width;
        let lone = internal.editor.lone_brackets(self.lone_brackets, across);
        let lone: Vec<Rectangle> = lone.collect();

        // NOTEPAD-EXTRA(#41)
        // NOTEPAD-EXTRA(#658)
        // --- Boxes behind brackets and their text ---
        // A faint box behind the bracket next to the caret, one behind its partner, and one
        // behind each bracket without a partner. The selection covers them, or selected code
        // would be too hard to read (ADR-0289). A bracket that is not on screen gets none.
        //
        // The theme's colour for success, or the one for danger if the bracket has
        // no partner. A theme without a palette gets the text colour or a red.
        let (matched, danger) = match theme.palette() {
            Some(p) => (faint(p.success, BRACKET_BOX), p.danger),
            None => (faint(style.value, 0.25), Color::from_rgb(0.9, 0.3, 0.3)),
        };
        let pair = self.bracket.iter().flat_map(|b| [b.here, b.partner]);
        let pair = pair.filter_map(|at| {
            let (x, y, width) = internal.editor.glyph_bounds(at.line, at.column)?;
            let bounds = Rectangle::new(Point::new(x, y), Size::new(width, line_h));
            Some((bounds, matched.into()))
        });
        // Without the background, the band of the caret's line would show through the boxes for
        // danger, and a bracket would be harder to read there. All backgrounds come first, or
        // each would leave a light edge on the box before it.
        let backgrounds = lone.iter().map(|&bounds| (bounds, style.background));
        let boxes = lone
            .iter()
            .map(|&bounds| (bounds, faint(danger, BRACKET_BOX).into()));
        for (bounds, fill) in backgrounds.chain(boxes).chain(pair) {
            if let Some(clipped) = text_bounds.intersection(&(bounds + translation)) {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: clipped,
                        border: Border::default().rounded(2.0),
                        ..renderer::Quad::default()
                    },
                    fill,
                );
            }
        }

        if internal.editor.is_empty() {
            if let Some(placeholder) = self.placeholder.clone() {
                renderer.fill_text(
                    Text {
                        content: placeholder.into_owned(),
                        bounds: text_bounds.size(),
                        // NOTEPAD-EXTRA(#41)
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
            // NOTEPAD-EXTRA(#411)
            // Without a hair less height, the software renderer would not cut off the text. At
            // the left edge it needs a pixel more, or the first letters would be lighter there.
            // Scrolled sideways, that pixel would show the letter before.
            let more = f32::from(text_origin.x == text_bounds.x);
            let clip_bounds = Rectangle {
                x: text_bounds.x - more,
                width: text_bounds.width + more,
                height: text_bounds.height - 0.01,
                ..text_bounds
            };
            // NOTEPAD-EXTRA(#228)
            renderer.fill_editor(&internal.editor, text_origin, style.value, clip_bounds);
        }

        // NOTEPAD-EXTRA(#374)
        // As wide as a space in a font with fixed widths.
        let line_breaks = internal.editor.selected_line_breaks(text_size.0 * 0.6);

        // NOTEPAD-EXTRA(#325)
        // NOTEPAD-EXTRA(#33)
        // The selection must be drawn without focus too. A match of the search is a
        // selection, and it would vanish while you type in the find field. The caret is
        // drawn only with focus, and blinks.
        if let Some(ends) = internal.selection_bounds() {
            // NOTEPAD-EXTRA(#374)
            // NOTEPAD-EXTRA(#382)
            let line_breaks = line_breaks.map(inside);
            // NOTEPAD-EXTRA(#374)
            let ranges = internal.editor.selected_rows(ends).chain(line_breaks);
            for range in ranges.filter_map(|range| text_bounds.intersection(&(range + translation)))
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

        // NOTEPAD-EXTRA(#251)
        // NOTEPAD-EXTRA(#658)
        // --- Lines under the brackets without a partner ---
        // A line along the bottom of the row, inside the box, so that the colour of the box is
        // not the only sign. The selection has a solid colour, so the lines must be drawn after
        // it.
        //
        // NOTEPAD-EXTRA(#668)
        // The line is thicker in a larger text.
        let thickness = (text_size.0 / 7.0).round().max(2.0);
        for &bracket in &lone {
            let line = Rectangle {
                y: bracket.y + bracket.height - thickness,
                height: thickness,
                ..bracket
            };
            if let Some(clipped) = text_bounds.intersection(&(line + translation)) {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: clipped,
                        ..renderer::Quad::default()
                    },
                    danger,
                );
            }
        }

        // NOTEPAD-EXTRA(#33)
        // NOTEPAD-EXTRA(#381)
        if let Some(position) = caret
            // NOTEPAD-EXTRA(#33)
            && let Some(focus) = state.focus.as_ref()
        {
            // NOTEPAD-EXTRA(#382)
            let cursor = inside(Rectangle::new(
                position,
                Size::new(
                    CARET_WIDTH,
                    self.line_height
                        .to_absolute(self.text_size.unwrap_or_else(|| renderer.default_size()))
                        .into(),
                ),
            )) + translation;

            if let Some(clipped_cursor) = text_bounds.intersection(&cursor) {
                // NOTEPAD-EXTRA(#420)
                // Do not leave out the hidden caret. All rectangles after it would get another
                // place in iced's list, and iced would draw them again with each blink
                // (`docs/native-rendering.md`, trap 5).
                let color = if focus.is_cursor_visible() {
                    style.value
                } else {
                    Color::TRANSPARENT
                };
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: clipped_cursor,
                        ..renderer::Quad::default()
                    },
                    color,
                );
            }
        }

        // NOTEPAD-EXTRA(#34)
        // --- Vertical scrollbar ---
        // NOTEPAD-EXTRA(#126)
        // One `vertical_extent()` per frame: with wrapping on it walks every line.
        if let Some(bar) = vertical_bar(bounds, text_bounds, internal.editor.vertical_extent()) {
            // NOTEPAD-EXTRA(#34)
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

        // NOTEPAD-EXTRA(#34)
        // --- Horizontal scrollbar ---
        if let Some(bar) = horizontal_bar {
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

        // NOTEPAD-EXTRA(#41)
        // --- Line numbers ---
        // One number per line, aligned to the right. A wrapped line has it at its first
        // row. The caret's line has the full text colour, the others a quieter one.
        if gutter.width > 0.0 {
            let active = internal.editor.cursor().position.line;
            let right = gutter.x + gutter.width - geometry::GUTTER_PAD;
            // NOTEPAD-EXTRA(#283)
            // Only the layer cuts off a number at the edge. The software renderer applies it
            // only to a text whose clip rectangle reaches beyond it, so the clip rectangle must
            // be the row and not `gutter`.
            renderer.start_layer(gutter);
            // NOTEPAD-EXTRA(#254)
            let digit = self.digit_width(&internal, renderer);
            // NOTEPAD-EXTRA(#41)
            // A thin line between the numbers and the text.
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle {
                        x: gutter.x + gutter.width - 1.0,
                        width: 1.0,
                        ..gutter
                    },
                    ..renderer::Quad::default()
                },
                faint(style.value, 0.1),
            );
            for (line_i, top) in internal.editor.visible_line_tops(text_bounds.height) {
                // NOTEPAD-EXTRA(#283)
                let row = Rectangle {
                    y: gutter.y + top,
                    height: line_h,
                    ..gutter
                };
                // NOTEPAD-EXTRA(#41)
                let color = if line_i == active {
                    style.value
                } else {
                    // NOTEPAD-EXTRA(#239)
                    style.line_number
                };
                // NOTEPAD-EXTRA(#41)
                let label = (line_i + 1).to_string();
                // Do not use `Alignment::Right`. iced would draw the number to the left
                // of the position, but repaint the area to the right of it. So the
                // numbers would change only when the whole window is drawn again.
                // Instead, start further left, by the width of the number.
                // NOTEPAD-EXTRA(#254)
                let width = label.len() as f32 * digit;
                // NOTEPAD-EXTRA(#41)
                let left = (right - width).max(gutter.x + 1.0);
                renderer.fill_text(
                    Text {
                        content: label,
                        // NOTEPAD-EXTRA(#427)
                        // iced breaks a text that is wider than this, whatever `wrapping`
                        // says, and the end would be out of sight. It must not be infinite,
                        // or iced would draw every number again with each blink of the caret.
                        bounds: Size::new(2.0 * width, line_h),
                        // NOTEPAD-EXTRA(#41)
                        size: text_size,
                        line_height: self.line_height,
                        font,
                        align_x: text::Alignment::Default,
                        align_y: alignment::Vertical::Top,
                        shaping: text::Shaping::Basic,
                        wrapping: Wrapping::None,
                    },
                    // NOTEPAD-EXTRA(#283)
                    Point::new(left, row.y),
                    color,
                    row,
                );
            }
            // NOTEPAD-EXTRA(#41)
            renderer.end_layer();
        }
        // NOTEPAD-EXTRA(#658)
        renderer.end_layer();
    }

    fn mouse_interaction(
        &self,
        // NOTEPAD-EXTRA(#34)
        tree: &widget::Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        // NOTEPAD-EXTRA(#41)
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let is_disabled = self.on_edit.is_none();
        // NOTEPAD-EXTRA(#34)
        let state = tree.state.downcast_ref::<State<Highlighter>>();

        // Over a scrollbar thumb the pointer is a hand and not the text cursor, which
        // shows that the thumb can be dragged.
        if state.thumb_drag.is_some() {
            return mouse::Interaction::Grabbing;
        }
        // NOTEPAD-EXTRA(#126)
        // Do this only for a pointer over the widget.
        let bounds = layout.bounds();
        if let Some(position) = cursor.position_over(bounds) {
            let internal = &self.content.0.borrow();
            // NOTEPAD-EXTRA(#228)
            let EditorGeometry {
                text_bounds,
                horizontal_bar,
                ..
            } = self.geometry(internal, renderer, bounds);
            // NOTEPAD-EXTRA(#34)
            let over = |bar: BarGeometry| bar.thumb.contains(position);
            // NOTEPAD-EXTRA(#670)
            // This runs with every movement of the pointer. With wrapping on,
            // `vertical_extent()` walks every line, so ask only where the bar can be.
            let over_vertical_bar = position.x >= vertical_bar_left(bounds)
                && vertical_bar(bounds, text_bounds, internal.editor.vertical_extent())
                    .is_some_and(over);
            // NOTEPAD-EXTRA(#34)
            if horizontal_bar.is_some_and(over) || over_vertical_bar {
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
    // NOTEPAD-EXTRA(#138)
    Highlighter: ViewHighlighter,
    Message: 'a,
    Theme: Catalog + 'a,
    Renderer: text::Renderer,
    // NOTEPAD-EXTRA(#34)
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
    // NOTEPAD-EXTRA(#249)
    Extend(Point),
    // NOTEPAD-EXTRA(#249)
    /// Where the pointer is in the window.
    Drag(Point),
    Release,
    // NOTEPAD-EXTRA(#249)
    /// How many rows down, and how far sideways, counted in rows.
    Scroll(f32, f32),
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
        // NOTEPAD-EXTRA(#228)
        text_origin: Point,
        cursor: mouse::Cursor,
        key_binding: Option<&dyn Fn(KeyPress) -> Option<Binding<Message>>>,
    ) -> Option<Self> {
        let binding = |binding| Some(Update::Binding(binding));

        match event {
            Event::Mouse(event) => match event {
                mouse::Event::ButtonPressed(mouse::Button::Left) => {
                    // NOTEPAD-EXTRA(#228)
                    if let Some(cursor_position) = cursor.position_over(bounds) {
                        let cursor_position = Point::ORIGIN + (cursor_position - text_origin);

                        // NOTEPAD-EXTRA(#249)
                        if state.modifiers.shift() {
                            return Some(Update::Extend(cursor_position));
                        }

                        // NOTEPAD-EXTRA(#228)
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
                // NOTEPAD-EXTRA(#249)
                mouse::Event::CursorMoved { position } => match state.drag_click {
                    Some(mouse::click::Kind::Single) => Some(Update::Drag(*position)),
                    _ => None,
                },
                mouse::Event::WheelScrolled { delta } if cursor.is_over(bounds) => {
                    // NOTEPAD-EXTRA(#249)
                    // With Shift, the wheel scrolls sideways. macOS turns it around itself.
                    let (x, y, by_steps) = match *delta {
                        mouse::ScrollDelta::Lines { x, y } => (x, y, true),
                        mouse::ScrollDelta::Pixels { x, y } => (x, y, false),
                    };
                    // A touchpad sends both at once: only the larger one counts.
                    let (x, y) = if x.abs() > y.abs() {
                        (x, 0.0)
                    } else {
                        (0.0, y)
                    };
                    let (x, y) = if state.modifiers.shift() && x == 0.0 {
                        (y, 0.0)
                    } else {
                        (x, y)
                    };
                    let rows = |turn: f32| match by_steps {
                        true if turn.abs() > 0.0 => turn.signum() * -(turn.abs() * 4.0).max(1.0),
                        true => 0.0,
                        false => -turn / 4.0,
                    };
                    Some(Update::Scroll(rows(y), rows(x)))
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
    // NOTEPAD-EXTRA(#239)
    /// The [`Color`] of the line numbers. Only the number of the caret's line is drawn in
    /// that of the value.
    pub line_number: Color,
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
        // NOTEPAD-EXTRA(#239)
        line_number: palette.secondary.base.color,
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

// NOTEPAD-EXTRA(#78)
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
    use crate::test_support::{content_of, drawn_again, rectangles};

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

    /// For the tests of the highlighter.
    impl Content<iced::Renderer> {
        /// The pieces of a line that have a colour, as bytes, with that colour.
        pub(crate) fn colours(&self, line: usize) -> Vec<(std::ops::Range<usize>, [u8; 4])> {
            let internal = self.0.borrow();
            let attributes = internal.editor.buffer().lines[line].attrs_list();
            let spans = attributes.spans_iter();
            spans
                .filter_map(|(range, piece)| Some((range.clone(), piece.color_opt?.as_rgba())))
                .collect()
        }

        /// How many lines have colours in memory.
        pub(crate) fn lines_with_colours(&self) -> usize {
            let lines = 0..self.line_count();
            lines.filter(|&line| !self.colours(line).is_empty()).count()
        }

        /// The text as it was handed to the renderer. It cannot be upgraded any more once the
        /// editor has changed something, and then the renderer paints the whole text again.
        pub(crate) fn drawn_text(&self) -> iced_graphics::text::editor::Weak {
            self.0.borrow().editor.downgrade()
        }

        pub(crate) fn lines_laid_out(&self) -> usize {
            let internal = self.0.borrow();
            let lines = internal.editor.buffer().lines.iter();
            lines.filter(|line| line.layout_opt().is_some()).count()
        }

        /// The rows are counted as iced's `Editor::highlight` does it.
        pub(crate) fn assert_rows_on_screen_are_laid_out(&self) {
            let internal = self.0.borrow();
            let editor = &internal.editor;
            let mut rows = (editor.bounds().height / editor.line_height()).ceil() as usize;
            let buffer = editor.buffer();
            for (i, line) in buffer.lines.iter().enumerate().skip(buffer.scroll().line) {
                let layout = line.layout_opt();
                let layout = layout.unwrap_or_else(|| panic!("line {i} is not laid out"));
                rows = rows.saturating_sub(layout.len());
                if rows == 0 {
                    break;
                }
            }
        }

        /// The lines of which every pixel is on screen, if none is wrapped.
        pub(crate) fn lines_on_screen(&self) -> std::ops::Range<usize> {
            let editor = &self.0.borrow().editor;
            let rows = (editor.bounds().height / editor.line_height()) as usize;
            let first = editor.buffer().scroll().line;
            first..(first + rows).min(editor.line_count())
        }
    }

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
    fn the_main_changes_to_iced_keep_their_marker() {
        let lines: Vec<&str> = SOURCE.lines().collect();
        // An issue and the first line of something changed for it. The nearest marker
        // above that line must have the number of the issue.
        let anchors: &[(u32, &str)] = &[
            (
                33,
                "        if let Some(ends) = internal.selection_bounds() {",
            ),
            (34, "pub trait ScrollOffset {"),
            (34, "impl ScrollOffset for iced_graphics::text::Editor {"),
            (34, "struct BarGeometry {"),
            (228, "struct EditorGeometry {"),
            (41, "pub struct BracketHighlight {"),
            (658, "pub struct LoneBrackets<'a> {"),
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
            (161, "    pub fn holds(&self, text: &str) -> bool {"),
            (
                161,
                "    pub fn text_of(&self, lines: ops::Range<usize>) -> String {",
            ),
            (153, "fn separator(ending: LineEnding) -> &'static str {"),
            (220, "    selects_lines: bool,"),
            (704, "    pub fn line_starts(&self) -> Arc<[usize]> {"),
            (
                220,
                "    pub fn selection_bounds(&self) -> Option<(Position, Position)> {",
            ),
            (
                325,
                "    fn selected_rows(&self, ends: (Position, Position)) -> impl Iterator<Item = Rectangle>;",
            ),
            (381, "    fn caret(&self) -> Option<Point>;"),
            (
                381,
                "fn caret_x(glyphs: &[LayoutGlyph], rtl: bool, column: usize, line_end: usize) -> f32 {",
            ),
        ];
        for &(issue, anchor) in anchors {
            let idx = lines
                .iter()
                .position(|l| l.contains(anchor))
                .unwrap_or_else(|| {
                    panic!("the line to look for is gone (moved or renamed?): {anchor:?}")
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
    fn every_issue_listed_here_has_a_marker() {
        let issues: std::collections::BTreeSet<u32> =
            SOURCE.lines().filter_map(marker_issue).collect();
        // The issues with a row in VENDORED.md: the two methods that are left out (#25), the
        // selection without focus (#33), the scrollbars (#34), line numbers, the caret's line and
        // brackets (#41), the maths in the core (#79), speed in large documents (#126), `move_to`
        // (#137), colours after a jump (#138), the highlighter of each tab (#144), positions in
        // text with a `\r` (#153), a part of the text and comparing it (#161), a text area without
        // any room (#162), where the selection starts and ends (#220), where the parts of the
        // widget are (#228), following the caret sideways (#229), the colour of the line numbers
        // (#239), keeping the caret in view (#348), the line under a bracket without a partner
        // (#251), cutting off the line numbers (#283), showing the caret when it has not moved
        // (#284), the place of the bottom scrollbar (#285), the sideways position of each tab
        // (#290), a double-click on a word (#307), a click on a line number (#318), a double-click
        // on an empty line (#322), the selected rows (#325), selected line breaks (#374), where the
        // caret is (#381), the caret at the end of a full row (#382), cutting off the text (#411),
        // what a blink of the caret paints (#420), room for wide digits (#427), the rows of lines
        // that are not on screen (#461), the brackets without a partner (#658), how strong the
        // boxes behind brackets are (#666), list numbers in Markdown (#667), how thick the line
        // under a bracket is (#668), what a movement of the pointer costs (#670), keeping where the
        // lines start (#704), the lines that a frame colours (#710), lines that have lost their
        // colours (#721), movements on the scrollbar that arrive together (#532), the last row at
        // the end of that scrollbar (#715), the end of the text under a message (#724), Shift and a
        // click, scrolling on in a drag and sideways with the wheel (#249), the caret after a word
        // of an input method (#677), the line breaks of what is copied on Windows (#358), the
        // width of the digits of the line numbers (#254), the licence text (#77) and these tests
        // (#78).
        for expected in [
            25u32, 33, 34, 41, 77, 78, 79, 126, 137, 138, 144, 153, 161, 162, 220, 228, 229, 239,
            249, 251, 254, 283, 284, 285, 290, 307, 318, 322, 325, 348, 358, 374, 381, 382, 411,
            420, 427, 461, 532, 658, 666, 667, 668, 670, 677, 704, 710, 715, 721, 724,
        ] {
            assert!(
                issues.contains(&expected),
                "no NOTEPAD-EXTRA(#{expected}) marker is left, although this issue changed the widget",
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

    /// The line numbers have the colour that the style gives them (#239). The one of the
    /// caret's line has that of the text, so that it stands out.
    #[test]
    fn line_numbers_are_drawn_in_their_colour_from_the_style() {
        let text = Color::from_rgb8(1, 2, 3);
        let muted = Color::from_rgb8(4, 5, 6);
        let mut content = content_of("a\nb\nc");
        content.perform(Action::Move(Motion::Down));
        let mut element: Element<'_, (), iced::Theme, iced::Renderer> = text_editor(&content)
            .line_numbers(true)
            .style(move |theme, status| Style {
                value: text,
                line_number: muted,
                ..default(theme, status)
            })
            .into();

        let mut renderer = iced::Renderer::new(iced::Font::MONOSPACE, 16.0.into());
        let mut tree = widget::Tree::new(&element);
        let window = Size::new(400.0, 200.0);
        let node = element.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, window),
        );
        element.as_widget().draw(
            &tree,
            &mut renderer,
            &iced::Theme::Light,
            &renderer::Style { text_color: text },
            Layout::new(&node),
            mouse::Cursor::Unavailable,
            &Rectangle::with_size(window),
        );

        // The text of the document is a `Text::Editor`.
        let numbers: Vec<_> = renderer
            .layers()
            .iter()
            .flat_map(|layer| &layer.text)
            .flat_map(|item| item.as_slice())
            .filter_map(|drawn| match drawn {
                iced_graphics::Text::Cached { content, color, .. } => {
                    Some((content.as_str(), *color))
                }
                _ => None,
            })
            .collect();
        assert_eq!(numbers, [("1", muted), ("2", text), ("3", muted)]);
    }

    /// A bracket without a partner has a solid line under it, inside its box, so that its
    /// colour is not the only sign (#251). It has both without the caret beside it (#658). The
    /// two of a pair have their boxes and no line.
    #[test]
    fn only_a_bracket_without_a_partner_has_a_line_under_it() {
        use crate::theme::Tokens;
        use notepad_syntax::ThemeMode;
        let at = |column| Position { line: 0, column };
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            let theme = Tokens::iced_theme(mode);
            let tokens = Tokens::of(mode);
            // The smallest size of the editor's text, the one it starts with, a large one and the
            // largest, and how thick the line is (#668).
            for (size, thickness) in [
                (6.0, 2.0),
                (14.0, 2.0),
                (16.0, 2.0),
                (32.0, 5.0),
                (96.0, 14.0),
            ] {
                let quads = |bracket, lone: &[usize], height| {
                    let content = content_of("()(");
                    let mut element: Element<'_, (), iced::Theme, iced::Renderer> =
                        text_editor(&content)
                            .size(size)
                            .height(Length::Fill)
                            .active_line(true)
                            .bracket_match(bracket)
                            .lone_brackets(LoneBrackets {
                                offsets: lone,
                                line_starts: &[0],
                                ..LoneBrackets::default()
                            })
                            .into();
                    let mut renderer = iced::Renderer::new(iced::Font::MONOSPACE, 16.0.into());
                    let mut tree = widget::Tree::new(&element);
                    let window = Size::new(600.0, height);
                    let node = element.as_widget_mut().layout(
                        &mut tree,
                        &renderer,
                        &layout::Limits::new(Size::ZERO, window),
                    );
                    element.as_widget().draw(
                        &tree,
                        &mut renderer,
                        &theme,
                        &renderer::Style::default(),
                        Layout::new(&node),
                        mouse::Cursor::Unavailable,
                        &Rectangle::with_size(window),
                    );
                    let layers = renderer.layers().iter();
                    let quads = layers.flat_map(|layer| &layer.quads);
                    // What has the colour of the background, the boxes, which are faint, and
                    // what has a solid colour of danger.
                    let mut plain = Vec::new();
                    let mut boxes = Vec::new();
                    let mut lines = Vec::new();
                    let mut bands = 0;
                    for (quad, background) in quads {
                        let iced::Background::Color(color) = *background else {
                            continue;
                        };
                        let red = color == faint(tokens.danger, BRACKET_BOX);
                        if red || color == faint(tokens.accent, BRACKET_BOX) {
                            boxes.push((quad.bounds, color));
                            // A red box has its own background, so that the band of the
                            // caret's line shows only through the boxes of a pair (ADR-0289).
                            assert_eq!(plain.contains(&quad.bounds), red);
                        } else if color == tokens.app_bg {
                            assert_eq!(boxes, [], "it would cover the edge of a box");
                            plain.push(quad.bounds);
                        } else if color == faint(theme.palette().text, CARET_BAND) {
                            bands += 1;
                            assert_eq!(plain.len(), 1, "the band is over a box");
                        } else if color == tokens.danger {
                            lines.push(quad.bounds);
                        }
                    }
                    assert_eq!(bands, 1, "the band of the caret's line");
                    (boxes, lines)
                };
                let label = format!("{mode:?} at {size} px");

                let pair = BracketHighlight {
                    here: at(0),
                    partner: at(1),
                };
                let (boxes, lines) = quads(Some(pair), &[], 300.0);
                let colours: Vec<_> = boxes.iter().map(|(_, color)| *color).collect();
                assert_eq!(colours, [faint(tokens.accent, BRACKET_BOX); 2], "{label}");
                assert_eq!(lines, [], "{label}");

                // A pair right beside a red box is drawn after the background of that box too.
                let (boxes, lines) = quads(Some(pair), &[2], 300.0);
                assert_eq!((boxes.len(), lines.len()), (3, 1), "{label}");

                let (boxes, lines) = quads(None, &[0, 1], 300.0);
                assert_eq!((boxes.len(), lines.len()), (2, 2), "{label}");

                let (boxes, lines) = quads(None, &[0], 300.0);
                let [(box_bounds, color)] = boxes[..] else {
                    panic!("{label}: {boxes:?}");
                };
                assert_eq!(color, faint(tokens.danger, BRACKET_BOX), "{label}");
                assert!(
                    (box_bounds.height - 1.3 * size).abs() < 0.01,
                    "{label}: {box_bounds:?} is not as high as the row"
                );
                let [line] = lines[..] else {
                    panic!("{label}: {lines:?}");
                };
                assert_eq!((line.x, line.width), (box_bounds.x, box_bounds.width));
                assert!((line.height - thickness).abs() < 0.01, "{label}: {line:?}");
                assert!(
                    (line.y + line.height - box_bounds.y - box_bounds.height).abs() < 0.01,
                    "{label}: {line:?} is not along the bottom of {box_bounds:?}"
                );

                // Without room for the line and 1 px more, the box ends there, and the line must
                // not land on what is below the text. There is as much space below the text as
                // above it.
                let missing = thickness + 1.0;
                let height = 2.0 * box_bounds.y + box_bounds.height - missing;
                let (boxes, lines) = quads(None, &[0], height);
                let [(cut_off, _)] = boxes[..] else {
                    panic!("{label}: {boxes:?}");
                };
                assert!(
                    (box_bounds.height - cut_off.height - missing).abs() < 0.01,
                    "{label}: {cut_off:?} of {box_bounds:?}"
                );
                assert_eq!(lines, [], "{label}");
            }
        }
    }

    // --- Brackets without a partner (#658) ---

    /// Each bracket on the list is found where its character is, whatever direction the line
    /// has, wherever it wraps, and however far the text is scrolled. Nothing else is.
    #[test]
    fn each_bracket_on_the_list_that_is_on_screen_is_marked() {
        let text = format!(
            "a) b\n\n{HEB} ) {HEB} [\n{}\n)\n()\n{}(",
            "word ( ".repeat(20),
            "x\n".repeat(60)
        );
        // Any bracket can be on the list. Whether it has a partner is for the core to say.
        let brackets = text.match_indices(['(', ')', '[']);
        let lone: Vec<usize> = brackets.map(|(at, _)| at).collect();
        assert_eq!(lone.len(), 1 + 2 + 20 + 3 + 1, "{lone:?}");
        for wrapping in [Wrapping::None, Wrapping::Word] {
            for scrolled in [0, 2, 40] {
                let mut content = lay_out_at(300.0, wrapping, &text);
                content.perform(Action::Scroll { lines: scrolled });
                let starts = content.line_starts();
                let brackets = LoneBrackets {
                    offsets: &lone,
                    line_starts: &starts,
                    ..LoneBrackets::default()
                };
                let places: Vec<_> = lone.iter().map(|&at| content.position_of(at).0).collect();
                let editor = &content.0.borrow().editor;
                for across in [f32::MIN..f32::MAX, 0.0..300.0, 200.0..500.0] {
                    let label = format!("{wrapping:?}, {scrolled} lines down, {across:?}");
                    let mut expected: Vec<_> = places
                        .iter()
                        .filter_map(|place| editor.glyph_bounds(place.line, place.column))
                        .filter(|(x, _, width)| *x < across.end && x + width > across.start)
                        .collect();
                    let found = editor.lone_brackets(brackets, across);
                    let mut found: Vec<_> = found.map(|r| (r.x, r.y, r.width)).collect();
                    let by_place = |a: &(f32, f32, f32), b: &(f32, f32, f32)| {
                        a.1.total_cmp(&b.1).then(a.0.total_cmp(&b.0))
                    };
                    expected.sort_by(by_place);
                    found.sort_by(by_place);
                    assert_eq!(found, expected, "{label}");
                    if scrolled < 40 {
                        assert!(!found.is_empty(), "{label}: none is on screen");
                    }
                }
            }
        }
    }

    /// A bracket that the edge of the view cuts in two is marked, and one right beside the edge
    /// is not.
    #[test]
    fn a_bracket_that_is_partly_on_screen_is_marked() {
        let content = lay_out_at(400.0, Wrapping::None, "ab ( cd");
        let editor = &content.0.borrow().editor;
        let (left, _, width) = editor.glyph_bounds(0, 3).expect("the bracket");
        let (middle, right) = (left + width / 2.0, left + width);
        let brackets = LoneBrackets {
            offsets: &[3],
            line_starts: &[0],
            ..LoneBrackets::default()
        };
        let marked = |across| editor.lone_brackets(brackets, across).count();
        assert_eq!(marked(middle..400.0), 1, "cut by the left edge");
        assert_eq!(marked(0.0..middle), 1, "cut by the right edge");
        assert_eq!(marked(right..400.0), 0, "left of the view");
        assert_eq!(marked(0.0..left), 0, "right of the view");
    }

    /// With no list, and with line starts that end too early, nothing is found and nothing
    /// panics.
    #[test]
    fn a_line_without_a_start_has_no_brackets() {
        let none: &[usize] = &[];
        assert_eq!(LoneBrackets::default().in_line(3), (0, none));
        let brackets = LoneBrackets {
            offsets: &[1, 4, 5, 9],
            line_starts: &[0, 4, 6],
            ..LoneBrackets::default()
        };
        assert_eq!(brackets.in_line(0), (0, &[1][..]));
        assert_eq!(brackets.in_line(1), (4, &[4, 5][..]));
        assert_eq!(brackets.in_line(2), (6, &[9][..]));
        assert_eq!(brackets.in_line(3), (0, none));
    }

    /// The selection has a solid colour. It covers the box, and the line is on top of it. A
    /// bracket that comes into view when the text is scrolled sideways has its line at its place
    /// too.
    #[test]
    fn the_line_under_a_bracket_can_be_seen_on_a_selection_and_after_scrolling_sideways() {
        use iced_core::renderer::Headless;
        let text = format!("( {}]", "word ".repeat(30));
        let last = text.len() - 1;
        let mut window = Window::new(&text);
        window.lone_brackets = vec![0, last];
        for column in [0, last] {
            // Select the bracket, and nothing else. The view goes there.
            let place = |column| Position { line: 0, column };
            window.content.move_to(Cursor {
                position: place(column + 1),
                selection: Some(place(column)),
            });
            window.next_frame(true);
            let size = Size::new(400, 200);
            let picture = window.renderer.screenshot(size, 1.0, Color::WHITE);
            let danger = iced::Theme::Light.palette().danger;
            // From which x to which x the pixels in the colour of the line go, and those in
            // the colour of the selection.
            let [line, selected] = [danger, Window::SELECTION].map(|colour| {
                let pixels = picture.as_chunks::<4>().0.iter().enumerate();
                let coloured = pixels.filter(|(_, pixel)| **pixel == colour.into_rgba8());
                let xs: Vec<_> = coloured.map(|(i, _)| i % 400).collect();
                xs.iter().min().copied().zip(xs.iter().max().copied())
            });
            assert!(
                line.is_some(),
                "column {column}: the selection covers the line"
            );
            assert_eq!(line, selected, "column {column}: not under the bracket");
        }
    }

    /// The box behind a bracket is where the line under it is, also in an editor that has the
    /// focus and whose text is scrolled sideways.
    #[test]
    fn the_box_behind_a_bracket_moves_sideways_with_the_text() {
        let text = format!("{}]", "word ".repeat(30));
        let last = text.len() - 1;
        let mut window = Window::new(&text);
        window.lone_brackets = vec![last];
        let in_the_text = Point::new(100.0, 15.0);
        let sent = window.drag(in_the_text, in_the_text);
        assert!(sent > 0, "the click missed the text and gave no focus");
        window.next_frame(false);
        // The view goes to the caret. Nothing is selected, because a selection covers the box.
        window.content.move_to(Cursor {
            position: Position {
                line: 0,
                column: last,
            },
            selection: None,
        });
        window.next_frame(true);
        let danger = iced::Theme::Light.palette().danger;
        let [boxes, lines] = [faint(danger, BRACKET_BOX), danger].map(|colour| {
            let quads = window.renderer.layers().iter();
            let quads = quads.flat_map(|layer| &layer.quads);
            let coloured = quads.filter(|(_, fill)| *fill == iced::Background::Color(colour));
            let across = coloured.map(|(quad, _)| (quad.bounds.x, quad.bounds.width));
            across.collect::<Vec<_>>()
        });
        assert_eq!(boxes.len(), 1, "{boxes:?}");
        assert_eq!(boxes, lines);
    }

    /// The hidden caret keeps its place in iced's list of rectangles (#420). Without it, iced would
    /// also draw the scrollbars again, twice a second.
    #[test]
    fn a_blink_of_the_caret_paints_only_the_caret() {
        use iced_core::renderer::Headless;
        // Wide and long enough for both scrollbars.
        let mut window = Window::new(&("( ".repeat(200) + &"\nx".repeat(50)));
        window.lone_brackets = (0..400).step_by(2).collect();
        let in_the_text = Point::new(100.0, 15.0);
        let sent = window.drag(in_the_text, in_the_text);
        assert!(sent > 0, "the click missed the text and gave no focus");
        let now = Instant::now();
        let blink = Duration::from_millis(Focus::CURSOR_BLINK_INTERVAL_MILLIS as u64);
        let [first, second] = [now, now + blink].map(|time| {
            let caret = window.frame_at(time, true);
            let caret = caret.expect("the editor has the focus").expand(1.0);
            let drawn = rectangles(&mut window.renderer);
            let size = Size::new(400, 200);
            let picture = window.renderer.screenshot(size, 1.0, Color::WHITE);
            (caret, drawn, picture)
        });

        let caret = first.0;
        let again = drawn_again(&first.1, &second.1);
        assert!(!again.is_empty(), "the caret does not blink");
        assert!(again.iter().all(|area| area.is_within(&caret)), "{again:?}");
        // The caret is there in one of the two pictures, and gone in the other.
        let [first, second] = [&first.2, &second.2].map(|picture| picture.as_chunks::<4>().0);
        let differs = (0..first.len()).filter(|&i| first[i] != second[i]);
        let differs: Vec<_> = differs
            .map(|i| Point::new((i % 400) as f32, (i / 400) as f32))
            .collect();
        assert!(!differs.is_empty(), "nobody sees the caret blink");
        assert!(
            differs.iter().all(|&pixel| caret.contains(pixel)),
            "{differs:?}"
        );
    }

    /// A word from an input method starts the blink of the caret anew, as a key does (#677).
    /// The click gave the focus 400 ms before the word. The caret is lit 250 ms after the word
    /// and dark 650 ms after the click, so it is lit only if the word started the blink.
    #[test]
    fn a_word_from_an_input_method_starts_the_blink_anew() {
        use iced_core::input_method;
        let mut window = Window::new("some text");
        let in_the_text = Point::new(100.0, 15.0);
        assert!(window.drag(in_the_text, in_the_text) > 0, "no focus");
        std::thread::sleep(Duration::from_millis(400));
        // The word is sent at `sent`, and the widget takes its time from then. The frame is
        // 250 ms later, so the margin is the cost of one message, not of a loaded machine.
        let mut sent = None;
        window.run(|ui, renderer, actions| {
            let commit = Event::InputMethod(input_method::Event::Commit("字".to_owned()));
            let cursor = mouse::Cursor::Unavailable;
            sent = Some(Instant::now());
            let _ = ui.update(&[commit], cursor, renderer, &mut clipboard::Null, actions);
        });
        let time = sent.expect("the word was sent") + Duration::from_millis(250);
        let caret = window
            .frame_at(time, true)
            .expect("the editor has the focus");
        let caret = caret.expand(1.0);
        let lit = rectangles(&mut window.renderer)
            .iter()
            .flatten()
            .any(|(quad, background)| {
                quad.bounds.is_within(&caret)
                    && matches!(background, iced::Background::Color(color) if color.a > 0.0)
            });
        assert!(
            lit,
            "the caret is dark right after a word from an input method"
        );
    }

    /// In a line that is all brackets, each frame goes through the glyphs once, in about 20 ms
    /// here in a debug build. Looking for each bracket from the start of the line takes about ten
    /// seconds.
    #[test]
    fn many_brackets_in_one_line_are_found_in_one_go() {
        let count = 50_000;
        let content = lay_out_at(400.0, Wrapping::None, &"(".repeat(count));
        let offsets: Vec<usize> = (0..count).collect();
        let brackets = LoneBrackets {
            offsets: &offsets,
            line_starts: &[0],
            ..LoneBrackets::default()
        };
        let editor = &content.0.borrow().editor;
        let started = std::time::Instant::now();
        let all = editor.lone_brackets(brackets, f32::MIN..f32::MAX);
        assert_eq!(all.count(), count);
        let elapsed = started.elapsed();
        assert!(elapsed < Duration::from_secs(1), "it took {elapsed:?}");
        let visible = editor.lone_brackets(brackets, 0.0..400.0).count();
        assert!((10..400).contains(&visible), "{visible} are on screen");
    }

    /// Whether a line starts with a list number is asked once for each row (#667). Asked for each
    /// letter, it takes about 16 seconds here.
    #[test]
    fn a_long_list_number_is_looked_at_once() {
        let count = 20_000;
        let content = lay_out_at(
            400.0,
            Wrapping::None,
            &format!("{}) a (", "1".repeat(count)),
        );
        let brackets = LoneBrackets {
            offsets: &[count, count + 4],
            line_starts: &[0],
            spare_list_numbers: true,
        };
        let editor = &content.0.borrow().editor;
        let started = std::time::Instant::now();
        let found = editor.lone_brackets(brackets, f32::MIN..f32::MAX);
        assert_eq!(found.count(), 1);
        let elapsed = started.elapsed();
        assert!(elapsed < Duration::from_secs(1), "it took {elapsed:?}");
    }

    /// The glyphs of a line without such a bracket are not looked at. Each time, that would be
    /// 50,000 here, and minutes for all the calls.
    #[test]
    fn a_long_line_without_a_marked_bracket_costs_nothing() {
        let count = 50_000;
        let content = lay_out_at(400.0, Wrapping::None, &format!("{}\n(", "x".repeat(count)));
        let brackets = LoneBrackets {
            offsets: &[count + 1],
            line_starts: &[0, count + 1],
            ..LoneBrackets::default()
        };
        let editor = &content.0.borrow().editor;
        let started = std::time::Instant::now();
        for call in 0..100_000 {
            let found = editor.lone_brackets(brackets, f32::MIN..f32::MAX);
            assert_eq!(found.count(), 1);
            // Looked at after each call, because all of them could take minutes.
            let elapsed = started.elapsed();
            assert!(
                elapsed < Duration::from_secs(5),
                "{call} calls took {elapsed:?}"
            );
        }
    }

    /// Each row on screen looks its brackets up in the list. Going through the whole list
    /// would take minutes here.
    #[test]
    fn the_brackets_of_a_line_are_looked_up_in_a_long_list() {
        // A bracket in each line.
        let count = 1_000_000;
        let offsets: Vec<usize> = (0..count).collect();
        let brackets = LoneBrackets {
            offsets: &offsets,
            line_starts: &offsets,
            ..LoneBrackets::default()
        };
        let started = std::time::Instant::now();
        for line in (0..count).step_by(100) {
            assert_eq!(brackets.in_line(line), (line, &[line][..]));
            // Looked at after each line, because all of them could take minutes.
            let elapsed = started.elapsed();
            assert!(
                elapsed < Duration::from_secs(5),
                "line {line} after {elapsed:?}"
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
    // editor. The tests here do that with many lines, and
    // `single_enormous_line_opens_edits_and_stays_one_line` with one very long line.

    /// A text of 8,000 lines can be opened, scrolled, edited at its end, selected and
    /// copied, and the widget gives back exactly that text.
    #[test]
    fn huge_multiline_buffer_opens_scrolls_edits_and_round_trips() {
        let text = "let value = 0;\n".repeat(8_000);
        let mut content = content_of(&text);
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

        // The shell hands `text()` to the core on every keystroke (#126).
        assert_eq!(
            content.text(),
            format!("{text}X"),
            "text() round-trips the buffer"
        );
    }

    /// Lines that are pasted before others, or deleted, are all moved at once and not one by
    /// one (#469). One by one, this takes well over 5 s even in a release build, and not 0.2 s.
    #[test]
    fn many_lines_go_in_and_out_at_once() {
        let half = "let value = 0;\n".repeat(50_000);
        let paste = || Action::Edit(Edit::Paste(Arc::new(half.clone())));
        let mut content = content_of("last");
        let started = Instant::now();
        content.perform(Action::Move(Motion::DocumentStart));
        content.perform(paste());
        content.perform(Action::Move(Motion::DocumentStart));
        content.perform(paste());
        assert_eq!(content.line_count(), 100_001);
        assert!(content.text() == format!("{half}{half}last"));

        content.perform(Action::SelectAll);
        content.perform(Action::Edit(Edit::Delete));
        assert_eq!(content.text(), "");
        let elapsed = started.elapsed();
        assert!(elapsed < Duration::from_secs(5), "it took {elapsed:?}");
    }

    /// Opening a text lays out only the lines on screen (#162).
    #[test]
    fn opening_a_text_lays_out_only_what_is_on_screen() {
        for wrapping in [Wrapping::None, Wrapping::Word] {
            let mut window = Window::new(&"some words in a line\n".repeat(3_000));
            window.wrapping = wrapping;
            window.next_frame(true);
            // The first size makes the editor forget the layout, but not which glyphs a line has.
            let internal = window.content.0.borrow();
            let lines = internal.editor.buffer().lines.iter();
            let shaped = lines.filter(|line| line.shape_opt().is_some()).count();
            assert!((5..40).contains(&shaped), "{shaped} lines, {wrapping:?}");
        }
    }

    /// A line that is laid out takes many times the memory of its text. So once 256 KB of text
    /// were laid out, the lines that are not on screen give theirs back (ADR-0314).
    #[test]
    fn paging_through_a_text_does_not_keep_all_lines_laid_out() {
        let words = "words ".repeat(80);
        let text: String = (0..2_000).map(|i| format!("{i} {words}\n")).collect();
        // With wrapping, each line takes about twelve rows. Both pages show about ten lines.
        for (wrapping, page_rows) in [(Wrapping::None, 10), (Wrapping::Word, 120)] {
            let mut window = Window::new(&text);
            window.wrapping = wrapping;
            window.height = (page_rows * 20) as f32;
            window.next_frame(true);
            let place = window.content.0.borrow().editor.glyph_bounds(0, 20);
            assert!(place.is_some());
            let mut most = 0;
            for page in 0..100 {
                window.content.perform(Action::Scroll { lines: page_rows });
                window.next_frame(true);
                let laid_out = window.content.lines_laid_out();
                assert!(
                    laid_out < 600,
                    "{laid_out} lines on page {page}, {wrapping:?}"
                );
                if page >= 70 {
                    most = most.max(laid_out);
                }
            }
            // Coming back to one of the last pages has to be quick.
            assert!(most > 300, "never more than {most} lines, {wrapping:?}");
            // One that only counts as unused keeps its memory.
            let internal = window.content.0.borrow();
            let lines = internal.editor.buffer().lines.iter();
            let unused = lines.filter(|line| format!("{line:?}").contains("Unused"));
            let unused = unused.count();
            assert!(unused < 600, "{unused} lines, {wrapping:?}");
            drop(internal);

            window.content.perform(Action::Scroll { lines: -100_000 });
            window.next_frame(true);
            assert_eq!(window.content.0.borrow().editor.glyph_bounds(0, 20), place);
        }
    }

    /// iced goes through all rows on screen and panics if the line of one is not laid out. That
    /// includes a last row of which only the edge is in view, which is easily left out if it has no
    /// letters. Here every page ends with such a row.
    #[test]
    fn paging_past_empty_lines_keeps_all_rows_on_screen_laid_out() {
        let text = format!("{}\n\n", "words ".repeat(400)).repeat(250);
        let mut window = Window::new(&text);
        window.next_frame(true);
        window.height = 10.0 + 9.3 * window.content.0.borrow().editor.line_height();
        for _ in 0..40 {
            window.content.perform(Action::Scroll { lines: 12 });
            window.next_frame(true);
            window.content.assert_rows_on_screen_are_laid_out();
        }
    }

    /// The same after any steps, in lines of any length.
    mod rows_on_screen {
        use super::*;
        use proptest::prelude::*;

        /// If a view is exactly some rows high, rounding can make their heights add up to a little
        /// more than the view, and cosmic-text would stop there. It can also make the height of the
        /// view divided by that of a row a little more than their number. Then iced asks for one
        /// row more.
        #[test]
        fn are_laid_out_in_a_view_of_any_height() {
            for text_size in [12.0, 14.0, 16.0] {
                let mut window = Window::new(&"some words\n".repeat(300));
                window.text_size = text_size;
                for height in 200..1_100 {
                    window.height = height as f32;
                    window.next_frame(true);
                    window.content.assert_rows_on_screen_are_laid_out();
                }
            }
        }

        /// The heights of very many rows add up to a number so large that `f32` rounds each row
        /// behind them to a height of its own.
        #[test]
        fn are_laid_out_behind_a_line_of_very_many_rows() {
            use iced_graphics::text::cosmic_text::{Attrs, Buffer, Metrics, Scroll, Shaping, Wrap};
            const ROWS: usize = 34_000;
            const ROW: f32 = 6.0 * 1.3;
            const VIEW: f32 = 8_000.0;
            let text = "a ".repeat(ROWS) + "\n" + &"b\n".repeat(2_000);
            let mut fonts = only_own_fonts();
            let mut buffer = Buffer::new_empty(Metrics::new(6.0, ROW));
            buffer.set_text(&mut fonts, &text, &Attrs::new(), Shaping::Advanced, None);
            buffer.set_wrap(&mut fonts, Wrap::Word);
            buffer.set_size(&mut fonts, Some(6.0), Some(VIEW));
            let rows = |buffer: &Buffer, line: usize| Some(buffer.lines[line].layout_opt()?.len());
            assert_eq!(rows(&buffer, 0), Some(ROWS));

            let vertical = (0..ROWS).fold(0.0, |sum, _| sum + ROW);
            buffer.set_scroll(Scroll::new(0, vertical, 0.0));
            buffer.shape_until_scroll(&mut fonts, true);
            assert_eq!(buffer.scroll().line, 1);
            for line in 1..=(VIEW / ROW).ceil() as usize {
                assert_eq!(rows(&buffer, line), Some(1), "line {line}");
            }
        }

        proptest! {
            // Laying out this much takes a while in a debug build.
            #![proptest_config(ProptestConfig::with_cases(4))]

            #[test]
            fn stay_laid_out_after_random_steps(
                words in prop::collection::vec(
                    prop::sample::select(vec![0, 0, 5, 400, 3_000]),
                    60..120,
                ),
                steps in prop::collection::vec((0..6, 1..40), 40),
                wraps in any::<bool>(),
                text_size in 8..30,
            ) {
                let lines = words.iter().map(|&n| "words ".repeat(n) + "\n");
                let mut window = Window::new(&lines.collect::<String>());
                window.text_size = text_size as f32;
                if wraps {
                    window.wrapping = Wrapping::Word;
                }
                for (step, n) in steps {
                    match step {
                        0 => window.content.perform(Action::Scroll { lines: n }),
                        1 => window.content.perform(Action::Scroll { lines: -n }),
                        2 => window.content.perform(Action::Move(Motion::PageDown)),
                        3 => window.content.perform(Action::Move(Motion::PageUp)),
                        4 => window.content.perform(Action::Edit(Edit::Insert('x'))),
                        _ => window.height = (180 + n) as f32,
                    }
                    window.next_frame(true);
                    window.content.assert_rows_on_screen_are_laid_out();
                }
            }
        }
    }

    /// Nothing is laid out before the text has a size (#162). iced sets the font, the size of the
    /// letters and the wrapping first, and each of them would lay out the first line in vain.
    #[test]
    fn a_new_text_is_not_laid_out_before_it_has_a_size() {
        use iced_graphics::text::cosmic_text::{Attrs, Buffer, Metrics, Shaping, Wrap};
        let mut fonts = only_own_fonts();
        let mut buffer = Buffer::new_empty(Metrics::new(1.0, 1.0));
        buffer.set_text(
            &mut fonts,
            "some words",
            &Attrs::new(),
            Shaping::Advanced,
            None,
        );
        buffer.set_metrics(&mut fonts, Metrics::new(16.0, 20.0));
        buffer.set_wrap(&mut fonts, Wrap::None);
        assert!(buffer.lines[0].shape_opt().is_none());
        // Also in a window that shows nothing, because `highlight` asks for the first line.
        buffer.set_size(&mut fonts, Some(400.0), Some(0.0));
        assert!(buffer.lines[0].layout_opt().is_some());
    }

    /// A text can be opened while the window has no room for it at all, and is there as soon as
    /// it has (#162).
    #[test]
    fn a_text_opens_in_a_window_without_any_room() {
        for wrapping in [Wrapping::None, Wrapping::Word] {
            let mut window = Window::new("some words\nin two lines");
            window.wrapping = wrapping;
            (window.width, window.height) = (0.0, 0.0);
            window.next_frame(true);
            // iced colours the first line all the same (#710).
            let coloured = window.content.0.borrow().editor.coloured_lines();
            assert_eq!(coloured, 0..1, "{wrapping:?}");
            (window.width, window.height) = (400.0, 200.0);
            window.next_frame(true);
            assert_eq!(window.content.lines_laid_out(), 2, "{wrapping:?}");
        }
    }

    /// Changing the size of the window lays out only the lines on screen, also if all of them
    /// were on screen before (#139).
    #[test]
    fn a_new_size_lays_out_only_what_is_on_screen() {
        for wrapping in [Wrapping::None, Wrapping::Word] {
            for (wider, higher) in [(1.0, 0.0), (0.0, 1.0)] {
                let mut window = Window::new(&"some words in a line\n".repeat(1_000));
                window.wrapping = wrapping;
                window.height = 25_000.0;
                window.next_frame(false);
                assert!(
                    window.content.lines_laid_out() > 990,
                    "not all lines were on screen"
                );
                window.height = 200.0;
                window.next_frame(false);
                window.width += wider;
                window.height += higher;
                window.next_frame(false);
                let laid_out = window.content.lines_laid_out();
                assert!(laid_out < 40, "{laid_out} lines, {wrapping:?}");
            }
        }
    }

    /// With wrapping, the scrollbar is about right for lines that were never on screen, and
    /// dragging its handle to the end once shows the end of the text (#162, #461).
    #[test]
    fn with_wrapping_the_scrollbar_counts_the_rows_that_were_never_on_screen() {
        let texts = [
            (0..400)
                .map(|i| "some words in a line ".repeat(1 + i * 7 % 30) + "\n")
                .collect(),
            "ein paar W\u{f6}rter auf Deutsch, \u{fc}ber die Zeile hinaus ".repeat(9) + "\n",
            "\u{65e5}\u{672c}\u{8a9e} \u{6587}\u{7ae0} ".repeat(60) + "\n",
        ];
        for (text, times) in texts.into_iter().zip([1, 300, 300]) {
            let text: String = text.repeat(times);
            let mut window = Window::new(&text);
            window.wrapping = Wrapping::Word;
            window.next_frame(false);
            let height = |window: &Window| window.content.0.borrow().editor.content_height();
            let guess = height(&window);
            let end = Point::new(394.0, 199.0);
            window.drag(Point::new(394.0, 10.0), end);
            window.next_frame(false);
            let top = window.content.0.borrow().editor.buffer().scroll().line;
            let lines = window.content.line_count();
            assert!(
                top + 6 >= lines,
                "at line {top} of {lines} after dragging to the end"
            );
            window.height = 1_000_000.0;
            window.next_frame(false);
            assert_eq!(window.content.lines_laid_out(), lines);
            let truth = height(&window);
            let off = (guess / truth - 1.0).abs();
            assert!(off < 0.2, "{guess} px, and it is {truth}");
        }
    }

    /// After a paste of many long lines, only those on screen are laid out. The scrollbar still
    /// counts about as many rows as there are (#461). Counting one row for each of the others, it
    /// was several times too short.
    #[test]
    fn after_a_large_paste_the_scrollbar_counts_the_rows_that_are_not_on_screen() {
        let mut window = Window::new("");
        window.wrapping = Wrapping::Word;
        window.next_frame(false);
        let text = "some words in a long line ".repeat(12) + "\n";
        let paste = Edit::Paste(Arc::new(text.repeat(500)));
        window.content.perform(Action::Edit(paste));
        window.next_frame(false);
        assert!(
            window.content.lines_laid_out() < 40,
            "all lines are laid out"
        );
        let height = |window: &Window| window.content.0.borrow().editor.content_height();
        let guess = height(&window);
        window.height = 1_000_000.0;
        window.next_frame(false);
        assert_eq!(window.content.lines_laid_out(), 501);
        let truth = height(&window);
        assert!(
            (guess / truth - 1.0).abs() < 0.2,
            "{guess} px, and it is {truth}"
        );
    }

    /// A layout at the end of a long text does not go through the lines above the view (#162).
    #[test]
    fn a_layout_far_down_looks_only_at_the_lines_on_screen() {
        let view = Size::new(400.0, 200.0);
        let [short, long] = [200, 200_000].map(|lines| {
            let mut content = content_of(&"x\n".repeat(lines));
            lay_out_in(&mut content, view, Wrapping::None);
            content.perform(Action::Move(Motion::DocumentEnd));
            lay_out_in(&mut content, view, Wrapping::None);
            fastest(|| lay_out_in(&mut content, view, Wrapping::None))
        });
        assert!(long < 5 * short, "{long:?}, and {short:?} in a short text");
    }

    /// Opening 200,000 lines takes a moment. Laying all of them out took over a minute in a
    /// debug build (#162).
    #[test]
    fn two_hundred_thousand_lines_open_quickly() {
        // Each line has a word of its own, which is not remembered from another one (ADR-0308).
        let lines =
            (0..200_000).map(|i| format!("line {i} of the fixture, with some more text in it\n"));
        let text: String = lines.collect();
        let started = Instant::now();
        let mut window = Window::new(&text);
        window.next_frame(false);
        let took = started.elapsed();
        assert!(took < Duration::from_secs(10), "{took:?}");
    }

    /// A font system that has the app's own fonts and nothing else.
    fn only_own_fonts() -> iced_graphics::text::cosmic_text::FontSystem {
        use iced_graphics::text::cosmic_text::{FontSystem, fontdb::Database};
        let mut faces = Database::new();
        for face in crate::fonts::BUNDLED_FONT_FACES {
            faces.load_font_data(face.to_vec());
        }
        FontSystem::new_with_locale_and_db("en-US".into(), faces)
    }

    /// Scrolling a long way skips the lines in between and does not lay them out, up as well as
    /// down (#284). With 200,000 lines of two rows, laying them out took 14 s in a release build.
    /// A line that is laid out counts with its own height, which the app never sets.
    #[test]
    fn scrolling_a_long_way_skips_the_lines_in_between() {
        use iced_graphics::text::cosmic_text::{self, Attrs, AttrsList, Buffer};
        use iced_graphics::text::cosmic_text::{Edit as _, Metrics, Shaping};
        crate::fonts::load_bundled();
        let mut fonts = iced_graphics::text::font_system().write().unwrap();
        let mut buffer = Buffer::new(fonts.raw(), Metrics::new(16.0, 20.8));
        buffer.set_size(fonts.raw(), Some(400.0), Some(200.0));
        let text = "x\n".repeat(50_000);
        buffer.set_text(fonts.raw(), &text, &Attrs::new(), Shaping::Advanced, None);
        let as_high_as_ten = Attrs::new().metrics(Metrics::new(16.0, 208.0));
        buffer.lines[3].set_attrs_list(AttrsList::new(&as_high_as_ten));
        buffer.shape_until_scroll(fonts.raw(), false);
        let mut editor = cosmic_text::Editor::new(buffer);
        // The line at the top after going so many rows, and how many lines are laid out.
        let mut after = |rows: f32| {
            let pixels = rows * 20.8;
            editor.action(fonts.raw(), cosmic_text::Action::Scroll { pixels });
            editor.shape_as_needed(fonts.raw(), false);
            editor.with_buffer(|buffer| {
                let lines = buffer.lines.iter();
                let laid_out = lines.filter(|line| line.layout_opt().is_some()).count();
                let top = buffer.scroll();
                (top.line as f32 + top.vertical / 20.8, laid_out)
            })
        };
        let (down, up) = (after(49_000.0), after(-48_000.0));
        // The other tests need the fonts too, also if this one fails.
        drop(fonts);
        for ((top, laid_out), line) in [(down, 48_991.0), (up, 991.0)] {
            assert!((top - line).abs() < 0.1, "at line {top}, not {line}");
            assert!(laid_out < 50, "{laid_out} lines are laid out");
        }
    }

    /// Lays `text` out in the font of this name.
    fn laid_out(text: &str, font: &'static str) -> Content<iced::Renderer> {
        let mut content = content_of(text);
        content.0.get_mut().editor.update(
            Size::new(500.0, 200.0),
            iced::Font::with_name(font),
            Pixels(16.0),
            LineHeight::default(),
            Wrapping::None,
            &mut highlighter::PlainText,
        );
        content
    }

    /// A long run of characters that no font has (#294). When cosmic-text kept a list of
    /// them, it looked each one up in all of it. It has only the app's own fonts here, because
    /// each font that it tries takes time (#486), and some computers have hundreds.
    #[test]
    fn a_long_line_that_no_font_has_opens_quickly() {
        use iced_graphics::text::cosmic_text::{Attrs, Buffer, Family, Metrics, Shaping};
        let mut fonts = only_own_fonts();
        let mut buffer = Buffer::new(&mut fonts, Metrics::new(16.0, 20.0));
        // Without this, nothing is laid out (ADR-0296).
        buffer.set_size(&mut fonts, None, None);
        let attrs = Attrs::new().family(Family::Name("DejaVu Sans Mono"));
        let zeros = "\0".repeat(40_000);
        let started = Instant::now();
        buffer.set_text(&mut fonts, &zeros, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut fonts, false);
        let elapsed = started.elapsed();
        assert!(elapsed < Duration::from_secs(4), "it took {elapsed:?}");
    }

    /// Characters that the font does not have come from another one, each at its own place and
    /// without a box beside it (#294). All others stay in their font. The font for icons, which
    /// iced always has, knows U+E800 and no letters. DejaVu Sans Mono knows the letters, and
    /// cosmic-text tries it a second time before the one for icons.
    #[test]
    fn characters_from_another_font_stay_in_their_place() {
        let glyphs = |text: &str, font: &'static str| {
            let content = laid_out(text, font);
            let content = content.0.borrow();
            let shape = content.editor.buffer().lines[0].shape_opt().unwrap();
            let words = shape.spans.iter().flat_map(|span| &span.words);
            words
                .flat_map(|word| &word.glyphs)
                .cloned()
                .collect::<Vec<_>>()
        };
        let text = "ab\u{e800}cd\u{e800}e";
        for font in ["Iced-Icons", "DejaVu Sans Mono"] {
            let glyphs = glyphs(text, font);
            let places: Vec<_> = glyphs.iter().map(|glyph| glyph.start..glyph.end).collect();
            let letters = text.char_indices().map(|(at, c)| at..at + c.len_utf8());
            assert_eq!(places, letters.collect::<Vec<_>>(), "{font}");
            let boxes = glyphs.iter().filter(|glyph| glyph.glyph_id == 0).count();
            assert_eq!(boxes, 0, "{font}");
            let mut fonts = iced_graphics::text::font_system().write().unwrap();
            let own = |id| fonts.raw().db().face(id).unwrap().families[0].0 == font;
            let own: Vec<_> = glyphs.iter().map(|glyph| glyph.font_id).map(own).collect();
            let has = text
                .chars()
                .map(|c| (c == '\u{e800}') == (font == "Iced-Icons"));
            assert_eq!(own, has.collect::<Vec<_>>(), "{font}");
        }
        // Behind U+202E, all of it goes from right to left.
        let backwards = glyphs(&format!("\u{202e}{text}"), "Iced-Icons");
        let starts: Vec<_> = backwards.iter().map(|glyph| glyph.start).collect();
        assert_eq!(starts, [13, 10, 9, 8, 5, 4, 3]);
    }

    /// Ctrl+Left looks for the word from the start of the line (#321). From its end, it takes
    /// 14 s in this line and not 0.02 s, but on a busy computer 0.5 s were seen (#524). Other
    /// tests can hold the fonts for a while, so the fastest of three tries counts.
    #[test]
    fn the_word_before_many_flags_is_found_quickly() {
        let text = format!("one two {}", "\u{1F1EC}\u{1F1E7}".repeat(6_000));
        let mut content = content_of(&text);
        let tries = (0..3).map(|_| {
            content.perform(Action::Move(Motion::End));
            let started = Instant::now();
            content.perform(Action::SelectWord);
            assert!(content.selection().as_deref() == Some(&text[4..]));
            content.perform(Action::Move(Motion::End));
            content.perform(Action::Move(Motion::WordLeft));
            assert_eq!(content.cursor().position.column, 4);
            started.elapsed()
        });
        let fastest = tries.min().unwrap();
        assert!(fastest < Duration::from_secs(5), "it took {fastest:?}");
    }

    /// Replacing, undoing and redoing something on screen does not move the view
    /// (#137). If the shell rebuilt the editor's text instead of changing it in place,
    /// the view would jump to the top.
    #[test]
    fn rewrites_in_place_keep_the_scroll_position() {
        use crate::test_support::{file_read, read_as};
        use crate::{Message, Shell};
        use notepad_core as core;
        let text: String = (0..2_000).map(|i| format!("line {i}\n")).collect();
        let (mut shell, _) = Shell::new();
        let _ = shell.update(file_read("/tmp/scroll.txt", read_as(text)));
        let id = shell.core.active_doc().id;
        // What a frame does: the editor scrolls until a moved caret is visible.
        let frame = |shell: &mut Shell| {
            let editor = &mut shell.buffers.get_mut(id).0.get_mut().editor;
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
        shell.buffers.get_mut(id).move_to(Cursor {
            position: caret,
            selection: None,
        });
        let scrolled = frame(&mut shell);
        assert!(scrolled > 0.0, "the caret at line 1000 scrolled the view");

        // "line 995" is on screen, five lines above the caret.
        let _ = shell.update(Message::FindQueryChanged("line 995\n".into()));
        let _ = shell.update(Message::ReplaceQueryChanged("LINE 995\n".into()));
        for step in [
            Message::ReplaceAll,
            Message::Core(core::Message::Undo),
            Message::Core(core::Message::Redo),
        ] {
            let shown = format!("{step:?}");
            let _ = shell.update(step);
            assert_eq!(frame(&mut shell), scrolled, "the view moved after {shown}");
        }

        // Every line changes, so the edit goes from the first line to the last (#281, #344).
        let _ = shell.update(Message::FindQueryChanged("line".into()));
        let _ = shell.update(Message::ReplaceQueryChanged("row  ".into()));
        shell.buffers.get_mut(id).move_to(Cursor {
            position: caret,
            selection: None,
        });
        let scrolled = frame(&mut shell);
        for step in [
            Message::ReplaceAll,
            crate::test_support::text_op("UPPERCASE"),
            crate::test_support::text_op("Reverse Lines"),
        ] {
            let shown = format!("{step:?}");
            let _ = shell.update(step);
            assert_eq!(frame(&mut shell), scrolled, "the view moved after {shown}");
        }

        // A selection made from the bottom up keeps its caret at the top (#466).
        let upwards = Cursor {
            position: caret,
            selection: Some(Position {
                line: 1_100,
                column: 0,
            }),
        };
        shell.buffers.get_mut(id).move_to(upwards);
        for label in ["lowercase", "Reverse Lines"] {
            let _ = shell.update(crate::test_support::text_op(label));
            assert_eq!(frame(&mut shell), scrolled, "the view moved after {label}");
            assert_eq!(shell.buffers.get(id).cursor(), upwards, "after {label}");
        }
        assert_eq!(
            shell.buffers.get(id).text(),
            shell.core.active_doc().content()
        );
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
            let rows = buffer.rows_of();
            let rows = |line: &iced_graphics::text::cosmic_text::BufferLine| rows(line);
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
        let content = content_of(&text);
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
    /// cosmic-text would lay out the lines on screen twice on every layout. Turning
    /// wrapping on gives the editor the width of the window again.
    #[test]
    fn without_wrapping_the_editor_does_not_get_narrower_and_wrapping_restores_its_width() {
        // One line far wider than the simulator's window of 1024 px, and enough short
        // lines to scroll it out of view.
        let text = format!("{}\n{}", "x".repeat(400), "short\n".repeat(200));
        let mut content = content_of(&text);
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
        assert_eq!(
            second, first,
            "without wrapping the editor never gets narrower again"
        );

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
    fn right_to_left_text_on_screen_brings_back_the_visible_width_without_wrapping() {
        // Line 0 is far wider than the simulator's window of 1024 px. The Hebrew line is
        // among short lines, well below the first screen.
        let text = format!(
            "{}\n{}\u{5e9}\u{5dc}\u{5d5}\u{5dd} \u{5e2}\u{5d5}\u{5dc}\u{5dd}\n{}",
            "x".repeat(400),
            "short\n".repeat(150),
            "short\n".repeat(60)
        );
        let mut content = content_of(&text);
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
            "the long left-to-right line must make the editor wider than the window ({ratcheted})"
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
            "with right-to-left text on screen the width is the visible one again, got {bounds:?}"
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

    // --- Where the text is after scrolling sideways (#228) ---

    /// The widget in a window, whose state is kept from one step to the
    /// next, as in the app.
    struct Window {
        content: Content<iced::Renderer>,
        /// 400 px, unless a test changes it. No more than that is in the picture.
        width: f32,
        /// 200 px, unless a test changes it. No more than that is in the picture.
        height: f32,
        line_numbers: bool,
        wrapping: Wrapping,
        text_size: f32,
        /// The offsets of the brackets without a partner.
        lone_brackets: Vec<usize>,
        cache: iced_test::runtime::user_interface::Cache,
        renderer: iced::Renderer,
    }

    impl Window {
        const SELECTION: Color = Color::from_rgb(1.0, 0.0, 0.0);

        fn new(text: &str) -> Self {
            Self {
                content: content_of(text),
                width: 400.0,
                height: 200.0,
                line_numbers: true,
                wrapping: Wrapping::None,
                text_size: 16.0,
                lone_brackets: Vec::new(),
                cache: Default::default(),
                renderer: iced::Renderer::new(iced::Font::DEFAULT, Pixels(16.0)),
            }
        }

        /// Lays out the widget and calls `step` with it. Then performs the actions that
        /// the widget has sent, and returns how many there were.
        fn run(
            &mut self,
            step: impl FnOnce(
                &mut iced_test::runtime::UserInterface<'_, Action, iced::Theme, iced::Renderer>,
                &mut iced::Renderer,
                &mut Vec<Action>,
            ),
        ) -> usize {
            let line_starts = self.content.line_starts();
            let element: Element<'_, Action, iced::Theme, iced::Renderer> =
                text_editor(&self.content)
                    .lone_brackets(LoneBrackets {
                        offsets: &self.lone_brackets,
                        line_starts: &line_starts,
                        ..LoneBrackets::default()
                    })
                    .line_numbers(self.line_numbers)
                    .wrapping(self.wrapping)
                    .size(self.text_size)
                    .height(Length::Fill)
                    .on_action(|action| action)
                    .style(|theme, status| Style {
                        selection: Self::SELECTION,
                        ..default(theme, status)
                    })
                    .into();
            let mut ui = iced_test::runtime::UserInterface::build(
                element,
                Size::new(self.width, self.height),
                std::mem::take(&mut self.cache),
                &mut self.renderer,
            );
            let mut actions = Vec::new();
            step(&mut ui, &mut self.renderer, &mut actions);
            self.cache = ui.into_cache();
            let sent = actions.len();
            for action in actions {
                self.content.perform(action);
            }
            sent
        }

        /// Sends the events of the mouse, each with the place of the pointer. Returns how
        /// many actions the editor got.
        fn mouse(&mut self, events: &[(mouse::Event, Point)]) -> usize {
            self.run(|ui, renderer, actions| {
                for &(event, at) in events {
                    let cursor = mouse::Cursor::Available(at);
                    let clipboard = &mut clipboard::Null;
                    let _ = ui.update(&[Event::Mouse(event)], cursor, renderer, clipboard, actions);
                }
            })
        }

        /// Presses the left button at `from` and lets go of it at `to`. Returns how many
        /// actions the editor got.
        fn drag(&mut self, from: Point, to: Point) -> usize {
            self.mouse(&[
                (mouse::Event::ButtonPressed(mouse::Button::Left), from),
                (mouse::Event::CursorMoved { position: to }, to),
                (mouse::Event::ButtonReleased(mouse::Button::Left), to),
            ])
        }

        /// Presses a key that types nothing.
        fn press(&mut self, key: keyboard::Key, modifiers: keyboard::Modifiers) {
            let pressed = Event::Keyboard(keyboard::Event::KeyPressed {
                modified_key: key.clone(),
                key,
                physical_key: key::Physical::Unidentified(key::NativeCode::Unidentified),
                location: keyboard::Location::Standard,
                modifiers,
                text: None,
                repeat: false,
            });
            self.run(|ui, renderer, actions| {
                let cursor = mouse::Cursor::Unavailable;
                let _ = ui.update(&[pressed], cursor, renderer, &mut clipboard::Null, actions);
            });
        }

        /// What the pointer looks like at `position`.
        fn pointer_at(&mut self, position: Point) -> mouse::Interaction {
            let mut pointer = mouse::Interaction::None;
            self.run(|ui, renderer, actions| {
                let cursor = mouse::Cursor::Available(position);
                let (state, _) = ui.update(&[], cursor, renderer, &mut clipboard::Null, actions);
                if let iced_test::runtime::user_interface::State::Updated {
                    mouse_interaction,
                    ..
                } = state
                {
                    pointer = mouse_interaction;
                }
            });
            pointer
        }

        /// Turns the wheel down by `steps` of four lines each, or up if `steps` is negative.
        fn wheel(&mut self, steps: f32) {
            let delta = mouse::ScrollDelta::Lines { x: 0.0, y: -steps };
            let wheel = mouse::Event::WheelScrolled { delta };
            self.mouse(&[(wheel, Point::new(200.0, 20.0))]);
        }

        /// Drags the handle of the bottom scrollbar from the left end until the pointer is
        /// at `x`.
        fn scroll_sideways(&mut self, x: f32) {
            self.scroll_sideways_from(48.0, x);
        }

        /// Drags the handle of the bottom scrollbar, which must be at `from`, to `to`.
        fn scroll_sideways_from(&mut self, from: f32, to: f32) {
            let sent = self.drag(Point::new(from, 194.0), Point::new(to, 194.0));
            assert_eq!(sent, 0, "the pointer missed the handle and hit the text");
        }

        /// Tells the widget that a frame is due, and draws it if `draw` is set, which takes
        /// much longer. Returns where the popup of an input method opens.
        fn next_frame(&mut self, draw: bool) -> Option<Rectangle> {
            self.frame_at(Instant::now(), draw)
        }

        /// The same for a frame that is due at `time`.
        fn frame_at(&mut self, time: Instant, draw: bool) -> Option<Rectangle> {
            let mut popup = None;
            self.run(|ui, renderer, actions| {
                let redraw = Event::Window(window::Event::RedrawRequested(time));
                let cursor = mouse::Cursor::Unavailable;
                let (state, _) =
                    ui.update(&[redraw], cursor, renderer, &mut clipboard::Null, actions);
                if let iced_test::runtime::user_interface::State::Updated {
                    input_method: InputMethod::Enabled { cursor, .. },
                    ..
                } = state
                {
                    popup = Some(cursor);
                }
                if draw {
                    let style = renderer::Style::default();
                    ui.draw(renderer, &iced::Theme::Light, &style, cursor);
                }
            });
            popup
        }

        /// Draws a frame. Returns from which x to which x the selection reaches in the
        /// picture, and where the popup of an input method opens.
        fn frame(&mut self) -> (Option<(usize, usize)>, Option<Rectangle>) {
            use iced_core::renderer::Headless;
            let popup = self.next_frame(true);
            let picture = self
                .renderer
                .screenshot(Size::new(400, 200), 1.0, Color::WHITE);
            let xs = || {
                let selected = Self::SELECTION.into_rgba8();
                let pixels = picture.as_chunks::<4>().0.iter().enumerate();
                pixels.filter_map(move |(i, pixel)| (*pixel == selected).then_some(i % 400))
            };
            (xs().min().zip(xs().max()), popup)
        }

        /// In the next frame: where the caret, or the start of the selection, is in the
        /// window, and where the text begins. The editor needs the focus. While the caret is
        /// out of sight, both are where the text begins, because the popup opens there.
        fn caret_and_text(&mut self) -> (f32, f32) {
            let popup = self.next_frame(false);
            let popup = popup.expect("the editor has the focus");
            let internal = self.content.0.borrow();
            let selected = internal.selection_bounds().map(|ends| {
                let first = internal.editor.selected_rows(ends).next();
                first.expect("a selected row is on screen").x
            });
            let caret = internal.editor.caret().map(|caret| caret.x);
            let in_text = selected.or(caret).unwrap_or(0.0);
            (popup.x, popup.x - in_text)
        }
    }

    /// While the app is busy, several movements of the pointer arrive before the editor has
    /// scrolled. They lead where the last one alone leads, and not further (#532).
    #[test]
    fn movements_on_the_scrollbar_that_arrive_together_are_not_added_up() {
        let text = "line\n".repeat(3_000);
        let scrolled_to = |ys: &[f32]| {
            let mut window = Window::new(&text);
            window.next_frame(false);
            let pressed = mouse::Event::ButtonPressed(mouse::Button::Left);
            let mut events = vec![(pressed, Point::new(396.0, 10.0))];
            events.extend(ys.iter().map(|&y| {
                let at = Point::new(396.0, y);
                (mouse::Event::CursorMoved { position: at }, at)
            }));
            window.mouse(&events);
            let internal = window.content.0.borrow();
            internal.editor.scroll_top()
        };
        let line = 16.0 * 1.3;
        for ys in [&[20.0, 30.0, 40.0, 50.0, 60.0][..], &[100.0, 50.0, 12.0]] {
            let together = scrolled_to(ys);
            let last = scrolled_to(&ys[ys.len() - 1..]);
            assert!(
                (together - last).abs() <= line,
                "{ys:?}: {together} in one go, {last} for the last alone"
            );
        }
    }

    /// With the handle of the scrollbar on the right at the bottom, the last row is in view
    /// as a whole, at any height of the window (#715).
    #[test]
    fn dragging_the_scrollbar_to_the_bottom_shows_the_whole_last_row() {
        let line = 16.0 * 1.3;
        for height in (200..222).step_by(3) {
            let mut window = Window::new(&format!("{}end", "line\n".repeat(2_999)));
            window.height = height as f32;
            window.next_frame(false);
            let sent = window.drag(Point::new(396.0, 10.0), Point::new(396.0, 1_000.0));
            assert_eq!(sent, 1, "the pointer missed the handle and hit the text");
            window.next_frame(false);
            let internal = window.content.0.borrow();
            let view = internal.editor.bounds().height;
            let below = 3_000.0 * line - internal.editor.scroll_top() - view;
            assert!(
                below < 0.5,
                "{height}: {below} px of the text are below the view"
            );
        }
    }

    /// When the text area gets lower, a caret that was in view stays in view, also if the end
    /// of the text then does not (#724).
    #[test]
    fn a_lower_text_area_does_not_push_the_caret_out_at_the_top() {
        let text = format!("{}end", "a line of the log\n".repeat(9));
        for wrapping in [Wrapping::None, Wrapping::Word] {
            for line in [0, 3] {
                let mut window = Window::new(&text);
                window.height = 300.0;
                window.wrapping = wrapping;
                window.next_frame(false);
                for _ in 0..line {
                    window.content.perform(Action::Move(Motion::Down));
                }
                window.next_frame(false);
                window.height = 60.0;
                window.next_frame(false);
                let internal = window.content.0.borrow();
                let editor = &internal.editor;
                let case = format!("{wrapping:?}, line {line}");
                assert_eq!(
                    editor.rows_to_caret(),
                    0,
                    "{case}: the caret is out of view"
                );
                // As far down as that allows, by whole rows.
                let top = editor.vertical_extent().scroll_top;
                let spare = line as f32 * editor.line_height() - top;
                let range = -0.5..editor.line_height();
                assert!(range.contains(&spare), "{case}: scrolled {top} px");
            }
        }
    }

    /// When the text area gets lower, as when a message appears above it, the end of the
    /// text stays in view if it was in view (#724). Otherwise the view does not move.
    #[test]
    fn the_end_of_the_text_stays_in_view_when_the_text_area_gets_lower() {
        let text = format!("{}end", "a line of the log\n".repeat(99));
        let view = |window: &Window| {
            let internal = window.content.0.borrow();
            let editor = &internal.editor;
            let extent = editor.vertical_extent();
            let below = extent.content_height - extent.scroll_top - editor.bounds().height;
            (extent.scroll_top, below)
        };
        for wrapping in [Wrapping::None, Wrapping::Word] {
            let mut window = Window::new(&text);
            window.wrapping = wrapping;
            window.next_frame(false);
            window.content.perform(Action::Move(Motion::DocumentEnd));
            window.next_frame(false);
            assert!(view(&window).1 < 0.5, "the end is not in view");
            window.height = 150.0;
            window.next_frame(false);
            let below = view(&window).1;
            assert!(below < 0.5, "{wrapping:?}: {below} px are below the view");

            // The caret is not in view, and the end is.
            window.content.perform(Action::Move(Motion::DocumentStart));
            window.next_frame(false);
            window.content.perform(Action::Scroll { lines: 1_000 });
            window.next_frame(false);
            window.height = 130.0;
            window.next_frame(false);
            let below = view(&window).1;
            assert!(below < 0.5, "{wrapping:?}: {below} px are below the view");

            window.content.perform(Action::Scroll { lines: -10 });
            window.next_frame(false);
            let (before, _) = view(&window);
            window.height = 100.0;
            window.next_frame(false);
            assert_eq!(view(&window).0, before, "{wrapping:?}: the view moved");
        }
    }

    impl Window {
        /// Presses or lets go of the modifier keys.
        fn hold(&mut self, modifiers: keyboard::Modifiers) {
            let event = Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers));
            self.run(|ui, renderer, actions| {
                let cursor = mouse::Cursor::Unavailable;
                let _ = ui.update(&[event], cursor, renderer, &mut clipboard::Null, actions);
            });
        }

        fn click(&mut self, at: Point) {
            self.drag(at, at);
        }

        fn caret_position(&self) -> Position {
            self.content.cursor().position
        }
    }

    /// Shift and a click select from the caret to the pointer (#249).
    #[test]
    fn shift_and_a_click_select_from_the_caret_to_the_pointer() {
        let mut window = Window::new("one two three\nfour five six");
        window.line_numbers = false;
        window.click(Point::new(6.0, 15.0));
        window.hold(keyboard::Modifiers::SHIFT);
        window.click(Point::new(390.0, 36.0));
        let all = window.content.selection().expect("a selection");
        assert_eq!(all, "one two three\nfour five six");
        // A second click goes on from the same place, and selects no word.
        window.click(Point::new(390.0, 15.0));
        assert_eq!(window.content.selection().as_deref(), Some("one two three"));
        window.hold(keyboard::Modifiers::empty());
        window.click(Point::new(390.0, 15.0));
        assert_eq!(window.content.selection(), None);
    }

    /// A drag past an edge of the text scrolls on and keeps selecting, up, down, and
    /// sideways (#249).
    #[test]
    fn a_drag_past_an_edge_scrolls_on_and_selects() {
        let line = "word ".repeat(100);
        let mut window = Window::new(&format!("{line}\n").repeat(100));
        window.line_numbers = false;
        window.next_frame(false);
        let pressed = mouse::Event::ButtonPressed(mouse::Button::Left);
        let from = Point::new(100.0, 100.0);
        window.mouse(&[(pressed, from)]);
        // One clock for all frames: the widget keeps the time at which it scrolls on.
        let mut time = Instant::now() + Duration::from_secs(1);
        let mut drag_to = |window: &mut Window, to: Point| {
            let moved = mouse::Event::CursorMoved { position: to };
            window.mouse(&[(moved, to)]);
            for _ in 0..40 {
                time += Duration::from_millis(100);
                window.frame_at(time, false);
            }
        };
        let scrolled = |window: &Window| {
            let internal = window.content.0.borrow();
            (internal.editor.scroll_top(), internal.horizontal_offset)
        };

        drag_to(&mut window, Point::new(100.0, 260.0));
        let (down, _) = scrolled(&window);
        assert!(down > 200.0, "it scrolled {down} down");
        assert!(window.caret_position().line > 15);

        drag_to(&mut window, Point::new(460.0, 100.0));
        let (_, right) = scrolled(&window);
        assert!(right > 200.0, "it scrolled {right} to the right");
        assert!(window.caret_position().column > 60);

        drag_to(&mut window, Point::new(-300.0, 100.0));
        assert_eq!(scrolled(&window).1, 0.0);
        drag_to(&mut window, Point::new(100.0, -60.0));
        assert!(scrolled(&window).0 < down);

        // After the button is let go, nothing moves on.
        let released = mouse::Event::ButtonReleased(mouse::Button::Left);
        window.mouse(&[(released, Point::new(100.0, -60.0))]);
        let before = scrolled(&window);
        window.frame_at(Instant::now() + Duration::from_secs(60), false);
        assert_eq!(scrolled(&window), before);
    }

    /// The wheel with Shift, and a sideways wheel, scroll sideways (#249).
    #[test]
    fn the_wheel_scrolls_sideways_with_shift_or_if_it_is_a_sideways_one() {
        let mut window = Window::new(&format!("{}\n", "word ".repeat(100)).repeat(100));
        window.next_frame(false);
        let turn = |window: &mut Window, x, y| {
            let delta = mouse::ScrollDelta::Lines { x, y };
            let wheel = mouse::Event::WheelScrolled { delta };
            window.mouse(&[(wheel, Point::new(200.0, 20.0))]);
            window.next_frame(false);
            let internal = window.content.0.borrow();
            (internal.editor.scroll_top(), internal.horizontal_offset)
        };
        let (top, right) = turn(&mut window, -1.0, 0.0);
        assert!(
            top == 0.0 && right > 0.0,
            "a sideways wheel: {top}, {right}"
        );
        assert_eq!(turn(&mut window, 1.0, 0.0), (0.0, 0.0));
        window.hold(keyboard::Modifiers::SHIFT);
        let (top, right) = turn(&mut window, 0.0, -1.0);
        assert!(top == 0.0 && right > 0.0, "Shift: {top}, {right}");
        assert_eq!(turn(&mut window, 0.0, 10.0), (0.0, 0.0));
        window.hold(keyboard::Modifiers::empty());
        assert!(turn(&mut window, 0.0, -1.0).0 > 0.0);
    }

    /// A touchpad sends both directions in one event. Only the larger one counts (#249).
    #[test]
    fn a_touchpad_scrolls_in_one_direction_at_a_time() {
        let mut window = Window::new(&format!("{}\n", "word ".repeat(100)).repeat(100));
        window.next_frame(false);
        let turn = |window: &mut Window, x, y| {
            let delta = mouse::ScrollDelta::Pixels { x, y };
            let wheel = mouse::Event::WheelScrolled { delta };
            window.mouse(&[(wheel, Point::new(200.0, 20.0))]);
            window.next_frame(false);
            let internal = window.content.0.borrow();
            (internal.editor.scroll_top(), internal.horizontal_offset)
        };
        let (top, right) = turn(&mut window, -3.0, -40.0);
        assert!(top > 0.0 && right == 0.0, "mostly down: {top}, {right}");
        let (below, right) = turn(&mut window, -40.0, -3.0);
        assert!(
            below == top && right > 0.0,
            "mostly sideways: {below}, {right}"
        );
    }

    /// Dragging selects the text under the pointer, also when the lines on screen need
    /// less scrolling than the last position of the scrollbar (#228). The text is then
    /// drawn further to the right than that position says.
    #[test]
    fn dragging_after_scrolling_sideways_selects_what_is_drawn_under_the_pointer() {
        // One line far wider than the window, then short ones, then some that are only a
        // little wider than the window.
        let text = format!(
            "{}\n{}{}",
            "x".repeat(2_000),
            "short, and not too short\n".repeat(100),
            "a line that is just a little wider than the window of this test\n".repeat(100),
        );
        for (rows, wrapping) in [
            (0, Wrapping::None),
            (50, Wrapping::None),
            (150, Wrapping::None),
            // The scrollbar is gone, but not its last position.
            (50, Wrapping::Word),
        ] {
            let mut window = Window::new(&text);
            window.scroll_sideways(300.0);
            window.content.perform(Action::Scroll { lines: rows });
            window.wrapping = wrapping;

            window.drag(Point::new(80.0, 15.0), Point::new(180.0, 15.0));
            let (selection, _) = window.frame();
            let (left, right) = selection
                .unwrap_or_else(|| panic!("nothing selected, {rows} rows down, {wrapping:?}"));
            assert!(
                left.abs_diff(80) < 10 && right.abs_diff(180) < 10,
                "dragged from 80 to 180, {rows} rows down, {wrapping:?}, \
                 but the selection is drawn from {left} to {right}"
            );
        }
    }

    /// The pointer is a hand over the handle of the bottom scrollbar, and only there. The
    /// handle has to be where it was dragged to (#228).
    #[test]
    fn the_pointer_is_a_hand_over_the_handle_of_the_bottom_scrollbar() {
        let mut window = Window::new(&"x".repeat(2_000));
        window.scroll_sideways(200.0);
        for (x, pointer) in [
            (48.0, mouse::Interaction::Text),
            (200.0, mouse::Interaction::Grab),
        ] {
            assert_eq!(window.pointer_at(Point::new(x, 194.0)), pointer, "at {x}");
        }
    }

    /// With wrapping on, the place of the handle of the right scrollbar depends on every line.
    /// Only a pointer that is as far right as the bar may ask for it (#670).
    #[test]
    fn moving_the_pointer_walks_no_lines() {
        let mut window = Window::new(&"a line\n".repeat(200_000));
        window.wrapping = Wrapping::Word;
        for (x, pointer) in [
            (392.0, mouse::Interaction::Text),
            (393.0, mouse::Interaction::Grab),
        ] {
            assert_eq!(window.pointer_at(Point::new(x, 10.0)), pointer, "at {x}");
        }

        window.run(|ui, renderer, actions| {
            let started = Instant::now();
            for i in 0..10_000 {
                let position = Point::new(100.0 + (i % 200) as f32, 100.0);
                let moved = Event::Mouse(mouse::Event::CursorMoved { position });
                let cursor = mouse::Cursor::Available(position);
                let _ = ui.update(&[moved], cursor, renderer, &mut clipboard::Null, actions);
                // Looked at after each movement, because all of them could take minutes.
                let took = started.elapsed();
                assert!(took < Duration::from_secs(5), "{i} movements took {took:?}");
            }
        });
    }

    /// The scrollbar at the bottom leaves the letters of the last row and the border of the
    /// editor free. It may only touch the gap below the letters (#285).
    #[test]
    fn the_bottom_scrollbar_does_not_cover_the_last_row() {
        let mut window = Window::new(&("short\n".repeat(50) + &"x".repeat(2_000)));
        let click = Point::new(80.0, 15.0);
        window.drag(click, click);
        window.content.perform(Action::Move(Motion::DocumentEnd));
        window.content.perform(Action::Move(Motion::Home));
        let caret = window.next_frame(false).expect("the editor has the focus");
        let bottom = caret.y + caret.height;
        assert!(bottom < 195.1, "the last row goes on to {bottom}");
        // The handle begins right under the caret.
        let x = caret.x + 5.0;
        for (y, pointer) in [
            (caret.y + 0.88 * caret.height, mouse::Interaction::Text),
            (196.0, mouse::Interaction::Grab),
            // The border of the editor.
            (199.0, mouse::Interaction::Text),
        ] {
            assert_eq!(window.pointer_at(Point::new(x, y)), pointer, "at {y}");
        }
    }

    /// The popup of an input method opens at the caret, also after scrolling sideways
    /// (#228).
    #[test]
    fn the_input_method_opens_at_the_caret_after_scrolling_sideways() {
        let mut window = Window::new(&"x".repeat(2_000));
        window.scroll_sideways(200.0);
        let click = Point::new(180.0, 15.0);
        window.drag(click, click);
        let (_, popup) = window.frame();
        let popup = popup.expect("the click gave the editor the focus");
        assert!(
            (popup.x - click.x).abs() < 10.0 && popup.contains(Point::new(popup.x, click.y)),
            "clicked at {click:?}, but the popup is for a caret at {popup:?}"
        );

        // The view follows the caret, and the popup is right in that same frame.
        window.content.perform(Action::Move(Motion::Home));
        let (_, popup) = window.frame();
        let x = popup.expect("the editor still has the focus").x;
        assert!(
            (0.0..60.0).contains(&x),
            "the caret is at the start of the line, but the popup is at {x}"
        );
    }

    /// After scrolling sideways, a click on a line number goes to the start of the row and
    /// shows it, also if the hand moves a little. A right-click there and a click below the
    /// editor leave the view alone. At the edge of the text, when there are no line numbers, a
    /// click takes the character there (#318).
    #[test]
    fn a_click_on_a_line_number_goes_to_the_start_of_the_row() {
        for moved_by in [0.0, 2.0] {
            let mut window = Window::new(&"x".repeat(2_000));
            let click = Point::new(180.0, 15.0);
            window.drag(click, click);
            let (_, start) = window.caret_and_text();
            window.scroll_sideways(200.0);
            let (_, away) = window.caret_and_text();
            for (button, y, x) in [
                (mouse::Button::Right, 15.0, 100.0),
                (mouse::Button::Left, 230.0, 140.0),
            ] {
                let at = Point::new(10.0, y);
                window.mouse(&[(mouse::Event::ButtonPressed(button), at)]);
                // The click outside takes the focus away, and one in the text brings it back.
                window.drag(Point::new(x, 15.0), Point::new(x, 15.0));
                let (_, text) = window.caret_and_text();
                let what = format!("{button:?} at {at}");
                assert!(begins_at(text, away), "{what}: from {away} to {text}");
            }
            window.drag(Point::new(10.0, 15.0), Point::new(10.0 + moved_by, 15.0));
            let cursor = window.content.cursor();
            assert_eq!((cursor.position.line, cursor.position.column), (0, 0));
            assert_eq!(window.content.selection(), None, "moved by {moved_by}");
            let (_, text) = window.caret_and_text();
            assert!(begins_at(text, start), "the text begins at {text}");
        }

        let mut window = Window::new(&"x".repeat(2_000));
        window.line_numbers = false;
        window.scroll_sideways_from(10.0, 100.0);
        let click = Point::new(3.0, 15.0);
        window.drag(click, click);
        let column = window.content.cursor().position.column;
        assert!(column > 100, "the click went to column {column}");
    }

    /// A selected line break shows as a block at the end of its line, so that a selected
    /// empty line can be seen (#374). In a wrapped line it is in the last row, and in a line
    /// that runs from right to left it is on the left.
    #[test]
    fn a_selected_line_break_shows_at_the_end_of_its_line() {
        use iced_core::renderer::Headless;
        let wrapped = "word ".repeat(30) + "end";
        for line in ["", "ab", &wrapped, HEB] {
            let mut window = Window::new(&format!("above\n{line}\nbelow"));
            window.line_numbers = false;
            window.wrapping = Wrapping::Word;
            let mut selected = |from: (usize, usize), to: (usize, usize)| {
                let place = |(line, column)| Position { line, column };
                window.content.move_to(Cursor {
                    position: place(to),
                    selection: Some(place(from)),
                });
                window.next_frame(true);
                let picture = window
                    .renderer
                    .screenshot(Size::new(400, 200), 1.0, Color::WHITE);
                let pixels = picture.as_chunks::<4>().0.iter().enumerate();
                let red = Window::SELECTION.into_rgba8();
                pixels
                    .filter(|(_, pixel)| **pixel == red)
                    .map(|(i, _)| (i % 400, i / 400))
                    .collect::<std::collections::BTreeSet<_>>()
            };
            let text_only = selected((1, 0), (1, line.len()));
            let down = selected((1, 0), (2, 0));
            assert_eq!(down, selected((2, 0), (1, 0)), "{line:?} from below");

            // The block is what the line break adds. The padding is 5 px, a row 20.8 px.
            let block = || down.difference(&text_only);
            let left = block().map(|(x, _)| *x).min().expect("a block") as f32 - 5.0;
            let right = block().map(|(x, _)| x + 1).max().unwrap() as f32 - 5.0;
            let top = block().map(|(_, y)| *y).min().unwrap() as f32 - 5.0;
            let bottom = block().map(|(_, y)| y + 1).max().unwrap() as f32 - 5.0;
            let editor = &window.content.0.borrow().editor;
            let last = line.char_indices().next_back();
            let last = last.and_then(|(column, _)| editor.glyph_bounds(1, column));
            let (x, y, width) = last.unwrap_or((0.0, 20.8, 0.0));
            let begins = if line == HEB {
                x - right
            } else {
                left - x - width
            };
            assert!(
                begins.abs() < 1.5,
                "{line:?}: {begins} px away from the text"
            );
            assert!(
                (8.0..11.0).contains(&(right - left)),
                "{line:?}: {left}..{right}"
            );
            assert!((top - y).abs() < 1.5, "{line:?}: at {top} and not at {y}");
            assert!(
                (bottom - top - 20.8).abs() < 2.0,
                "{line:?}: {top}..{bottom}"
            );
        }
    }

    // --- Selecting a word or a line with the mouse (#307, #322) ---

    /// A double-click selects the word under the pointer and no other, also at the edge of
    /// the word (#307). Shift and an arrow key then go on from its end by letters, and with
    /// Ctrl by words (#311).
    #[test]
    fn a_double_click_selects_only_the_word_it_touches() {
        for column in [10, 12, 15] {
            let mut content = content_of("The quick brown fox");
            put_caret(&mut content, 0, column);
            content.perform(Action::SelectWord);
            assert_eq!(content.selection().as_deref(), Some("brown"), "at {column}");
            for (motion, selected) in [
                (Motion::Right, "brown "),
                (Motion::Left, "brown"),
                (Motion::Left, "brow"),
                (Motion::WordRight, "brown"),
                (Motion::WordRight, "brown fox"),
            ] {
                content.perform(Action::Select(motion));
                let now = content.selection();
                assert_eq!(now.as_deref(), Some(selected), "at {column}, {motion:?}");
            }
        }
        // Where no word is, it is the text up to the words beside it, also by letters.
        let mut content = content_of("one ++ two");
        put_caret(&mut content, 0, 5);
        content.perform(Action::SelectWord);
        assert_eq!(content.selection().as_deref(), Some("one ++ two"));
        content.perform(Action::Select(Motion::Left));
        assert_eq!(content.selection().as_deref(), Some("one ++ tw"));
    }

    /// A double or triple click on an empty line selects nothing. With an empty selection,
    /// Ctrl+C would empty the clipboard, and the next Backspace would delete nothing (#322).
    #[test]
    fn a_double_click_on_an_empty_line_selects_nothing() {
        for select in [Action::SelectWord, Action::SelectLine] {
            let mut content = content_of("one\n\ntwo");
            put_caret(&mut content, 1, 0);
            content.perform(select.clone());
            assert_eq!(content.selection(), None, "{select:?}");
            assert_eq!(content.cursor().selection, None, "{select:?}");
            content.perform(Action::Edit(Edit::Backspace));
            assert_eq!(content.text(), "one\ntwo", "{select:?}");
        }
    }

    // --- A key shows the caret (#284, #365) ---

    /// With this key, Home and End go to the start and the end of the text.
    const JUMP: keyboard::Modifiers = if cfg!(target_os = "macos") {
        keyboard::Modifiers::ALT
    } else {
        keyboard::Modifiers::CTRL
    };

    /// A key that acts at the caret brings it back into view, up and down and sideways, also
    /// if the caret cannot go any further, or if Delete leaves it where it is (#284, #365).
    /// Copying does not.
    #[test]
    fn a_key_that_does_not_move_the_caret_brings_it_into_view_too() {
        use key::Named::{ArrowDown, ArrowLeft, ArrowRight, ArrowUp, Backspace, Delete, End, Home};
        use keyboard::{Key, Modifiers};
        let (start, end) = (Motion::DocumentStart, Motion::DocumentEnd);
        let (plain, shift) = (Modifiers::empty(), Modifiers::SHIFT);
        for line_numbers in [true, false] {
            let mut window = Window::new(long_line("word").repeat(100).trim_end());
            window.line_numbers = line_numbers;
            let click = Point::new(80.0, 15.0);
            window.drag(click, click);
            let (_, edge) = window.caret_and_text();
            // Whether the caret is in view, also while something is selected.
            let in_view = |window: &mut Window| {
                let (_, text) = window.caret_and_text();
                let editor = &window.content.0.borrow().editor;
                let Position { line, column } = editor.cursor().position;
                let place = match column.checked_sub(1) {
                    Some(before) => {
                        let glyph = editor.glyph_bounds(line, before);
                        glyph.map(|(x, y, width)| (x + width, y))
                    }
                    None => editor.glyph_bounds(line, column).map(|(x, y, _)| (x, y)),
                };
                // The text area is 5 px away from the edges of the window.
                let height = 200.0 - 10.0 - editor.line_height();
                place.is_some_and(|(x, y)| {
                    (edge - 0.1..392.0).contains(&(text + x)) && (-0.1..=height + 0.1).contains(&y)
                })
            };
            for (at, key, modifiers) in [
                (start, Home, JUMP),
                (start, Home, JUMP | shift),
                (start, ArrowLeft, plain),
                (start, ArrowUp, plain),
                (start, Backspace, plain),
                (start, Delete, plain),
                (end, End, JUMP),
                (end, End, JUMP | shift),
                (end, ArrowRight, plain),
                (end, ArrowDown, plain),
                (end, Delete, plain),
            ] {
                let what = format!("{key:?} with {modifiers:?}, line numbers: {line_numbers}");
                let (other, wheel, handle) = match at {
                    Motion::DocumentStart => (end, 10.0, (60.0, 300.0)),
                    _ => (start, -10.0, (380.0, 150.0)),
                };
                window.content.perform(Action::Move(other));
                window.content.perform(if modifiers.shift() {
                    Action::Select(at)
                } else {
                    Action::Move(at)
                });
                let caret = window.content.cursor();
                for (up_and_down, sideways) in [(true, false), (false, true)] {
                    assert!(in_view(&mut window), "before {what}");
                    if up_and_down {
                        window.wheel(wheel);
                    }
                    if sideways {
                        window.scroll_sideways_from(handle.0, handle.1);
                    }
                    window.press(Key::Character("c".into()), Modifiers::COMMAND);
                    assert!(!in_view(&mut window), "{what}: Ctrl+C has scrolled back");
                    window.press(Key::Named(key), modifiers);
                    assert!(in_view(&mut window), "after {what}, sideways: {sideways}");
                    assert_eq!(window.content.cursor(), caret, "{what} moved the caret");
                }
            }
        }
    }

    /// A key puts the caret on no other row than the one it goes to. This is about rows that
    /// end without a blank, where the end of one and the start of the next are the same place
    /// in the text (#284).
    #[test]
    fn showing_the_caret_does_not_take_it_to_another_row() {
        use key::Named::{ArrowDown, Home};
        use keyboard::{Key, Modifiers};
        for modifiers in [Modifiers::empty(), Modifiers::SHIFT] {
            let mut window = Window::new(&"ab-".repeat(1_000));
            window.wrapping = Wrapping::Word;
            let click = Point::new(80.0, 15.0);
            window.drag(click, click);
            window.next_frame(false);
            window.press(Key::Named(Home), Modifiers::empty());
            window.next_frame(false);
            // Far beyond the last row that is in view at first.
            for row in 1..=30 {
                let before = window.content.cursor().position.column;
                window.press(Key::Named(ArrowDown), modifiers);
                window.next_frame(false);
                let after = window.content.cursor().position.column;
                assert!(
                    after > before,
                    "stuck at {before} in row {row}, {modifiers:?}"
                );
            }
        }
    }

    /// At the start or the end of a wrapped row, the same key once more moves neither the caret
    /// nor the view. After scrolling away, it brings that row back and not another one of the
    /// paragraph (#284). In rows that end without a blank, the end of one and the start of the
    /// next are the same place in the text. Of a selection, the row at its own side then counts.
    #[test]
    fn a_key_at_the_edge_of_a_wrapped_row_stays_there_and_shows_that_row() {
        use key::Named::{self, ArrowDown, ArrowUp, End, Home};
        use keyboard::{Key, Modifiers};
        let check = |word: &str, modifiers: Modifiers, arrow: Named, key: Named| {
            let what = format!("{key:?} after {arrow:?} with {modifiers:?} in {word:?}");
            let mut window = Window::new(&word.repeat(1_000));
            window.wrapping = Wrapping::Word;
            let click = Point::new(80.0, 15.0);
            window.drag(click, click);
            put_caret(&mut window.content, 0, 1_501);
            let press = |window: &mut Window, key| {
                window.press(Key::Named(key), modifiers);
                window.next_frame(false);
            };
            // More rows than are in view, so the caret ends up at the edge of the view.
            for _ in 0..12 {
                press(&mut window, arrow);
            }
            press(&mut window, key);
            let cursor = window.content.cursor();

            let is_behind_the_letter = if modifiers.shift() && word == "ab-" {
                arrow == ArrowDown
            } else {
                key == End
            };
            let letter = cursor.position.column - usize::from(is_behind_the_letter);
            let row = |window: &Window| {
                let editor = &window.content.0.borrow().editor;
                let (_, y, _) = editor.glyph_bounds(0, letter)?;
                // The text area is 5 px away from the edges of the window.
                let lowest = 200.0 - 10.0 - editor.line_height();
                (-0.1..=lowest + 0.1).contains(&y).then_some(y)
            };
            let before = row(&window);
            assert!(before.is_some(), "not in view after {what}");
            for steps in [0.0, -10.0, 10.0] {
                if steps != 0.0 {
                    window.wheel(steps);
                    window.next_frame(false);
                    assert_eq!(row(&window), None, "still in view, {what}");
                }
                for time in 1..=3 {
                    press(&mut window, key);
                    let what = format!("{what}, press {time}, {steps} steps away");
                    assert_eq!(window.content.cursor(), cursor, "{what}");
                    let row = row(&window);
                    assert!(row.is_some(), "not in view: {what}");
                    if steps == 0.0 {
                        assert_eq!(row, before, "the view moved: {what}");
                    }
                }
            }
        };
        for word in ["word ", "ab-"] {
            for modifiers in [Modifiers::empty(), Modifiers::SHIFT] {
                for arrow in [ArrowDown, ArrowUp] {
                    check(word, modifiers, arrow, Home);
                    check(word, modifiers, arrow, End);
                }
            }
        }
    }

    /// Delete brings back the row of the caret, and not only its paragraph, when the paragraph
    /// was scrolled away as a whole (#365). It has to be laid out again after the change. The
    /// lines in between have several rows each.
    #[test]
    fn delete_shows_the_row_of_the_caret_in_a_long_paragraph() {
        use keyboard::{Key, Modifiers, key::Named::Delete};
        let paragraph = "word ".repeat(1_000);
        let lines = ("line ".repeat(20) + "\n").repeat(100);
        for steps in [-60.0, 60.0] {
            let mut window = Window::new(&format!("{lines}{paragraph}\n{lines}"));
            window.wrapping = Wrapping::Word;
            let click = Point::new(80.0, 15.0);
            window.drag(click, click);
            put_caret(&mut window.content, 100, 2_001);
            window.next_frame(false);
            window.wheel(steps);
            window.next_frame(false);
            window.press(Key::Named(Delete), Modifiers::empty());
            window.next_frame(false);
            let editor = &window.content.0.borrow().editor;
            let letter = editor.glyph_bounds(100, 2_001);
            let (_, y, _) = letter.unwrap_or_else(|| panic!("out of view, {steps} steps away"));
            assert!((-0.1..170.0).contains(&y), "at {y}, {steps} steps away");
        }
    }

    /// A key moves the view by whole rows. In a window that has got lower than two rows, the
    /// caret's row may not fit in completely then. The view stops with a part of it, and does not
    /// go up and down forever (#284).
    #[test]
    fn a_key_shows_a_part_of_the_caret_where_whole_rows_do_not_fit() {
        use keyboard::{Key, Modifiers, key::Named::Home};
        for (rows, steps) in [(1.2, -5), (1.2, 5), (0.5, -5), (0.5, 5)] {
            let mut window = Window::new(&"word ".repeat(1_000));
            window.wrapping = Wrapping::Word;
            window.drag(Point::new(80.0, 10.0), Point::new(80.0, 10.0));
            let line_height = window.content.0.borrow().editor.line_height();
            // At the lower edge the row ends with the view, so at the upper one there is half a row.
            window.height = 10.0 + 5.5 * line_height;
            put_caret(&mut window.content, 0, 2_501);
            window.press(Key::Named(Home), Modifiers::empty());
            window.next_frame(false);
            window.height = 10.0 + rows * line_height;
            window.content.perform(Action::Scroll { lines: steps });
            window.next_frame(false);
            window.press(Key::Named(Home), Modifiers::empty());
            window.next_frame(false);
            let column = window.content.cursor().position.column;
            let editor = &window.content.0.borrow().editor;
            let row = editor.glyph_bounds(0, column);
            let top = row.map(|(_, y, _)| y / line_height);
            let what = format!("{rows} rows high, from {steps} rows away: {top:?}");
            assert!(top.is_some_and(|top| -1.0 < top && top < rows), "{what}");
        }
    }

    /// After a new font, language or theme, only the lines on screen are laid out again. A key
    /// shows the caret all the same, and the view then stands where it would stand without the
    /// change (#284, #365). The lines in between are not all laid out for that, which would take
    /// seconds in a large file.
    #[test]
    fn a_key_shows_the_caret_when_the_lines_in_between_are_not_laid_out() {
        use keyboard::{Key, Modifiers, key::Named};
        let text = ("word ".repeat(40) + "\n").repeat(100);
        for (key, modifiers, line, steps) in [
            (Named::Home, JUMP, 0, 200.0),
            (Named::End, JUMP, 100, -200.0),
            (Named::Delete, Modifiers::empty(), 50, 200.0),
            (Named::Delete, Modifiers::empty(), 50, -200.0),
        ] {
            let what = format!("{key:?} in line {line}, {steps} steps away");
            // Where the view is after the key, and how many lines are laid out.
            let view_after = |new_font: bool| {
                let mut window = Window::new(&text);
                window.wrapping = Wrapping::Word;
                window.height = 1_000.0;
                let click = Point::new(80.0, 15.0);
                window.drag(click, click);
                put_caret(&mut window.content, line, if line == 50 { 101 } else { 0 });
                window.next_frame(false);
                window.wheel(steps);
                window.next_frame(false);
                if new_font {
                    for font in [iced::Font::MONOSPACE, iced::Font::DEFAULT] {
                        window.renderer = iced::Renderer::new(font, Pixels(16.0));
                        window.next_frame(false);
                    }
                }
                window.press(Key::Named(key), modifiers);
                window.next_frame(false);
                let editor = &window.content.0.borrow().editor;
                assert_eq!(editor.rows_to_caret(), 0, "out of view: {what}, {new_font}");
                let buffer = editor.buffer();
                let lines = buffer.lines.iter();
                let laid_out = lines.filter(|line| line.layout_opt().is_some()).count();
                let scroll = buffer.scroll();
                ((scroll.line, scroll.vertical.round()), laid_out)
            };
            let (view, _) = view_after(false);
            let (view_after_a_new_font, laid_out) = view_after(true);
            assert_eq!(view_after_a_new_font, view, "{what}");
            assert!(laid_out < 30, "{laid_out} lines are laid out: {what}");
        }
    }

    /// One step of the wheel goes four rows, also through lines that are not laid out, as after
    /// a new font (#284). Only a longer way than the view is high skips them.
    #[test]
    fn a_step_of_the_wheel_goes_four_rows_after_a_new_font_too() {
        let mut window = Window::new(&("word ".repeat(40) + "\n").repeat(100));
        window.wrapping = Wrapping::Word;
        window.next_frame(false);
        window.wheel(50.0);
        window.next_frame(false);
        for font in [iced::Font::MONOSPACE, iced::Font::DEFAULT] {
            window.renderer = iced::Renderer::new(font, Pixels(16.0));
            window.next_frame(false);
        }
        // Where the line after the one at the top begins, in rows from the top.
        let line = window.content.0.borrow().editor.buffer().scroll().line + 1;
        let begins = |window: &Window| {
            let editor = &window.content.0.borrow().editor;
            let (_, y, _) = editor.glyph_bounds(line, 0)?;
            Some(y / editor.line_height())
        };
        let before = begins(&window).unwrap();
        window.wheel(-1.0);
        window.next_frame(false);
        let after = begins(&window);
        assert!(
            after.is_some_and(|after| (after - before - 4.0).abs() < 0.1),
            "from {before} to {after:?}"
        );
    }

    /// In a window lower than a row, a key brings back the caret as far as it fits (#284).
    #[test]
    fn a_key_shows_the_caret_in_a_window_lower_than_a_row() {
        use key::Named::{End, Home};
        use keyboard::{Key, Modifiers};
        // At the start of a row the top of the row is in view at first, and at the end of the
        // text the bottom of it.
        for (key, steps) in [(Home, 5.0), (Home, -5.0), (End, -5.0)] {
            for height in [20.0, 25.0] {
                let mut window = Window::new(&("word ".repeat(1_000) + "end"));
                window.wrapping = Wrapping::Word;
                window.height = height;
                window.drag(Point::new(80.0, 10.0), Point::new(80.0, 10.0));
                if key == Home {
                    put_caret(&mut window.content, 0, 2_001);
                } else {
                    window.content.perform(Action::Move(Motion::DocumentEnd));
                }
                window.next_frame(false);
                window.press(Key::Named(key), Modifiers::empty());
                window.next_frame(false);
                let letter = window.content.cursor().position.column - usize::from(key == End);
                window.wheel(steps);
                window.next_frame(false);
                for time in 1..=3 {
                    window.press(Key::Named(key), Modifiers::empty());
                    window.next_frame(false);
                    let what =
                        format!("{key:?}, height {height}, {steps} steps away, press {time}");
                    let editor = &window.content.0.borrow().editor;
                    let row = editor.glyph_bounds(0, letter);
                    let (_, y, _) = row.unwrap_or_else(|| panic!("not in view: {what}"));
                    let bottom = height - 10.0 - editor.line_height();
                    assert!((bottom - 1.1..=1.1).contains(&y), "at {y}: {what}");
                }
            }
        }
    }

    /// A long way with the wheel or the scrollbar, after the lines on screen were deleted and
    /// before the next frame. The view is still behind the last line then, and the app crashed
    /// (#284).
    #[test]
    fn scrolling_far_right_after_the_lines_on_screen_are_gone_shows_what_is_left() {
        for left in [0, 3] {
            for lines in [-50, 50] {
                let mut window = Window::new(&"x\n".repeat(1_000));
                let click = Point::new(80.0, 15.0);
                window.drag(click, click);
                window.next_frame(false);
                window.wheel(1_000.0);
                window.next_frame(false);
                put_caret(&mut window.content, left, 0);
                let to_the_end = Action::Select(Motion::DocumentEnd);
                for action in [to_the_end, Action::Edit(Edit::Delete)] {
                    window.content.perform(action);
                }
                window.content.perform(Action::Scroll { lines });
                window.next_frame(true);
                let top = window.content.0.borrow().editor.buffer().scroll();
                let what = format!("{left} lines left, {lines} lines scrolled");
                assert_eq!((top.line, top.vertical), (0, 0.0), "{what}");
            }
        }
    }

    /// Delete in a window so low that it shows no text, with the lines on screen selected and the
    /// caret far above them. The view stays behind the last line until there is room again, and
    /// the app crashed (#284).
    #[test]
    fn delete_in_a_window_without_room_for_text_shows_what_is_left_when_there_is_room() {
        use key::Named::{Delete, End, Home};
        use keyboard::{Key, Modifiers};
        for wrapping in [Wrapping::None, Wrapping::Word] {
            for height in [0.0, 9.0, 10.0, 15.0] {
                let mut window = Window::new(&"x\n".repeat(1_000));
                window.wrapping = wrapping;
                let click = Point::new(80.0, 15.0);
                window.drag(click, click);
                for (key, modifiers) in [(End, JUMP), (Home, JUMP | Modifiers::SHIFT)] {
                    window.press(Key::Named(key), modifiers);
                    window.next_frame(false);
                }
                window.wheel(1_000.0);
                window.next_frame(false);
                window.height = height;
                window.next_frame(false);
                window.press(Key::Named(Delete), Modifiers::empty());
                window.next_frame(true);
                window.height = 200.0;
                window.next_frame(true);
                let editor = &window.content.0.borrow().editor;
                let top = editor.buffer().scroll();
                let what = format!("{wrapping:?}, {height} px high");
                assert_eq!((top.line, top.vertical), (0, 0.0), "{what}");
                assert_eq!(editor.rows_to_caret(), 0, "{what}");
            }
        }
    }

    /// Many actions can arrive between two frames. Whatever they are, the app goes on, and
    /// afterwards a key still shows the caret (#284). The actions are random, but the same ones
    /// in each run.
    #[test]
    fn any_actions_between_two_frames_leave_a_view_that_can_show_the_caret() {
        use keyboard::{Key, key::Named};
        let mut state = 0x9E37_79BC_u64;
        let mut random = move |below: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % below as u64) as usize
        };
        for round in 0..60 {
            let text = ["x\n", "a\rb\r\nc\n\rd\n", "word word word word word word\n"][random(3)];
            let mut window = Window::new(&text.repeat(100));
            window.wrapping = [Wrapping::None, Wrapping::Word][random(2)];
            let click = Point::new(80.0, 15.0);
            window.drag(click, click);
            window.width = [60.0, 400.0][random(2)];
            // In every second round there is no room for text.
            window.height = [10.0, 200.0][round % 2];
            let mut done = Vec::new();
            for _ in 0..40 {
                let motion = [Motion::DocumentStart, Motion::DocumentEnd][random(2)];
                let lines = [-500, -60, -9, 9, 60, 500][random(6)];
                let font = [iced::Font::MONOSPACE, iced::Font::DEFAULT][random(2)];
                let action = match random(12) {
                    0 | 1 => Some(Action::Scroll { lines }),
                    2 | 3 => Some(Action::Edit(Edit::Delete)),
                    4 => Some(Action::Edit(Edit::Paste(Arc::new(
                        "p\n".repeat(random(200)),
                    )))),
                    5 | 6 => Some(Action::Select(motion)),
                    7 => Some(Action::Move(motion)),
                    8 => {
                        window.renderer = iced::Renderer::new(font, Pixels(16.0));
                        None
                    }
                    _ => {
                        window.next_frame(false);
                        None
                    }
                };
                done.push(format!("{action:?}"));
                let Some(action) = action else { continue };
                // As a key does it. The wheel does not ask for the caret.
                if !matches!(action, Action::Scroll { .. }) {
                    window.content.show_caret();
                }
                window.content.perform(action);
            }
            window.height = 200.0;
            for key in [Named::End, Named::Home] {
                window.press(Key::Named(key), JUMP);
                window.next_frame(false);
                let left = window.content.0.borrow().editor.rows_to_caret();
                assert_eq!(left, 0, "round {round}, {key:?} after {done:?}");
            }
            let top = window.content.0.borrow().editor.buffer().scroll();
            assert_eq!(
                (top.line, top.vertical),
                (0, 0.0),
                "round {round}: {done:?}"
            );
        }
    }

    // --- Following the caret sideways (#229) ---

    /// Whether the text begins at `x`, up to a rounding error, which depends on the fonts.
    fn begins_at(text: f32, x: f32) -> bool {
        (text - x).abs() < 0.1
    }

    /// When the text area gets narrower or the text larger, a caret or a selection that was
    /// in view stays in view (#348). One that was scrolled away from is left where it is.
    #[test]
    fn a_caret_that_was_in_view_stays_in_view_when_the_room_for_it_changes() {
        // The scrollbar on the right begins at 393.
        let check = |window: &mut Window, after: &str| {
            let (at, text) = window.caret_and_text();
            let end = window.width - 8.0;
            assert!(at > 0.0 && at < end, "{after}: at {at}, text from {text}");
        };

        let line = "word ".repeat(100);
        let mut window = Window::new(&line);
        window.line_numbers = false;
        let click = Point::new(80.0, 15.0);
        window.drag(click, click);
        window.next_frame(false);
        window.content.perform(Action::Move(Motion::End));
        check(&mut window, "End");
        window.line_numbers = true;
        check(&mut window, "the line numbers");
        window.width = 250.0;
        check(&mut window, "a narrower window");

        window.width = 400.0;
        let mut window = Window::new(&format!("{line}needle{line}"));
        let place = |column| Position { line: 0, column };
        window.drag(click, click);
        window.next_frame(false);
        window.content.move_to(Cursor {
            position: place(506),
            selection: Some(place(500)),
        });
        check(&mut window, "a selection");
        for size in [18.0, 24.0] {
            window.text_size = size;
            check(&mut window, &format!("a selection at {size} px"));
        }
        window.line_numbers = false;
        window.width = 250.0;
        check(&mut window, "a selection in a narrower window");

        // Scrolled away from it, the view stays.
        // What a drag of the bottom scrollbar does.
        window.content.0.borrow_mut().horizontal_offset = 0.0;
        let (_, before) = window.caret_and_text();
        window.line_numbers = true;
        window.text_size = 16.0;
        let (_, after) = window.caret_and_text();
        assert!(after >= before, "the text moved from {before} to {after}");
    }

    /// Without wrapping, the view follows the caret when it moves, with and without line
    /// numbers, and leaves room to see it behind the last character. When only the
    /// scrollbar moves, the view stays (#229).
    #[test]
    fn a_caret_that_has_moved_comes_into_view_sideways() {
        for line_numbers in [true, false] {
            let line = "word ".repeat(400);
            let mut window = Window::new(&format!("{line}\n{line}"));
            window.line_numbers = line_numbers;
            let click = Point::new(80.0, 15.0);
            window.drag(click, click);
            let (_, unscrolled) = window.caret_and_text();

            // The scrollbar on the right begins at 393.
            let in_view = |x: f32| x > unscrolled && x < 392.0;
            window.content.perform(Action::Move(Motion::End));
            let (caret, text) = window.caret_and_text();
            assert!(
                in_view(caret),
                "End, {line_numbers}: the caret is at {caret}"
            );
            assert!(
                text < unscrolled,
                "End, {line_numbers}: the text did not move"
            );

            window.scroll_sideways_from(380.0, 200.0);
            let (caret, _) = window.caret_and_text();
            assert!(!in_view(caret), "the scrollbar can leave the caret behind");
            window.content.perform(Action::Move(Motion::Down));
            let (caret, _) = window.caret_and_text();
            assert!(
                in_view(caret),
                "Down, {line_numbers}: the caret is at {caret}"
            );

            window.content.perform(Action::Move(Motion::Home));
            let (_, text) = window.caret_and_text();
            assert!(begins_at(text, unscrolled), "after Home it is at {text}");

            // Unwrapped, the same place in the text is much further to the right.
            window.wrapping = Wrapping::Word;
            window.content.perform(Action::Move(Motion::DocumentEnd));
            window.frame();
            window.wrapping = Wrapping::None;
            let (caret, _) = window.caret_and_text();
            assert!(in_view(caret), "unwrapped: the caret is at {caret}");
        }
    }

    /// With wrapping on, cosmic-text lets the space at the end of a full row hang over the
    /// edge. The caret and the block of a selected line break behind it are drawn just inside
    /// the edge, and so is a caret behind a letter that ends right at the edge (#382).
    #[test]
    fn the_caret_at_the_end_of_a_full_wrapped_row_is_inside_the_edge() {
        use iced_core::renderer::Headless;
        // The text area is from 5 to 395.
        let mut hanging = 0;
        for (narrow, wide) in (20..31).flat_map(|wide| (0..40).map(move |narrow| (narrow, wide))) {
            let row = format!("{}{} ", "i".repeat(narrow), "a".repeat(wide));
            let mut window = Window::new(&format!("{row}\nx"));
            window.line_numbers = false;
            window.wrapping = Wrapping::Word;
            let click = Point::new(80.0, 100.0);
            // A frame at the time before the click finds the caret in the lit half of its
            // blink, however busy the computer is.
            let before = Instant::now();
            window.drag(click, click);
            window.next_frame(false);
            put_caret(&mut window.content, 0, row.len());
            window.next_frame(false);
            let caret = window.content.0.borrow().editor.caret().expect("on screen");
            // A word wider than the window has no such space.
            let width = window.content.0.borrow().editor.visible_width(Some(0.0));
            if caret.y > 0.0 || width > 390.0 || caret.x + CARET_WIDTH <= 390.0 {
                continue;
            }
            hanging += 1;

            window.frame_at(before, true);
            let size = Size::new(400, 200);
            let picture = window.renderer.screenshot(size, 1.0, Color::WHITE);
            let dark = |x: usize| (6..24).any(|y| picture[(y * 400 + x) * 4] < 128);
            assert!(dark(394), "{narrow}, {wide}: no caret for x {}", caret.x);

            window.content.move_to(Cursor {
                position: Position { line: 1, column: 0 },
                selection: Some(Position {
                    line: 0,
                    column: row.len(),
                }),
            });
            let block = window.frame().0.expect("the line break is drawn");
            assert!(
                block.1 < 395 && block.1 - block.0 >= 8,
                "{narrow}, {wide}: the block is at {block:?}"
            );
        }
        assert!(hanging > 3, "only {hanging} rows had a hanging space");
    }

    /// At the far right, the text is at the same place whether the caret or the scrollbar
    /// brought it there. It was 1 px off, so a page could look shifted when you came back to
    /// it (#162).
    #[test]
    fn the_caret_and_the_scrollbar_go_equally_far_to_the_right() {
        for (line, right_end) in [
            ("word ".repeat(400), Motion::End),
            ("\u{5e9}\u{5dc}\u{5d5}\u{5dd} ".repeat(400), Motion::Home),
        ] {
            let mut window = Window::new(&format!("{line}\nshort"));
            window.scroll_sideways(1_000.0);
            window.next_frame(false);
            let offset = |window: &Window| window.content.0.borrow().horizontal_offset;
            let dragged = offset(&window);

            window.content.perform(Action::Move(Motion::DocumentEnd));
            window.next_frame(false);
            assert!(offset(&window) < 100.0, "the caret is in the short line");
            for motion in [Motion::DocumentStart, right_end] {
                window.content.perform(Action::Move(motion));
                window.next_frame(false);
            }
            let followed = offset(&window);
            assert!(
                (followed - dragged).abs() < 0.1,
                "{right_end:?}: {followed} with the caret, {dragged} with the scrollbar"
            );
        }
    }

    /// A selection that a command makes, such as a search result, is shown from end to end.
    /// If it is wider than the window, its end with the caret is shown (#229).
    #[test]
    fn a_new_selection_comes_into_view_sideways() {
        let line = "x".repeat(2_000);
        let mut window = Window::new(&format!("{line}\n{line}"));
        window.frame();
        let (_, _, char_width) = window
            .content
            .0
            .borrow()
            .editor
            .glyph_bounds(0, 0)
            .expect("the first line is on screen");
        // Where the selection is drawn, from its left to its right edge.
        let mut select = |line, columns: ops::Range<usize>| {
            let at = |column| Position { line, column };
            window.content.move_to(Cursor {
                position: at(columns.end),
                selection: Some(at(columns.start)),
            });
            let (selection, _) = window.frame();
            let (left, right) = selection
                .unwrap_or_else(|| panic!("{columns:?} of line {line} is not in view at all"));
            (left as f32, right as f32 + 1.0)
        };
        for (line, columns) in [
            (0, 1_000..1_010), // to the right
            (1, 1_990..2_000), // the end of a line
            (0, 1_000..1_010), // back to the left
            (1, 995..1_005),   // only its first half is out of view
            (1, 0..10),        // the start of a line
        ] {
            let (left, right) = select(line, columns.clone());
            assert!(
                (right - left - 10.0 * char_width).abs() < 2.0,
                "{columns:?} of line {line} is only in view from {left} to {right}"
            );
        }

        // Too wide for the window. The end with the caret is shown, and as much of the rest
        // as fits, wherever the view was before.
        let mut right = 0.0;
        for before in [0..10, 1_990..2_000] {
            select(1, before);
            let (left, caret) = select(0, 1_000..1_060);
            assert!(left < 28.0, "the selection is only in view from {left}");
            assert!((380.0..392.0).contains(&caret), "the caret is at {caret}");
            right = caret;
        }
        // It shrinks, and now both ends would fit. The caret is in view, so nothing moves.
        let (_, shrunk) = select(0, 1_000..1_030);
        assert!(
            (right - shrunk - 30.0 * char_width).abs() < 2.0,
            "the view jumped: the caret went from {right} to {shrunk}"
        );

        // Selected once more by `Next`, it comes back from end to end (#284).
        select(0, 1_000..1_010);
        window.scroll_sideways_from(210.0, 380.0);
        assert_eq!(window.frame().0, None, "it is still in view");
        window.content.show_caret();
        let (selection, _) = window.frame();
        let (left, right) = selection.expect("the selection is in view again");
        assert!(
            ((right - left) as f32 + 1.0 - 10.0 * char_width).abs() < 2.0,
            "it is only in view from {left} to {right}"
        );
    }

    /// Without wrapping, the caret at the end of a line that only just fits is in view too.
    /// Where the line and the caret do fit, nothing is scrolled, and so the longer lines
    /// further down are shown from their start (#229).
    #[test]
    fn the_caret_behind_a_line_that_just_fits_is_in_view() {
        let line = "x".repeat(30);
        let longer = format!("{line}xxx\n").repeat(50);
        let mut window = Window::new(&format!("{line}\n{}{longer}", "short\n".repeat(50)));
        window.line_numbers = false;
        let click = Point::new(80.0, 15.0);
        window.drag(click, click);
        let (_, unscrolled) = window.caret_and_text();
        let line_width = window.content.0.borrow().editor.min_bounds().width;
        for spare in [-0.9, -0.1, 0.0, 0.1, 0.9, 1.1, 3.0, 6.0] {
            // The padding is 5 px on both sides.
            window.width = 5.0 + line_width + spare + 5.0;
            window.content.perform(Action::Move(Motion::End));
            let (caret, text) = window.caret_and_text();
            let edge = window.width - 5.0;
            assert!(
                caret + 1.0 <= edge,
                "{spare} px to spare: the caret is at {caret}, the edge at {edge}"
            );
            if spare > 1.0 {
                assert!(
                    begins_at(text, unscrolled),
                    "{spare} px to spare are enough"
                );
                window.content.perform(Action::Scroll { lines: 60 });
                let (_, text) = window.caret_and_text();
                assert!(
                    begins_at(text, unscrolled),
                    "{spare} px to spare: nobody scrolled"
                );
            }
            window.content.perform(Action::Move(Motion::Home));
            window.next_frame(false);
        }

        // Next to a longer line there is room to keep it clear of the scrollbar too, which
        // begins 7 px before the edge of the window.
        window.content = content_of(&format!("{line}\n{line}xxx"));
        window.width = 5.0 + line_width + 2.0 + 5.0;
        window.content.perform(Action::Move(Motion::End));
        let (caret, _) = window.caret_and_text();
        assert!(caret + 1.0 <= window.width - 7.0, "the caret is at {caret}");
    }

    /// With wrapping on, a space or a tab at the end of a full row hangs over the edge until
    /// the next word starts a new row. The text does not move for it, not even while a word
    /// wider than the window is on screen. It moves for the caret in such a word, because the
    /// word is not broken, and back to its start when the caret leaves the word (#229).
    #[test]
    fn with_wrapping_on_only_a_word_wider_than_the_window_moves_the_text() {
        let click = Point::new(80.0, 15.0);
        let wide = "x".repeat(100);
        for line_numbers in [true, false] {
            for (blank, below) in [(" ", ""), ("\t", ""), (" ", &wide), ("\t", &wide)] {
                // Each time, the words end somewhere else in the row.
                for shift in 0..10 {
                    let mut window = Window::new(&format!("\n{below}"));
                    window.line_numbers = line_numbers;
                    window.wrapping = Wrapping::Word;
                    window.drag(click, click);
                    let (_, start) = window.caret_and_text();
                    let text = "i".repeat(shift) + &["", "and", "so", "on"].join(blank).repeat(5);
                    for c in text.chars() {
                        window.content.perform(Action::Edit(Edit::Insert(c)));
                        let (_, now) = window.caret_and_text();
                        assert!(
                            begins_at(now, start),
                            "the text moved to {now} at {c:?}, {shift} letters first"
                        );
                    }
                }
            }

            let mut window = Window::new(&format!("above\n{wide} and so on"));
            window.line_numbers = line_numbers;
            window.wrapping = Wrapping::Word;
            window.drag(click, click);
            let (_, start) = window.caret_and_text();
            // A search result in the wide word.
            window.content.move_to(Cursor {
                position: Position {
                    line: 1,
                    column: 70,
                },
                selection: Some(Position {
                    line: 1,
                    column: 60,
                }),
            });
            let (left, text) = window.caret_and_text();
            assert!(text < start && left < 392.0, "the result is at {left}");
            window.content.perform(Action::Move(Motion::End));
            let (caret, text) = window.caret_and_text();
            assert!(text < 0.0 && caret < 392.0, "the caret is at {caret}");
            // The rows around it fit, so they are shown from their start.
            window.content.perform(Action::Move(Motion::Down));
            let (_, text) = window.caret_and_text();
            assert!(begins_at(text, start), "in the row below it is at {text}");
        }
    }

    /// A click or a drag in the text leaves it under the pointer where it is, also at the edges
    /// and all the way to the right. Otherwise the second click of a double-click would hit
    /// something else (#229).
    #[test]
    fn the_mouse_does_not_move_the_text_sideways() {
        let press = |x| {
            let button = mouse::Event::ButtonPressed(mouse::Button::Left);
            (button, Point::new(x, 15.0))
        };
        let release = (
            mouse::Event::ButtonReleased(mouse::Button::Left),
            Point::new(80.0, 15.0),
        );
        for handle in [399.0, 203.0] {
            let mut window = Window::new(&"x".repeat(2_000));
            window.mouse(&[press(80.0), release]);
            window.frame();
            window.scroll_sideways(handle);
            let (_, text) = window.caret_and_text();
            let mut check = |events: &[_], what: &str, x: f32| {
                window.mouse(events);
                let (_, now) = window.caret_and_text();
                assert!((now - text).abs() < 0.1, "{what} at {x}: {text} to {now}");
            };
            for x in [200.0, 392.0, 32.0] {
                check(&[press(x), release], "click", x);
            }
            check(&[press(200.0)], "press", 200.0);
            // Past an edge of the text, a drag scrolls on (#249).
            for x in [390.0, 60.0] {
                let position = Point::new(x, 15.0);
                let moved = mouse::Event::CursorMoved { position };
                check(&[(moved, position)], "drag", x);
            }
        }
    }

    /// The strip takes its width from the digits of the editor's font (#254).
    #[test]
    fn the_strip_of_the_line_numbers_has_room_for_the_digits_of_the_font() {
        use iced_core::renderer::Headless;
        // The fonts are the same for the whole process, so this needs one of its own.
        if !crate::test_support::alone(
            "text_editor::tests::the_strip_of_the_line_numbers_has_room_for_the_digits_of_the_font",
        ) {
            return;
        }
        let font = crate::fonts::resolve(crate::fonts::load_wide());
        let renderer = iced_test::futures::futures::executor::block_on(
            <iced::Renderer as Headless>::new(font, Pixels(16.0), None),
        )
        .expect("the software renderer");
        let content = Content::<iced::Renderer>::with_text(&"x\n".repeat(200));
        let widget: TextEditor<'_, _, (), iced::Theme, _> = TextEditor::new(&content)
            .line_numbers(true)
            .font(font)
            .size(16.0);
        let strip = widget.gutter_width(&content.0.borrow(), &renderer);
        let number =
            measure::text_width::<<iced::Renderer as text::Renderer>::Paragraph>("201", font, 16.0);
        let needed = number + 2.0 * geometry::GUTTER_PAD;
        assert!(
            (needed..needed + 1.5).contains(&strip),
            "{strip} for {needed}"
        );

        // The width is kept, because it is asked for with every event. Measuring it each
        // time takes over 5 s in a debug build.
        let start = std::time::Instant::now();
        for _ in 0..200_000 {
            widget.gutter_width(&content.0.borrow(), &renderer);
        }
        let took = start.elapsed();
        assert!(took.as_secs() < 3, "{took:?}");

        // A width that is kept does not outlive the size that it was measured in.
        let larger = widget.size(32.0);
        let strip = larger.gutter_width(&content.0.borrow(), &renderer);
        assert!(strip > 1.5 * needed, "{strip}");
    }

    // --- The line numbers stay inside the editor (#283) ---

    /// A line number has room for digits of any width. With less, iced breaks it, and the last
    /// digit is out of sight. But the room has an end. Without one, iced multiplies infinity
    /// by 0, and a text with such bounds counts as changed in every frame (#427).
    #[test]
    fn a_line_number_has_room_for_wide_digits() {
        let mut window = Window::new(&"x\n".repeat(12_000));
        window.text_size = 72.0;
        // The line numbers there have five digits.
        window.content.perform(Action::Move(Motion::DocumentEnd));
        window.next_frame(true);
        let layers = window.renderer.layers();
        let texts = layers.iter().flat_map(|layer| &layer.text);
        let mut numbers = 0;
        for text in texts.flat_map(|item| item.as_slice()) {
            if let iced_graphics::Text::Cached {
                content, bounds, ..
            } = text
            {
                numbers += 1;
                // Hardly any font has a digit wider than the text is high.
                let wide = content.len() as f32 * 72.0;
                assert!(bounds.width >= wide, "{content} has {} px", bounds.width);
                assert_eq!(text, &text.clone(), "it counts as changed");
            }
        }
        assert!(numbers > 0, "no line number is drawn");
    }

    /// The number of a row that is only partly visible is cut off at the edge, at the bottom
    /// and at the top (#283).
    #[test]
    fn a_line_number_is_cut_off_at_the_edge_of_the_text_area() {
        use iced_core::renderer::Headless;
        let mut window = Window::new(&"x\n".repeat(20));
        // So large that three rows and a part of a fourth fit into the window.
        window.text_size = 40.0;

        // The text area is 5 px away from the edges of the widget.
        for (to, inside, outside) in [
            (Motion::DocumentStart, 194..195, 195..199),
            (Motion::DocumentEnd, 5..6, 1..5),
        ] {
            window.content.perform(Action::Move(to));
            window.next_frame(true);
            let size = Size::new(400, 200);
            let picture = window.renderer.screenshot(size, 1.0, Color::WHITE);
            let picture = picture.as_chunks::<4>().0;
            // Whether there is anything in these rows of the strip with the line numbers.
            let drawn = |mut rows: ops::Range<usize>| {
                rows.any(|y| {
                    picture[y * 400..][6..60]
                        .iter()
                        .any(|pixel| *pixel != [255; 4])
                })
            };
            assert!(drawn(inside), "no part of the number is there, {to:?}");
            assert!(!drawn(outside), "the number is not cut off, {to:?}");
        }
    }

    /// A tab goes to the next multiple of four columns, the width that the text operations
    /// count for it (#470).
    #[test]
    fn a_tab_is_drawn_as_wide_as_the_text_operations_count_it() {
        let x_after = |blanks: &str| {
            let mut window = Window::new(&format!("{blanks}x"));
            window.next_frame(false);
            let editor = &window.content.0.borrow().editor;
            editor
                .glyph_bounds(0, blanks.len())
                .expect("the x is there")
                .0
        };
        let tab = notepad_core::textops::DEFAULT_TAB_WIDTH;
        for (blanks, columns) in [
            ("\t", tab),
            (" \t", tab),
            ("   \t", tab),
            ("    \t", 2 * tab),
            ("\t\t", 2 * tab),
        ] {
            let (x, spaces) = (x_after(blanks), x_after(&" ".repeat(columns)));
            assert!(
                (x - spaces).abs() < 0.01,
                "{blanks:?}: {x} and not {spaces}"
            );
        }
    }

    /// A row of text that is only partly visible is cut off at the edge of the text area, at
    /// the bottom and at the top (#411).
    #[test]
    fn a_row_of_text_is_cut_off_at_the_edge_of_the_text_area() {
        use iced_core::renderer::Headless;
        for wrapping in [Wrapping::Word, Wrapping::None] {
            let mut window = Window::new(["x"; 20].join("\n").as_str());
            window.line_numbers = false;
            window.wrapping = wrapping;
            // So large that three rows and a part of a fourth fit into the window.
            window.text_size = 40.0;

            // The text area is 5 px away from the edges of the widget.
            for (to, inside, outside) in [
                (Motion::DocumentStart, 190..195, 195..199),
                (Motion::DocumentEnd, 5..15, 1..5),
            ] {
                window.content.perform(Action::Move(to));
                window.next_frame(true);
                let size = Size::new(400, 200);
                let picture = window.renderer.screenshot(size, 1.0, Color::WHITE);
                let picture = picture.as_chunks::<4>().0;
                let drawn = |mut rows: ops::Range<usize>| {
                    rows.any(|y| picture[y * 400..][6..60].iter().any(|p| *p != [255; 4]))
                };
                let what = format!("{to:?}, wrapping {wrapping:?}");
                assert!(drawn(inside), "no part of the row is there, {what}");
                assert!(!drawn(outside), "the row is not cut off, {what}");
            }
        }
    }

    /// The text is cut off a pixel before its left edge, because a letter can reach a little
    /// over it, as this one does with its accent in the app's own font. Scrolled sideways, it is
    /// cut off right at the edge, or a strip of the letter before would be there. On the right,
    /// the text goes on to the last pixel of the text area (#411).
    #[test]
    fn a_letter_may_reach_a_pixel_over_the_left_edge() {
        use iced_core::renderer::Headless;
        let mut window = Window::new(&format!("\u{38e}{}", "\u{2588}".repeat(500)));
        window.line_numbers = false;
        window.text_size = 40.0;
        // Whether there is anything of the row in these columns.
        let drawn = |window: &mut Window, columns: ops::Range<usize>| {
            window.next_frame(true);
            let size = Size::new(400, 200);
            let picture = window.renderer.screenshot(size, 1.0, Color::WHITE);
            let picture = picture.as_chunks::<4>().0;
            let mut rows = (10..60).map(|y| &picture[y * 400..][columns.clone()]);
            rows.any(|row| row.iter().any(|pixel| *pixel != [255; 4]))
        };
        // The text area goes from 5 to 395.
        assert!(!drawn(&mut window, 2..4), "too much of the letter");
        assert!(drawn(&mut window, 4..5), "the accent is cut off");
        assert!(drawn(&mut window, 394..395), "the last pixel is cut off");
        assert!(!drawn(&mut window, 395..399), "too much on the right");
        window.scroll_sideways_from(10.0, 100.0);
        assert!(!drawn(&mut window, 2..5), "a strip of the letter before");
        assert!(drawn(&mut window, 5..30), "no text");
    }

    // --- Painting a part of the window (#708) ---

    /// Paints these parts of the last frame into `picture`, as iced does when only they have
    /// changed.
    fn paint(
        renderer: &mut iced::Renderer,
        picture: &mut tiny_skia::Pixmap,
        scale: f32,
        parts: &[Rectangle],
    ) {
        let size = Size::new(picture.width(), picture.height());
        let viewport = iced_graphics::Viewport::with_physical_size(size, scale);
        let mut mask = tiny_skia::Mask::new(size.width, size.height).expect("a mask");
        let pixels = &mut picture.as_mut();
        renderer.draw(pixels, &mut mask, &viewport, parts, Color::WHITE);
    }

    /// iced's painter leaves out the letters that are not near the part it paints. But a letter
    /// can reach past its place, and then a piece of it belongs into the part next to it. Here
    /// each part is smaller than a letter, so if the painter left out too much, pieces would be
    /// missing everywhere.
    #[test]
    fn a_window_painted_in_small_parts_looks_the_same() {
        let rows = [
            // Several accents on one letter.
            "e\u{301}A\u{30a}\u{301} Z\u{300}\u{301}\u{302}\u{303}\u{316}\u{317} j\u{308}fW",
            // The second emoji is one of three characters.
            "\u{1f600}x\u{1f468}\u{200d}\u{1f469}x\u{2764}\u{fe0f}",
            // Arabic lam and alef, which are drawn as one, and a letter that is a whole sentence.
            "\u{633}\u{644}\u{627}\u{645} \u{fdfd}",
            // Hebrew, Thai, and Hindi, with marks above and below.
            "\u{5e9}\u{5c1}\u{5b8}\u{5dc} \u{e17}\u{e35}\u{e48} \u{915}\u{94d}\u{937}\u{93f}",
            "a line that goes on behind the right edge of the window",
        ];
        crate::fonts::load_bundled();
        let font = iced::Font::with_name(crate::fonts::BUNDLED_FAMILY);
        let mut window = Window::new(&rows.join("\n"));
        window.renderer = iced::Renderer::new(font, Pixels(16.0));
        (window.width, window.height) = (200.0, 120.0);
        window.next_frame(true);

        let whole = [Rectangle::with_size(Size::new(200.0, 120.0))];
        let corners = (0..12).flat_map(|row| (0..20).map(move |column| (column, row)));
        let parts = corners.map(|(column, row)| {
            let corner = Point::new(column as f32 * 10.0, row as f32 * 10.0);
            Rectangle::new(corner, Size::new(10.0, 10.0))
        });
        let parts: Vec<_> = parts.collect();
        for scale in [1.0, 1.5, 2.0] {
            let [whole, in_parts] = [&whole[..], &parts[..]].map(|parts| {
                let [width, height] = [200.0, 120.0].map(|side| (side * scale) as u32);
                let mut picture = tiny_skia::Pixmap::new(width, height).expect("a picture");
                paint(&mut window.renderer, &mut picture, scale, parts);
                picture.take()
            });
            let ink = whole.iter().filter(|value| **value < 128).count();
            assert!(ink > 1_000, "there is hardly any text: {ink}");
            // Two of 255 are nothing but rounding.
            let differs = |(a, b): &(&u8, &u8)| a.abs_diff(**b) > 2;
            // Around the text area, iced itself rounds a part in another way than the whole window.
            let row = (200.0 * scale) as usize * 4;
            let [top, bottom] = [(5.0 * scale).ceil(), 115.0 * scale].map(|y| y as usize * row);
            let inside = whole[top..bottom].iter().zip(&in_parts[top..bottom]);
            let different = inside.filter(differs).count();
            assert_eq!(different, 0, "values of the picture, scaled by {scale}");
        }
    }

    /// The painter has to go through all letters of the line, because those of a line in both
    /// directions are not in order. But only the ones near the part that it paints cost more
    /// than that. If it paints all of them, it takes far longer than this allows.
    #[test]
    fn letters_far_from_the_painted_part_cost_next_to_nothing() {
        let mut window = Window::new(&"x".repeat(50_000));
        (window.width, window.height) = (200.0, 60.0);
        window.next_frame(true);
        let mut picture = tiny_skia::Pixmap::new(200, 60).expect("a picture");
        let caret = Rectangle::new(Point::new(100.0, 5.0), Size::new(3.0, 20.0));

        let (mut painting, mut walking) = (Duration::MAX, Duration::MAX);
        for _ in 0..5 {
            let started = Instant::now();
            paint(&mut window.renderer, &mut picture, 1.0, &[caret]);
            painting = painting.min(started.elapsed());

            let editor = &window.content.0.borrow().editor;
            let started = Instant::now();
            for letter in editor.buffer().layout_runs().flat_map(|row| row.glyphs) {
                std::hint::black_box(letter.physical((0.0, 0.0), 1.0));
            }
            walking = walking.min(started.elapsed());
        }
        assert!(
            painting < walking * 8,
            "{painting:?}, and going through the letters {walking:?}"
        );
    }

    // --- The picture that is kept on a Mac (#707) ---

    mod with_empty_memory {
        use super::*;
        use iced_core::Renderer as _;
        use iced_tiny_skia::window::compositor::{self, Canvas};
        use proptest::prelude::*;

        /// Paints the last frame like on a Mac, where the memory for each frame is empty.
        /// Returns the parts that were painted. Whatever they are, the picture has to look as
        /// if all of it had been painted.
        fn paint_on_a_mac(
            renderer: &mut iced::Renderer,
            canvas: &mut Canvas,
            size: Size<u32>,
            scale: f32,
            background: Color,
        ) -> Vec<Rectangle> {
            use iced_core::renderer::Headless;
            let mut memory = vec![0_u32; (size.width * size.height) as usize];
            let viewport = iced_graphics::Viewport::with_physical_size(size, scale);
            let painted =
                compositor::paint(renderer, canvas, &mut memory, 0, &viewport, background);
            let whole = renderer.screenshot(size, scale, background);
            let pixels = memory.iter().map(|pixel| pixel.to_be_bytes());
            let picture = pixels.flat_map(|[a, r, g, b]| [r, g, b, a]);
            // Two of 255 are nothing but rounding.
            let differs = |(a, b): &(u8, &u8)| a.abs_diff(**b) > 2;
            let different = picture.zip(&whole).filter(differs).count();
            assert_eq!(different, 0, "values of the picture, {painted:?} painted");
            painted
        }

        #[test]
        fn a_blink_paints_only_the_caret() {
            let mut window = Window::new(&"some text\n".repeat(20));
            let in_the_text = Point::new(100.0, 15.0);
            let sent = window.drag(in_the_text, in_the_text);
            assert!(sent > 0, "the click missed the text and gave no focus");
            let now = Instant::now();
            let blink = Duration::from_millis(Focus::CURSOR_BLINK_INTERVAL_MILLIS as u64);
            let caret = window.frame_at(now, false);
            let caret = caret.expect("the editor has the focus").expand(2.0);

            let size = Size::new(400, 200);
            let mut canvas = Canvas::new(true);
            canvas.resize(size.width, size.height);
            window.run(|ui, renderer, actions| {
                // In the last frame nothing has changed.
                let frames = [now, now + blink, now + blink];
                let [first, second, last] = frames.map(|time| {
                    let due = Event::Window(window::Event::RedrawRequested(time));
                    let cursor = mouse::Cursor::Unavailable;
                    let _ = ui.update(&[due], cursor, renderer, &mut clipboard::Null, actions);
                    let style = renderer::Style::default();
                    ui.draw(renderer, &iced::Theme::Light, &style, cursor);
                    paint_on_a_mac(renderer, &mut canvas, size, 1.0, Color::WHITE)
                });
                assert_eq!(first, [Rectangle::with_size(Size::new(400.0, 200.0))]);
                assert!(!second.is_empty(), "the caret does not blink");
                assert!(
                    second.iter().all(|part| part.is_within(&caret)),
                    "{second:?}"
                );
                assert!(last.is_empty(), "{last:?}");
            });
        }

        /// The letters of a long line reach further than cosmic-text says that the line does.
        #[test]
        fn a_blink_at_the_end_of_a_long_line_paints_the_letters_too() {
            crate::fonts::load_bundled();
            let font = iced::Font::with_name(crate::fonts::BUNDLED_FAMILY);
            // A blank at the end would not show that the last letter is cut off.
            let mut window = Window::new("word and more ".repeat(860).trim_end());
            window.renderer = iced::Renderer::new(font, Pixels(14.0));
            window.text_size = 14.0;
            let in_the_text = Point::new(100.0, 15.0);
            window.drag(in_the_text, in_the_text);
            let now = Instant::now();
            let blink = Duration::from_millis(Focus::CURSOR_BLINK_INTERVAL_MILLIS as u64);
            window.frame_at(now, false);
            let size = Size::new(400, 200);
            // The caret goes from the end into the last word, which is "more".
            let steps = [Motion::End, Motion::Left, Motion::Left, Motion::Left];
            for (step, motion) in steps.into_iter().enumerate() {
                window.content.perform(Action::Move(motion));
                // This frame scrolls to the caret.
                window.frame_at(now, false);
                let mut canvas = Canvas::new(true);
                canvas.resize(size.width, size.height);
                window.run(|ui, renderer, actions| {
                    let [_, painted] = [now, now + blink].map(|time| {
                        let due = Event::Window(window::Event::RedrawRequested(time));
                        let cursor = mouse::Cursor::Unavailable;
                        let _ = ui.update(&[due], cursor, renderer, &mut clipboard::Null, actions);
                        let style = renderer::Style::default();
                        ui.draw(renderer, &iced::Theme::Light, &style, cursor);
                        paint_on_a_mac(renderer, &mut canvas, size, 1.0, Color::WHITE)
                    });
                    assert!(!painted.is_empty(), "step {step}: the caret is out of view");
                });
            }
        }

        /// Both have the same number of pixels, so an old picture would fit into the memory.
        const SIZES: [Size<u32>; 2] = [Size::new(40, 30), Size::new(30, 40)];
        const COLOURS: [Color; 3] = [Color::WHITE, Color::BLACK, Color::from_rgb(1.0, 0.0, 0.0)];

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(64))]

            /// The kept picture goes with every change of the boxes, the background, and the
            /// size of the window.
            #[test]
            fn any_frame_looks_as_if_all_of_it_was_painted(
                scale in prop::sample::select(vec![1.0_f32, 2.0]),
                frames in prop::collection::vec(
                    (
                        prop::sample::select(SIZES.to_vec()),
                        prop::sample::select(COLOURS.to_vec()),
                        prop::collection::vec(
                            (
                                (0..40_u16, 0..40_u16),
                                (1..20_u16, 1..20_u16),
                                prop::sample::select(COLOURS.to_vec()),
                            ),
                            0..4,
                        ),
                    ),
                    1..12,
                ),
            ) {
                let mut renderer = iced::Renderer::new(iced::Font::DEFAULT, Pixels(16.0));
                let mut canvas = Canvas::new(true);
                let mut last_size = None;
                for (size, background, boxes) in frames {
                    if last_size.replace(size) != Some(size) {
                        canvas.resize(size.width, size.height);
                    }
                    let [width, height] = [size.width, size.height].map(|side| side as f32 / scale);
                    renderer.reset(Rectangle::with_size(Size::new(width, height)));
                    for ((x, y), (width, height), colour) in boxes {
                        let place = Point::new(x.into(), y.into());
                        let bounds = Rectangle::new(place, Size::new(width.into(), height.into()));
                        let quad = renderer::Quad { bounds, ..Default::default() };
                        renderer.fill_quad(quad, colour);
                    }
                    paint_on_a_mac(&mut renderer, &mut canvas, size, scale, background);
                    // Without a change, nothing is painted, but the picture is still there.
                    let again = paint_on_a_mac(&mut renderer, &mut canvas, size, scale, background);
                    prop_assert!(again.is_empty(), "{:?}", again);
                }
            }
        }
    }

    // --- Where the caret is (#381) ---

    /// Puts the caret at `column` of `line`, with nothing selected.
    fn put_caret(content: &mut Content<iced::Renderer>, line: usize, column: usize) {
        content.move_to(Cursor {
            position: Position { line, column },
            selection: None,
        });
    }

    /// At the start of a line the caret is at the edge where the line begins, also before a
    /// blank at which the line wraps, or before a number in Hebrew or Arabic. The app used to
    /// crash at both (#381).
    #[test]
    fn the_caret_at_the_start_of_a_line_is_at_the_edge_where_it_begins() {
        let caret_at = |column, line: &str, wrapping| {
            let mut window = Window::new(&format!("above\n{line}"));
            window.wrapping = wrapping;
            let click = Point::new(80.0, 15.0);
            window.drag(click, click);
            put_caret(&mut window.content, 1, column);
            let (_, popup) = window.frame();
            popup.expect("the editor has the focus").x
        };
        let wide = "x".repeat(100);
        for wrapping in [Wrapping::None, Wrapping::Word] {
            let left = caret_at(0, "x", wrapping);
            for blank in [" ", "\t"] {
                let x = caret_at(0, &format!("{blank}{wide}"), wrapping);
                assert_eq!(x, left, "{blank:?} and a wide word, {wrapping:?}");
            }
            for start in ["", "1 ", "12. ", "2026-12-26 "] {
                for word in [HEB, ARABIC] {
                    let x = caret_at(0, &format!("{start}{word}"), wrapping);
                    // The window is 400 px wide, its padding 5 px and the caret 1 px.
                    assert!(
                        (x - 394.0).abs() < 0.1,
                        "{start:?} and {word}, {wrapping:?}: the caret is at {x}"
                    );
                }
            }
        }
    }

    /// In a line of both directions, the caret is where the next character begins, which is on
    /// the right of a Hebrew letter. At the start and the end of the line it is at the edge
    /// (#381).
    #[test]
    fn the_caret_in_a_line_of_both_directions_is_where_the_next_character_begins() {
        for (line, rtl) in [
            (format!("12. {HEB} abc {HEB} 34"), true),
            (format!("abc {HEB} 12 def {HEB}"), false),
        ] {
            let mut window = Window::new(&line);
            window.next_frame(false);
            let mut caret_at = |column| {
                put_caret(&mut window.content, 0, column);
                let editor = &window.content.0.borrow().editor;
                let caret = editor.caret();
                let caret = caret.unwrap_or_else(|| panic!("no caret at {column} of {line:?}"));
                (caret.x, editor.glyph_bounds(0, column))
            };
            for (column, c) in line.char_indices().skip(1) {
                if !c.is_alphanumeric() {
                    continue;
                }
                let (x, next) = caret_at(column);
                let (left, _, width) = next.expect("the line is on screen");
                let begins = if c.is_ascii() {
                    left
                } else {
                    left + width - 1.0
                };
                assert!(
                    (x - begins).abs() < 0.1,
                    "{column} of {line:?}: the caret is at {x}, and {c:?} begins at {begins}"
                );
            }
            let (start, _) = caret_at(0);
            let (end, _) = caret_at(line.len());
            let editor = &window.content.0.borrow().editor;
            let (view, width) = (editor.bounds().width, editor.min_bounds().width);
            let edges = if rtl {
                (view - 1.0, view - width)
            } else {
                (0.0, width)
            };
            assert!(
                (start - edges.0).abs() < 0.1 && (end - edges.1).abs() < 0.1,
                "{line:?} goes from {edges:?}, but the caret from {start} to {end}"
            );
        }
    }

    /// A text, laid out in a window `width` wide and high enough for all of it.
    fn lay_out_at(width: f32, wrapping: Wrapping, text: &str) -> Content<iced::Renderer> {
        let mut content = content_of(text);
        lay_out_in(&mut content, Size::new(width, 1_000.0), wrapping);
        content
    }

    /// How long `step` takes. All tests of the window share the fonts, so a step that needs them
    /// may have to wait for another test. The fastest of 200 did not.
    fn fastest(mut step: impl FnMut()) -> Duration {
        let times = (0..200).map(|_| {
            let started = Instant::now();
            step();
            started.elapsed()
        });
        times.min().expect("there are 200 of them")
    }

    /// Lays out the text for a view of this size.
    fn lay_out_in(content: &mut Content<iced::Renderer>, view: Size, wrapping: Wrapping) {
        content.0.get_mut().editor.update(
            view,
            iced::Font::DEFAULT,
            Pixels(16.0),
            LineHeight::default(),
            wrapping,
            &mut highlighter::PlainText,
        );
    }

    /// Whatever a text is made of and wherever it wraps, the caret is in the row of the
    /// character before or after it, and nothing crashes (#381).
    #[test]
    fn the_caret_has_a_place_in_every_text() {
        const PARTS: [&str; 9] = [
            "word",
            " ",
            "\t",
            "12",
            "a-b-c-d-e",
            HEB,
            // Arabic lam and alef, which are drawn as one.
            "\u{644}\u{627}",
            // An emoji of three characters.
            "\u{1f468}\u{200d}\u{1f469}",
            "\r",
        ];
        for i in 0..PARTS.len().pow(3) {
            let text = [i / 81, i / 9 % 9, i % 9].map(|part| PARTS[part]).concat();
            for wrapping in [Wrapping::None, Wrapping::Word] {
                let mut content = lay_out_at(40.0, wrapping, &text);
                for line in 0..content.line_count() {
                    let line_text = content.line(line).expect("a line").text.into_owned();
                    let ends = line_text.char_indices().map(|(i, c)| i + c.len_utf8());
                    for column in std::iter::once(0).chain(ends) {
                        let at = format!("{column} of line {line} in {text:?}, {wrapping:?}");
                        put_caret(&mut content, line, column);
                        check_the_row_of_the_caret(&content, &at);
                        // Coming from the right, the caret is on the other side of a wrap.
                        content.perform(Action::Move(Motion::Right));
                        content.perform(Action::Move(Motion::Left));
                        check_the_row_of_the_caret(&content, &at);

                        content.move_to(Cursor {
                            position: Position { line, column },
                            selection: Some(Position { line: 0, column: 0 }),
                        });
                        // While something is selected, there is no caret.
                        assert_eq!(content.0.borrow().editor.caret(), None, "{at}");
                    }
                }
            }
        }
    }

    /// Checks that the caret is in the row of the character before or after it, and inside
    /// that row. `at` is for the message.
    fn check_the_row_of_the_caret(content: &Content<iced::Renderer>, at: &str) {
        use iced_graphics::text::cosmic_text::LayoutRun;
        let editor = &content.0.borrow().editor;
        let caret = editor.caret();
        let caret = caret.unwrap_or_else(|| panic!("no caret at {at}"));
        let Position { line, column } = editor.cursor().position;
        let mut rows = editor.buffer().layout_runs();
        let row = rows
            .find(|row| row.line_i == line && (row.line_top - caret.y).abs() < 0.1)
            .unwrap_or_else(|| panic!("{at}: there is no row at {caret:?}"));
        let lefts = row.glyphs.iter().map(|glyph| glyph.x);
        let rights = row.glyphs.iter().map(|glyph| glyph.x + glyph.w);
        let (left, right) = (lefts.fold(caret.x, f32::min), rights.fold(0.0, f32::max));
        assert!(
            caret.x >= left && caret.x <= right + 0.1,
            "{at}: {caret:?} is not in its row"
        );
        // Beside a blank that was dropped before the row. The caret is 1 px wide.
        if row.rtl && row.glyphs.iter().all(|glyph| glyph.start > column) {
            assert!(
                caret.x > right - 1.1,
                "{at}: {caret:?} is not at the start of its row"
            );
        }
        // A blank that was dropped where the line wraps is in no row.
        let touches = |row: &LayoutRun<'_>| {
            let mut glyphs = row.glyphs.iter();
            glyphs.any(|glyph| glyph.start <= column && column <= glyph.end)
        };
        let rows = editor.buffer().layout_runs();
        assert!(
            touches(&row)
                || !rows
                    .filter(|row| row.line_i == line)
                    .any(|row| touches(&row)),
            "{at}: {caret:?} is in the wrong row"
        );
    }

    /// Each text keeps its own place when one widget shows them in turn, as with two tabs. The
    /// text shown second used to be scrolled as far as the first (#290).
    #[test]
    fn each_text_keeps_how_far_it_is_scrolled_sideways() {
        let long = "x".repeat(2_000);
        let mut window = Window::new(&long);
        let click = Point::new(80.0, 15.0);
        window.mouse(&[
            (mouse::Event::ButtonPressed(mouse::Button::Left), click),
            (mouse::Event::ButtonReleased(mouse::Button::Left), click),
        ]);
        let (_, start) = window.caret_and_text();
        window.scroll_sideways(200.0);
        let (_, scrolled) = window.caret_and_text();
        assert!(scrolled < start - 100.0, "{start} to {scrolled}");

        // With the caret at the same place, the view has no reason to move.
        let mut other = content_of(&long);
        other.move_to(window.content.cursor());
        std::mem::swap(&mut window.content, &mut other);
        let (_, second) = window.caret_and_text();
        assert!((second - start).abs() < 0.1, "{start} to {second}");
        std::mem::swap(&mut window.content, &mut other);
        let (_, back) = window.caret_and_text();
        assert!((back - scrolled).abs() < 0.1, "{scrolled} to {back}");
    }

    /// The theme can change while the caret is out of sight above. All lines get new colours,
    /// but only those on screen are laid out again, so the caret has no place. The app used to
    /// crash in the next frame (#381).
    #[test]
    fn the_theme_can_change_while_the_caret_is_out_of_sight() {
        use crate::highlight::{Settings, SyntectHighlighter, to_format};
        use notepad_syntax::ThemeMode;
        let mut content = content_of(&"fn main() {}\n".repeat(200));
        for theme in [ThemeMode::Light, ThemeMode::Dark, ThemeMode::Dark] {
            let syntax = "Rust";
            let element: Element<'_, (), iced::Theme, iced::Renderer> = text_editor(&content)
                .active_line(true)
                .height(Length::Fill)
                .highlight_with::<SyntectHighlighter>(Settings { syntax, theme }, to_format)
                .into();
            let mut ui = iced_test::simulator(element);
            let _ = ui.snapshot(&iced::Theme::Light).expect("a picture");
            drop(ui);
            if content.0.borrow().editor.scroll_top() == 0.0 {
                content.perform(Action::Scroll { lines: 100 });
            }
        }
        assert!(content.0.borrow().editor.scroll_top() > 0.0);
    }

    /// A click beside the first or the last character of a row puts the caret there, also where
    /// the row begins or ends inside text that runs against its line, such as an English
    /// sentence in a Hebrew line (#381).
    #[test]
    fn a_click_at_the_start_or_the_end_of_a_row_puts_the_caret_there() {
        let hyphens = [ARABIC; 30].join("-");
        for (text, both_ends) in [
            (
                format!("{HEB} {}", ["the quick brown fox"; 8].join(" ")),
                true,
            ),
            (format!("see {} end", [HEB; 30].join(" ")), true),
            ([HEB; 30].join(" "), true),
            // Here the end of a row and the start of the next one are the same column.
            (hyphens.clone(), true),
            // In an English line, iced does not say which of the two it is. A click on the
            // left, at the end of the row, puts the caret at the start of the next one.
            (format!("see {hyphens} end"), false),
        ] {
            let mut content = lay_out_at(200.0, Wrapping::Word, &text);
            let rows: Vec<_> = {
                let editor = &content.0.borrow().editor;
                let runs = editor.buffer().layout_runs();
                runs.map(|row| {
                    let left = row.glyphs.iter().map(|glyph| glyph.x);
                    let left = left.fold(f32::MAX, f32::min);
                    (row.line_top, left, left + row.line_w)
                })
                .collect()
            };
            assert!(rows.len() > 3, "{text:?} has only {} rows", rows.len());
            // The first and the last row touch an end of the line, where the caret is at the
            // edge of the row.
            for &(top, left, right) in &rows[1..rows.len() - 1] {
                let xs = [right - 1.0, left + 1.0];
                for x in xs.into_iter().take(if both_ends { 2 } else { 1 }) {
                    content.perform(Action::Click(Point::new(x, top + 5.0)));
                    let caret = content.0.borrow().editor.caret();
                    let caret = caret.unwrap_or_else(|| {
                        panic!("no caret after a click at {x}, {top} in {text:?}")
                    });
                    assert!(
                        // Left of the row, it would be outside the text area.
                        caret.x > left - 0.1
                            && (caret.x - x).abs() < 3.0
                            && (caret.y - top).abs() < 0.1,
                        "a click at {x}, {top} in {text:?} puts the caret at {caret:?}"
                    );
                }
            }
        }
    }

    /// Each letter moves the caret on, also one with a mark, which can be two glyphs, and the
    /// Arabic lam and alef, which are drawn as one (#381).
    #[test]
    fn the_caret_moves_on_with_every_letter() {
        for (text, columns) in [
            (format!("ab \u{5e9}\u{5b8}{HEB} c"), [3, 7, 9, 11]),
            ("ab \u{645}\u{644}\u{627}\u{645} c".to_owned(), [3, 5, 7, 9]),
        ] {
            let mut content = lay_out_at(400.0, Wrapping::None, &text);
            let xs = columns.map(|column| {
                put_caret(&mut content, 0, column);
                let caret = content.0.borrow().editor.caret();
                let caret = caret.unwrap_or_else(|| panic!("no caret at {column} of {text:?}"));
                caret.x
            });
            assert!(
                xs.windows(2).all(|x| x[0] > x[1] + 1.0),
                "{text:?}: the caret is at {xs:?}"
            );
        }
    }

    /// U+202D makes Hebrew letters run from left to right. The line is still at the right edge,
    /// and so is the caret (#381).
    #[test]
    fn the_caret_is_at_the_text_when_hebrew_letters_run_from_left_to_right() {
        let text = format!("12\u{202d}{HEB}");
        let mut content = lay_out_at(400.0, Wrapping::None, &text);
        put_caret(&mut content, 0, 7);
        let editor = &content.0.borrow().editor;
        let (left, ..) = editor.glyph_bounds(0, 7).expect("the line is on screen");
        let caret = editor.caret();
        assert!(
            caret.is_some_and(|caret| (caret.x - left).abs() < 0.1),
            "{caret:?}, and the letter begins at {left}"
        );
    }

    /// Between two blanks that are both dropped where the line wraps, the caret is behind the
    /// last character of the row, also in text that runs against its line (#381).
    #[test]
    fn between_two_dropped_blanks_the_caret_is_behind_the_last_character() {
        for (start, word) in [("see", HEB), (HEB, "word")] {
            let text = format!("{start}{}", format!("  {word}").repeat(12));
            let mut dropped = 0;
            for width in 60..200 {
                let mut content = lay_out_at(width as f32, Wrapping::Word, &text);
                for column in text.match_indices("  ").map(|(blank, _)| blank + 1) {
                    put_caret(&mut content, 0, column);
                    let editor = &content.0.borrow().editor;
                    let glyphs = || editor.buffer().layout_runs().flat_map(|row| row.glyphs);
                    if glyphs().any(|glyph| glyph.start <= column && column <= glyph.end) {
                        continue;
                    }
                    dropped += 1;
                    let before = glyphs().filter(|glyph| glyph.end < column);
                    let last = before.max_by_key(|glyph| glyph.end).expect("a word");
                    let behind = if last.level.is_rtl() {
                        last.x
                    } else {
                        last.x + last.w
                    };
                    let caret = editor.caret();
                    assert!(
                        caret.is_some_and(|caret| (caret.x - behind).abs() < 0.1),
                        "{column} of {text:?} at {width} px: {caret:?}, not {behind}"
                    );
                }
            }
            assert!(dropped > 0, "no two blanks were dropped in {text:?}");
        }
    }

    /// When a key moves the caret just after the wheel, before the next frame, the view goes to
    /// it (#381).
    #[test]
    fn a_key_right_after_the_wheel_brings_the_caret_into_view() {
        let mut window = Window::new(&long_line("word").repeat(100));
        let click = Point::new(200.0, 15.0);
        window.drag(click, click);
        window.next_frame(false);
        window.wheel(1.0);
        window.content.perform(Action::Move(Motion::End));
        let (caret, _) = window.caret_and_text();
        assert!(
            (0.0..395.0).contains(&caret),
            "after End the caret is at {caret}"
        );
    }

    /// Forty words, so a line wider than the window.
    fn long_line(word: &str) -> String {
        [word; 40].join(" ") + "\n"
    }

    /// The text stays where the scrollbar has put it when the caret goes out of sight and comes
    /// back, and when a Hebrew line moves to the right because a wider one comes into view. In
    /// none of these cases has the caret moved (#381).
    #[test]
    fn scrolling_up_and_down_does_not_move_the_text_sideways() {
        let mut window = Window::new(&long_line("word").repeat(100));
        let click = Point::new(200.0, 15.0);
        window.drag(click, click);
        window.next_frame(false);
        window.scroll_sideways(200.0);
        let (_, text) = window.caret_and_text();
        let caret_in_view = |window: &Window| {
            let editor = &window.content.0.borrow().editor;
            editor.caret().is_some()
        };
        window.wheel(15.0);
        window.next_frame(false);
        assert!(!caret_in_view(&window), "after turning the wheel");
        window.wheel(-15.0);
        let (_, now) = window.caret_and_text();
        assert!(
            begins_at(now, text),
            "the wheel has moved the text to {now}"
        );
        put_caret(&mut window.content, 6, 0);
        window.next_frame(false);
        window.scroll_sideways(200.0);
        let (_, text) = window.caret_and_text();
        window.height = 100.0;
        window.next_frame(false);
        assert!(!caret_in_view(&window), "in a lower window");
        window.height = 200.0;
        let (_, now) = window.caret_and_text();
        assert!(
            begins_at(now, text),
            "a lower window has moved the text to {now}"
        );

        let lines = long_line(HEB);
        let wider = lines.replace('\n', HEB) + "\n";
        for with_the_wheel in [true, false] {
            let mut window = Window::new(&(lines.repeat(11) + &wider + &lines.repeat(40)));
            window.line_numbers = false;
            window.drag(click, click);
            window.next_frame(false);
            put_caret(&mut window.content, 5, 0);
            window.next_frame(false);
            window.scroll_sideways_from(350.0, 5.0);
            let (caret, text) = window.caret_and_text();
            assert!(caret > 400.0, "the caret is still in view, at {caret}");
            if with_the_wheel {
                window.wheel(1.0);
            } else {
                window.drag(Point::new(396.0, 10.0), Point::new(396.0, 25.0));
            }
            let (now, text_now) = window.caret_and_text();
            assert!(
                now - text_now > caret - text + 1.0,
                "no wider line has come into view"
            );
            assert!(
                begins_at(text_now, text),
                "the text is at {text_now}, with the wheel: {with_the_wheel}"
            );
        }
    }

    /// The view goes to the caret when another text size, the end of wrapping or another text
    /// puts it somewhere else, also if its column stays the same. In a Hebrew line the caret
    /// is then as far from the edge at which the line begins as before (#381).
    #[test]
    fn the_caret_stays_in_view_when_the_text_around_it_changes() {
        let check = |window: &mut Window, after: &str| {
            let (caret, _) = window.caret_and_text();
            assert!(
                (5.0..395.0).contains(&caret),
                "after {after} the caret is at {caret}"
            );
        };
        for (word, column) in [("word", 40 * 5 - 1), (HEB, 0)] {
            let mut window = Window::new(&long_line(word).repeat(20));
            window.line_numbers = false;
            window.wrapping = Wrapping::Word;
            let click = Point::new(200.0, 15.0);
            window.drag(click, click);
            window.next_frame(false);
            put_caret(&mut window.content, 1, column);
            window.next_frame(false);
            window.wrapping = Wrapping::None;
            check(&mut window, &format!("the end of wrapping in {word:?}"));
            for size in [20.0, 28.0, 12.0] {
                window.text_size = size;
                check(&mut window, &format!("a change to {size} px in {word:?}"));
            }

            put_caret(&mut window.content, 0, 0);
            window.next_frame(false);
            window.wheel(3.0);
            window.next_frame(false);
            window.content = content_of(&long_line(&HEB.repeat(2)));
            check(&mut window, &format!("a Hebrew text in place of {word:?}"));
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
            let content = content_of(input);
            let text = content.text();
            assert_eq!(text, input, "round-trip of {input:?}");
            // It gets its memory at once (#126). A text that grows line by line has room to
            // spare.
            assert_eq!(text.capacity(), text.len(), "the memory for {input:?}");
            // `Clone` uses `text()`.
            assert_eq!(content.clone().text(), input, "clone of {input:?}");
            assert!(content.holds(input), "it holds {input:?}");
            assert!(!content.holds(&format!("{input}.")), "more than {input:?}");
            let mut shorter = input.to_owned();
            if shorter.pop().is_some() {
                assert!(!content.holds(&shorter), "less than {input:?}");
            }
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
            let content = content_of(text);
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
        let content = content_of("ab\rc");
        assert_eq!(content.offset_of(at(0, 99)), 2);
        assert_eq!(content.offset_of(at(9, 0)), 4);
        assert_eq!(content.position_of(99), (at(1, 1), 0));

        // The editor's lines depend on how the text came about. After Enter at the start
        // of "c", the `\r` and the new `\n` are two endings, and a line starts at offset
        // 3. If the same text is opened, they are one ending, and offset 3 is inside it.
        let mut content = content_of("ab\rc");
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
                let mut content = content_of(&start);
                for op in ops {
                    // Asked before each edit, so that a list that outlives it is noticed (#704).
                    content.line_starts();
                    content.perform(match op {
                        Op::Paste(s) => Action::Edit(Edit::Paste(Arc::new(s))),
                        Op::Enter => Action::Edit(Edit::Enter),
                        Op::Backspace => Action::Edit(Edit::Backspace),
                        Op::Delete => Action::Edit(Edit::Delete),
                        Op::Move(m) => Action::Move(m),
                    });
                }
                let text = content.text();
                prop_assert_eq!(content.line_starts().len(), content.line_count());
                let past_the_end = Position { line: usize::MAX, column: 0 };
                prop_assert_eq!(content.offset_of(past_the_end), text.len());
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
            let mut content = content_of("abcdef\nghi");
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
        let mut content = content_of("abcdef");
        content.move_to(Cursor {
            position: at(0, 3),
            selection: Some(at(0, 1)),
        });
        assert_eq!(caret(&content), (at(0, 3), Some(at(0, 1))));
        assert_eq!(content.selection().as_deref(), Some("bc"));
    }

    /// Checks the selected rows on screen against the list that iced makes of all of them, and
    /// that each is where its letters are drawn. `at` is for the message.
    fn check_the_selected_rows(content: &Content<iced::Renderer>, at: &str) {
        let internal = content.0.borrow();
        let editor = &internal.editor;
        let view = editor.bounds().height;
        let ends = internal.selection_bounds();
        let ours = ends.map(|ends| editor.selected_rows(ends).collect());
        let mut ours: Vec<Rectangle> = ours.unwrap_or_default();
        // Without a selection, iced looks for the caret, and panics if that is out of view.
        let mut iced = Vec::new();
        if editor.cursor().selection.is_some()
            && let Selection::Range(rows) = editor.selection()
        {
            iced = rows;
        }
        // If less than this of a row is on screen, rounding decides whether it counts.
        for rows in [&mut ours, &mut iced] {
            rows.retain(|row| row.y + row.height > 0.01 && row.y < view - 0.01);
        }
        let near = |a: f32, b: f32| (a - b).abs() < 0.01;
        let is_same = |(a, b): (&Rectangle, &Rectangle)| {
            near(a.x, b.x) && near(a.y, b.y) && near(a.width, b.width) && near(a.height, b.height)
        };
        assert!(
            ours.len() == iced.len() && ours.iter().zip(&iced).all(is_same),
            "{at}, {ends:?}: {ours:?} and not {iced:?}"
        );
        // cosmic-text draws no row of which only a hair is on screen.
        let is_drawn = |row: &&Rectangle| row.y + row.height > 4.0 && row.y < view - 4.0;
        for row in ours.iter().filter(is_drawn) {
            let mut runs = editor.buffer().layout_runs();
            assert!(
                runs.any(|run| near(run.line_top, row.y)),
                "{at}, {ends:?}: no letters are drawn at {row:?}"
            );
        }
    }

    /// The selected rows on screen are the ones that iced would draw, and only they are looked
    /// at (#325). In a row that is selected as a whole and has text of both directions, adding up
    /// the letters would stop too early.
    #[test]
    fn the_selected_rows_are_those_iced_would_draw() {
        let text = format!(
            "{}\n\n{HEB} abc {HEB} 12\nabc {HEB} def\nlast line",
            ["word"; 30].join(" ")
        );
        let lines: Vec<&str> = text.split('\n').collect();
        for wrapping in [Wrapping::None, Wrapping::Word, Wrapping::WordOrGlyph] {
            let mut content = content_of(&text);
            // Three rows and a bit.
            let view = Size::new(120.0, 70.0);
            let ends: Vec<Position> = lines
                .iter()
                .enumerate()
                .flat_map(|(line, text)| {
                    let middle = text.char_indices().map(|(column, _)| column);
                    let middle = middle.filter(|column| *column % 10 == 0);
                    middle
                        .chain([text.len()])
                        .map(move |column| Position { line, column })
                })
                .collect();
            for &position in &ends {
                for &other in &ends {
                    content.move_to(Cursor {
                        position,
                        selection: Some(other),
                    });
                    lay_out_in(&mut content, view, wrapping);
                    check_the_selected_rows(&content, &format!("{wrapping:?}"));
                    content.perform(Action::Scroll { lines: -2 });
                    lay_out_in(&mut content, view, wrapping);
                    check_the_selected_rows(&content, &format!("{wrapping:?}, two rows up"));
                }
            }
        }
    }

    mod selected_rows {
        //! The same for random texts, selections and places of the view (#325).
        use super::*;
        use proptest::prelude::*;
        use proptest::sample::Index;

        const PARTS: [&str; 10] = [
            "word",
            " ",
            "\t",
            "12",
            "a-b-c-d-e",
            HEB,
            // Arabic lam and alef, which are drawn as one.
            "\u{644}\u{627}",
            // An emoji of three characters.
            "\u{1f468}\u{200d}\u{1f469}",
            "\n",
            "\n",
        ];

        #[derive(Debug, Clone)]
        enum Selected {
            /// From one place to another, in either direction.
            Characters([Index; 4]),
            /// Whole lines, as after a triple-click, and then so many more with Shift and Down.
            Lines(Index, usize),
        }

        fn selected() -> impl Strategy<Value = Selected> {
            prop_oneof![
                3 => any::<[Index; 4]>().prop_map(Selected::Characters),
                1 => (any::<Index>(), 0..3_usize)
                    .prop_map(|(line, more)| Selected::Lines(line, more)),
            ]
        }

        /// A place between two characters.
        fn place(content: &Content<iced::Renderer>, line: Index, column: Index) -> Position {
            let line = line.index(content.line_count());
            let text = content.line(line).expect("a line").text.into_owned();
            let columns = text.char_indices().map(|(column, _)| column);
            let columns: Vec<usize> = columns.chain([text.len()]).collect();
            Position {
                line,
                column: *column.get(&columns),
            }
        }

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(256))]
            #[test]
            fn in_a_random_text(
                parts in prop::collection::vec(prop::sample::select(PARTS.to_vec()), 0..200),
                wrapping in prop::sample::select(
                    vec![Wrapping::None, Wrapping::Word, Wrapping::WordOrGlyph],
                ),
                width in 60.0..260.0_f32,
                height in 1.0..150.0_f32,
                steps in prop::collection::vec((selected(), -40..40_i32), 1..6),
            ) {
                let view = Size::new(width, height);
                let mut content = content_of(&parts.concat());
                lay_out_in(&mut content, view, wrapping);
                for (selected, scroll) in steps {
                    match selected {
                        Selected::Characters([line, column, other_line, other_column]) => {
                            let cursor = Cursor {
                                position: place(&content, line, column),
                                selection: Some(place(&content, other_line, other_column)),
                            };
                            content.move_to(cursor);
                        }
                        Selected::Lines(line, more) => {
                            let position = place(&content, line, line);
                            content.move_to(Cursor { position, selection: None });
                            content.perform(Action::SelectLine);
                            for _ in 0..more {
                                content.perform(Action::Select(Motion::Down));
                            }
                        }
                    }
                    lay_out_in(&mut content, view, wrapping);
                    check_the_selected_rows(&content, "before the scroll");
                    content.perform(Action::Scroll { lines: scroll });
                    lay_out_in(&mut content, view, wrapping);
                    check_the_selected_rows(&content, "after the scroll");
                }
            }
        }
    }

    /// While everything is selected, only the rows on screen are looked at (#325). A scroll by
    /// no row makes iced forget its list, as each message does.
    #[test]
    fn the_selected_rows_cost_nothing_with_everything_selected() {
        let [short, long] = [200, 20_000].map(|lines| {
            let mut content = content_of(&"some words\n".repeat(lines));
            content.perform(Action::SelectAll);
            lay_out_in(&mut content, Size::new(400.0, 200.0), Wrapping::None);
            fastest(|| {
                content.perform(Action::Scroll { lines: 0 });
                let internal = content.0.borrow();
                let ends = internal.selection_bounds().expect("everything is selected");
                let rows = internal.editor.selected_rows(ends).count();
                assert!((1..20).contains(&rows), "{rows} rows on screen");
            })
        });
        assert!(long < 5 * short, "{long:?}, and {short:?} in a short text");
    }

    /// Where the selection starts and ends in a long line that is not wrapped is looked up, and
    /// not searched for from its start in every frame (#325).
    #[test]
    fn the_ends_of_a_selection_in_a_long_line_are_looked_up() {
        let mut content = content_of(&"some words and ".repeat(7_000));
        content.move_to(Cursor {
            position: Position {
                line: 0,
                column: 100_000,
            },
            selection: Some(Position {
                line: 0,
                column: 50_000,
            }),
        });
        lay_out_in(&mut content, Size::new(400.0, 200.0), Wrapping::None);
        let internal = content.0.borrow();
        let ends = internal.selection_bounds().expect("half of it is selected");
        let started = Instant::now();
        for _ in 0..10_000 {
            assert_eq!(internal.editor.selected_rows(ends).count(), 1);
        }
        let elapsed = started.elapsed();
        assert!(
            elapsed < Duration::from_secs(2),
            "10,000 frames took {elapsed:?}: the whole line is searched for each"
        );
    }

    /// If the selection starts above the view, the popup of an input method opens at the first
    /// selected row on screen, and not at a place outside the text (#325).
    #[test]
    fn the_input_method_opens_at_the_first_selected_row_on_screen() {
        let mut window = Window::new(&"word\n".repeat(100));
        let click = Point::new(200.0, 15.0);
        window.drag(click, click);
        window.content.perform(Action::SelectAll);
        window.next_frame(false);
        window.wheel(5.0);
        let popup = window.next_frame(false).expect("the editor has the focus");
        let editor = &window.content.0.borrow().editor;
        assert!(editor.scroll_top() > 0.0, "nothing is above the view");
        // The text area begins 5 px below the edge of the widget.
        assert!(
            popup.y <= 5.0 && popup.y > 5.0 - editor.line_height(),
            "the popup opens at {popup:?}"
        );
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
            // Shift and an arrow key go on by single characters after a double-click (#311),
            // and by whole lines after a triple-click.
            (&[SelectWord, Select(Motion::Right)], Some("bar ")),
            (
                &[SelectLine, Select(Motion::Down)],
                Some("foo bar baz\nqux quux"),
            ),
            // A new selection starts again with single characters.
            (
                &[
                    SelectLine,
                    Move(Motion::Left),
                    Select(Motion::Right),
                    Select(Motion::Right),
                ],
                Some("fo"),
            ),
            (
                &[
                    SelectLine,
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
            let mut content = content_of("foo bar baz\nqux quux\n");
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
        let mut content = content_of("foo bar");
        content.perform(SelectLine);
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
        let mut content = content_of(&text);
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

    /// After an edit, all lines are gone through once to find where they start, and not again for
    /// each position (#704). With a walk for each, 20,000 of them would take over a minute in a
    /// release build.
    #[test]
    fn the_lines_are_walked_once_until_the_next_edit() {
        let [short, long] = [200, 200_000].map(|line| {
            let mut content = lay_out_at(300.0, Wrapping::None, &"a\r".repeat(line));
            let end = Position { line, column: 0 };
            fastest(|| {
                content.perform(Action::Move(Motion::Right));
                assert_eq!(content.offset_of(end), 2 * line);
                assert_eq!(content.position_of(2 * line), (end, 0));
            })
        });
        assert!(long < 5 * short, "{long:?}, and {short:?} in a short text");
    }

    /// `text()` gives the same as iced's own version, `upstream` here, which is slower. It
    /// is checked for a text that was just opened and after edits.
    #[test]
    fn text_is_what_the_upstream_code_gives_after_edits() {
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

        let mut content = content_of("alpha\r\nbeta");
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
        let mut content = content_of(&text);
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

    // --- Up and Down (#499) ---

    /// With no row above or below, Up and Down leave the caret where it is, whatever has
    /// brought it there. cosmic-text looked for it only on one side of a letter, did not find
    /// it at the end of the text, and went on from the start of the line.
    #[test]
    fn up_in_the_first_row_and_down_in_the_last_one_leave_the_caret_alone() {
        let rows = "word ".repeat(9);
        let hyphens = "ab-".repeat(15);
        let hebrew = format!("{HEB}\n{HEB} {HEB} {HEB}");
        let ends_in_hebrew = format!("ab {HEB}");
        let ends_in_english = format!("{HEB} ab");
        for text in [
            "one\ntwo\nthree",
            "one\n",
            "",
            &rows,
            &hyphens,
            &hebrew,
            &ends_in_hebrew,
            &ends_in_english,
        ] {
            for before in [Motion::Home, Motion::End] {
                for (edge, key) in [
                    (Motion::DocumentStart, Motion::Up),
                    (Motion::DocumentEnd, Motion::Down),
                ] {
                    for action in [Action::Move, Action::Select] {
                        let mut content = lay_out_at(100.0, Wrapping::Word, text);
                        content.perform(Action::Move(before));
                        content.perform(Action::Move(edge));
                        let caret = content.cursor();
                        let last = action(key);
                        content.perform(last.clone());
                        let what = format!("{last:?} after {before:?} and {edge:?} in {text:?}");
                        assert_eq!(content.cursor(), caret, "{what}");
                    }
                }
            }
        }
        // In between too, where a word runs against its line.
        for text in [format!("ab {HEB} cd"), format!("{HEB} ab {HEB}")] {
            let mut content = lay_out_at(400.0, Wrapping::None, &text);
            for column in (0..=text.len()).filter(|column| text.is_char_boundary(*column)) {
                for key in [Motion::Up, Motion::Down] {
                    put_caret(&mut content, 0, column);
                    content.perform(Action::Move(key));
                    let after = content.cursor().position.column;
                    assert_eq!(after, column, "{key:?} in {text:?}");
                }
            }
        }
    }

    /// Up, Down, Home and End start from the row and the place where the caret is, also at the
    /// two ends of a line, and a Hebrew line is no different.
    #[test]
    fn a_key_goes_on_from_the_row_and_the_place_of_the_caret() {
        use Motion::{DocumentEnd, DocumentStart, Down, End, Home, Left, Right, Up};
        let english = "abcd\nabcd\nabcd".to_owned();
        let hebrew = format!("{HEB}\n{HEB}\n{HEB}");
        let ends_in_hebrew = format!("ab {HEB}\nab {HEB}");
        let ends_in_accents = "abx\u{302}\u{323}\nabx\u{302}\u{323}cd".to_owned();
        // Three rows of three words.
        let rows = "word ".repeat(9).trim_end().to_owned();
        for (text, motions, line, column) in [
            // From the start of a line to the end of the one before, and the other way round.
            (&english, vec![DocumentStart, Down, Left, Down], 1, 4),
            (&english, vec![DocumentEnd, Home, Left, Up], 0, 4),
            (&english, vec![DocumentStart, End, Right, Down], 2, 0),
            (&hebrew, vec![DocumentStart, Down, Right, Down], 1, 8),
            (&hebrew, vec![DocumentEnd, Home, Right, Up], 0, 8),
            (&hebrew, vec![DocumentStart, End, Left, Down], 2, 0),
            (&hebrew, vec![DocumentStart, Home, Down], 1, 0),
            (&hebrew, vec![DocumentEnd, End, Up], 1, 8),
            (&hebrew, vec![DocumentStart, Home, Left, Down], 1, 2),
            (&ends_in_hebrew, vec![Home, DocumentEnd, Up], 0, 11),
            (
                &ends_in_accents,
                vec![Down, DocumentStart, End, Right, Left, Down],
                1,
                7,
            ),
            // Over the blank at which a line wraps, into the next row.
            (&rows, vec![DocumentStart, End, Right, Down], 0, 30),
            (&rows, vec![DocumentStart, End, Right, End], 0, 29),
            // The last row of a line that wraps.
            (&rows, vec![Home, DocumentEnd, Up], 0, 29),
            (&rows, vec![Home, DocumentEnd, Home], 0, 30),
            (&rows, vec![Home, DocumentEnd, End], 0, 44),
        ] {
            let mut content = lay_out_at(150.0, Wrapping::Word, text);
            for &motion in &motions {
                content.perform(Action::Move(motion));
            }
            let position = content.cursor().position;
            assert_eq!(
                position,
                Position { line, column },
                "{motions:?} in {text:?}"
            );
        }
    }

    /// Down and Up keep the caret at its place also in a word that runs against its line, such as
    /// a number in a Hebrew line, whichever way the caret has come there.
    #[test]
    fn down_and_up_keep_the_place_in_a_word_that_runs_against_its_line() {
        for (line, word) in [
            (format!("{HEB} 1234 {HEB}"), 9..13),
            (format!("{HEB} abcd {HEB}"), 9..13),
            (format!("ab {HEB} cd"), 3..11),
        ] {
            let text = format!("{line}\n{line}");
            // The ends of the word are at the same place on the screen as what is beside it.
            let inside = (word.start + 1..word.end).filter(|&column| line.is_char_boundary(column));
            for column in inside {
                for way in [[Motion::Left, Motion::Right], [Motion::Right, Motion::Left]] {
                    let mut content = lay_out_at(400.0, Wrapping::None, &text);
                    put_caret(&mut content, 0, column);
                    for motion in way {
                        content.perform(Action::Move(motion));
                    }
                    for (key, line) in [(Motion::Down, 1), (Motion::Up, 0)] {
                        content.perform(Action::Move(key));
                        let expected = Position { line, column };
                        let at = content.cursor().position;
                        assert_eq!(at, expected, "{key:?} after {way:?} in {text:?}");
                    }
                }
            }
        }
    }

    /// In front of the first letter of a line, the caret is in front of all of its glyphs, also if
    /// it has come from the line before.
    #[test]
    fn up_and_down_from_a_first_letter_of_several_glyphs_go_to_the_start() {
        let text = "abcdef\nx\u{302}\u{323}yz\nabcdef";
        for (key, line) in [(Motion::Up, 0), (Motion::Down, 2)] {
            let mut content = lay_out_at(400.0, Wrapping::None, text);
            for motion in [Motion::DocumentStart, Motion::End, Motion::Right, key] {
                content.perform(Action::Move(motion));
            }
            let expected = Position { line, column: 0 };
            assert_eq!(content.cursor().position, expected, "{key:?}");
        }
    }

    /// A letter with accents or points can have several glyphs. The caret is in front of all of them
    /// or behind all of them, also in a word that runs against its line.
    #[test]
    fn down_and_up_keep_the_place_beside_a_letter_of_several_glyphs() {
        let accents = "x\u{302}\u{323}yz\u{302}\u{323}";
        let points = "\u{5e9}\u{5b8}\u{5c1}\u{5dc}\u{5d5}\u{5b9}\u{5dd}";
        for (line, columns) in [
            (format!("ab{accents}cd"), [2, 7, 8, 13]),
            (format!("{HEB}{points}{HEB}"), [8, 14, 16, 20]),
            // The ends of the word are at the same place on the screen as what is beside it.
            (format!("{HEB} {accents}q {HEB}"), [14, 15, 15, 20]),
            (format!("ab {points}{HEB} cd"), [9, 11, 15, 17]),
        ] {
            let text = format!("{line}\n{line}");
            for column in columns {
                for way in [[Motion::Left, Motion::Right], [Motion::Right, Motion::Left]] {
                    let mut content = lay_out_at(400.0, Wrapping::None, &text);
                    put_caret(&mut content, 0, column);
                    for motion in way {
                        content.perform(Action::Move(motion));
                    }
                    for (key, line) in [(Motion::Down, 1), (Motion::Up, 0)] {
                        content.perform(Action::Move(key));
                        let expected = Position { line, column };
                        let at = content.cursor().position;
                        assert_eq!(at, expected, "{key:?} after {way:?} in {text:?}");
                    }
                }
            }
        }
    }

    /// Up and Down go on from the column where the caret is after anything but Up and Down has
    /// put it there (#557).
    #[test]
    fn down_starts_from_the_column_where_the_caret_was_put() {
        type Way = fn(&mut Content<iced::Renderer>, f32);
        // The second line is short. Down from column 8 ends behind it.
        let down_to_the_short_line = || {
            let text = "abcdefghij\nab\nabcdefghij\nabcdefghij";
            let mut content = lay_out_at(400.0, Wrapping::None, text);
            put_caret(&mut content, 0, 8);
            content.perform(Action::Move(Motion::Down));
            let row = content.0.borrow().editor.line_height();
            (content, row)
        };
        let ways: [(&str, Way); 9] = [
            ("a click", |content, row| {
                content.perform(Action::Click(Point::new(0.0, row * 1.5)));
            }),
            ("a drag and Right", |content, row| {
                content.perform(Action::Drag(Point::new(0.0, row * 1.5)));
                content.perform(Action::Move(Motion::Right));
            }),
            ("typing", |content, _| {
                content.perform(Action::Edit(Edit::Insert('x')));
            }),
            ("pasting", |content, _| {
                content.perform(Action::Edit(Edit::Paste(Arc::new("x".to_owned()))));
            }),
            ("Enter", |content, _| {
                content.perform(Action::Edit(Edit::Enter));
            }),
            ("Backspace", |content, _| {
                content.perform(Action::Edit(Edit::Backspace));
            }),
            ("Delete", |content, _| {
                content.perform(Action::Edit(Edit::Delete));
            }),
            ("a command", |content, _| put_caret(content, 1, 1)),
            ("a command that selects, and Right", |content, _| {
                content.move_to(Cursor {
                    position: Position { line: 1, column: 1 },
                    selection: Some(Position { line: 1, column: 0 }),
                });
                content.perform(Action::Move(Motion::Right));
            }),
        ];
        for (what, way) in ways {
            let (mut content, row) = down_to_the_short_line();
            way(&mut content, row);
            let Position { line, column } = content.cursor().position;
            content.perform(Action::Move(Motion::Down));
            let below = Position {
                line: line + 1,
                column,
            };
            assert_eq!(content.cursor().position, below, "Down after {what}");
        }
        // Scrolling, and Shift with Down and then Down, which only ends the selection, keep it.
        for keys in [
            [Action::Move(Motion::Down), Action::Scroll { lines: 1 }],
            [Action::Select(Motion::Down), Action::Move(Motion::Down)],
        ] {
            let text = "abcdefghij\nab\nabcdefghij";
            let mut content = lay_out_at(400.0, Wrapping::None, text);
            put_caret(&mut content, 0, 8);
            for key in keys.clone() {
                content.perform(key);
            }
            content.perform(Action::Move(Motion::Down));
            let expected = Position { line: 2, column: 8 };
            assert_eq!(content.cursor().position, expected, "{keys:?}");
        }
    }

    /// A system reports its language with a region, as in `ja-JP`. Chinese characters then come
    /// from the font of that language, and not from the one for Simplified Chinese (#706).
    #[test]
    fn the_font_for_chinese_characters_follows_the_language_of_the_system() {
        use iced_graphics::text::cosmic_text::{
            Fallback, HanRegion, PlatformFallback, Script, han_region,
        };
        let regions = [
            HanRegion::Japan,
            HanRegion::Korea,
            HanRegion::HongKong,
            HanRegion::Taiwan,
            HanRegion::China,
        ];
        // Japan, Korea, Hong Kong, Taiwan and China.
        let fonts = if cfg!(target_os = "windows") {
            [
                "Yu Gothic",
                "Malgun Gothic",
                "MingLiU_HKSCS",
                "Microsoft JhengHei UI",
                "Microsoft YaHei UI",
            ]
        } else if cfg!(target_os = "macos") {
            [
                "Hiragino Sans",
                "Apple SD Gothic Neo",
                "PingFang HK",
                "PingFang TC",
                "PingFang SC",
            ]
        } else {
            [
                "Noto Sans CJK JP",
                "Noto Sans CJK KR",
                "Noto Sans CJK HK",
                "Noto Sans CJK TC",
                "Noto Sans CJK SC",
            ]
        };
        for (locale, region) in LANGUAGES_OF_SYSTEMS {
            let chosen = PlatformFallback.script_fallback(Script::Han, locale);
            assert_eq!(chosen, [fonts[region]], "{locale}");
            // Windows and macOS ask this, so their match is tried on every system.
            assert_eq!(han_region(locale), regions[region], "{locale}");
        }
    }

    /// What a system can report, and which of the five above it leads to.
    const LANGUAGES_OF_SYSTEMS: [(&str, usize); 16] = [
        ("ja", 0),
        ("ja-JP", 0),
        ("ja_JP.UTF-8", 0),
        ("ko", 1),
        ("ko-KR", 1),
        ("zh-HK", 2),
        ("zh_HK.UTF-8", 2),
        ("zh-TW", 3),
        ("zh-Hant", 3),
        ("zh-Hant-TW", 3),
        ("zh", 4),
        ("zh-CN", 4),
        ("zh-Hans", 4),
        ("zh-Hans-HK", 4),
        ("en-US", 4),
        ("", 4),
    ];

    /// With less than a page left, a page key goes as far as it can. A short row in between does not
    /// change the column.
    #[test]
    fn a_page_key_goes_to_the_first_or_the_last_row_and_keeps_the_column() {
        use Motion::{Down, PageDown, PageUp, Up};
        for (keys, line) in [
            (vec![PageDown], 2),
            (vec![Down, PageDown], 2),
            (vec![Down, PageDown, PageUp], 0),
            (vec![PageDown, Up, Up, Up, PageDown], 2),
        ] {
            let mut content = lay_out_at(400.0, Wrapping::None, "abcdef\na\nabcdef");
            put_caret(&mut content, 0, 4);
            for &key in &keys {
                content.perform(Action::Move(key));
            }
            let expected = Position { line, column: 4 };
            assert_eq!(content.cursor().position, expected, "{keys:?}");
        }
        // The same if the last row is the short one, and the caret has already stopped there.
        for (stop, back, line, text) in [(Down, Up, 0, "abcdef\na"), (Up, Down, 1, "a\nabcdef")] {
            let mut content = lay_out_at(400.0, Wrapping::None, text);
            put_caret(&mut content, line, 4);
            for key in [stop, stop, back] {
                content.perform(Action::Move(key));
            }
            let expected = Position { line, column: 4 };
            assert_eq!(content.cursor().position, expected, "{back:?} in {text:?}");
        }
    }

    /// Page Down in the last row and Page Up in the first one look for the caret once, and not
    /// once for each row of the window. In a long line, that takes a while.
    #[test]
    fn a_page_key_with_nowhere_to_go_costs_no_more_than_an_arrow_key() {
        let mut content = lay_out_at(400.0, Wrapping::None, &"word ".repeat(4_000));
        for (arrow, page) in [
            (Motion::Down, Motion::PageDown),
            (Motion::Up, Motion::PageUp),
        ] {
            let mut time = |key: Motion| {
                let once = |_| {
                    let start = std::time::Instant::now();
                    content.perform(Action::Move(key));
                    start.elapsed()
                };
                (0..20).map(once).min().unwrap()
            };
            // The window has 48 rows.
            let (arrow_time, page_time) = (time(arrow), time(page));
            assert!(
                page_time < arrow_time * 10,
                "{page:?} took {page_time:?}, {arrow:?} {arrow_time:?}"
            );
        }
    }

    /// Between two blanks at which a line wraps, and between two letters that share a glyph, no
    /// glyph starts or ends at the caret. A key still goes on from its row.
    #[test]
    fn a_key_goes_on_from_its_row_where_no_glyph_starts_or_ends() {
        let word = lay_out_at(400.0, Wrapping::None, "word");
        let width = word.0.borrow().editor.buffer().lines[0]
            .layout_opt()
            .unwrap()[0]
            .w;
        // Four rows of one word, and the blanks are in none of them.
        let text = ["word"; 4].join("  ");
        for (key, column) in [
            (Motion::Up, 4),
            (Motion::Down, 16),
            (Motion::Home, 6),
            (Motion::End, 10),
        ] {
            let mut content = lay_out_at(width + 1.0, Wrapping::Word, &text);
            put_caret(&mut content, 0, 11);
            content.perform(Action::Move(key));
            assert_eq!(content.cursor().position.column, column, "{key:?}");
        }

        // Many fonts have one glyph for lam and alef, the two letters in the middle.
        let word = "\u{633}\u{644}\u{627}\u{645}";
        let mut content = lay_out_at(400.0, Wrapping::None, &format!("{word}\n{word}"));
        put_caret(&mut content, 0, 4);
        content.perform(Action::Move(Motion::Down));
        let Position { line, column } = content.cursor().position;
        assert!(line == 1 && (4..=6).contains(&column), "{line}, {column}");
    }

    // --- Characters that no font has (#486) ---

    mod without_a_font {
        use super::*;
        use iced_graphics::text::cosmic_text::{Attrs, AttrsList, AttrsOwned, Buffer, Color};
        use iced_graphics::text::cosmic_text::{Fallback, Family, FontSystem, Metrics};
        use iced_graphics::text::cosmic_text::{PlatformFallback, ShapeGlyph, ShapeLine};
        use iced_graphics::text::cosmic_text::{ShapeRunCache, ShapeRunKey};
        use iced_graphics::text::cosmic_text::{Shaping, Stretch, Style, fontdb};
        use proptest::prelude::*;
        use std::sync::Arc;

        /// U+31350 is a rare Chinese character, and U+0378 stands for nothing yet.
        const RARE: &str = "\u{31350}";
        const UNKNOWN: &str = "\u{378}";

        /// Each glyph with its font, its place and its colour.
        type Glyphs = Vec<(fontdb::ID, u16, std::ops::Range<usize>, u32, Option<Color>)>;

        /// The font for icons has no letters, so they have to come from the other fonts. Only
        /// fonts of the same style and stretch are tried, and the one that is asked for.
        const ICONS: Attrs = Attrs::new().family(Family::Name(crate::fonts::SYMBOL_FAMILY));
        const APP: Attrs = Attrs::new().family(Family::Name(crate::fonts::BUNDLED_FAMILY));

        fn glyphs(fonts: &mut FontSystem, text: &str, attrs: &Attrs) -> Glyphs {
            glyphs_of(fonts, [(text, attrs.clone())], attrs)
        }

        /// The same for a line whose parts have different colours.
        fn glyphs_of<'a>(
            fonts: &mut FontSystem,
            parts: impl IntoIterator<Item = (&'a str, Attrs<'a>)>,
            attrs: &Attrs,
        ) -> Glyphs {
            let mut buffer = Buffer::new(fonts, Metrics::new(16.0, 20.0));
            // Without this, nothing is laid out (ADR-0296).
            buffer.set_size(fonts, None, None);
            buffer.set_rich_text(fonts, parts, attrs, Shaping::Advanced, None);
            buffer.shape_until_scroll(fonts, false);
            let rows = buffer.layout_runs();
            rows.flat_map(|row| row.glyphs)
                .map(|g| {
                    let place = g.start..g.end;
                    (g.font_id, g.glyph_id, place, g.x.to_bits(), g.color_opt)
                })
                .collect()
        }

        /// How many letters are drawn as a box.
        fn boxes(fonts: &mut FontSystem, text: &str, attrs: &Attrs) -> usize {
            let glyphs = glyphs(fonts, text, attrs);
            glyphs.iter().filter(|(_, glyph, ..)| *glyph == 0).count()
        }

        /// The file of one of the fonts that iced brings.
        fn file_of(family: &str) -> Vec<u8> {
            let mut fonts = iced_graphics::text::font_system().write().unwrap();
            let all = fonts.raw().db();
            let face = all.faces().find(|face| face.families[0].0 == family);
            let data = all.with_face_data(face.unwrap().id, |data, _| data.to_vec());
            data.unwrap()
        }

        /// Only one of the fonts that iced brings, also under the name of a font that is tried
        /// before most others.
        fn only(family: &str) -> fontdb::Database {
            let mut only = fontdb::Database::new();
            only.load_font_data(file_of(family));
            let mut face = only.faces().next().unwrap().clone();
            face.families[0].0 = PlatformFallback.common_fallback()[0].into();
            only.push_face_info(face);
            only
        }

        fn icons() -> fontdb::Database {
            only(crate::fonts::SYMBOL_FAMILY)
        }

        fn with_only(fonts: fontdb::Database) -> FontSystem {
            FontSystem::new_with_locale_and_db("en-US".into(), fonts)
        }

        /// All fonts are tried only once for each character that none of them has. Each time took
        /// milliseconds on a computer with hundreds of fonts, and a line of 40 KB half a minute.
        /// So once they have been tried, 200 fonts may not take much longer than one. How long
        /// that is depends on the computer: it was over 4 seconds on a busy Mac.
        #[test]
        fn a_line_of_words_that_no_font_has_opens_quickly() {
            // Alone, before a blank, inside a word, with a mark, both at once, a sign of which the
            // font has only one part, and a Thai letter that is drawn as two.
            let text = format!(
                "{RARE}{RARE} {UNKNOWN} a{RARE}c {RARE}\u{301} a{UNKNOWN}\u{301}c a\u{2226}c \u{e33} "
            );
            let face = Arc::new(crate::fonts::BUNDLED_FONT_FACES[0]);
            let time_with = |more_fonts: usize| {
                let mut fonts = icons();
                for _ in 0..more_fonts {
                    fonts.load_font_source(fontdb::Source::Binary(face.clone()));
                }
                let mut fonts = with_only(fonts);
                // Only here are they all tried.
                let missing = boxes(&mut fonts, &text, &ICONS);
                assert!(missing >= 9, "a font has some of them: {missing} boxes");
                let started = Instant::now();
                // Shaped words are remembered with this number, so each round shapes all of
                // them again (ADR-0308).
                for round in 1..=100 {
                    boxes(&mut fonts, &text, &ICONS.metadata(round));
                }
                started.elapsed()
            };
            let (one, many) = (time_with(1), time_with(200));
            assert!(many < one * 10, "{one:?} with 1 font, {many:?} with 200");
        }

        /// If only the last font has a letter, all others are tried before it, but only once and
        /// not for each word (#436). On a computer without the usual Japanese font it was so for
        /// nearly every letter of a Japanese text.
        #[test]
        fn a_letter_that_only_the_last_font_has_is_looked_for_once() {
            const ICON: &str = "\u{e800}";
            let last = file_of(crate::fonts::SYMBOL_FAMILY);
            let face = Arc::new(crate::fonts::BUNDLED_FONT_FACES[0]);
            let time_with = |fonts_before: usize, limit: Duration| {
                let mut fonts = fontdb::Database::new();
                for _ in 0..fonts_before {
                    fonts.load_font_source(fontdb::Source::Binary(face.clone()));
                }
                fonts.load_font_data(last.clone());
                let mut fonts = with_only(fonts);
                // Only here are they all tried.
                assert_eq!(boxes(&mut fonts, ICON, &APP), 0);
                let started = Instant::now();
                for part in 1..=50 {
                    boxes(&mut fonts, &format!("{ICON} ").repeat(100), &APP);
                    // Looked at after each part, because all of them could take a minute.
                    let took = started.elapsed();
                    assert!(took < limit, "{part} parts took {took:?}, not {limit:?}");
                }
                started.elapsed()
            };
            let one = time_with(1, Duration::MAX);
            time_with(200, one * 10);
        }

        /// In Hebrew a `<` is drawn as a `>`, also if the same one was in an English text before,
        /// and the other way round (#436).
        #[test]
        fn a_bracket_is_mirrored_even_if_it_was_shaped_the_other_way_before() {
            let mut fonts = only_own_fonts();
            let mut bracket_in = |text: &str| {
                let at = text.find(['<', '>']).unwrap();
                let glyphs = glyphs(&mut fonts, text, &APP);
                let bracket = glyphs.iter().find(|(_, _, place, ..)| place.start == at);
                bracket.unwrap().1
            };
            let (left, right) = (bracket_in("a < b"), bracket_in("a > b"));
            assert_ne!(left, right);
            assert_eq!(bracket_in(&format!("{HEB} < {HEB}")), right);
            assert_eq!(bracket_in(&format!("{HEB} > {HEB}")), left);
            assert_eq!(bracket_in("a < b"), left);
        }

        fn key(text: &str) -> ShapeRunKey {
            ShapeRunKey {
                text: text.into(),
                default_attrs: AttrsOwned::new(&APP),
                attrs_spans: Vec::new(),
                rtl: false,
            }
        }

        /// Cost pin. `FxHasher`, which cosmic-text uses for its other tables, has no random seed.
        /// With it, all of these words have the same hash, and each is compared with all others. That
        /// takes more than 50 times as long.
        #[test]
        fn words_that_are_made_to_have_the_same_hash_are_found_quickly() {
            // What `FxHasher` does with eight bytes, and what the second eight of a word have to
            // be to give the same result behind any first eight.
            let step = |hash: u64, bytes: [u8; 8]| {
                let mixed = hash.rotate_left(5) ^ u64::from_ne_bytes(bytes);
                mixed.wrapping_mul(0x517c_c1b7_2722_0a95)
            };
            let same = step(0, *b"00000000").rotate_left(5) ^ u64::from_ne_bytes(*b"00000000");
            let words = (0..u32::MAX).filter_map(|i| {
                let first = format!("{i:08}");
                let bytes = first.as_bytes().try_into().unwrap();
                let second = (step(0, bytes).rotate_left(5) ^ same).to_ne_bytes();
                let second = str::from_utf8(&second)
                    .ok()
                    .filter(|text| text.is_ascii())?;
                Some(first + second)
            });
            let made: Vec<String> = words.take(10_000).collect();
            let ordinary: Vec<String> = (0..10_000).map(|i| format!("{i:016}")).collect();
            let [ordinary, made] = [ordinary, made].map(|words| {
                let started = Instant::now();
                let mut memory = ShapeRunCache::default();
                for word in &words {
                    memory.insert(key(word), Vec::new());
                }
                assert!(words.iter().all(|word| memory.get(&key(word)).is_some()));
                started.elapsed()
            });
            assert!(
                made < 10 * ordinary,
                "{made:?}, and {ordinary:?} for others"
            );
        }

        /// The sign behind each letter joins it with the next one, without an end (#719).
        #[test]
        fn an_endless_syllable_is_laid_out() {
            // Without the table `GSUB`, the font is treated like one that is made for this script.
            let mut font = crate::fonts::BUNDLED_FONT_FACES[0].to_vec();
            let table = font.windows(4).position(|tag| tag == b"GSUB").unwrap();
            font[table..table + 4].copy_from_slice(b"GSUA");
            let mut fonts = fontdb::Database::new();
            fonts.load_font_data(font);
            let syllable = "\u{915}\u{94d}".repeat(300);
            let shown = glyphs(&mut with_only(fonts), &syllable, &APP);
            assert!(shown.len() >= 600, "{} glyphs", shown.len());
        }

        /// What is remembered cannot grow for ever (ADR-0308). A word that has no room even alone
        /// does not push out the others.
        #[test]
        fn the_memory_for_words_starts_over_when_it_is_full() {
            let mut fonts = only_own_fonts();
            let attrs = AttrsList::new(&APP);
            let line = ShapeLine::new(&mut fonts, "a", &attrs, Shaping::Advanced, 4);
            let glyph = line.spans[0].words[0].glyphs[0].clone();
            // Each word needs a little more than its glyphs, so there is no room for four of these.
            let glyphs = vec![glyph; ShapeRunCache::MAX_BYTES / 4 / size_of::<ShapeGlyph>()];
            let quarter = glyphs.as_slice();
            let mut memory = ShapeRunCache::default();
            let mut kept_after = |word: &str, glyphs: &[ShapeGlyph]| {
                memory.insert(key(word), glyphs.to_vec());
                ["a", "b", "c", "d"].map(|word| memory.get(&key(word)).is_some())
            };
            let too_long = "e".repeat(ShapeRunCache::MAX_BYTES);
            for (word, glyphs, kept) in [
                ("a", quarter, [true, false, false, false]),
                ("b", quarter, [true, true, false, false]),
                ("c", quarter, [true, true, true, false]),
                (too_long.as_str(), &quarter[..0], [true, true, true, false]),
                ("d", quarter, [false, false, false, true]),
                ("a", quarter, [true, false, false, true]),
            ] {
                let first = &word[..1];
                assert_eq!(kept_after(word, glyphs), kept, "after {first}");
            }
        }

        /// A character that is found in one place can be missing in another: before its font is
        /// loaded, in italic or condensed text, or as a bracket in a line that runs the other
        /// way, if the font has only its mirror image. And if a font has only one part of a word,
        /// that part is found the next time too. A mark at the start of a word can take the next
        /// ones from their letter, and then the letter is found without them.
        #[test]
        fn a_character_that_was_missing_once_is_drawn_where_a_font_has_it() {
            let letter = "\u{634}";
            // The mirror image of U+2215, which DejaVu Sans Mono has.
            let (slash, mirrored) = ("\u{29f5}", "\u{202e}\u{29f5}");
            // The font does not have this letter, but it has an O with a macron and the accent.
            let (composed, in_a_word) = ("\u{1e52}", "\u{1e52}\u{378}");
            // Behind two marks it is drawn as one with them, and U+0659 is in no font.
            let (behind_one, behind_two) = ("\u{659}\u{1e52}", "\u{64b}\u{659}\u{1e52}");
            // The font has this Greek letter only in one piece, and the rules for Korean words
            // do not put the two parts together.
            let (in_parts, after_korean) = ("(\u{3b1}\u{345}", "(\u{ac00},\u{3b1}\u{345}");
            // The mark behind the pawn is in no font.
            let (marked, after_a_mark) = ("\u{265f}\u{659}", "\u{61a}\u{265f}\u{659}");
            let normal = &ICONS;
            let (italic, condensed) = (
                &ICONS.style(Style::Italic),
                &ICONS.stretch(Stretch::Condensed),
            );
            let mut fonts = with_only(icons());
            let without_letters = fonts.db().len();
            for (is_loaded, text, attrs, expected) in [
                (false, letter, normal, 1),
                (true, letter, italic, 1),
                (true, letter, condensed, 1),
                (true, letter, normal, 0),
                (true, slash, normal, 1),
                (true, mirrored, normal, 0),
                (true, in_a_word, normal, 1),
                (true, composed, normal, 0),
                (true, behind_two, normal, 3),
                (true, behind_one, normal, 1),
                (true, after_korean, normal, 3),
                (true, in_parts, normal, 0),
                (true, marked, normal, 2),
                (true, after_a_mark, normal, 2),
            ] {
                if is_loaded && fonts.db().len() == without_letters {
                    let face = crate::fonts::BUNDLED_FONT_FACES[0].to_vec();
                    fonts.db_mut().load_font_data(face);
                }
                let boxes = boxes(&mut fonts, text, attrs);
                assert_eq!(boxes, expected, "{text:?}, {attrs:?}, {is_loaded}");
            }
        }

        /// A font of another style and weight is only tried if it is asked for. So what was
        /// missing in one font is found when the user picks the other one.
        #[test]
        fn a_character_is_found_when_its_font_is_picked() {
            let mut fonts = icons();
            fonts.load_font_data(crate::fonts::BUNDLED_FONT_FACES[3].to_vec());
            let mut fonts = with_only(fonts);
            let boxes = [ICONS, APP].map(|attrs| boxes(&mut fonts, "a", &attrs));
            assert_eq!(boxes, [1, 0]);
        }

        /// The mark at the start of each word takes the one behind the pawn. In the first word that
        /// one is in no font. In the second it is, so the first mark is drawn there too, also with
        /// a character that nobody sees and that is not in both fonts.
        #[test]
        fn a_character_is_not_missing_because_of_its_neighbour() {
            let picked = Attrs::new().family(Family::Name("Fira Sans"));
            let mut both = only("Fira Sans");
            both.load_font_data(crate::fonts::BUNDLED_FONT_FACES[0].to_vec());
            for hidden in [
                "",
                "\u{200d}",
                "\u{34f}",
                "\u{fe00}",
                "\u{e0067}",
                "\u{e0100}",
            ] {
                let mut fonts = with_only(both.clone());
                let words =
                    ["\u{659}", "\u{65a}"].map(|mark| format!("\u{64b}{hidden}\u{2659}{mark}"));
                let boxes = words.map(|word| boxes(&mut fonts, &word, &picked));
                assert_eq!(boxes, [2, 0], "{hidden:?}");
            }
        }

        /// In a font without rules for Tamil, such as the one for icons, the parts of a word can
        /// change places. Then one of them ends before it starts, so it has no text of its own.
        #[test]
        fn a_word_whose_parts_are_out_of_order_is_laid_out() {
            let word = "\u{bc8}\u{200c}\u{bcb}\u{bcb}";
            let glyphs = glyphs(&mut with_only(icons()), word, &ICONS);
            let places = glyphs
                .iter()
                .map(|(_, _, place, ..)| (place.start, place.end));
            assert_eq!(places.collect::<Vec<_>>(), [(3, 0), (0, 12), (0, 12)]);

            // In a narrow view, that part has a row of its own.
            let mut fonts = with_only(icons());
            let mut buffer = Buffer::new(&mut fonts, Metrics::new(16.0, 20.0));
            buffer.set_size(&mut fonts, Some(20.0), Some(100.0));
            buffer.set_text(&mut fonts, word, &ICONS, Shaping::Advanced, None);
            buffer.shape_until_scroll(&mut fonts, false);
            assert_eq!(buffer.layout_runs().count(), 3);
        }

        /// The parts of a text, some of them in red, and its font. `None` loads another font.
        type Step = Option<(Vec<(&'static str, Attrs<'static>)>, Attrs<'static>)>;

        fn step() -> impl Strategy<Value = Step> {
            let parts = vec![
                "a", "-", " ", "\t", "<", RARE, UNKNOWN, "\u{301}", "\u{1e52}", "\u{634}",
                "\u{5e9}", "\u{202e}", "\u{29f5}", "\u{e800}", "\u{e33}",
            ];
            let parts = (prop::sample::select(parts), prop::bool::ANY);
            let text = prop::collection::vec(parts, 1..6);
            let families = prop::sample::select(vec![ICONS, APP]);
            let styles = prop::sample::select(vec![Style::Normal, Style::Italic, Style::Oblique]);
            let text = (text, families, styles).prop_map(|(text, attrs, style)| {
                let attrs = attrs.style(style);
                let red = attrs.clone().color(Color::rgb(255, 0, 0));
                let parts = text.into_iter().map(|(part, is_red)| {
                    let attrs = if is_red { &red } else { &attrs };
                    (part, attrs.clone())
                });
                Some((parts.collect::<Vec<_>>(), attrs))
            });
            prop_oneof![1 => Just(None), 6 => text]
        }

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(64))]

            /// Whatever was laid out before, a text looks the same as with fonts that have not
            /// been used yet.
            #[test]
            fn what_is_remembered_changes_no_text(steps in prop::collection::vec(step(), 1..12)) {
                let mut used = with_only(icons());
                // The bold and slanted one first, because it is only tried if it is asked for.
                let mut faces = crate::fonts::BUNDLED_FONT_FACES.iter().rev();
                used.db_mut().load_font_data(faces.next().unwrap().to_vec());
                for step in steps {
                    let Some((parts, attrs)) = step else {
                        if let Some(face) = faces.next() {
                            used.db_mut().load_font_data(face.to_vec());
                        }
                        continue;
                    };
                    let mut fresh = with_only(used.db().clone());
                    prop_assert_eq!(
                        glyphs_of(&mut used, parts.clone(), &attrs),
                        glyphs_of(&mut fresh, parts.clone(), &attrs),
                        "{:?} in {:?}", parts, attrs
                    );
                }
            }
        }
    }

    // --- Lines that hold text of both directions (#149) ---

    /// The Hebrew word "shalom", four letters written from right to left.
    const HEB: &str = "\u{5e9}\u{5dc}\u{5d5}\u{5dd}";
    const ARABIC: &str = "\u{645}\u{631}\u{62d}\u{628}\u{627}";

    /// Lines that hold several paragraphs of different directions, each with a name and
    /// whether its first paragraph runs from right to left. cosmic-text breaks lines only
    /// at `\r` and `\n`, but for the Unicode rules on direction a paragraph also ends at
    /// U+2029, U+0085 and U+001C to U+001E. cosmic-text 0.15.0 panics on every one of
    /// these lines. Our patched copy in `vendor/cosmic-text` lays out the whole line in
    /// the direction of its first paragraph (ADR-0263).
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
        let mut font_system = only_own_fonts();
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

    /// These signs open one part of the text inside the other. On the highest level, the letters run
    /// from left to right, and no level is left that runs the other way (#720).
    #[test]
    fn a_row_on_the_highest_level_of_direction_is_laid_out() {
        let signs = "\u{2067}\u{2066}".repeat(62) + "\u{2067}";
        let text = signs.clone() + &"some words ".repeat(30);
        let content = lay_out_at(300.0, Wrapping::Word, &text);
        let internal = content.0.borrow();
        let row = internal.editor.buffer().layout_runs().nth(3).unwrap();
        let words: String = row.glyphs.iter().map(|g| &text[g.start..g.end]).collect();
        assert!(words.len() > 20 && text.contains(&words), "{words:?}");
        assert!(row.glyphs.is_sorted_by(|a, b| a.x < b.x));
    }

    #[test]
    fn mixed_direction_paragraph_lines_open_lay_out_draw_and_round_trip() {
        // What happens when a file is opened: the widget gets the text, lays it out and
        // draws it (#149). With wrapping and without, because `layout` treats
        // right-to-left text differently without it (ADR-0071).
        for (label, line, _) in mixed_direction_lines() {
            for wrapping in [Wrapping::None, Wrapping::Word] {
                let document = format!("first line\n{line}\nlast line");
                let content = content_of(&document);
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

        let mut pasted = content_of("abc");
        lay_out(&pasted);
        pasted.perform(Action::Move(Motion::DocumentEnd));
        pasted.perform(Action::Edit(Edit::Paste(Arc::new(format!(
            "\u{2029}{HEB}"
        )))));
        lay_out(&pasted);
        assert_eq!(pasted.text(), format!("abc\u{2029}{HEB}"));

        let mut typed = content_of("abc");
        typed.perform(Action::Move(Motion::DocumentEnd));
        typed.perform(Action::Edit(Edit::Insert('\u{2029}')));
        lay_out(&typed);
        typed.perform(Action::Edit(Edit::Insert('\u{5e9}')));
        lay_out(&typed);
        assert_eq!(typed.text(), "abc\u{2029}\u{5e9}");
    }
}
