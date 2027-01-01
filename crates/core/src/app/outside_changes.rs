//! Files changed by another program, in the core (#51): what the shell's watch reports, "Reload" and
//! "Keep mine". [`apply`](super::apply) hands each of their messages to one function here. A change
//! only marks the tab and never changes its text (ADR-0043).
//!
//! A save reports a change here too: to the other tabs with its file, and to its own tab if the file
//! was not the expected one. The question about overwriting that file is in
//! [`saving`](super::saving). [`opening`](super::opening) puts the text that "Reload" has read into
//! the tab. `DiskStatus` and `DiskMeta`, which saving reads too, are in `app`.

#[cfg(doc)]
use super::Message;
use super::{DiskMeta, DiskStatus, Effect, Look, State, TabId, read_again};
use crate::encoding::Decode;

/// [`Message::DiskChanged`].
pub(super) fn note(state: &mut State, id: TabId, meta: Result<DiskMeta, Look>) -> Vec<Effect> {
    // The watch reports the file's new fingerprint, or `Err` if the file was
    // deleted, renamed or cannot be read. Compare it with the remembered one (ADR-0044) and
    // only *mark* the tab. Never touch the text here (ADR-0043).
    let Some(doc) = state.doc_mut(id) else {
        return vec![]; // the tab was closed before the event arrived
    };
    let kept = matches!(doc.disk_status, DiskStatus::Kept(_));
    match meta {
        Err(_) if kept => {}
        // The text stays in memory, the shell offers Save As, and the tab counts as
        // unsaved (ADR-0133).
        Err(look) => {
            // An answer about a file that cannot be read holds, whatever its time and size
            // are now.
            let answered = match doc.disk_status {
                DiskStatus::Gone {
                    answered: true,
                    look: then,
                } => then == look || (then.is_ok() && look.is_ok()),
                _ => false,
            };
            doc.disk_status = DiskStatus::Gone { answered, look };
        }
        // Our own write, a file that is back, or only a new time (`touch`).
        // Clear any status and tell the user nothing. The time is remembered,
        // so that the shell's quick check matches next time.
        Ok(fresh) if doc.file_is_unchanged(&fresh) => {
            doc.disk = Some(fresh);
            doc.disk_status = DiskStatus::InSync;
        }
        // After "Keep mine" nothing more is announced (ADR-0250).
        Ok(fresh) if kept => doc.disk_status = DiskStatus::Kept(fresh),
        // The content is different. Mark the tab. The text is not touched, so
        // unsaved edits stay, and the shell shows the bar that asks what to do.
        Ok(fresh) => doc.disk_status = DiskStatus::Modified(fresh),
    }
    // The shell's view derives the bar from `disk_status`.
    vec![]
}

/// [`Message::ReloadFromDisk`].
pub(super) fn reload_from_disk(state: &mut State, id: TabId) -> Vec<Effect> {
    // Load the file again and drop unsaved edits. The shell answers with
    // `FileReloaded`, which replaces the text and clears the status.
    match state.doc_mut(id) {
        Some(doc) => read_again(doc, Decode::Keep(doc.file_encoding())),
        None => vec![],
    }
}

/// [`Message::KeepMine`].
pub(super) fn keep_mine(state: &mut State, id: TabId) -> Vec<Effect> {
    // Keep the text and not the changed file, and announce nothing more. The tab is
    // unsaved from now on (ADR-0250).
    let Some(doc) = state.doc_mut(id) else {
        return vec![];
    };
    match &mut doc.disk_status {
        DiskStatus::Modified(file) => doc.disk_status = DiskStatus::Kept(*file),
        DiskStatus::Gone { answered, .. } => *answered = true,
        DiskStatus::InSync | DiskStatus::Kept(_) => {}
    }
    vec![]
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use super::super::{FileToRead, Message, update};
    use super::*;
    use proptest::prelude::*;
    use std::io::ErrorKind;
    use std::path::PathBuf;
    use std::time::SystemTime;

    #[test]
    fn external_change_while_clean_marks_modified_without_touching_the_buffer() {
        let mut s = State::default();
        load_with_meta(&mut s, "/t/a.txt", "abc", meta(1, 3));
        let id = s.active_doc().id;
        let fx = update(
            &mut s,
            // different content
            disk_changed(id, Ok(meta(2, 4))),
        );
        assert!(
            fx.is_empty(),
            "only the state is marked, and `view` makes the bar from it"
        );
        assert_eq!(s.active_doc().disk_status, DiskStatus::Modified(meta(2, 4)));
        assert_eq!(s.active_doc().disk_meta(), Some(&meta(2, 4)));
        assert_eq!(
            s.active_doc().content(),
            "abc",
            "the buffer is never touched"
        );
    }

    #[test]
    fn external_change_while_dirty_preserves_unsaved_edits() {
        // The most important case: when another program changes the file, what the
        // user has typed must never be lost.
        let mut s = State::default();
        load_with_meta(&mut s, "/t/a.txt", "abc", meta(1, 3));
        update(&mut s, Message::Edited("abc + mine".into()));
        assert!(s.active_doc().dirty());
        let id = s.active_doc().id;
        update(&mut s, disk_changed(id, Ok(meta(2, 9))));
        assert_eq!(s.active_doc().disk_status, DiskStatus::Modified(meta(2, 9)));
        assert_eq!(
            s.active_doc().content(),
            "abc + mine",
            "unsaved edits survive"
        );
        assert!(s.active_doc().dirty(), "and the tab stays dirty");
    }

    #[test]
    fn our_own_write_is_not_seen_as_an_external_change() {
        let mut s = State::default();
        load_with_meta(&mut s, "/t/a.txt", "abc", meta(1, 3));
        let id = s.active_doc().id;
        let changed = Ok(meta(2, 9));
        update(&mut s, disk_changed(id, changed));
        // We save over that, and the shell reports the new fingerprint of the file.
        let fx = overwrite(&mut s, id, None);
        update(&mut s, write_done_as(&fx, meta(5, 3)));
        assert_eq!(s.active_doc().disk_status, DiskStatus::InSync);
        assert_eq!(s.active_doc().disk_meta(), Some(&meta(5, 3)));
        // Then the watch reports our own write, with that same fingerprint. Nothing
        // must happen, and no bar may appear.
        update(&mut s, disk_changed(id, Ok(meta(5, 3))));
        assert_eq!(s.active_doc().disk_status, DiskStatus::InSync);
    }

    #[test]
    fn a_touch_with_no_content_change_does_not_prompt() {
        let mut s = State::default();
        // The remembered time is UNIX_EPOCH + 1 s (from `meta(1, 3)`).
        load_with_meta(&mut s, "/t/a.txt", "abc", meta(1, 3));
        let id = s.active_doc().id;
        // The same hash, so the same content, and only a newer time, as `touch` gives. The
        // size is newer too: another program wrote the last letter while the file was read.
        let touched = DiskMeta {
            modified: Some(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(99)),
            len: 4,
            hash: 1,
        };
        update(&mut s, disk_changed(id, Ok(touched)));
        assert_eq!(
            s.active_doc().disk_status,
            DiskStatus::InSync,
            "no false alarm"
        );
        assert_eq!(
            s.active_doc().disk_meta(),
            Some(&touched),
            "the new time is kept, so the file is not read again next time"
        );
    }

    #[test]
    fn a_deleted_file_is_marked_gone_and_keeps_the_buffer() {
        let mut s = State::default();
        load_with_meta(&mut s, "/t/a.txt", "abc", meta(1, 3));
        let id = s.active_doc().id;
        update(&mut s, disk_changed(id, GONE));
        assert_eq!(
            s.active_doc().disk_status,
            DiskStatus::Gone {
                answered: false,
                look: Err(ErrorKind::NotFound)
            }
        );
        assert_eq!(s.active_doc().disk_meta(), None);
        assert_eq!(
            s.active_doc().content(),
            "abc",
            "the buffer is kept in memory"
        );
        // Somebody has deleted or moved the file, so saving does not simply write it again
        // (ADR-0271).
        assert_eq!(
            update(&mut s, Message::SaveRequested),
            [ask_to_overwrite(id, "a.txt")]
        );
    }

    #[test]
    fn reload_from_disk_emits_a_reload_then_replaces_the_buffer() {
        let mut s = State::default();
        let encoding = enc("Windows-1252");
        update(
            &mut s,
            Message::FileLoaded {
                path: PathBuf::from("/t/a.txt"),
                content: "old".into(),
                encoding,
                lossy: false,
                disk: Some(meta(1, 3)),
            },
        );
        let id = s.active_doc().id;
        update(&mut s, disk_changed(id, Ok(meta(2, 3))));
        // The user clicks Reload: the core asks the shell to re-read the file, in the same
        // encoding.
        let fx = update(&mut s, Message::ReloadFromDisk { id });
        assert_eq!(
            fx,
            vec![Effect::ReadFile(FileToRead {
                path: PathBuf::from("/t/a.txt"),
                tab: Some(id),
                decode: Decode::Keep(encoding),
            })]
        );
        // Until the shell answers, which may take an answer of the user first
        // (ADR-0298), the text and the reported change stay.
        assert_eq!(s.active_doc().content(), "old");
        assert_eq!(s.active_doc().disk_status, DiskStatus::Modified(meta(2, 3)));
        // The shell sends back the new text and the new fingerprint.
        update(
            &mut s,
            Message::FileReloaded {
                id,
                content: "new from disk".into(),
                encoding,
                lossy: false,
                disk: Some(meta(2, 3)),
            },
        );
        assert_eq!(s.active_doc().content(), "new from disk");
        assert_eq!(s.active_doc().disk_status, DiskStatus::InSync);
        assert_eq!(s.active_doc().disk_meta(), Some(&meta(2, 3)));
        assert!(!s.active_doc().dirty(), "a reloaded text counts as saved");
    }

    /// Read `file`, whose bytes are `bytes`, and report it, as the shell does.
    fn read(s: &mut State, file: FileToRead, bytes: &[u8]) {
        let (content, encoding, lossy) = file.decode.decode(bytes.to_vec()).expect("valid bytes");
        let disk = None;
        let message = match file.tab {
            None => Message::FileLoaded {
                path: file.path,
                content,
                encoding,
                lossy,
                disk,
            },
            Some(id) => Message::FileReloaded {
                id,
                content,
                encoding,
                lossy,
                disk,
            },
        };
        update(s, message);
    }

    /// A tab for a file with these bytes.
    fn opened(bytes: &[u8]) -> State {
        let mut s = State::default();
        read(&mut s, FileToRead::opening("/t/a.txt"), bytes);
        s
    }

    /// Send `message`, which reads the active tab's file again. By now the file has
    /// these bytes. Returns the new text and the name of its encoding.
    fn read_again_after(s: &mut State, message: Message, bytes: &[u8]) -> (String, &'static str) {
        let mut fx = update(s, message);
        let Some(Effect::ReadFile(file)) = fx.pop() else {
            panic!("nothing is read");
        };
        read(s, file, bytes);
        let doc = s.active_doc();
        assert!(!doc.dirty(), "the tab has the text of the file");
        (doc.content().to_string(), doc.encoding.label())
    }

    fn reload(s: &mut State, bytes: &[u8]) -> (String, &'static str) {
        let id = s.active_doc().id;
        read_again_after(s, Message::ReloadFromDisk { id }, bytes)
    }

    /// Pick an encoding in the list and save the file in it.
    fn convert(s: &mut State, label: &str) {
        update(s, Message::SetEncoding(label.into()));
        let id = s.active_doc().id;
        saved(s, id, "/t/a.txt");
    }

    fn bytes_in(label: &str, text: &str) -> Vec<u8> {
        crate::encoding::encode_for_save(text, enc(label)).expect("has these characters")
    }

    #[test]
    fn a_reload_recognises_the_encoding_again_if_the_bytes_show_a_different_one() {
        // Regression (#287, #386): the file was read in the encoding it had before.
        for (had, now, text) in [
            // Some bytes are not valid in the old encoding.
            ("UTF-8", "Windows-1252", "café crème"),
            ("Shift_JIS", "Windows-1252", "café crème"),
            ("GBK", "ISO-8859-2", "Zażółć gęślą jaźń."),
            // Valid UTF-8 with a letter that is not ASCII.
            ("Windows-1252", "UTF-8", "café"),
            ("Shift_JIS", "UTF-8", "日本"),
            // There is a BOM.
            ("UTF-8", "UTF-8 BOM", "plain"),
            ("Windows-1252", "UTF-8 BOM", "café crème"),
            ("ISO-8859-2", "UTF-16 LE", "café"),
            // The BOM is gone. These four bytes are also valid in UTF-16.
            ("UTF-8 BOM", "UTF-8", "abcd"),
            ("UTF-16 LE", "UTF-8", "abcd"),
            ("UTF-16 BE", "Windows-1252", "café crème"),
        ] {
            let mut s = opened(b"");
            convert(&mut s, had);
            let got = reload(&mut s, &bytes_in(now, text));
            assert_eq!(got, (text.to_string(), now), "it was in {had}");
        }
    }

    #[test]
    fn a_reload_does_not_use_an_encoding_that_was_not_saved() {
        // Regression (#213): the file was read in the encoding chosen for the next
        // save, which it does not have.
        let mut s = opened(b"abc");
        update(&mut s, Message::SetEncoding("UTF-16 LE".into()));
        assert_eq!(reload(&mut s, b"abcd"), ("abcd".to_string(), "UTF-8"));

        // Nor does such a choice take the place of one that was saved.
        convert(&mut s, "ISO-8859-2");
        update(&mut s, Message::SetEncoding("UTF-16 LE".into()));
        let polish = bytes_in("ISO-8859-2", "żółw");
        assert_eq!(reload(&mut s, &polish), ("żółw".to_string(), "ISO-8859-2"));
    }

    #[test]
    fn a_reload_keeps_the_encoding_if_the_bytes_show_no_other() {
        // Recognising these files again would give another encoding: ASCII looks like
        // UTF-8, and so does UTF-16 without a BOM, and a short text is easily taken for
        // something else. It makes no difference how the tab got its encoding.
        for (label, long, short) in [
            ("ISO-8859-2", "Zażółć gęślą jaźń.", "żółw"),
            ("Shift_JIS", "日本語のテキストです。", "これは日本語です。"),
            ("GBK", "中文文本", "你好"),
            ("Windows-1252", "café crème", "“€€€€€€€€”"),
        ] {
            let recognised = opened(&bytes_in(label, long));
            let mut reopened = opened(b"plain");
            read_again_after(&mut reopened, Message::ReopenAs(label.into()), b"plain");
            let mut converted = opened(b"plain");
            convert(&mut converted, label);
            for mut s in [recognised, reopened, converted] {
                for text in ["", "plain.", short, "", short] {
                    let got = reload(&mut s, &bytes_in(label, text));
                    assert_eq!(got, (text.to_string(), label));
                }
            }
        }

        // An empty file keeps its BOM too.
        for label in ["UTF-8 BOM", "UTF-16 LE", "UTF-16 BE"] {
            let mut s = opened(&bytes_in(label, "é"));
            assert_eq!(reload(&mut s, b""), (String::new(), label));
        }

        let bare = |text| bytes_in("UTF-16 LE", text)[2..].to_vec();
        let mut s = opened(&bare("a"));
        read_again_after(&mut s, Message::ReopenAs("UTF-16 LE".into()), &bare("a"));
        for text in ["ab", "abc", "日本"] {
            assert_eq!(reload(&mut s, &bare(text)), (text.to_string(), "UTF-16LE"));
        }
    }

    #[test]
    fn a_reload_cannot_see_every_new_encoding() {
        // The price of ADR-0247: these files are read in a wrong encoding.
        for (had, now, shown) in [
            // Every byte is valid in Windows-1252.
            ("Windows-1252", bytes_in("Shift_JIS", "日本"), "“ú–{"),
            ("Windows-1252", bytes_in("ISO-8859-2", "żółw"), "¿ó³w"),
            // One letter in GBK that is also one in UTF-8.
            ("GBK", bytes_in("GBK", "一"), "һ"),
            // In Windows-1252 this is "café", but the last byte can be half a letter in GBK.
            ("GBK", b"caf\xe9".to_vec(), "caf\u{FFFD}"),
            // UTF-16 without the BOM it had.
            ("UTF-16 LE", b"a\0b\0".to_vec(), "a\0b\0"),
        ] {
            let mut s = opened(b"");
            convert(&mut s, had);
            assert_eq!(reload(&mut s, &now).0, shown);
        }

        // ASCII in a file that never had a BOM and was reopened as UTF-16.
        let mut s = opened(b"a\0");
        read_again_after(&mut s, Message::ReopenAs("UTF-16 LE".into()), b"a\0");
        assert_eq!(reload(&mut s, b"abcd").0, "扡摣");
        assert_eq!(reload(&mut s, b"abc").0, "扡�");
    }

    #[test]
    fn a_growing_log_in_an_old_encoding_keeps_it_wherever_it_was_cut_off() {
        for (label, encoding, text) in [
            ("Shift_JIS", encoding_rs::SHIFT_JIS, "日本語"),
            ("GBK", encoding_rs::GBK, "中文文本"),
            ("UTF-16 LE", encoding_rs::UTF_16LE, "log 日😀"),
        ] {
            let log = bytes_in(label, text);
            // UTF-16 without its BOM.
            let log = log.strip_prefix(b"\xFF\xFE").unwrap_or(&log);
            for end in 0..=log.len() {
                let mut s = opened(b"");
                read_again_after(&mut s, Message::ReopenAs(label.into()), b"");
                let (expected, _) = encoding.decode_without_bom_handling(&log[..end]);
                assert_eq!(reload(&mut s, &log[..end]).0, expected);
                assert_eq!(reload(&mut s, log).0, text);
            }
        }
    }

    #[test]
    fn a_log_that_is_opened_in_the_middle_of_a_letter_is_right_after_a_reload() {
        // Regression (#468): it opened as Windows-1252, and `Reload` kept that.
        let log = bytes_in(
            "GBK",
            "2026-12-26 服务已启动\n2026-12-26 错误，文件已更改\n",
        );
        let cut_off = log.len() - 12;
        let mut s = opened(&log[..cut_off]);
        let shown = "2026-12-26 服务已启动\n2026-12-26 错误�";
        assert_eq!(s.active_doc().content(), shown);
        let shown = "2026-12-26 服务已启动\n2026-12-26 错误，文件已更改\n";
        assert_eq!(reload(&mut s, &log), (shown.to_string(), "GBK"));
    }

    #[test]
    fn one_byte_that_does_not_fit_makes_a_reload_guess() {
        // Also the price of ADR-0247: the guess is mostly Windows-1252, and "Reopen as…"
        // refuses the right encoding then.
        let damaged = |bytes: &[u8]| [&bytes[..4], b"\xFF", &bytes[5..]].concat();
        let log = "Der Dienst läuft, geprüft.".as_bytes();
        let japanese = &bytes_in("Shift_JIS", "日本語のテキストです。")[..];
        for (label, good, bad, shown) in [
            ("UTF-8", log, damaged(log), "Der ÿienst lÃ¤uft"),
            ("Shift_JIS", japanese, damaged(japanese), "“ú–{ÿê"),
        ] {
            let mut s = opened(b"");
            read_again_after(&mut s, Message::ReopenAs(label.into()), good);
            let (text, now) = reload(&mut s, &bad);
            assert!(text.starts_with(shown), "{text}");
            assert_eq!(now, "Windows-1252");
            assert!(Decode::Strict(enc(label)).decode(bad).is_err());

            // When the bytes are right again, only UTF-8 is recognised. In Windows-1252
            // every byte is valid, so the others stay that.
            let utf_8 = reload(&mut s, good).1 == "UTF-8";
            assert_eq!(utf_8, label == "UTF-8");
        }
    }

    #[test]
    fn a_growing_log_ends_up_right_wherever_it_was_cut_off() {
        // Regression (#387): if the last letter was cut off, all of the text turned into
        // wrong letters. That still happens if there is no other letter that is not
        // ASCII, but only until the next `Reload`.
        let log = "log: ü läuft 日本 😀\n".as_bytes();
        let only_letter = log.iter().position(|b| !b.is_ascii()).unwrap() + 1;
        for first in 0..=log.len() {
            for next in first..=log.len() {
                let mut s = opened(&log[..first]);
                let (text, label) = reload(&mut s, &log[..next]);
                if next == only_letter {
                    assert_ne!(label, "UTF-8");
                } else {
                    let expected = String::from_utf8_lossy(&log[..next]);
                    assert_eq!((&*text, label), (&*expected, "UTF-8"));
                }
            }
        }
    }

    #[test]
    fn reload_from_disk_without_a_path_does_nothing() {
        let mut s = State::default();
        // A fresh untitled tab has no path.
        let id = s.active_doc().id;
        assert!(update(&mut s, Message::ReloadFromDisk { id }).is_empty());
    }

    /// A clean tab with the file `/t/a.txt`, which another program has changed, and the
    /// answer "Keep mine". Returns the id of the document.
    fn kept_mine(s: &mut State) -> TabId {
        load_with_meta(s, "/t/a.txt", "abc", meta(1, 3));
        let id = s.active_doc().id;
        let changed = Ok(meta(2, 9));
        update(s, disk_changed(id, changed));
        assert!(s.active_doc().disk_status.is_announced());
        assert!(!s.active_doc().dirty(), "nothing was edited or answered");
        assert_eq!(update(s, Message::KeepMine { id }), []);
        assert!(s.active_doc().dirty());
        id
    }

    #[test]
    fn a_file_is_read_again_only_if_something_new_can_be_in_it() {
        let opened = || {
            let mut s = State::default();
            load_with_meta(&mut s, "/t/a.txt", "abc", meta(1, 3));
            s
        };
        let nothing_new = |s: &State, now: DiskMeta| {
            let look = Ok((now.modified, now.len));
            s.active_doc().nothing_new(look)
        };
        let s = opened();
        assert!(nothing_new(&s, meta(1, 3)));
        assert!(!nothing_new(&s, meta(2, 3)), "another time");
        assert!(!nothing_new(&s, meta(1, 4)), "another size");
        assert!(!s.active_doc().nothing_new(Err(ErrorKind::NotFound)));

        // It is known to have changed. With another size than at first it cannot have its old
        // content back, so a log that grows is not read each time (#309).
        for answered in [false, true] {
            let mut s = opened();
            let id = s.active_doc().id;
            let changed = Ok(meta(2, 9));
            update(&mut s, disk_changed(id, changed));
            if answered {
                update(&mut s, Message::KeepMine { id });
            }
            assert!(nothing_new(&s, meta(2, 9)));
            assert!(nothing_new(&s, meta(3, 12)), "it grows");
            assert!(!nothing_new(&s, meta(3, 3)), "the old size");
        }

        // Whatever is there after the file was gone is new.
        let mut s = opened();
        let id = s.active_doc().id;
        update(&mut s, disk_changed(id, GONE));
        assert!(!nothing_new(&s, meta(1, 3)));
    }

    #[test]
    fn the_newest_report_is_remembered_whatever_was_answered() {
        for answered in [false, true] {
            let mut s = State::default();
            load_with_meta(&mut s, "/t/a.txt", "abc", meta(1, 3));
            let id = s.active_doc().id;
            for file in [meta(2, 9), meta(3, 12)] {
                update(&mut s, disk_changed(id, Ok(file)));
                assert_eq!(s.active_doc().disk_meta(), Some(&file), "{answered}");
                if answered {
                    update(&mut s, Message::KeepMine { id });
                }
            }
        }

        let mut s = State::default();
        load_with_meta(&mut s, "/t/a.txt", "abc", meta(1, 3));
        let id = s.active_doc().id;
        for look in [GONE_LOOK, Err(ErrorKind::TimedOut)] {
            update(&mut s, disk_changed(id, Err(look)));
            assert_eq!(s.active_doc().last_look(), Some(look));
        }

        // The file is back before "Keep in editor" gets here, so there is nothing to answer.
        update(&mut s, disk_changed(id, Ok(meta(1, 3))));
        update(&mut s, Message::KeepMine { id });
        assert_eq!(s.active_doc().disk_status, DiskStatus::InSync);
    }

    #[test]
    fn after_keep_mine_nothing_is_announced_but_a_save_asks() {
        // Regression (#329): each new line in a log brought the message back.
        let mut s = State::default();
        let id = kept_mine(&mut s);
        for file in [Ok(meta(2, 9)), Ok(meta(3, 12)), GONE, Ok(meta(4, 5)), GONE] {
            update(&mut s, disk_changed(id, file));
            let doc = s.active_doc();
            assert!(!doc.disk_status.is_announced(), "the file is now {file:?}");
            assert_eq!((doc.content(), doc.dirty()), ("abc", true));
            let fx = update(&mut s, Message::SaveRequested);
            assert_eq!(fx, [ask_to_overwrite(id, "a.txt")], "{file:?}");
        }
    }

    #[test]
    fn keep_mine_ends_when_the_file_and_the_text_are_the_same_again() {
        type End = fn(TabId) -> Message;
        let ends: [(&str, End); 3] = [
            ("saved", |id| Message::OverwriteConfirmed {
                id,
                path: PathBuf::from("/t/a.txt"),
                look: None,
            }),
            ("loaded again", |id| {
                file_reloaded(id, "new", Some(meta(2, 9)))
            }),
            ("has its old content back", |id| {
                disk_changed(id, Ok(meta(1, 3)))
            }),
        ];
        for (what, end) in ends {
            let mut s = State::default();
            let id = kept_mine(&mut s);
            let mut fx = update(&mut s, end(id));
            if !writes(&fx).is_empty() {
                fx = update(&mut s, write_done(&fx));
            }
            let mut expected = vec![];
            if what == "loaded again" {
                expected.push(Effect::TextReplaced { id });
            }
            assert_eq!(fx, expected, "{what}");
            let doc = s.active_doc();
            let now = (doc.disk_status, doc.dirty());
            assert_eq!(now, (DiskStatus::InSync, false), "{what}");
            let changed = Ok(meta(7, 7));
            update(&mut s, disk_changed(id, changed));
            assert!(s.active_doc().disk_status.is_announced(), "{what}");
        }
    }

    #[test]
    fn a_text_that_was_kept_is_unsaved() {
        // Regression (#404): closing the tab or quitting asked nothing, and the text was gone,
        // because the file has the one of the other program.
        let mut s = State::default();
        let id = kept_mine(&mut s);
        let fx = close_tab(&mut s, 0);
        assert!(matches!(fx.as_slice(), [Effect::ConfirmClose { id: asked }] if *asked == id));
        let fx = update(&mut s, Message::QuitRequested);
        assert_eq!(fx, [Effect::ConfirmQuit]);
        assert_eq!(s.unsaved().len(), 1);
        // An edit that is taken back does not make it a saved one either.
        update(&mut s, Message::Edited("abcd".into()));
        update(&mut s, Message::Undo);
        assert!(s.active_doc().dirty());
        // "Save all" does not overwrite the file without asking.
        let fx = update(&mut s, Message::QuitSaveAll);
        assert_eq!(fx, [ask_to_overwrite(id, "a.txt")]);
    }

    #[test]
    fn a_tab_whose_file_is_gone_is_unsaved_until_the_file_is_back() {
        // Regression (#208): closing the tab or quitting asked nothing, and the text,
        // which was in no file, was gone.
        let mut s = State::default();
        let known = meta(1, 3);
        load_with_meta(&mut s, "/t/a.txt", "abc", known);
        let id = s.active_doc().id;

        update(&mut s, disk_changed(id, GONE));
        assert!(s.active_doc().dirty());
        let fx = close_tab(&mut s, 0);
        assert!(matches!(fx.as_slice(), [Effect::ConfirmClose { id: asked }] if *asked == id));
        update(&mut s, Message::KeepMine { id });
        assert!(s.active_doc().dirty(), "also after \"Keep in editor\"");
        assert_eq!(
            update(&mut s, Message::QuitRequested),
            [Effect::ConfirmQuit]
        );

        update(&mut s, disk_changed(id, Ok(known)));
        assert!(!s.active_doc().dirty(), "the file is back as it was");
    }

    #[test]
    fn keep_in_editor_remembers_that_the_file_is_gone() {
        // Regression (#278): the answer cleared the status, so the next report about the
        // missing file looked like news.
        let mut s = State::default();
        let known = meta(1, 3);
        load_with_meta(&mut s, "/t/a.txt", "abc", known);
        let id = s.active_doc().id;
        let save_asks = |s: &mut State| {
            let fx = update(s, Message::SaveRequested);
            match fx.as_slice() {
                [Effect::ConfirmOverwrite { .. }, ..] => true,
                [Effect::WriteFile { .. }, ..] => {
                    // It fails, so that the tab still knows the file as it was before.
                    update(s, write_failed(&fx));
                    false
                }
                fx => panic!("a save asks or writes: {fx:?}"),
            }
        };

        // It is deleted again after it was back with the content we know, and again after
        // it was back with another one.
        for back in [known, meta(2, 9)] {
            update(&mut s, disk_changed(id, GONE));
            assert!(save_asks(&mut s), "gone, before the answer");
            update(&mut s, Message::KeepMine { id });
            assert!(!save_asks(&mut s), "gone, after the answer");

            let meta = Ok(back);
            update(&mut s, disk_changed(id, meta));
            assert_eq!(save_asks(&mut s), back != known, "back as {back:?}");
        }
        update(&mut s, disk_changed(id, GONE));
        assert!(save_asks(&mut s), "gone once more");
    }

    #[test]
    fn keep_in_editor_is_about_what_was_seen_of_the_file() {
        // Regression (#431): the message came back with each change in the folder.
        let time = |s| SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(s);
        let looks: [Look; 4] = [
            Ok((Some(time(1)), 5)),
            Err(ErrorKind::IsADirectory),
            Err(ErrorKind::TimedOut),
            Err(ErrorKind::NotFound),
        ];
        let mut s = State::default();
        load_with_meta(&mut s, "/t/a.log", "abc", meta(1, 3));
        update(&mut s, Message::Edited("mine".into()));
        let id = s.active_doc().id;
        for look in looks {
            let report = disk_changed(id, Err(look));
            update(&mut s, report.clone());
            assert!(s.active_doc().disk_status.is_announced(), "{look:?}");
            assert_eq!(asked(&update(&mut s, Message::SaveRequested)), [id]);
            update(&mut s, Message::KeepMine { id });
            update(&mut s, report);
            assert!(!s.active_doc().disk_status.is_announced(), "{look:?}");
            // Only a missing file cannot be lost. One that cannot be read can be, and the
            // user was not told that there is one.
            let fx = update(&mut s.clone(), Message::SaveRequested);
            let is_missing = look == Err(ErrorKind::NotFound);
            assert_eq!(written(&fx).is_empty(), !is_missing, "{look:?}");
            assert_eq!(asked(&fx).is_empty(), is_missing, "{look:?}");
        }
    }

    #[test]
    fn keep_in_editor_holds_for_a_file_that_cannot_be_read_whatever_its_time_and_size() {
        // Regression (#519): the message came back each time a log grew.
        let time = |s| Some(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(s));
        let mut s = State::default();
        load_with_meta(&mut s, "/t/a.log", "abc", meta(1, 3));
        let id = s.active_doc().id;
        update(&mut s, disk_changed(id, Err(Ok((time(1), 5)))));
        update(&mut s, Message::KeepMine { id });
        for look in [Ok((time(2), 5)), Ok((time(3), 6)), Ok((None, 0))] {
            update(&mut s, disk_changed(id, Err(look)));
            let answered = true;
            let kept = DiskStatus::Gone { answered, look };
            assert_eq!(s.active_doc().disk_status, kept);
            assert_eq!(asked(&update(&mut s.clone(), Message::SaveRequested)), [id]);
        }
        update(&mut s, disk_changed(id, GONE));
        assert!(s.active_doc().disk_status.is_announced(), "it is gone now");
    }

    #[test]
    fn disk_changed_for_an_unknown_id_does_nothing() {
        let mut s = State::default();
        load_with_meta(&mut s, "/t/a.txt", "abc", meta(1, 3));
        assert!(update(&mut s, disk_changed(9999, GONE)).is_empty());
        assert_eq!(s.active_doc().disk_status, DiskStatus::InSync);
    }

    #[test]
    fn a_file_without_a_fingerprint_takes_the_one_of_the_first_report() {
        // A load for which the shell could not get a fingerprint has none
        // (`disk: None`). The first report of the watch then cannot show that the
        // content has changed, so its fingerprint is remembered and the user is not
        // asked.
        let mut s = State::default();
        load(&mut s, "/t/a.txt", "abc");
        let id = s.active_doc().id;
        assert_eq!(s.active_doc().disk_meta(), None);
        update(&mut s, disk_changed(id, Ok(meta(4, 3))));
        assert_eq!(
            s.active_doc().disk_status,
            DiskStatus::InSync,
            "nothing is announced"
        );
        assert_eq!(
            s.active_doc().disk_meta(),
            Some(&meta(4, 3)),
            "the fingerprint is kept"
        );

        // From now on, a different fingerprint is a change.
        update(&mut s, disk_changed(id, Ok(meta(5, 3))));
        assert_eq!(s.active_doc().disk_status, DiskStatus::Modified(meta(5, 3)));
    }

    #[test]
    fn answers_to_a_disk_prompt_for_a_closed_tab_touch_nothing() {
        // The answers (reload, keep mine, overwrite) carry the id of the tab they
        // are for, and so does the text that a reload has read. If that tab has been
        // closed in the meantime, they must not act on another one.
        let mut s = State::default();
        // Tab A: clean, changed on disk, about to be closed.
        load_with_meta(&mut s, "/t/a.txt", "abc", meta(1, 3));
        let closed = s.active_doc().id;
        update(&mut s, disk_changed(closed, Ok(meta(2, 9))));
        // Tab B: unsaved and changed on disk too. An answer that wrongly reached B
        // would reload it, remember the new fingerprint or write the file.
        load_with_meta(&mut s, "/t/b.txt", "def", meta(3, 3));
        update(&mut s, Message::Edited("mine".into()));
        let open = s.active_doc().id;
        update(&mut s, disk_changed(open, Ok(meta(4, 9))));
        close_tab(&mut s, 0); // A is clean: it closes at once
        assert_eq!(s.docs.len(), 1);
        assert_eq!(s.active_doc().id, open);

        assert!(update(&mut s, Message::ReloadFromDisk { id: closed }).is_empty());
        assert!(update(&mut s, Message::KeepMine { id: closed }).is_empty());
        assert!(overwrite(&mut s, closed, None).is_empty());
        update(&mut s, file_reloaded(closed, "from disk", Some(meta(2, 9))));
        let doc = s.active_doc();
        assert_eq!(doc.disk_status, DiskStatus::Modified(meta(4, 9)));
        assert_eq!(doc.disk, Some(meta(3, 3)));
        assert_eq!(doc.content(), "mine");
    }

    proptest! {
        /// Whatever the watch reports (`DiskChanged`), and however often the user
        /// answers "Keep mine", the text never changes. A change on disk only marks
        /// the tab.
        #[test]
        fn what_the_watch_finds_never_changes_the_text(
            content in ".{0,80}",
            verdicts in prop::collection::vec(
                prop_oneof![
                    Just(None),
                    (any::<u64>(), 0u64..128).prop_map(|(h, l)| Some((h, l))),
                ],
                0..40,
            ),
        ) {
            let mut s = State::default();
            load_with_meta(&mut s, "/t/a.txt", &content, meta(0, content.len() as u64));
            let id = s.active_doc().id;
            for v in verdicts {
                let msg = match v {
                    None => disk_changed(id, GONE),
                    Some((h, l)) => disk_changed(id, Ok(DiskMeta { modified: None, len: l, hash: h })),
                };
                update(&mut s, msg);
                update(&mut s, Message::KeepMine { id });
                prop_assert_eq!(s.active_doc().content(), &content, "buffer must be untouched");
            }
        }
    }
}
