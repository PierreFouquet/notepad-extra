#![no_main]
//! Fuzz the pure string helpers. They must never panic, whatever the input: broken
//! paths, a lone `\r`, huge texts.

use libfuzzer_sys::fuzz_target;
use notepad_core::EndOfLine;
use notepad_core::{find, text};
use std::path::Path;

fuzz_target!(|s: String| {
    let _ = EndOfLine::detect(&s);
    let canonical = EndOfLine::to_lf(&s);
    let _ = EndOfLine::Lf.join(&canonical);
    let _ = EndOfLine::Crlf.join(&canonical);
    let _ = text::basename(Path::new(&s));
    // Finding the language (#32): any path has to give one without a panic.
    let _ = notepad_syntax::detect(&s);

    // The helpers that turn offsets into positions and back, as the status bar (#37)
    // and go to line need. Any byte offset and any line and column are allowed, also
    // past the end or inside a character. They are moved to a valid place and never
    // cause a panic.
    let _ = find::line_count(&s);
    for off in [
        0,
        s.len() / 2,
        s.len(),
        s.len().saturating_add(7),
        usize::MAX,
    ] {
        let (line, col) = find::line_col_of(&s, off);
        let _ = find::goto_line_offset(&s, off);
        let _ = find::offset_at(&s, off, off);
        // And from the position back to an offset.
        let _ = find::offset_at(&s, line, col);
    }
});
