//! Detecting, decoding and encoding the bytes of a file (#50, #59, #103).
//!
//! In memory all text is UTF-8. This module turns the **bytes** of a file into such
//! a `String` and back. The shell reads and writes the file itself (ADR-0004).
//!
//! Callers can rely on three things:
//! - **No bytes cause a panic.** [`Decode::Detect`] always returns some text, with U+FFFD
//!   for what is not valid, so a binary file opens too (ADR-0034).
//! - **UTF-8 comes back byte for byte.** A valid UTF-8 file without a BOM is
//!   written back as it was (#103).
//! - **No save loses characters unnoticed.** [`encode_for_save`] returns `Err` if
//!   the encoding does not have a character of the text (ADR-0036).
//!
//! The work is done by [`encoding_rs`], and [`chardetng`] guesses the encoding of a
//! file without a BOM (ADR-0141).

use chardetng::{EncodingDetector, Iso2022JpDetection, Utf8Detection};
use encoding_rs::{
    DecoderResult, EUC_JP, EncoderResult, Encoding, GB18030, GBK, ISO_8859_2, ISO_8859_15,
    SHIFT_JIS, UTF_8, UTF_16BE, UTF_16LE, WINDOWS_1252,
};
use std::collections::HashMap;
use std::ops::Range;

/// The encoding of a document, and whether its file starts with a BOM.
///
/// Only UTF-8 and UTF-16 can have a BOM. `bom` makes the difference between
/// `"UTF-8"` and `"UTF-8 BOM"` in the list, and it remembers whether the file had
/// one, so that a save writes it back (ADR-0139). A file in `GBK` also remembers which
/// code its `€` had.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FileEncoding {
    enc: &'static Encoding,
    bom: bool,
    /// Whether the file is read as `GBK` and has `A2 E3` for a `€`, which GB 18030 has
    /// and `GBK` does not. A save then writes GB 18030 (#451).
    long_euro: bool,
}

/// UTF-8 without a BOM (ADR-0140).
impl Default for FileEncoding {
    fn default() -> Self {
        FileEncoding {
            enc: UTF_8,
            bom: false,
            long_euro: false,
        }
    }
}

/// One encoding in the list: its label, the encoding, and whether it writes a BOM.
/// `label` and `from_label` both read [`ENCODINGS`], and `options_match_table`
/// checks that [`options`] fits too.
struct Entry {
    label: &'static str,
    enc: &'static Encoding,
    bom: bool,
}

/// The encodings in the list, in this order. More are to come (#299, ADR-0143).
/// UTF-16 has a BOM here (ADR-0142), the ones after it never do. [`Decode::Detect`]
/// can also find encodings that are not in the list.
static ENCODINGS: &[Entry] = &[
    Entry {
        label: "UTF-8",
        enc: UTF_8,
        bom: false,
    },
    Entry {
        label: "UTF-8 BOM",
        enc: UTF_8,
        bom: true,
    },
    Entry {
        label: "UTF-16 LE",
        enc: UTF_16LE,
        bom: true,
    },
    Entry {
        label: "UTF-16 BE",
        enc: UTF_16BE,
        bom: true,
    },
    Entry {
        label: "Windows-1252",
        enc: WINDOWS_1252,
        bom: false,
    },
    Entry {
        label: "ISO-8859-2",
        enc: ISO_8859_2,
        bom: false,
    },
    Entry {
        label: "ISO-8859-15",
        enc: ISO_8859_15,
        bom: false,
    },
    Entry {
        label: "Shift_JIS",
        enc: SHIFT_JIS,
        bom: false,
    },
    Entry {
        label: "GBK",
        enc: GBK,
        bom: false,
    },
];

/// The labels in the list, in this order. The test `options_match_table` checks
/// that they are the same as in [`ENCODINGS`].
static OPTIONS: &[&str] = &[
    "UTF-8",
    "UTF-8 BOM",
    "UTF-16 LE",
    "UTF-16 BE",
    "Windows-1252",
    "ISO-8859-2",
    "ISO-8859-15",
    "Shift_JIS",
    "GBK",
];

impl FileEncoding {
    /// The label in the status bar. An encoding that was guessed and is not in the
    /// list is shown by its official name (WHATWG).
    pub fn label(self) -> &'static str {
        ENCODINGS
            .iter()
            .find(|e| e.enc == self.enc && e.bom == self.bom)
            .map(|e| e.label)
            .unwrap_or_else(|| self.enc.name())
    }

    /// The encoding for a label from the list, or `None` for one that is not in it.
    /// The caller then changes nothing.
    pub fn from_label(label: &str) -> Option<FileEncoding> {
        ENCODINGS
            .iter()
            .find(|e| e.label == label)
            .map(|e| FileEncoding {
                enc: e.enc,
                bom: e.bom,
                long_euro: false,
            })
    }

    /// `enc` without a BOM, as a guess finds it.
    fn without_bom(enc: &'static Encoding) -> Self {
        FileEncoding {
            enc,
            bom: false,
            long_euro: false,
        }
    }

    /// This encoding for a file with these `bytes` and this `text` (#451).
    fn with_euro_of(self, bytes: &[u8], text: &str) -> Self {
        FileEncoding {
            long_euro: self.enc == GBK && text.contains('€') && has_long_euro(bytes),
            ..self
        }
    }
}

/// Whether `bytes`, read as `GBK`, have the code `A2 E3`. The bytes of two codes side by
/// side do not count, so this goes from one code to the next.
fn has_long_euro(mut bytes: &[u8]) -> bool {
    loop {
        let len = match *bytes {
            [] => return false,
            [0xA2, 0xE3, ..] => return true,
            // A code of four bytes, then one of two.
            [0x81..=0xFE, 0x30..=0x39, 0x81..=0xFE, 0x30..=0x39, ..] => 4,
            [0x81..=0xFE, 0x30..=0x39, ..] => 1,
            [0x81..=0xFE, _, ..] => 2,
            _ => 1,
        };
        bytes = &bytes[len..];
    }
}

/// The labels in the list, in this order.
pub fn options() -> &'static [&'static str] {
    OPTIONS
}

/// How many bytes the encoding is guessed from. Words that are only ASCII do not count, and
/// the last word that does is read to its end (ADR-0259).
const GUESSED_FROM: usize = 1024 * 1024;

/// How to turn the bytes of a file into text (ADR-0037).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decode {
    /// In the encoding that is detected from the bytes, as when a file is opened.
    Detect,
    /// In this encoding, which the file had before another program changed it, unless
    /// the bytes show a different one. Then as in [`Decode::Detect`] (ADR-0247).
    Keep(FileEncoding),
    /// In this encoding, and only if all bytes are valid in it (ADR-0037).
    Strict(FileEncoding),
}

impl Decode {
    /// Decode `bytes` this way and return the text with the encoding it had. Only
    /// [`Decode::Strict`] can fail. The bytes are taken over, so valid UTF-8 becomes
    /// the text without a copy (ADR-0145), unless the file keeps UTF-16. The `bool` says
    /// whether bytes that are not valid were replaced. It is never `true` for
    /// [`Decode::Strict`].
    pub fn decode(self, bytes: Vec<u8>) -> Result<(String, FileEncoding, bool), String> {
        match self {
            Decode::Detect => Ok(decode_owned(bytes, None)),
            Decode::Keep(had) => Ok(decode_owned(bytes, Some(had))),
            Decode::Strict(encoding) => {
                decode_strict_owned(bytes, encoding).map(|(text, enc)| (text, enc, false))
            }
        }
    }
}

/// Detect the encoding of `bytes` and decode them. Never fails and never panics: a
/// binary file opens too (ADR-0034). The first of these that fits decides
/// (ADR-0248):
///
/// 1. A **BOM** of UTF-8 or UTF-16. It is not part of the text, and `bom` is
///    `true`.
/// 2. **Valid UTF-8**, also if the bytes end in the middle of a letter and an earlier
///    one is not ASCII.
/// 3. The **guess of [`chardetng`]**, which always names an encoding: Windows-1252
///    if it recognises nothing (ADR-0144). For a large file it is made from the first
///    part, if the rest is valid in that encoding too (ADR-0259). Before a text is taken
///    for Windows-1252, it is checked whether it is one in `GBK`, `Shift_JIS` or the like
///    that ends in the middle of a letter (ADR-0267).
///
/// Bytes that are not valid in that encoding become U+FFFD, and the `bool` is `true`.
/// Saving the text over the file then loses those bytes (ADR-0224).
///
/// It takes the bytes over (ADR-0145). Valid UTF-8, which most files are, becomes the
/// `String` without a copy, even with a BOM. Any other encoding needs new memory for
/// the text.
///
/// `had` is the encoding that the file had before, if that is known. It comes before the
/// guess, and before UTF-8 if all bytes are ASCII ([`Decode::Keep`]).
fn decode_owned(mut bytes: Vec<u8>, had: Option<FileEncoding>) -> (String, FileEncoding, bool) {
    // The bytes read now decide about the `€` (#451), not the ones read before.
    let had = had.map(|had| FileEncoding {
        long_euro: false,
        ..had
    });
    if bytes.is_empty() {
        return (String::new(), had.unwrap_or_default(), false);
    }
    if let Some((enc, bom_len)) = Encoding::for_bom(&bytes) {
        let detected = FileEncoding {
            enc,
            bom: true,
            long_euro: false,
        };
        if enc == UTF_8 {
            bytes.drain(..bom_len);
            return match String::from_utf8(bytes) {
                Ok(text) => (text, detected, false),
                Err(err) => (err.into_utf8_lossy(), detected, true),
            };
        }
        let (text, lossy) = enc.decode_without_bom_handling(&bytes[bom_len..]);
        return (text.into_owned(), detected, lossy);
    }
    // If the BOM is gone, the encoding is not the same any more. And UTF-8 has its own
    // rules below.
    let had = had.filter(|had| !had.bom && had.enc != UTF_8);
    let bytes = match String::from_utf8(bytes) {
        Ok(text) => match had.filter(|_| text.is_ascii()) {
            None => return (text, FileEncoding::default(), false),
            // ASCII is the same in all old encodings.
            Some(had) if had.enc.is_ascii_compatible() => return (text, had, false),
            // But in UTF-16 two bytes make one letter, so the bytes have to be decoded.
            Some(_) => text.into_bytes(),
        },
        Err(err) => {
            // Without a length, the error is a letter that is cut off at the end.
            let cut_off = err.utf8_error().error_len().is_none();
            let before = &err.as_bytes()[..err.utf8_error().valid_up_to()];
            if cut_off && !before.is_ascii() {
                return (err.into_utf8_lossy(), FileEncoding::default(), true);
            }
            // Get the bytes back. Nothing was copied.
            err.into_bytes()
        }
    };
    let (text, encoding, lossy) = decode_old(&bytes, had);
    let encoding = encoding.with_euro_of(&bytes, &text);
    (text, encoding, lossy)
}

/// The rest of [`decode_owned`], for bytes that are no UTF-8 and have no BOM, or for
/// ASCII in a file that was in UTF-16.
fn decode_old(bytes: &[u8], had: Option<FileEncoding>) -> (String, FileEncoding, bool) {
    if let Some(had) = had
        && let Some((text, cut_off)) = decode_up_to_a_cut(bytes, had.enc)
    {
        return (text, had, cut_off);
    }
    // Both ISO-2022-JP and UTF-8 may be guessed (ADR-0248). Valid UTF-8 never gets
    // here, because ASCII always fits UTF-16.
    let mut detector = EncodingDetector::new(Iso2022JpDetection::Allow);
    // Words that are only ASCII are left out. Without an escape character in the file, that
    // never changes the guess. Commas and full stops must not end a word, because the crate
    // looks at the ones after Hebrew letters (ADR-0259).
    let words = bytes
        .split_inclusive(|byte| byte.is_ascii_whitespace() || b"'\"".contains(byte))
        .filter(|word| !word.is_ascii());
    // They are put together first, because `feed` is slow if it is called for each word.
    let (mut part, mut fed) = (Vec::new(), 0);
    for word in words {
        part.extend_from_slice(word);
        if part.len() >= GUESSED_FROM.max(fed) {
            detector.feed(&part, false);
            let enc = detector.guess(None, Utf8Detection::Allow);
            if let Some((text, cut_off)) = decode_up_to_a_cut(bytes, enc)
                && (!cut_off || looks_cut_off(bytes))
            {
                return (text, FileEncoding::without_bom(enc), cut_off);
            }
            fed += part.len();
            part.clear();
        }
    }
    detector.feed(&part, false);
    // Until it knows that the file ends here, a letter that is cut off rules out nothing.
    let if_cut_off = detector.guess(None, Utf8Detection::Allow);
    detector.feed(b"", true);
    let enc = detector.guess(None, Utf8Detection::Allow);
    if enc == WINDOWS_1252
        && if_cut_off != enc
        && looks_cut_off(bytes)
        && let Some((text, true)) = decode_up_to_a_cut(bytes, if_cut_off)
    {
        let enc = if_cut_off;
        return (text, FileEncoding::without_bom(enc), true);
    }
    let (text, lossy) = enc.decode_without_bom_handling(bytes);
    (text.into_owned(), FileEncoding::without_bom(enc), lossy)
}

/// Decode `bytes` in `enc`, or return `None` if some of them are not valid in it. A letter
/// that is cut off at the end is allowed. It becomes one U+FFFD, and the `bool` is `true`.
fn decode_up_to_a_cut(bytes: &[u8], enc: &'static Encoding) -> Option<(String, bool)> {
    let mut decoder = enc.new_decoder_without_bom_handling();
    // No byte becomes more than three, and `encoding_rs` wants a few more to be free
    // than it writes.
    let mut text = String::with_capacity(3 * bytes.len() + 3);
    // With `false`, a letter that is cut off at the end is no error.
    let (result, _) = decoder.decode_to_string_without_replacement(bytes, &mut text, false);
    if result != DecoderResult::InputEmpty {
        return None;
    }
    // Now it is, and it becomes U+FFFD.
    let (.., cut_off) = decoder.decode_to_string(b"", &mut text, true);
    Some((text, cut_off))
}

/// Whether `bytes` are more likely a text in `GBK`, `Shift_JIS` or the like that ends in
/// the middle of a letter than one in Windows-1252. The numbers are those of ADR-0267.
fn looks_cut_off(bytes: &[u8]) -> bool {
    let Some(&last) = bytes.last().filter(|last| !last.is_ascii()) else {
        return false;
    };
    // Windows-1252 has nearly all of its letters from 0xC0 on, and its signs before that.
    // Read in it, a Chinese word looks like `·þÎñ`, with letters and signs side by side.
    let mut seen = [false; 256];
    seen[usize::from(last)] = true;
    let mut seen_pairs = vec![false; 1 << 16];
    let mut pairs = 0;
    for pair in bytes.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        seen[usize::from(a)] = true;
        if a.min(b) >= 0x80 && (a < 0xC0) != (b < 0xC0) {
            let seen_before = &mut seen_pairs[usize::from(a) << 8 | usize::from(b)];
            pairs += usize::from(!*seen_before);
            *seen_before = true;
            if pairs == 10 {
                return true;
            }
        }
    }
    let different = |range: Range<usize>| seen[range].iter().filter(|&&seen| seen).count();
    pairs >= 4 && 3 * different(0x80..0xC0) >= different(0x80..256)
}

/// Decode `bytes` as `want` for "Reopen as…". A BOM of that encoding is not part of
/// the text, and `bom` in the result says whether there was one. Returns `Err` if any
/// bytes are not valid in that encoding (ADR-0037). In the encodings with one byte for
/// each character every byte is valid, so those never fail.
///
/// It takes the bytes over, and valid UTF-8 is not copied (#126). The standard library
/// and `encoding_rs` agree on what valid UTF-8 is, and a random test checks that both
/// ways give the same.
fn decode_strict_owned(
    bytes: Vec<u8>,
    want: FileEncoding,
) -> Result<(String, FileEncoding), String> {
    let (strip, bom) = matching_bom(&bytes, want);
    let decoded = FileEncoding {
        enc: want.enc,
        bom,
        long_euro: false,
    };
    if want.enc == UTF_8 {
        let mut bytes = bytes;
        bytes.drain(..strip);
        return match String::from_utf8(bytes) {
            Ok(text) => Ok((text, decoded)),
            Err(err) => Err(reopen_refused(err.as_bytes(), want)),
        };
    }
    let body = &bytes[strip..];
    match want
        .enc
        .decode_without_bom_handling_and_without_replacement(body)
    {
        Some(text) => {
            let decoded = decoded.with_euro_of(body, &text);
            Ok((text.into_owned(), decoded))
        }
        None => Err(reopen_refused(body, want)),
    }
}

/// How many bytes at the start to skip when decoding as `want`, and whether there
/// is a BOM. Only a BOM of that encoding is skipped. Any other one is ordinary
/// text, for example a UTF-16 BOM in a file that is reopened as Windows-1252.
fn matching_bom(bytes: &[u8], want: FileEncoding) -> (usize, bool) {
    match Encoding::for_bom(bytes) {
        Some((bom_enc, bom_len)) if bom_enc == want.enc => (bom_len, true),
        _ => (0, false),
    }
}

/// The error for a file that cannot be reopened as `want`. It names the encoding
/// and how many places are not valid.
fn reopen_refused(body: &[u8], want: FileEncoding) -> String {
    let n = count_malformed(body, want.enc);
    format!(
        "Cannot reopen as {}: {} byte sequence(s) not valid {}",
        want.label(),
        n,
        want.label()
    )
}

/// How many places in `bytes` are not valid in `enc`. A U+FFFD that is really in the
/// file does not count (#214). This decodes everything once more, which is fine because
/// it only runs for an error.
fn count_malformed(mut bytes: &[u8], enc: &'static Encoding) -> usize {
    let mut decoder = enc.new_decoder_without_bom_handling();
    let mut text = [0; 1024]; // not used
    let mut n = 0;
    loop {
        // This stops at each place that is not valid, and goes on after it.
        let (result, read, _) = decoder.decode_to_utf8_without_replacement(bytes, &mut text, true);
        bytes = &bytes[read..];
        match result {
            DecoderResult::InputEmpty => return n,
            DecoderResult::OutputFull => {}
            DecoderResult::Malformed(..) => n += 1,
        }
    }
}

/// Encode `text` for saving, with a BOM if the encoding has one. UTF-8 and UTF-16
/// have every character and always work. Any other encoding returns `Err` if it
/// lacks a character of the text, with its name and how many are missing. The
/// caller then **must not write the file** (ADR-0036). No encoding lacks a character
/// that a file in it can be read with (#425, ADR-0243).
pub fn encode_for_save(text: &str, encoding: FileEncoding) -> Result<Vec<u8>, String> {
    let enc = encoding.enc;
    if enc == UTF_8 {
        let mut out = Vec::with_capacity(text.len() + 3);
        if encoding.bom {
            out.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
        }
        out.extend_from_slice(text.as_bytes());
        return Ok(out);
    }
    if enc == UTF_16LE || enc == UTF_16BE {
        let big_endian = enc == UTF_16BE;
        let mut out = Vec::with_capacity(text.len() * 2 + 2);
        if encoding.bom {
            out.extend_from_slice(if big_endian {
                &[0xFE, 0xFF]
            } else {
                &[0xFF, 0xFE]
            });
        }
        // `encoding_rs` cannot write UTF-16, so it is done here.
        for unit in text.encode_utf16() {
            let pair = if big_endian {
                unit.to_be_bytes()
            } else {
                unit.to_le_bytes()
            };
            out.extend_from_slice(&pair);
        }
        return Ok(out);
    }
    let enc = if encoding.long_euro { GB18030 } else { enc };
    encode_exactly(text, enc).map_err(|missing| {
        format!(
            "Cannot save as {}: {missing} character(s) not representable",
            encoding.label()
        )
    })
}

/// `text` in `enc`, or how many of its characters the encoding does not have.
fn encode_exactly(text: &str, enc: &'static Encoding) -> Result<Vec<u8>, usize> {
    let mut encoder = enc.new_encoder();
    // Writing straight into `bytes` would touch all of its free memory again for each
    // character that is missing.
    let mut block = [0; 4096];
    let mut bytes = Vec::with_capacity(text.len());
    let mut read = 0;
    let mut codes = None;
    loop {
        let (result, more, written) =
            encoder.encode_from_utf8_without_replacement(&text[read..], &mut block, true);
        read += more;
        bytes.extend_from_slice(&block[..written]);
        match result {
            EncoderResult::InputEmpty => break,
            EncoderResult::OutputFull => {}
            // GB 18030 is GBK with a code for nearly everything else (ADR-0243).
            EncoderResult::Unmappable(_) if enc == GBK => return encode_exactly(text, GB18030),
            EncoderResult::Unmappable(_) => {
                let codes = codes.get_or_insert_with(|| codes_by_text(enc));
                let start = text.floor_char_boundary(read - 1);
                let next = text[read..].chars().next().map_or(0, char::len_utf8);
                if let Some(code) = codes.get(&text[start..read + next]) {
                    bytes.extend_from_slice(code);
                    read += next;
                } else {
                    // A `?` for what is missing, so that the characters after it keep
                    // their places in the comparison below.
                    let code = codes.get(&text[start..read]);
                    bytes.extend_from_slice(code.map_or(b"?", Vec::as_slice));
                }
            }
        }
    }
    // Some characters are replaced by others without an `Unmappable`, such as `¥` by
    // `\` in Shift_JIS (#288). Only decoding the bytes again shows that. An encoding
    // with one byte for each character never does it.
    if enc.is_single_byte() && codes.is_none() {
        return Ok(bytes);
    }
    let decoded = enc.decode_without_bom_handling(&bytes).0;
    if decoded == text {
        return Ok(bytes);
    }
    let mut decoded = decoded.chars();
    Err(text.chars().filter(|&c| decoded.next() != Some(c)).count())
}

/// The codes of `enc` by what they are read as, for the characters that `encoding_rs`
/// reads but never writes. If several are read as the same, it is the lowest one
/// (ADR-0243). Four codes of Big5 are read as two characters. Two characters of one
/// byte each are in the map as well, but nobody asks for them, because the first one is
/// not missing. This tries every code, which takes 1 to 4 ms.
fn codes_by_text(enc: &'static Encoding) -> HashMap<String, Vec<u8>> {
    // In EUC-JP only the codes of three bytes are never written, and they start with 8F.
    let start: &[u8] = if enc == EUC_JP { &[0x8F] } else { &[] };
    let mut codes = HashMap::new();
    for lead in 0x81..=0xFE {
        for trail in 0x40..=0xFE {
            let code = [start, &[lead, trail]].concat();
            if let Some(text) = enc.decode_without_bom_handling_and_without_replacement(&code) {
                codes.entry(text.into_owned()).or_insert(code);
            }
        }
    }
    codes
}

#[cfg(test)]
mod tests {
    use super::*;
    use encoding_rs::{BIG5, EUC_KR, ISO_2022_JP};
    use proptest::prelude::*;

    fn fe(label: &str) -> FileEncoding {
        FileEncoding::from_label(label).expect("known label")
    }

    /// `text` saved in `enc`, also if that is not in the list.
    fn save(text: &str, enc: &'static Encoding) -> Result<Vec<u8>, String> {
        encode_for_save(text, FileEncoding::without_bom(enc))
    }

    /// For each encoding that can be guessed, except UTF-8 and ISO-2022-JP, its name and a
    /// text.
    const TEXTS: &str = "\
windows-1252: Die Prüfung läuft, bitte später öffnen.
windows-1250: Plik został zmieniony, więc proszę go zapisać. Wyjście błędne…
ISO-8859-2: Příliš žluťoučký kůň úpěl ďábelské ódy, uložte změny.
windows-1251: Файл изменён другой программой, загрузить его снова?
KOI8-U: Файл изменён другой программой, загрузить его снова?
IBM866: Файл изменён другой программой, загрузить его снова?
ISO-8859-5: Файл изменён другой программой, загрузить его снова?
windows-1253: Άνοιγμα αρχείου… Το αρχείο άλλαξε, να φορτωθεί ξανά;
ISO-8859-7: Άνοιγμα αρχείου. Το αρχείο άλλαξε, να φορτωθεί ξανά;
windows-1254: Dosya başka bir program tarafından değiştirildi, yeniden yüklensin mi?
windows-1255: הקובץ שונה על ידי תוכנית אחרת, האם לטעון אותו שוב?
ISO-8859-8: ?בוש ותוא ןועטל םאה ,תרחא תינכות ידי לע הנוש ץבוקה
windows-1256: تم تغيير الملف بواسطة برنامج آخر، هل تريد تحميله مرة أخرى؟
ISO-8859-6: تم تغيير الملف بواسطة برنامج آخر، هل تريد تحميله مرة أخرى؟
windows-1257: Failą pakeitė kita programa „Užrašinė“, ar įkelti jį iš naujo?
ISO-8859-13: Failą pakeitė kita programa „Užrašinė“, ar įkelti jį iš naujo?
ISO-8859-4: Failu mainīja cita programma, vai ielādēt to vēlreiz? Kļūda šeit.
windows-1258: Tâ\u{323}p tin đa\u{303} bi\u{323} thay đô\u{309}i, mơ\u{309} la\u{323}i không?
windows-874: ไฟล์ถูกเปลี่ยนโดยโปรแกรมอื่น ต้องการโหลดใหม่หรือไม่
GBK: 文件已被其他程序更改，是否重新加载？
Big5: 檔案已被其他程式變更，是否重新載入？
Shift_JIS: ファイルが他のプログラムによって変更されました。
EUC-JP: ファイルが他のプログラムによって変更されました。
EUC-KR: 다른 프로그램이 파일을 변경했습니다. 다시 불러올까요?
";

    /// The encodings of [`TEXTS`], each with its text and that text saved in it.
    fn texts() -> impl Iterator<Item = (FileEncoding, String, Vec<u8>)> {
        TEXTS.lines().map(|line| {
            let (name, text) = line.split_once(": ").expect("a name and a text");
            let enc = Encoding::for_label(name.as_bytes()).expect("known name");
            let text = format!("{text}\n");
            let bytes = save(&text, enc).expect("the encoding has these letters");
            (FileEncoding::without_bom(enc), text, bytes)
        })
    }

    /// [`Decode::Detect`], as the app opens a file.
    fn decode(bytes: &[u8]) -> (String, FileEncoding, bool) {
        Decode::Detect
            .decode(bytes.to_vec())
            .expect("detecting never fails")
    }

    /// [`Decode::Strict`], as the app reopens a file in `want`.
    fn decode_strict(bytes: &[u8], want: FileEncoding) -> Result<(String, FileEncoding), String> {
        let read = Decode::Strict(want).decode(bytes.to_vec());
        read.map(|(text, encoding, _)| (text, encoding))
    }

    /// The simple decoders that copy, to compare the others with for any bytes
    /// (ADR-0137).
    mod reference {
        use super::super::*;
        use std::collections::BTreeSet;

        /// #451, said in another way: a text in `GBK` that ends in `A2 E3` ends in `€` only
        /// if the two bytes are one code.
        fn with_euro(mut encoding: FileEncoding, bytes: &[u8]) -> FileEncoding {
            encoding.long_euro = encoding.enc == GBK
                && (2..=bytes.len()).any(|end| {
                    bytes[..end].ends_with(b"\xA2\xE3")
                        && GBK
                            .decode_without_bom_handling(&bytes[..end])
                            .0
                            .ends_with('€')
                });
            encoding
        }

        pub fn decode(bytes: &[u8]) -> (String, FileEncoding, bool) {
            let (text, encoding, lossy) = decode_without_euro(bytes);
            (text, with_euro(encoding, bytes), lossy)
        }

        fn decode_without_euro(bytes: &[u8]) -> (String, FileEncoding, bool) {
            if let Some((enc, bom_len)) = Encoding::for_bom(bytes) {
                let (text, lossy) = enc.decode_without_bom_handling(&bytes[bom_len..]);
                return (
                    text.into_owned(),
                    FileEncoding {
                        enc,
                        bom: true,
                        long_euro: false,
                    },
                    lossy,
                );
            }
            // With `false`, a letter that is cut off at the end is no error.
            let mut text = String::with_capacity(3 * bytes.len());
            let (result, _) = UTF_8
                .new_decoder_without_bom_handling()
                .decode_to_string_without_replacement(bytes, &mut text, false);
            if result == DecoderResult::InputEmpty
                && (text.len() == bytes.len() || !text.is_ascii())
            {
                let (text, lossy) = UTF_8.decode_without_bom_handling(bytes);
                return (text.into_owned(), FileEncoding::default(), lossy);
            }
            let [enc, if_cut_off] = [true, false].map(|last| {
                let mut detector = EncodingDetector::new(Iso2022JpDetection::Allow);
                detector.feed(bytes, last);
                detector.guess(None, Utf8Detection::Allow)
            });
            let (text, lossy) = enc.decode_without_bom_handling(bytes);
            let first = (text.into_owned(), FileEncoding::without_bom(enc), lossy);
            // The conditions of ADR-0267, one after the other.
            if enc != WINDOWS_1252 || bytes.last().is_none_or(u8::is_ascii) {
                return first;
            }
            let pairs = bytes.iter().zip(&bytes[1..]);
            let pairs = pairs.filter(|(a, b)| **a.min(b) >= 0x80 && (**a < 0xC0) != (**b < 0xC0));
            let different: BTreeSet<u8> = bytes.iter().copied().filter(|&b| b >= 0x80).collect();
            let signs = different.range(..0xC0).count();
            let pairs = pairs.collect::<BTreeSet<_>>().len();
            if pairs < 4 || pairs < 10 && signs * 3 < different.len() {
                return first;
            }
            let (text, lossy) = if_cut_off.decode_without_bom_handling(bytes);
            let mut decoder = if_cut_off.new_decoder_without_bom_handling();
            let mut unused = String::with_capacity(3 * bytes.len() + 3);
            let (result, _) =
                decoder.decode_to_string_without_replacement(bytes, &mut unused, false);
            if !lossy || result != DecoderResult::InputEmpty {
                return first;
            }
            let enc = if_cut_off;
            (text.into_owned(), FileEncoding::without_bom(enc), true)
        }

        /// [`Decode::Keep`], word for word as in ADR-0247.
        pub fn keep(bytes: &[u8], had: FileEncoding) -> (String, FileEncoding, bool) {
            if bytes.is_empty() {
                return (String::new(), with_euro(had, bytes), false);
            }
            let recognised = decode(bytes);
            let bom = had.bom || recognised.1.bom;
            let utf_8 = recognised.1.enc == UTF_8 && !bytes.is_ascii();
            let mut text = String::with_capacity(3 * bytes.len() + 3);
            let (result, _) = had
                .enc
                .new_decoder_without_bom_handling()
                .decode_to_string_without_replacement(bytes, &mut text, false);
            if bom || utf_8 || had.enc == UTF_8 || result != DecoderResult::InputEmpty {
                return recognised;
            }
            let (text, lossy) = had.enc.decode_without_bom_handling(bytes);
            (text.into_owned(), with_euro(had, bytes), lossy)
        }

        pub fn decode_strict(
            bytes: &[u8],
            want: FileEncoding,
        ) -> Result<(String, FileEncoding), String> {
            let (text, encoding) = decode_strict_without_euro(bytes, want)?;
            Ok((text, with_euro(encoding, bytes)))
        }

        fn decode_strict_without_euro(
            bytes: &[u8],
            want: FileEncoding,
        ) -> Result<(String, FileEncoding), String> {
            let (body, bom) = match Encoding::for_bom(bytes) {
                Some((bom_enc, bom_len)) if bom_enc == want.enc => (&bytes[bom_len..], true),
                _ => (bytes, false),
            };
            match want
                .enc
                .decode_without_bom_handling_and_without_replacement(body)
            {
                Some(text) => Ok((
                    text.into_owned(),
                    FileEncoding {
                        enc: want.enc,
                        bom,
                        long_euro: false,
                    },
                )),
                None => {
                    let n = count_malformed(body, want.enc);
                    Err(format!(
                        "Cannot reopen as {}: {} byte sequence(s) not valid {}",
                        want.label(),
                        n,
                        want.label()
                    ))
                }
            }
        }
    }

    /// Most calls of the simple decoders above come from a random test, whose bytes
    /// are rarely valid UTF-8 and only sometimes start with the BOM of the wanted
    /// encoding. This one goes through every branch each time (ADR-0105) and checks
    /// that the real decoders agree (#126).
    #[test]
    fn reference_oracles_agree_with_the_decoders_on_every_branch() {
        // Texts for which the encoding is guessed twice (ADR-0267): one in GBK that ends in
        // the middle of a letter, the same with too few letters, and a Korean one that is
        // complete.
        let [mut long, mut short] = ["服务已启动错误", "服务"].map(|text| save(text, GBK).unwrap());
        long.push(0xA1);
        short.push(0xA1);
        for bytes in [long, short, save("대상 오", EUC_KR).unwrap()] {
            assert_eq!(reference::decode(&bytes), decode(&bytes));
        }

        // Valid UTF-8 without a BOM.
        let plain = b"plain ascii, valid utf-8".to_vec();
        assert_eq!(reference::decode(&plain), decode(&plain));
        assert_eq!(reference::decode(&plain).1, FileEncoding::default());

        // A BOM of the wanted encoding, for UTF-8 and for UTF-16.
        let utf8_bom = [0xEFu8, 0xBB, 0xBF, b'h', b'i'];
        assert_eq!(
            reference::decode_strict(&utf8_bom, fe("UTF-8")),
            decode_strict(&utf8_bom, fe("UTF-8"))
        );
        let utf16 = encode_for_save("hi", fe("UTF-16 LE")).unwrap();
        assert_eq!(
            reference::decode_strict(&utf16, fe("UTF-16 LE")),
            decode_strict(&utf16, fe("UTF-16 LE"))
        );
        assert_eq!(
            reference::decode_strict(&utf16, fe("UTF-16 LE")).unwrap().0,
            "hi"
        );

        // No BOM and not valid UTF-8, so the encoding is guessed.
        let latin1 = b"caf\xE9 au lait".to_vec();
        assert_eq!(reference::decode(&latin1), decode(&latin1));
        let (guessed_text, guessed, _) = reference::decode(&latin1);
        assert!(!guessed.bom);
        assert_ne!(
            guessed.enc, UTF_8,
            "invalid UTF-8 must not be reported as UTF-8"
        );
        assert!(
            guessed_text.starts_with("caf"),
            "the ASCII prefix survives any guess"
        );

        // The guess leaves out words of ASCII, but not this comma or full stop. Without it,
        // these Hebrew letters would be taken for windows-1255 (#377).
        for hebrew in [
            b"N\xe2\xef ,\xe0\xe0 \xe0\xe1",
            b"N\xe2\xef .\xe0\xe0 \xe0\xe1",
        ] {
            assert_eq!(reference::decode(hebrew), decode(hebrew));
            assert_eq!(decode(hebrew).1.label(), "ISO-8859-8");
        }

        // A file that had an encoding, which it keeps or not.
        let cp1252 = fe("Windows-1252");
        for (bytes, encoding) in [
            (&latin1, cp1252),
            (&vec![], cp1252),
            (&"é".into(), fe("UTF-8")),
        ] {
            let kept = reference::keep(bytes, cp1252);
            assert_eq!(kept.1, encoding);
            assert_eq!(kept, decode_owned(bytes.clone(), Some(cp1252)));
        }

        // Bytes that `decode_strict` refuses.
        let bad = [b'h', 0xFFu8];
        assert_eq!(
            reference::decode_strict(&bad, fe("UTF-8")),
            decode_strict(&bad, fe("UTF-8"))
        );
        assert!(reference::decode_strict(&bad, fe("UTF-8")).is_err());
    }

    #[test]
    fn owned_decode_of_valid_utf8_reuses_the_buffer() {
        // Valid UTF-8 must become the `String` in the same memory, without a copy
        // (ADR-0145). A BOM is removed in place, so the pointer stays the same
        // there too.
        let mut bytes = Vec::with_capacity(64);
        bytes.extend_from_slice("héllo 世界".as_bytes());
        let (ptr, cap) = (bytes.as_ptr(), bytes.capacity());
        let (text, enc, _) = decode_owned(bytes, None);
        assert_eq!(text, "héllo 世界");
        assert_eq!(enc, fe("UTF-8"));
        assert_eq!(text.as_ptr(), ptr, "valid UTF-8 must not be copied");
        assert_eq!(text.capacity(), cap);

        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice(b"hi");
        let ptr = bytes.as_ptr();
        let (text, enc, _) = decode_owned(bytes, None);
        assert_eq!(text, "hi");
        assert_eq!(enc, fe("UTF-8 BOM"));
        assert_eq!(text.as_ptr(), ptr, "a BOM is stripped in place");

        // ASCII is the same in the encoding that the file keeps.
        let bytes = b"hi".to_vec();
        let ptr = bytes.as_ptr();
        let kept = decode_owned(bytes, Some(fe("Shift_JIS")));
        assert_eq!(kept, ("hi".to_string(), fe("Shift_JIS"), false));
        assert_eq!(kept.0.as_ptr(), ptr, "ASCII must not be copied");

        // `decode_strict_owned` must not copy either.
        let bytes = vec![0xEF, 0xBB, 0xBF, b'x'];
        let ptr = bytes.as_ptr();
        let (text, enc) = decode_strict_owned(bytes, fe("UTF-8 BOM")).expect("valid");
        assert_eq!(
            (text.as_str(), text.as_ptr(), enc),
            ("x", ptr, fe("UTF-8 BOM"))
        );
    }

    #[test]
    fn owned_decode_falls_back_to_lossy_utf8_on_malformed_bytes() {
        // Bytes after a BOM that are not valid UTF-8 must give what `encoding_rs`
        // gives, with U+FFFD in those places.
        let bytes = vec![0xEF, 0xBB, 0xBF, b'h', 0xFF, b'i'];
        assert_eq!(decode(&bytes), reference::decode(&bytes));
        assert_eq!(decode(&bytes).0, "h\u{FFFD}i");
        // `decode_strict` refuses with the same error and the same number.
        let err = decode_strict_owned(vec![0xFF, b'h', 0xFF], fe("UTF-8")).unwrap_err();
        assert_eq!(
            err,
            reference::decode_strict(&[0xFF, b'h', 0xFF], fe("UTF-8")).unwrap_err()
        );
        assert!(err.contains("2 byte sequence(s)"), "{err}");
    }

    #[test]
    fn utf_8_that_ends_in_the_middle_of_a_letter_is_recognised() {
        // Regression (#387): all of the text turned into wrong letters. It is the same if
        // the file had another encoding before.
        for text in [
            "Die Übertragung läuft, geprü",
            "これは",
            "Привет",
            "你好",
            "é😀",
        ] {
            let (last, _) = text.char_indices().last().unwrap();
            // The bytes of the cut letter are lost if the text is saved (#214).
            let expected = (format!("{}\u{FFFD}", &text[..last]), fe("UTF-8"), true);
            for end in last + 1..text.len() {
                let bytes = &text.as_bytes()[..end];
                assert_eq!(decode(bytes), expected);
                for had in options() {
                    let kept = Decode::Keep(fe(had)).decode(bytes.to_vec());
                    assert_eq!(kept.as_ref(), Ok(&expected), "{had}");
                }
            }
        }
    }

    #[test]
    fn a_text_in_another_encoding_that_looks_cut_off_is_not_utf_8() {
        // The first five end in a byte that a letter of UTF-8 can start with. In two of
        // them it is the only one that is not ASCII, so nothing says that it is UTF-8. In
        // the others an earlier byte is not valid. The last one has such a byte too, and
        // then a whole letter at the end (ADR-0248).
        for bytes in [
            &b"caf\xe9"[..],
            b"\xc3",
            b"\xe9t\xe9",
            b"\x93\xfa\x96\x7b\x82\xc3",
            b"\xd6\xd0\xce\xc4\xb1\xe0",
            b"gepr\xc3\xbcft \xff l\xc3\xa4",
        ] {
            assert_ne!(decode(bytes).1, fe("UTF-8"), "{bytes:x?}");
        }
    }

    #[test]
    fn a_text_is_recognised_in_every_encoding_and_a_long_one_too() {
        for (encoding, text, bytes) in texts() {
            // This one is short, so the guess is made from all of it.
            assert_eq!(decode(&bytes), (text.clone(), encoding, false));
            // This one is longer than the part that the guess is made from (ADR-0259). That
            // takes long, so only an encoding for Latin letters, one for others and one with two
            // bytes for each are tried.
            if ["ISO-8859-2", "windows-1251", "GBK"].contains(&encoding.label()) {
                let n = GUESSED_FROM / bytes.len() + 2;
                let (long, guessed, lossy) = decode(&bytes.repeat(n));
                assert_eq!((guessed, lossy), (encoding, false));
                assert!(long == text.repeat(n), "{}", encoding.label());
            }
        }
    }

    #[test]
    fn a_sign_before_the_letters_does_not_decide_the_encoding() {
        // `°` alone does not say that this is windows-1251. ASCII before the letters does not
        // count, neither as lines nor in the same line as the `°`, as in a dump of a database.
        // And 800 KB of rows with a `°` are not enough for a guess (ADR-0259).
        let (encoding, text, bytes) = texts().nth(3).unwrap();
        let row = "(1,'yes'),";
        let rows = row.repeat(GUESSED_FROM / row.len() + 1);
        let lines = rows.replace(',', "\n");
        for before in [
            format!("21 °C\n{lines}"),
            format!("{rows}(2,'°C')\n"),
            format!("{rows}(2,'°C')\n").replace('\'', "\""),
            "2026-12-26T18:05:12Z;sensor-4;outside;21,5°C\n".repeat(17_000),
        ] {
            let bytes = [save(&before, encoding.enc).unwrap(), bytes.repeat(100)].concat();
            let (read, guessed, lossy) = decode(&bytes);
            assert_eq!((guessed, lossy), (encoding, false));
            assert!(read == before + &text.repeat(100));
        }
    }

    #[test]
    fn a_guess_that_does_not_fit_the_rest_of_the_file_is_not_taken() {
        // The first part is valid GBK, but the last line is not. Then the guess is made from
        // the whole file (ADR-0259).
        let line = save("文件已被其他程序更改\n", GBK).unwrap();
        let mut bytes = line.repeat(GUESSED_FROM / line.len() + 2);
        bytes.extend_from_slice(b"\x81 \xfc\n");
        let (read, encoding, lossy) = decode(&bytes);
        assert_eq!((encoding, lossy), (fe("Windows-1252"), false));
        // Everything could be read, so saving gives back the same bytes.
        assert!(encode_for_save(&read, encoding).unwrap() == bytes);
    }

    #[test]
    fn a_guess_that_does_not_fit_is_made_again_from_twice_as_much() {
        // The first 1 MB is UTF-8, but the byte after it is not. With the next 1 MB the guess is
        // windows-1251. Right after that byte, from the whole file, or without UTF-8 it would
        // be Windows-1252 (ADR-0259).
        let windows_1251 = Encoding::for_label(b"windows-1251").unwrap();
        let mb = |line: &str, enc| {
            let line = save(line, enc).unwrap();
            line.repeat(GUESSED_FROM / line.len() + 1)
        };
        let bytes = [
            mb("Prüfung\n", UTF_8),
            b"\xff\n".to_vec(),
            mb("Файл изменён другой программой\n", windows_1251),
            mb("文件已被其他程序更改\n", GBK),
        ]
        .concat();
        let (_, encoding, lossy) = decode(&bytes);
        assert_eq!((encoding.label(), lossy), ("windows-1251", false));
    }

    #[test]
    fn a_text_that_is_cut_off_in_a_letter_is_recognised() {
        // Regression (#468): a log is often read while a program is still writing it. The
        // last five texts are Chinese, Japanese and Korean ones.
        for (encoding, text, line) in texts().skip(19) {
            let two = line.repeat(2);
            for end in line.len()..two.len() {
                let (shown, cut_off) = encoding.enc.decode_without_bom_handling(&two[..end]);
                let expected = (shown.into_owned(), encoding, cut_off);
                assert_eq!(decode(&two[..end]), expected);
                // Once the rest is written, `Reload` shows all of it.
                let whole = Decode::Keep(encoding).decode(two.clone());
                assert_eq!(whole, Ok((text.repeat(2), encoding, false)));
            }
        }
    }

    #[test]
    fn a_large_log_that_is_cut_off_is_recognised_by_its_first_part() {
        // After 1 MB in GBK comes some EUC-JP, which is valid in GBK too, and half a letter. All
        // of it together would be taken for EUC-JP (ADR-0259, ADR-0267).
        let chinese = save("服务\n", GBK).unwrap();
        let japanese = save("ファイルが変更されました\n", EUC_JP).unwrap();
        let bytes = [
            chinese.repeat(GUESSED_FROM / chinese.len() + 1),
            japanese.repeat(5_000),
            b"\xce".to_vec(),
        ]
        .concat();
        let (read, encoding, lossy) = decode(&bytes);
        assert_eq!((encoding, lossy), (fe("GBK"), true));
        assert!(read.starts_with("服务") && read.ends_with("\n\u{FFFD}"));
    }

    #[test]
    fn a_jumble_has_ten_pairs_of_a_letter_and_a_sign_or_four_and_many_signs() {
        // The numbers of ADR-0267, each just met and just missed. `€` is 80, the first sign in
        // Windows-1252, `¿` is BF, the last one, and `À` is C0, the first letter.
        for (text, jumble) in [
            // Ten different pairs, with one sign.
            ("À¿ Á¿ Â¿ Ã¿ Ä¿ Å¿ Æ¿ Ç¿ È¿ É¿", true),
            ("À¿ Á¿ Â¿ Ã¿ Ä¿ Å¿ Æ¿ Ç¿ È¿ À¿", false),
            // Four pairs, with two signs among six different ones, and among seven.
            ("À¿ Á¿ Â€ Ã€", true),
            ("À¿ Á¿ Â€ Ã€ Ä", false),
            // Three pairs.
            ("À¿ Á¿ Â€", false),
        ] {
            let bytes = save(text, WINDOWS_1252).unwrap();
            assert_eq!(looks_cut_off(&bytes), jumble, "{text}");
        }
    }

    #[test]
    fn a_text_that_only_looks_cut_off_in_a_letter_keeps_its_encoding() {
        // Without one of the conditions of ADR-0267, each of these would be read as
        // Chinese or Korean.
        let letters = "ÍòÐóÑöÓúÚüáœçªéºíÁñÉ\n";
        let short = format!("{letters}Atenuació");
        let long = letters.repeat(GUESSED_FROM / 21 + 1) + "Atenuació";
        for (encoding, text) in [
            // The first guess is right.
            ("windows-1251", "Ініціал"),
            // A letter and a sign are side by side only twice.
            ("Windows-1252", "German (Bone, »ß«"),
            // Many different letters, but only three signs.
            ("Windows-1252", &short),
            // The same letters again and again. The first part looks Chinese too.
            ("Windows-1252", &long),
        ] {
            let enc = Encoding::for_label(encoding.as_bytes()).unwrap();
            let bytes = save(text, enc).unwrap();
            let encoding = FileEncoding::without_bom(enc);
            assert_eq!(decode(&bytes), (text.to_string(), encoding, false));
        }
        // GB 18030 has letters of four bytes. After two of them, the last byte is ASCII.
        let mut bytes = save("服务已启动错误", GBK).unwrap();
        bytes.extend_from_slice(b"\x81\x30");
        assert_eq!(decode(&bytes).1, fe("Windows-1252"));
    }

    #[test]
    fn options_match_table() {
        assert_eq!(OPTIONS.len(), ENCODINGS.len());
        for (opt, entry) in OPTIONS.iter().zip(ENCODINGS.iter()) {
            assert_eq!(*opt, entry.label);
        }
    }

    #[test]
    fn label_from_label_round_trip() {
        // Check first that the list is not empty. Otherwise the loop below would
        // run zero times and the test would pass.
        //
        // Leave both messages plain. An `options()` inside them would only run when
        // the test fails, and the coverage check would count it as a line that is
        // never reached.
        assert!(!options().is_empty(), "the picker needs some options");
        assert!(options().contains(&"UTF-8"), "UTF-8 must be offered");
        for label in options() {
            let enc = FileEncoding::from_label(label).expect("known label");
            assert_eq!(enc.label(), *label);
        }
        assert_eq!(FileEncoding::from_label("nonsense"), None);
    }

    #[test]
    fn each_way_to_decode_deals_with_bytes_that_do_not_fit() {
        // `é` in Windows-1252, which is not valid UTF-8.
        let bytes = || b"caf\xe9".to_vec();
        let latin = Ok(("café".to_string(), fe("Windows-1252"), false));
        assert_eq!(Decode::Detect.decode(bytes()), latin);
        assert_eq!(Decode::Strict(fe("Windows-1252")).decode(bytes()), latin);
        assert_eq!(Decode::Keep(fe("UTF-8")).decode(bytes()), latin);
        assert!(Decode::Strict(fe("UTF-8")).decode(bytes()).is_err());

        // Valid UTF-8 becomes the text without a copy (ADR-0145).
        for how in [
            Decode::Detect,
            Decode::Strict(fe("UTF-8")),
            Decode::Keep(fe("UTF-8")),
        ] {
            let bytes = b"plain".to_vec();
            let address = bytes.as_ptr();
            let (text, ..) = how.decode(bytes).expect("valid");
            assert_eq!(text.as_ptr(), address, "{how:?} copied the text");
        }
    }

    #[test]
    fn decode_strict_keeps_a_bom_that_is_not_the_wanted_encoding() {
        // FF FE is the BOM of UTF-16 LE and not of Windows-1252, so it is ordinary
        // text here.
        let (text, enc) = decode_strict(&[0xFF, 0xFE, b'h'], fe("Windows-1252"))
            .expect("every byte is a character in Windows-1252");
        assert_eq!(text, "ÿþh", "a foreign BOM decodes as text");
        assert!(!enc.bom, "a foreign BOM is not reported as this file's BOM");
    }

    #[test]
    fn default_is_utf8_no_bom() {
        let d = FileEncoding::default();
        assert_eq!(d.label(), "UTF-8");
        assert_eq!(d, fe("UTF-8"));
    }

    #[test]
    fn empty_bytes_decode_as_utf8() {
        let (text, enc, _) = decode(b"");
        assert_eq!(text, "");
        assert_eq!(enc, fe("UTF-8"));
    }

    #[test]
    fn plain_utf8_decodes_without_bom() {
        let (text, enc, _) = decode("héllo 世界".as_bytes());
        assert_eq!(text, "héllo 世界");
        assert_eq!(enc, fe("UTF-8"));
    }

    #[test]
    fn utf8_bom_is_detected_and_stripped() {
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice("hi".as_bytes());
        let (text, enc, _) = decode(&bytes);
        assert_eq!(text, "hi");
        assert_eq!(enc, fe("UTF-8 BOM"));
    }

    #[test]
    fn bom_only_file_decodes_to_empty() {
        let (text, enc, _) = decode(&[0xEF, 0xBB, 0xBF]);
        assert_eq!(text, "");
        assert_eq!(enc, fe("UTF-8 BOM"));
    }

    #[test]
    fn utf16_le_round_trips_with_bom() {
        let text = "Hello, 世界! 😀";
        let bytes = encode_for_save(text, fe("UTF-16 LE")).unwrap();
        assert_eq!(&bytes[..2], &[0xFF, 0xFE]); // LE BOM
        let (decoded, enc, _) = decode(&bytes);
        assert_eq!(decoded, text);
        assert_eq!(enc, fe("UTF-16 LE"));
    }

    #[test]
    fn utf16_be_round_trips_with_bom() {
        let text = "Hello, 世界! 😀";
        let bytes = encode_for_save(text, fe("UTF-16 BE")).unwrap();
        assert_eq!(&bytes[..2], &[0xFE, 0xFF]); // BE BOM
        let (decoded, enc, _) = decode(&bytes);
        assert_eq!(decoded, text);
        assert_eq!(enc, fe("UTF-16 BE"));
    }

    #[test]
    fn utf16_reopened_without_a_bom_saves_without_adding_one() {
        // "Reopen as UTF-16" on a file without a BOM remembers that there is none,
        // and a save must not add one (ADR-0139). This holds for both byte orders.
        // The UTF-16 encodings in the list always have a BOM, so only this way
        // leads to a save without one.
        for (label, bom) in [("UTF-16 LE", [0xFF, 0xFE]), ("UTF-16 BE", [0xFE, 0xFF])] {
            let with_bom = encode_for_save("Hi 世", fe(label)).unwrap();
            assert_eq!(
                &with_bom[..2],
                &bom,
                "{label}: the labelled form writes its BOM"
            );
            let bare = &with_bom[2..];
            let (text, enc) = decode_strict(bare, fe(label)).unwrap();
            assert_eq!(text, "Hi 世", "{label}: BOM-less bytes still decode");
            assert!(
                !enc.bom,
                "{label}: no BOM in the bytes means none in the encoding"
            );
            assert_eq!(enc.enc, fe(label).enc);
            let saved = encode_for_save(&text, enc).unwrap();
            assert_eq!(saved, bare, "{label}: a BOM-less encoding saves BOM-less");
        }
    }

    #[test]
    fn windows_1252_round_trips_via_forced_decode() {
        let text = "café — résumé"; // Windows-1252 has both é and the em dash
        let bytes = encode_for_save(text, fe("Windows-1252")).unwrap();
        // The em dash is the single byte 0x97 in Windows-1252.
        assert!(bytes.contains(&0x97));
        let (decoded, enc) = decode_strict(&bytes, fe("Windows-1252")).unwrap();
        assert_eq!(decoded, text);
        assert_eq!(enc, fe("Windows-1252"));
    }

    #[test]
    fn iso_8859_variants_round_trip() {
        // ISO-8859-2, for Central Europe, has 'ř'. ISO-8859-15 does not.
        let text = "Dvořák";
        let bytes = encode_for_save(text, fe("ISO-8859-2")).unwrap();
        let (decoded, _) = decode_strict(&bytes, fe("ISO-8859-2")).unwrap();
        assert_eq!(decoded, text);

        // ISO-8859-15 (Latin-9) is Latin-1 with the euro sign.
        let euro = "10 € each";
        let bytes = encode_for_save(euro, fe("ISO-8859-15")).unwrap();
        let (decoded, _) = decode_strict(&bytes, fe("ISO-8859-15")).unwrap();
        assert_eq!(decoded, euro);
    }

    #[test]
    fn shift_jis_and_gbk_round_trip() {
        let jp = "日本語テキスト";
        let bytes = encode_for_save(jp, fe("Shift_JIS")).unwrap();
        let (decoded, _) = decode_strict(&bytes, fe("Shift_JIS")).unwrap();
        assert_eq!(decoded, jp);

        let zh = "中文文本";
        let bytes = encode_for_save(zh, fe("GBK")).unwrap();
        let (decoded, _) = decode_strict(&bytes, fe("GBK")).unwrap();
        assert_eq!(decoded, zh);
    }

    #[test]
    fn lossy_legacy_save_is_blocked_with_a_named_error() {
        let err = encode_for_save("😀", fe("Windows-1252")).unwrap_err();
        assert!(
            err.contains("Windows-1252"),
            "error names the encoding: {err}"
        );
        // Look for the number with its unit. A bare '1' is already in
        // "Windows-1252", so that would pass for any count.
        assert!(
            err.contains("1 character(s)"),
            "error counts one bad char: {err}"
        );
    }

    #[test]
    fn lossy_count_is_accurate() {
        // Two emoji that Windows-1252 does not have, between letters that it has.
        let err = encode_for_save("a😀b🎉c", fe("Windows-1252")).unwrap_err();
        assert!(
            err.contains("2 character(s)"),
            "error counts two bad chars: {err}"
        );
        // One more emoji must change the number, so the count cannot be a fixed
        // one.
        let err3 = encode_for_save("a😀b🎉c✨", fe("Windows-1252")).unwrap_err();
        assert!(
            err3.contains("3 character(s)"),
            "error counts three bad chars: {err3}"
        );
    }

    #[test]
    fn a_save_that_would_change_a_character_is_refused() {
        // Regression (#288): the encodings do not have these characters. `encoding_rs`
        // writes others in their place, such as `\` for `¥`, and reports no error.
        for (enc, text) in [
            (SHIFT_JIS, "¥‾−"),
            (EUC_JP, "¥‾−"),
            // All 18 characters from Unicode's private area that GBK would change, such as
            // U+E78D into `︐`.
            (
                GBK,
                "\u{E78D}\u{E78E}\u{E78F}\u{E790}\u{E791}\u{E792}\u{E793}\u{E794}\u{E795}\
                 \u{E796}\u{E81E}\u{E826}\u{E82B}\u{E82C}\u{E832}\u{E843}\u{E854}\u{E864}",
            ),
        ] {
            for c in text.chars() {
                assert_eq!(
                    encode_for_save(&c.to_string(), FileEncoding::without_bom(enc)),
                    Err(format!(
                        "Cannot save as {}: 1 character(s) not representable",
                        enc.name()
                    )),
                    "{c:?}"
                );
            }
        }
        // They count together with the emoji, which `encoding_rs` does report.
        assert_eq!(
            encode_for_save("日本 5¥ 😀 ‾ − 🎉", fe("Shift_JIS")).unwrap_err(),
            "Cannot save as Shift_JIS: 5 character(s) not representable"
        );
        // Shift_JIS does have what was written in their place.
        assert_eq!(
            encode_for_save("5\\ ~ －", fe("Shift_JIS")).unwrap(),
            b"5\\ ~ \x81\x7C"
        );
        // An encoding that has the character still saves it.
        assert_eq!(encode_for_save("5¥", fe("Windows-1252")).unwrap(), b"5\xA5");
    }

    #[test]
    fn a_file_with_a_rare_character_is_saved_with_the_bytes_it_had() {
        // Regression (#425): the character at the end could be read, but `encoding_rs`
        // never writes its code, so the save was refused.
        for (enc, text, code, character) in [
            (
                GBK,
                "这个文件是用中文写的，",
                &b"\x94\x39\xFC\x36"[..],
                '😀',
            ),
            (
                SHIFT_JIS,
                "これは日本語で書かれた普通の文章です。毎日の仕事のことを少しだけ書きます。",
                b"\xF0\x40",
                '\u{E000}',
            ),
            (EUC_JP, "これは日本語です。", b"\x8F\xB0\xA1", '丂'),
            (BIG5, "這是一個用中文寫的檔案。", b"\x88\x59", 'À'),
        ] {
            let file = [&*enc.encode(text).0, code].concat();
            let (mut text_read, encoding, _) = decode(&file);
            assert_eq!(text_read, format!("{text}{character}"));
            assert_eq!(encoding, FileEncoding::without_bom(enc));

            text_read.push('a');
            let saved = encode_for_save(&text_read, encoding);
            assert_eq!(saved, Ok([&*file, b"a"].concat()), "{}", enc.name());
        }
    }

    /// A file with every code of `enc` in a line of its own. Some lines are not valid.
    fn every_code(enc: &'static Encoding) -> Vec<u8> {
        let mut lines = Vec::new();
        for a in 0..=0xFF {
            lines.extend_from_slice(&[a, b'\n']);
        }
        for a in 0x80..=0xFF {
            for b in 0x30..=0xFF {
                lines.extend_from_slice(&[a, b, b'\n']);
                for c in 0x80..=0xFF {
                    if enc == EUC_JP && a == 0x8F {
                        lines.extend_from_slice(&[a, b, c, b'\n']);
                    }
                    if enc == GBK && b <= b'9' {
                        for d in b'0'..=b'9' {
                            lines.extend_from_slice(&[a, b, c, d, b'\n']);
                        }
                    }
                }
            }
        }
        lines
    }

    #[test]
    fn whatever_a_file_can_be_read_with_can_be_saved() {
        // Regression (#425): the texts of 1,087,977 codes of GBK, 1,880 of Shift_JIS,
        // 5,786 of EUC-JP and 3,851 of Big5 could not be saved.
        for enc in [GBK, SHIFT_JIS, EUC_JP, BIG5] {
            let encoding = FileEncoding::without_bom(enc);
            let file = every_code(enc);
            let text = enc.decode_without_bom_handling(&file).0;
            // Leave out what is not valid. The same sign is also what one code of GBK is
            // read as, see `a_text_with_more_than_gbk_has_is_written_as_gb_18030`.
            let text = text.replace('\u{FFFD}', "");
            let saved = encode_for_save(&text, encoding).expect("all of it was read");
            // Without `assert_eq!`, which would print a million characters.
            let read = decode_strict(&saved, encoding).expect("valid").0;
            assert!(read == text, "{}", enc.name());
        }
    }

    #[test]
    fn a_save_writes_the_code_of_the_library_or_else_the_lowest() {
        // ADR-0243. In GBK no character without a code of the library has two of them.
        for enc in [SHIFT_JIS, EUC_JP, BIG5] {
            let file = every_code(enc);
            let texts = enc.decode_without_bom_handling(&file).0;
            let codes = file.split(|&b| b == b'\n').zip(texts.split('\n'));
            let mut lowest = HashMap::new();
            for (code, text) in codes.filter(|(_, text)| !text.contains('\u{FFFD}')) {
                lowest.entry(text).or_insert(code);
            }
            let (texts, lowest): (Vec<_>, Vec<_>) = lowest.into_iter().unzip();
            let saved = save(&texts.join("\n"), enc).expect("all of it was read");
            for ((saved, text), lowest) in saved.split(|&b| b == b'\n').zip(texts).zip(lowest) {
                let (library, _, missing) = enc.encode(text);
                let expected = if missing { lowest } else { &*library };
                assert_eq!(saved, expected, "{text:?} in {}", enc.name());
            }
        }
        // The other code of each is `9F D8` and `A0 5F`.
        assert_eq!(save("弌鍮", BIG5), Ok(b"\x93\x61\x92\xC8".to_vec()));
    }

    #[test]
    fn a_text_with_more_than_gbk_has_is_written_as_gb_18030() {
        // The two have different codes for `€`, and other programs know only their own
        // (ADR-0243).
        assert_eq!(save("5€", GBK), Ok(b"5\x80".to_vec()));
        assert_eq!(save("5€😀", GBK), Ok(b"5\xA2\xE3\x94\x39\xFC\x36".to_vec()));
        // `�` is a character like any other here. If it stands for bytes that could not be
        // read, the app asks before it saves (#214).
        assert_eq!(save("�", GBK), Ok(b"\x84\x31\xA4\x37".to_vec()));
    }

    #[test]
    fn a_file_that_has_the_euro_of_gb_18030_keeps_it() {
        // #451: the text does not show which of the two codes the file had.
        let chinese = save("价格已经更改了，价格是5", GBK).unwrap();
        let file = |rest: &[u8]| [&chinese[..], rest].concat();
        let long = file(b"\xA2\xE3\n");
        let (text, detected, _) = decode(&long);
        assert_eq!((detected.label(), text.ends_with("5€\n")), ("GBK", true));
        assert_eq!(encode_for_save(&text, detected), Ok(long.clone()));
        for how in [Decode::Strict(fe("GBK")), Decode::Keep(fe("GBK"))] {
            let (text, read, _) = how.decode(long.clone()).unwrap();
            assert_eq!(encode_for_save(&text, read), Ok(long.clone()), "{how:?}");
        }
        // Both codes in one file: the text has one `€`, so all are written the long way.
        let (text, read, _) = decode(&file(b"\x80\xA2\xE3"));
        assert_eq!(encode_for_save(&text, read), Ok(file(b"\xA2\xE3\xA2\xE3")));
        // `81 A2` and `E3 80` are two other letters, and the `€` is an `80`.
        let short = file(b"\x81\xA2\xE3\x80\x80");
        let (text, read, _) = decode(&short);
        assert_eq!((read.label(), text.ends_with('€')), ("GBK", true));
        assert_eq!(encode_for_save(&text, read), Ok(short));
        // A code of four bytes is one code, and a number that only starts like one is not.
        assert!(has_long_euro(b"\x94\x39\xFC\x36\xA2\xE3"));
        assert!(has_long_euro(b"\x81\x30\xA2\xE3"));
        assert!(!has_long_euro(b"\x81\x30\x81\x30\x81"));
        for bytes in [&long, &file(b"\x81\xA2\xE3\x80\x80")] {
            assert_eq!(reference::decode(bytes), decode(bytes));
            let gbk = fe("GBK");
            assert_eq!(reference::keep(bytes, gbk).1, decode(bytes).1);
            let strict = decode_strict(bytes, gbk);
            assert_eq!(reference::decode_strict(bytes, gbk), strict);
        }
        // A file that is read again says it anew.
        let (text, read, _) = Decode::Keep(read).decode(long.clone()).unwrap();
        assert_eq!(encode_for_save(&text, read), Ok(long));
        for now in [file(b"\x80"), b"5".to_vec(), vec![]] {
            let (_, had, _) = decode(&file(b"\xA2\xE3"));
            let (_, read, _) = Decode::Keep(had).decode(now.clone()).unwrap();
            assert_eq!(encode_for_save("€", read), Ok(b"\x80".to_vec()), "{now:?}");
        }
    }

    #[test]
    fn big5_has_codes_for_two_characters_at_once() {
        for (text, bytes) in [
            ("Ê\u{304}", &b"\x88\x62"[..]),
            ("aÊ\u{30C}ê\u{304}", b"a\x88\x64\x88\xA3"),
            ("Ê", b"\x88\x66"),
            ("ÊêÀ", b"\x88\x66\x88\xA7\x88\x59"),
        ] {
            assert_eq!(save(text, BIG5).as_deref(), Ok(bytes), "{text}");
        }
        // The accent has no code of its own, and the letter with another one neither.
        for text in ["\u{304}Ê", "Ê\u{301}ê"] {
            assert_eq!(
                save(text, BIG5).unwrap_err(),
                "Cannot save as Big5: 1 character(s) not representable"
            );
        }
    }

    #[test]
    fn a_missing_character_that_the_library_reports_as_another_one_is_counted() {
        // It reports the escape character as `�`, which is longer in UTF-8.
        assert_eq!(
            save("\u{1B}é", ISO_2022_JP).unwrap_err(),
            "Cannot save as ISO-2022-JP: 2 character(s) not representable"
        );
    }

    #[test]
    fn a_save_whose_bytes_look_like_a_bom_is_not_refused() {
        // In GBK these three characters have the bytes of `是` in UTF-8 with a BOM.
        assert_eq!(
            encode_for_save("锘挎槸", fe("GBK")),
            Ok(b"\xEF\xBB\xBF\xE6\x98\xAF".to_vec())
        );
    }

    #[test]
    fn an_encoding_with_one_byte_for_each_character_changes_none() {
        // `encode_exactly` relies on this and does not decode those bytes again. They
        // stand for characters up to U+FFFF only.
        let mut buf = [0u8; 4];
        for enc in ENCODINGS
            .iter()
            .map(|e| e.enc)
            .filter(|e| e.is_single_byte())
        {
            for c in '\0'..='\u{FFFF}' {
                let one = &*c.encode_utf8(&mut buf);
                let (bytes, _, missing) = enc.encode(one);
                if !missing {
                    let (text, _) = enc.decode_without_bom_handling(&bytes);
                    assert_eq!(text, one, "{c:?} in {}", enc.name());
                }
            }
        }
    }

    #[test]
    fn utf_8_and_utf_16_can_save_emoji_kanji_and_accents() {
        let text = "emoji 😀 kanji 日本 accents éàü";
        assert!(encode_for_save(text, fe("UTF-8")).is_ok());
        assert!(encode_for_save(text, fe("UTF-8 BOM")).is_ok());
        assert!(encode_for_save(text, fe("UTF-16 LE")).is_ok());
        assert!(encode_for_save(text, fe("UTF-16 BE")).is_ok());
    }

    #[test]
    fn utf_8_is_saved_with_a_bom_only_if_that_was_chosen() {
        assert_eq!(encode_for_save("x", fe("UTF-8")).unwrap(), b"x");
        assert_eq!(
            encode_for_save("x", fe("UTF-8 BOM")).unwrap(),
            vec![0xEF, 0xBB, 0xBF, b'x']
        );
    }

    #[test]
    fn decode_strict_accepts_valid_bytes_and_strips_bom() {
        // A UTF-16 LE file with a BOM can be reopened as that, without the BOM in
        // the text.
        let text = "Hello, 世界!";
        let bytes = encode_for_save(text, fe("UTF-16 LE")).unwrap();
        let (decoded, enc) = decode_strict(&bytes, fe("UTF-16 LE")).unwrap();
        assert_eq!(decoded, text);
        assert_eq!(enc, fe("UTF-16 LE"));
    }

    #[test]
    fn decode_strict_blocks_invalid_utf8() {
        // A lone 0xFF is not valid UTF-8. Reopening as UTF-8 must give an error
        // that names the encoding, not U+FFFD in the text.
        let err = decode_strict(&[b'h', b'i', 0xFF], fe("UTF-8")).unwrap_err();
        assert!(err.contains("UTF-8"), "error names the encoding: {err}");
        assert!(
            err.contains("1 byte sequence(s)"),
            "error counts the one bad sequence: {err}"
        );
        // Two wrong bytes in two places must count as two, so the number cannot be
        // a fixed one.
        let err2 = decode_strict(&[0xFF, b'h', 0xFF], fe("UTF-8")).unwrap_err();
        assert!(
            err2.contains("2 byte sequence(s)"),
            "error counts both bad sequences: {err2}"
        );
    }

    #[test]
    fn a_replacement_character_in_the_file_does_not_count_as_malformed() {
        // Regression (#214): U+FFFD can really be in a file, as EF BF BD. Only what
        // is not valid counts.
        let err = decode_strict(b"\xEF\xBF\xBD\xFF", fe("UTF-8")).unwrap_err();
        assert!(err.contains(": 1 byte sequence(s)"), "{err}");
        // The same in UTF-16, where the last byte is half a character.
        let err = decode_strict(b"\xFD\xFF\xFD\xFF\x41", fe("UTF-16 LE")).unwrap_err();
        assert!(err.contains(": 1 byte sequence(s)"), "{err}");
        // A long text between two places, so that it is counted in several pieces.
        let long = [b"\xFF", &[b'a'; 5000][..], b"\xFF"].concat();
        let err = decode_strict(&long, fe("UTF-8")).unwrap_err();
        assert!(err.contains(": 2 byte sequence(s)"), "{err}");
    }

    #[test]
    fn a_decode_says_whether_it_replaced_something() {
        // After a BOM (#214).
        let lossy = |bytes: &[u8]| decode(bytes).2;
        assert!(lossy(b"\xEF\xBB\xBFa\xFFb"));
        assert!(!lossy(b"\xEF\xBB\xBFab"));
        assert!(lossy(b"\xFF\xFEa\0b"));
        assert!(!lossy(b"\xFF\xFEa\0b\0"));
        // U+FFFD that is really in the file is not a loss.
        assert!(!lossy("a\u{FFFD}b".as_bytes()));
        assert!(!lossy("\u{FEFF}a\u{FFFD}b".as_bytes()));
        // A guessed encoding can be right although one byte does not fit.
        let mut korean = encoding_rs::EUC_KR
            .encode("한국어 텍스트 파일입니다. 이것은 긴 문장입니다.")
            .0
            .into_owned();
        assert!(!lossy(&korean));
        korean.push(0xFF);
        assert_eq!(decode(&korean).1.label(), "EUC-KR");
        assert!(lossy(&korean));
        // UTF-8 that ends in the middle of a letter (#387).
        assert!(lossy(b"\xC3\xBC \xC3"));
        // In the encoding that the file had before. A letter that is cut off does not
        // change it (ADR-0247), but its bytes are lost.
        let lossy = |bytes: &[u8], had| Decode::Keep(had).decode(bytes.to_vec()).unwrap().2;
        assert!(!lossy(b"caf\xE9", fe("Windows-1252")));
        assert!(!lossy(b"\x93\xFA", fe("Shift_JIS")));
        assert!(lossy(b"\x93\xFA\x93", fe("Shift_JIS")));
        let utf_16 = FileEncoding {
            enc: UTF_16LE,
            bom: false,
            long_euro: false,
        };
        assert!(!lossy(b"a\0b\0", utf_16));
        assert!(lossy(b"a\0b", utf_16));
        assert!(!lossy(b"", utf_16));
    }

    #[test]
    fn decode_strict_blocks_odd_length_utf16() {
        // UTF-16 always has an even number of bytes, so this is refused.
        assert!(decode_strict(&[0x41, 0x00, 0x42], fe("UTF-16 LE")).is_err());
    }

    #[test]
    fn every_byte_can_be_read_as_windows_1252() {
        // Every byte is a character in Windows-1252, so reopening as that always
        // works, even for a binary file.
        let bytes: Vec<u8> = (0u8..=255).collect();
        assert!(decode_strict(&bytes, fe("Windows-1252")).is_ok());
    }

    proptest! {
        /// `decode` never panics, whatever the bytes.
        #[test]
        fn decode_never_panics(bytes in proptest::collection::vec(any::<u8>(), 0..512)) {
            let _ = decode(&bytes);
            for label in options() {
                let want = FileEncoding::from_label(label).unwrap();
                let _ = decode_owned(bytes.clone(), Some(want));
                let _ = decode_strict(&bytes, want); // Ok or Err, never a panic
            }
        }

        /// The app's decoders, which take the bytes over, and the simple ones, which
        /// borrow them, give the same text, encoding and error, for any bytes and
        /// every encoding in the list. Many of the random bytes start with a BOM, or
        /// are UTF-8 that may be cut off, so that every branch is reached often.
        #[test]
        fn owned_and_borrowed_decoders_agree(
            prefix in prop_oneof![
                Just(vec![]),
                Just(vec![0xEFu8, 0xBB, 0xBF]),
                Just(vec![0xFFu8, 0xFE]),
                Just(vec![0xFEu8, 0xFF]),
            ],
            body in prop_oneof![
                proptest::collection::vec(any::<u8>(), 0..64),
                // UTF-8, and half of the time a part of an `é` at the end.
                proptest::string::bytes_regex(r"[aé]{0,4}(?-u:\xC3?)").unwrap(),
                // Words, some of them only ASCII, which the guess leaves out (#377). From
                // `\xE0` on, the bytes are also the Hebrew letters.
                proptest::string::bytes_regex(
                    r#"(?-u:([aN1.,'" ]{0,4}([\x80-\xFF]{0,3}|[\xE0-\xFA]{2,4})[ ,.'"\n]?){0,8})"#,
                )
                .unwrap(),
                // Chinese in GBK, half of the time without the last byte (#468).
                ("[a服务已启动错误文件]{0,12}", 0..2usize).prop_map(|(text, cut)| {
                    let mut bytes = save(&text, GBK).unwrap();
                    bytes.truncate(bytes.len().saturating_sub(cut));
                    bytes
                }),
            ],
        ) {
            let bytes: Vec<u8> = prefix.into_iter().chain(body).collect();
            prop_assert_eq!(decode(&bytes), reference::decode(&bytes));
            for label in options() {
                let want = FileEncoding::from_label(label).unwrap();
                for had in [want, FileEncoding { bom: false, ..want }] {
                    prop_assert_eq!(
                        decode_owned(bytes.clone(), Some(had)),
                        reference::keep(&bytes, had)
                    );
                }
                prop_assert_eq!(
                    decode_strict_owned(bytes.clone(), want),
                    reference::decode_strict(&bytes, want)
                );
            }
        }

        /// A decode says that it replaced something exactly when "Reopen as…" refuses
        /// the same bytes in the same encoding (#214).
        #[test]
        fn a_lossy_decode_is_one_that_a_strict_decode_refuses(
            bom in any::<bool>(),
            body in prop::collection::vec(any::<u8>(), 0..300),
        ) {
            let bytes = [if bom { &b"\xEF\xBB\xBF"[..] } else { b"" }, &body].concat();
            let (text, enc, lossy) = decode(&bytes);
            prop_assert_eq!(decode_strict(&bytes, enc).ok(), (!lossy).then_some((text, enc)));
            for label in options() {
                let had = FileEncoding { bom: false, ..fe(label) };
                let (text, enc, lossy) = Decode::Keep(had).decode(bytes.clone()).unwrap();
                let strict = decode_strict(&bytes, enc).ok();
                prop_assert_eq!(strict, (!lossy).then_some((text, enc)), "{}", label);
            }
        }

        /// Any valid UTF-8 without a BOM is saved again byte for byte.
        #[test]
        fn valid_utf8_round_trips_byte_identically(s in ".{0,300}") {
            prop_assume!(!s.starts_with('\u{FEFF}'));
            let bytes = s.as_bytes();
            let (text, enc, _) = decode(bytes);
            prop_assert_eq!(&text, &s);
            prop_assert_eq!(enc, FileEncoding::default());
            let reencoded = encode_for_save(&text, enc).unwrap();
            prop_assert_eq!(reencoded, bytes.to_vec());
        }
    }

    proptest! {
        // Fewer cases than usual, because a refused save tries all codes.
        #![proptest_config(ProptestConfig::with_cases(40))]

        /// What is saved reads back as the same text. Otherwise the save is refused, and
        /// the message has the right number of characters (ADR-0036, #425).
        #[test]
        fn a_save_reads_back_as_the_same_text_or_is_refused(
            text in "[a\\\\~é¥‾−－日ア€😀\u{E78D}\u{E000}丂ÊÀ\u{304}\u{FFFD}]{0,8}",
        ) {
            let others = [EUC_JP, BIG5].map(FileEncoding::without_bom);
            for encoding in options().iter().map(|label| fe(label)).chain(others) {
                let label = encoding.label();
                let missing = match label {
                    "Windows-1252" => "‾−－日ア😀\u{E78D}\u{E000}丂\u{304}\u{FFFD}",
                    "ISO-8859-2" => "¥‾−－日ア€😀\u{E78D}\u{E000}丂ÊÀ\u{304}\u{FFFD}",
                    "ISO-8859-15" => "‾−－日ア😀\u{E78D}\u{E000}丂\u{304}\u{FFFD}",
                    "Shift_JIS" => "é¥‾−€😀\u{E78D}丂ÊÀ\u{304}\u{FFFD}",
                    "GBK" => "\u{E78D}",
                    "EUC-JP" => "¥‾−€😀\u{E78D}\u{E000}\u{304}\u{FFFD}",
                    "Big5" => "¥‾−😀\u{E78D}\u{E000}丂\u{304}\u{FFFD}",
                    _ => "", // UTF-8 and UTF-16
                };
                // Big5 has this letter with its accent, but not the accent alone.
                let accent = if label == "Big5" { text.matches("Ê\u{304}").count() } else { 0 };
                let missing = text.chars().filter(|&c| missing.contains(c)).count() - accent;
                let read = encode_for_save(&text, encoding)
                    .map(|bytes| decode_strict(&bytes, encoding).expect("valid").0);
                let expected = if missing == 0 {
                    Ok(text.clone())
                } else {
                    Err(format!("Cannot save as {label}: {missing} character(s) not representable"))
                };
                prop_assert_eq!(read, expected);
            }
        }
    }
}
