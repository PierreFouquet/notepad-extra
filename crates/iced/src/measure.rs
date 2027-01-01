//! How wide a text is, for what has to be placed before iced lays it out (ADR-0326).

use iced::advanced::text;
use iced::{Font, Size, alignment};
use std::cell::RefCell;
use std::collections::HashMap;

/// The width of `content` on one line in `font` at `size`, rounded up to whole pixels.
///
/// For short texts of the interface only, because it shapes `content`.
pub fn text_width<P: text::Paragraph>(content: &str, font: P::Font, size: f32) -> f32 {
    let paragraph = P::with_text(text::Text {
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

/// How many widths [`kept_width`] holds before it starts over.
const MOST: usize = 1_000;

thread_local! {
    static KEPT: RefCell<HashMap<(Font, u32, String), f32>> = RefCell::default();
}

/// [`text_width`] of the app's renderer, measured once for each text, font and size. `view`
/// asks for the same texts after every message, and measuring one locks all fonts.
pub fn kept_width(content: &str, font: Font, size: f32) -> f32 {
    type Paragraph = <iced::Renderer as text::Renderer>::Paragraph;
    KEPT.with_borrow_mut(|kept| {
        let key = (font, size.to_bits(), content.to_owned());
        if kept.len() >= MOST && !kept.contains_key(&key) {
            kept.clear();
        }
        let measure = || text_width::<Paragraph>(content, font, size);
        *kept.entry(key).or_insert_with(measure)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        /// What is kept is what a measurement gives, whatever was asked before.
        #[test]
        fn a_kept_width_is_a_measured_one(
            asked in prop::collection::vec(("[aMi ]{0,4}", 0..2usize, 1..3u8), 1..20),
        ) {
            type Paragraph = <iced::Renderer as text::Renderer>::Paragraph;
            for (words, font, size) in asked {
                let font = [Font::DEFAULT, Font::MONOSPACE][font];
                let size = 12.0 * f32::from(size);
                let measured = text_width::<Paragraph>(&words, font, size);
                prop_assert_eq!(kept_width(&words, font, size), measured);
            }
        }
    }

    #[test]
    fn a_kept_width_costs_no_measurement() {
        let start = std::time::Instant::now();
        for _ in 0..200_000 {
            kept_width("Remove Duplicate Lines", Font::DEFAULT, 14.0);
        }
        // Measuring it each time takes over 5 s in a debug build.
        let took = start.elapsed();
        assert!(took.as_secs() < 3, "{took:?}");
    }

    #[test]
    fn the_kept_widths_start_over_when_there_are_too_many() {
        for i in 0..=MOST {
            kept_width(&i.to_string(), Font::DEFAULT, 16.0);
        }
        assert_eq!(KEPT.with_borrow(HashMap::len), 1);
    }
}
