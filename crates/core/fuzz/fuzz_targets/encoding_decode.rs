#![no_main]
//! Fuzz decoding (#50, with #59 and #103). When a file is opened, `decode` gets its
//! raw bytes, whatever they are: text, an old code page, UTF-16 or a binary file.
//! When another program changed an open file, `decode_with` gets the new bytes and
//! the tab's encoding. Neither may panic or fail, because every file has to open
//! (ADR-0034). So for any bytes:
//!
//! * the text they return can always be saved as UTF-8 again;
//! * if the list of encodings has the label of the reported encoding, `from_label`
//!   gives that same encoding back, so `label` and `from_label` agree;
//! * `decode_with` works with every encoding in the list;
//! * both say that bytes were replaced exactly when "Reopen as…" would refuse them (#214).

use libfuzzer_sys::fuzz_target;
use notepad_core::encoding::{self, FileEncoding};

fuzz_target!(|bytes: &[u8]| {
    // Opening: the encoding is detected.
    let (text, enc, lossy) = encoding::decode(bytes);
    assert_eq!(lossy, encoding::decode_strict(bytes, enc).is_err());

    // Any decoded text can be written as UTF-8, so this save is never refused for
    // losing characters (#103).
    assert!(
        encoding::encode_for_save(&text, FileEncoding::default()).is_ok(),
        "decoded text failed to re-encode as UTF-8",
    );

    // If the list has this label, reading it back must give the same encoding. An
    // encoding that was guessed and is not in the list is unknown to `from_label`,
    // which is fine.
    let label = enc.label();
    if let Some(parsed) = FileEncoding::from_label(label) {
        assert_eq!(parsed, enc, "label {label:?} round-trips to a different encoding");
    }

    // Reloading a changed file: every encoding in the list decodes any bytes
    // without a panic, and that text can be saved as UTF-8 too.
    for &opt in encoding::options() {
        let want = FileEncoding::from_label(opt).expect("options() label must parse");
        let (forced, _got, lossy) = encoding::decode_with(bytes, want);
        assert!(
            encoding::encode_for_save(&forced, FileEncoding::default()).is_ok(),
            "force-decoded text ({opt}) failed to re-encode as UTF-8",
        );

        // Reopening in another encoding (#50): either text or an error, never a
        // panic. The text can be saved as UTF-8 too.
        let strict = encoding::decode_strict(bytes, want);
        assert_eq!(lossy, strict.is_err());
        if let Ok((strict, _)) = strict {
            assert!(
                encoding::encode_for_save(&strict, FileEncoding::default()).is_ok(),
                "strict-decoded text ({opt}) failed to re-encode as UTF-8",
            );
        }
    }
});
