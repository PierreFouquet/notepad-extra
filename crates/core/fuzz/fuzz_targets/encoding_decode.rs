#![no_main]
//! Fuzz decoding (#50, with #59 and #103). When a file is opened, `Decode::Detect`
//! gets its raw bytes, whatever they are: text, an old code page, UTF-16 or a binary file.
//! When another program changed an open file, `Decode::Keep` gets the new bytes and the
//! encoding that the file had. Neither may panic or fail, because every file has to open
//! (ADR-0034). So for any bytes:
//!
//! * the text they return can always be saved as UTF-8 again;
//! * the text of `Decode::Detect` can also be saved in the encoding that was detected, and is
//!   then read as the same text again (#425);
//! * if the list of encodings has the label of the reported encoding, `from_label`
//!   gives that same encoding back, so `label` and `from_label` agree;
//! * `Decode::Keep` works with every encoding in the list;
//! * both say that bytes were replaced exactly when "Reopen as…" would refuse them (#214).

use libfuzzer_sys::fuzz_target;
use notepad_core::encoding::{self, Decode, FileEncoding};

fuzz_target!(|bytes: &[u8]| {
    // Opening: the encoding is detected.
    let detect = Decode::Detect.decode(bytes.to_vec());
    let (text, enc, lossy) = detect.expect("every file opens");
    let strict = |want| Decode::Strict(want).decode(bytes.to_vec());
    assert_eq!(lossy, strict(enc).is_err());

    // Any decoded text can be written as UTF-8, so this save is never refused for
    // losing characters (#103).
    assert!(
        encoding::encode_for_save(&text, FileEncoding::default()).is_ok(),
        "decoded text failed to re-encode as UTF-8",
    );

    // What was read can be saved as it was (#425), apart from U+FFFD, which stands for
    // bytes that are not valid. Not tried below too, because looking for the codes that
    // the library never writes is slow in this build.
    let readable = text.replace('\u{FFFD}', "?");
    let saved = encoding::encode_for_save(&readable, enc).expect("all of it was read");
    let read = Decode::Strict(enc).decode(saved).expect("just saved in it");
    assert_eq!(read.0, readable, "{}", enc.label());

    // If the list has this label, reading it back must give the same encoding. An
    // encoding that was guessed and is not in the list is unknown to `from_label`,
    // which is fine.
    let label = enc.label();
    if let Some(parsed) = FileEncoding::from_label(label) {
        assert_eq!(
            parsed, enc,
            "label {label:?} round-trips to a different encoding"
        );
    }

    // Reloading a changed file that had any encoding of the list: any bytes are read
    // without a panic, and that text can be saved as UTF-8 too.
    for &opt in encoding::options() {
        let want = FileEncoding::from_label(opt).expect("options() label must parse");
        let (reloaded, got, lossy) = Decode::Keep(want)
            .decode(bytes.to_vec())
            .expect("every file opens");
        assert_eq!(lossy, strict(got).is_err());
        assert!(
            encoding::encode_for_save(&reloaded, FileEncoding::default()).is_ok(),
            "text of a file that was in {opt} failed to re-encode as UTF-8",
        );

        // Reopening in another encoding (#50): either text or an error, never a
        // panic. The text can be saved as UTF-8 too.
        if let Ok((reopened, ..)) = strict(want) {
            assert!(
                encoding::encode_for_save(&reopened, FileEncoding::default()).is_ok(),
                "strict-decoded text ({opt}) failed to re-encode as UTF-8",
            );
        }
    }
});
