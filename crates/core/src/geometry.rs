//! The sums behind the line-number gutter and the scrollbars of the `text_editor`
//! widget (#79), which builds its rectangles from these numbers
//! (`crates/iced/src/text_editor.rs`). Plain numbers only, no `iced` types. Why
//! they are here and not in the widget: ADR-0070.

/// Space in logical px on each side of the line numbers (#41). The widget needs it
/// too, to align the numbers to the right.
pub const GUTTER_PAD: f32 = 6.0;

/// The shortest a scrollbar thumb gets, in logical px (#34), so that it can still
/// be grabbed in a very long document.
pub const MIN_THUMB_LEN: f32 = 24.0;

/// How many decimal digits `n` has, at least 1: an empty document still shows "1".
/// The gutter is made wide enough for its largest line number with this.
pub fn digit_count(n: usize) -> u32 {
    n.max(1).ilog10() + 1
}

/// Width in logical px of the line-number gutter for `line_count` lines at
/// `text_size` px, or `0.0` when it is switched off (#41): room for the widest line
/// number, and [`GUTTER_PAD`] on each side.
///
/// The widget must use this width everywhere, or clicks land in the wrong column.
pub fn gutter_width(enabled: bool, line_count: usize, text_size: f32) -> f32 {
    if !enabled {
        return 0.0;
    }
    // A digit of the default font is about 0.6 em wide. [`GUTTER_PAD`] covers the
    // rest.
    let digits = digit_count(line_count) as f32;
    (digits * text_size * 0.6).ceil() + GUTTER_PAD * 2.0
}

/// What is left of `width` px after taking off the `gutter`. Never negative, also
/// when the gutter is wider than the whole area (#41).
pub fn inset_width(width: f32, gutter: f32) -> f32 {
    (width - gutter).max(0.0)
}

/// The thumb of one scrollbar (#34): how long it is, where on its track it sits,
/// and how far the document can scroll.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollThumb {
    /// Thumb length in px, never below [`MIN_THUMB_LEN`].
    pub length: f32,
    /// Start of the thumb, in px from the start of the track.
    pub offset_along_track: f32,
    /// How far the content can scroll (what does not fit in the viewport). At least
    /// `1.0`, so it is safe to divide by it.
    pub max_scroll: f32,
}

/// Work out the thumb for one scrollbar, horizontal or vertical. `viewport_len` is
/// the visible part, `content_len` the whole, `offset` how far it is scrolled now
/// and `track_len` the length of the track, all in px along the same direction.
///
/// An `offset` below zero or past the end is moved into the range first.
pub fn scroll_thumb(
    viewport_len: f32,
    content_len: f32,
    offset: f32,
    track_len: f32,
) -> ScrollThumb {
    let ratio = (viewport_len / content_len).min(1.0);
    let length = (track_len * ratio).max(MIN_THUMB_LEN);
    let max_scroll = (content_len - viewport_len).max(1.0);
    let travel = track_len - length;
    let offset_along_track = travel * (offset.clamp(0.0, max_scroll) / max_scroll);
    ScrollThumb {
        length,
        offset_along_track,
        max_scroll,
    }
}

/// How far to scroll when the thumb is dragged to `offset_along_track`: the reverse of
/// [`scroll_thumb`]. `travel` is how far the thumb can move, which is the length of the
/// track without its own. Dragged past an end of the track, it counts as at that end.
pub fn scroll_offset(offset_along_track: f32, travel: f32, max_scroll: f32) -> f32 {
    (offset_along_track / travel.max(1.0)).clamp(0.0, 1.0) * max_scroll
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn gutter_is_zero_when_disabled() {
        assert_eq!(gutter_width(false, 100_000, 14.0), 0.0);
    }

    #[test]
    fn gutter_grows_with_the_line_count_digits() {
        let one = gutter_width(true, 9, 14.0);
        let two = gutter_width(true, 99, 14.0);
        let three = gutter_width(true, 999, 14.0);
        assert!(two > one, "two digits are wider than one");
        assert!(three > two, "three digits are wider than two");
        // A document with one line still gets a gutter, one digit wide.
        assert!(gutter_width(true, 1, 14.0) > 0.0);
    }

    #[test]
    fn gutter_scales_with_font_size() {
        assert!(gutter_width(true, 100, 24.0) > gutter_width(true, 100, 12.0));
    }

    #[test]
    fn gutter_width_is_the_exact_reserved_strip() {
        // The tests above only check that the width grows, and a wrong formula such
        // as `digits + text_size` grows too. So this one checks the numbers
        // themselves: ceil(digits * text_size * 0.6) + GUTTER_PAD * 2.
        assert_eq!(gutter_width(true, 9, 14.0), 21.0); // 1 digit: ceil(8.4) + 12
        assert_eq!(gutter_width(true, 99, 14.0), 29.0); // 2 digits: ceil(16.8) + 12
        assert_eq!(gutter_width(true, 999, 14.0), 38.0); // 3 digits: ceil(25.2) + 12
        // Half the font size is not half the gutter, because the padding stays the
        // same.
        assert_eq!(gutter_width(true, 9, 7.0), 17.0); // ceil(4.2) + 12
    }

    #[test]
    fn digit_count_counts_decimal_digits() {
        assert_eq!(digit_count(0), 1); // an empty document shows "1"
        assert_eq!(digit_count(1), 1);
        assert_eq!(digit_count(9), 1);
        assert_eq!(digit_count(10), 2);
        assert_eq!(digit_count(999), 3);
        assert_eq!(digit_count(1000), 4);
    }

    #[test]
    fn inset_width_never_goes_negative() {
        assert_eq!(inset_width(100.0, 30.0), 70.0);
        assert_eq!(inset_width(100.0, 100.0), 0.0);
        // A gutter wider than the area leaves zero, not less.
        assert_eq!(inset_width(40.0, 50.0), 0.0);
    }

    #[test]
    fn thumb_is_at_least_the_minimum_length() {
        // A document far taller than the viewport still gets a thumb that can be
        // grabbed.
        let t = scroll_thumb(100.0, 1_000_000.0, 0.0, 300.0);
        assert!(t.length >= MIN_THUMB_LEN);
    }

    #[test]
    fn thumb_sits_at_the_track_start_when_unscrolled() {
        let t = scroll_thumb(100.0, 400.0, 0.0, 300.0);
        assert_eq!(t.offset_along_track, 0.0);
    }

    #[test]
    fn thumb_geometry_is_exact() {
        // The other tests only check that the thumb is long enough, starts at 0 and
        // moves forward. They would also pass with `content_len + viewport_len` in
        // place of `-`, so this one checks the numbers.
        // viewport 100 of content 400 on a 300px track, scrolled halfway (150):
        //   ratio   = 100/400              = 0.25
        //   length  = 300 * 0.25           = 75
        //   max     = 400 - 100            = 300
        //   travel  = 300 - 75             = 225
        //   along   = 225 * (150 / 300)    = 112.5
        let t = scroll_thumb(100.0, 400.0, 150.0, 300.0);
        assert_eq!(t.length, 75.0);
        assert_eq!(t.max_scroll, 300.0);
        assert_eq!(t.offset_along_track, 112.5);

        // Scrolled to the end, the thumb touches the end of the track.
        let end = scroll_thumb(100.0, 400.0, 300.0, 300.0);
        assert_eq!(end.offset_along_track, 225.0);
    }

    #[test]
    fn thumb_travels_toward_the_end_as_offset_grows() {
        let track = 300.0;
        let top = scroll_thumb(100.0, 400.0, 0.0, track);
        let mid = scroll_thumb(100.0, 400.0, top.max_scroll / 2.0, track);
        let bot = scroll_thumb(100.0, 400.0, top.max_scroll, track);
        assert!(mid.offset_along_track > top.offset_along_track);
        assert!(bot.offset_along_track > mid.offset_along_track);
    }

    #[test]
    fn dragging_the_thumb_scrolls_to_where_scroll_thumb_would_put_it() {
        // The same bar as in `thumb_geometry_is_exact`.
        for offset in [0.0, 150.0, 300.0] {
            let t = scroll_thumb(100.0, 400.0, offset, 300.0);
            let travel = 300.0 - t.length;
            assert_eq!(
                scroll_offset(t.offset_along_track, travel, t.max_scroll),
                offset
            );
        }
        // Dragged past either end of the track.
        assert_eq!(scroll_offset(-10.0, 225.0, 300.0), 0.0);
        assert_eq!(scroll_offset(500.0, 225.0, 300.0), 300.0);
        // The track has no room for the thumb to move.
        assert_eq!(scroll_offset(0.0, 0.0, 300.0), 0.0);
        assert_eq!(scroll_offset(0.0, -4.0, 300.0), 0.0);
    }

    proptest! {
        /// The gutter width is finite, never negative, and zero only when it is
        /// switched off, for any number of lines and any sensible font size.
        #[test]
        fn gutter_width_is_finite_and_nonnegative(
            enabled in any::<bool>(),
            line_count in 0usize..2_000_000,
            text_size in 1.0f32..200.0,
        ) {
            let w = gutter_width(enabled, line_count, text_size);
            prop_assert!(w.is_finite());
            prop_assert!(w >= 0.0);
            prop_assert_eq!(w == 0.0, !enabled);
        }

        /// `inset_width` is never negative and never more than the original width.
        #[test]
        fn inset_width_stays_in_range(width in 0.0f32..10_000.0, gutter in 0.0f32..10_000.0) {
            let w = inset_width(width, gutter);
            prop_assert!(w >= 0.0);
            prop_assert!(w <= width);
        }

        /// The thumb never panics or gives NaN, keeps its shortest length, and
        /// keeps `max_scroll >= 1.0` so that it is safe to divide by, for every
        /// value the widget can pass.
        #[test]
        fn thumb_geometry_is_well_formed(
            viewport in 1.0f32..5_000.0,
            content in 1.0f32..5_000_000.0,
            offset in -10_000.0f32..5_000_000.0,
            track in 1.0f32..5_000.0,
        ) {
            let t = scroll_thumb(viewport, content, offset, track);
            prop_assert!(t.length.is_finite() && t.length >= MIN_THUMB_LEN);
            prop_assert!(t.max_scroll >= 1.0);
            prop_assert!(t.offset_along_track.is_finite());
            // Wherever the content is scrolled to, the thumb stays on its track, if that is
            // long enough for one.
            let end = (track - t.length).max(0.0);
            prop_assert!(
                track < MIN_THUMB_LEN || (0.0..=end).contains(&t.offset_along_track),
                "{:?} on a track of {}", t, track
            );
        }
    }
}
