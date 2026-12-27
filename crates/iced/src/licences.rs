//! The licences of the libraries in the app, built into the program (ADR-0277).

use flate2::bufread::ZlibDecoder;
use std::io::Read;

/// The file `packaging/THIRD-PARTY-LICENSES.txt`, compressed by `build.rs`.
const PACKED: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/licences.zlib"));

/// The text of the file. It is unpacked on each call.
pub fn text() -> String {
    let mut text = String::new();
    ZlibDecoder::new(PACKED)
        .read_to_string(&mut text)
        .expect("build.rs has compressed a text file");
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_in_the_program_is_the_packaged_file() {
        let packaged = include_str!("../../../packaging/THIRD-PARTY-LICENSES.txt");
        // Not `assert_eq!`, which would print both texts.
        assert!(text() == packaged, "the two differ");
    }

    /// ADR-0277 lets the program grow by less than 100 KB.
    #[test]
    fn the_licences_are_built_in_compressed() {
        assert!(PACKED.len() < 100_000, "{} bytes", PACKED.len());
    }
}
