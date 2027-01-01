//! How wide a text is, for what has to be placed before iced lays it out (ADR-0326).

use iced::advanced::text::{self, Paragraph as _};
use iced::{Font, Size, alignment};

/// The width of `content` on one line in `font` at `size`, rounded up to whole pixels.
///
/// For short texts of the interface only, because it shapes `content`.
pub fn text_width(content: &str, font: Font, size: f32) -> f32 {
    let paragraph = <iced::Renderer as text::Renderer>::Paragraph::with_text(text::Text {
        content,
        bounds: Size::INFINITE,
        size: size.into(),
        line_height: Default::default(),
        font,
        align_x: Default::default(),
        align_y: alignment::Vertical::Top,
        shaping: Default::default(),
        wrapping: text::Wrapping::None,
    });
    paragraph.min_width().ceil()
}
