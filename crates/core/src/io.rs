//! Reading and writing files, and opening links. The shell calls these to carry out
//! an [`crate::Effect`]; `update` itself never does.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Whether `url` may be handed to the system to open, for the links in the About
/// dialog (#40). It must be `https`, name a host and no user, and hold no spaces or
/// control characters (ADR-0009).
///
/// This only looks at the form of the URL. Never pass one that comes from a
/// document.
pub fn is_safe_external_url(url: &str) -> bool {
    const PREFIX: &str = "https://";
    let Some(rest) = url.strip_prefix(PREFIX) else {
        return false;
    };
    // No spaces or control characters anywhere.
    if url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return false;
    }
    // The host is everything up to the first '/', '?' or '#'. There must be one,
    // and it must not have an `@`: in `https://github.com@evil` the real host is
    // `evil`.
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    !authority.is_empty() && !authority.contains('@')
}

/// Read `path` as UTF-8 text. Any other content is an error. This is for the
/// preferences file. Documents are read with [`read_file_bytes`] and
/// `encoding::decode_owned`, so that every encoding opens (#50, #59).
pub fn read_file(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("Failed to read file: {e}"))
}

/// Read the bytes of `path`, to open it as a document (#50, #59). The content is
/// never an error, so a binary file opens too (ADR-0034). Only a file that cannot
/// be read is one, such as a missing file, a folder, or one without permission.
pub fn read_file_bytes(path: &Path) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|e| format!("Failed to read file: {e}"))
}

/// Write `bytes` to `path`, and create missing folders. For documents, `bytes` come
/// from `encoding::encode_for_save`, which adds the BOM and refuses to lose
/// characters. The line endings must be put back before that (#50).
pub fn write_file_bytes(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
        && !parent.exists()
    {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create dir: {e}"))?;
    }
    fs::write(path, bytes).map_err(|e| format!("Failed to save file: {e}"))
}

/// Write `content` to `path` as it is, and create missing folders. Line endings
/// must already be put back (see [`crate::EndOfLine::join`]).
pub fn write_file(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
        && !parent.exists()
    {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create dir: {e}"))?;
    }
    fs::write(path, content).map_err(|e| format!("Failed to save file: {e}"))
}

/// The temporary file for [`write_file_atomic`]: `preferences.json.tmp` for
/// `preferences.json`. It has to be in the same folder, because a rename is only
/// atomic within one file system.
fn tmp_sibling(path: &Path) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(".tmp");
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(name),
        _ => PathBuf::from(name),
    }
}

/// Write `content` to a temporary file first, make sure it is on the disk, then
/// rename it to `path`. If the app or the computer stops halfway, `path` holds
/// either the whole old content or the whole new one, never half of it. Used for
/// the preferences (ADR-0052). If the rename fails, the temporary file is removed.
pub fn write_file_atomic(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
        && !parent.exists()
    {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create dir: {e}"))?;
    }
    let tmp = tmp_sibling(path);
    // Without the `sync_all`, the rename could reach the disk before the content
    // does.
    let write = (|| {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(content.as_bytes())?;
        f.sync_all()
    })();
    if let Err(e) = write {
        let _ = fs::remove_file(&tmp);
        return Err(format!("Failed to save file: {e}"));
    }
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp); // do not leave it lying around
        format!("Failed to save file: {e}")
    })
}

/// The command that asks the system to open `url` in the user's browser, or `None`
/// if it is not a [safe URL](is_safe_external_url). The app itself never uses the
/// network (ADR-0009).
///
/// * **Windows:** `rundll32 url.dll,FileProtocolHandler <url>`
/// * **macOS:** `open <url>`
/// * **Linux and others:** `xdg-open <url>`
///
/// Separate from [`open_external`], so that it can be tested without starting
/// anything.
fn opener_argv(url: &str) -> Option<(&'static str, Vec<String>)> {
    if !is_safe_external_url(url) {
        return None;
    }
    #[cfg(target_os = "windows")]
    {
        Some((
            "rundll32.exe",
            vec!["url.dll,FileProtocolHandler".to_string(), url.to_string()],
        ))
    }
    #[cfg(target_os = "macos")]
    {
        Some(("open", vec![url.to_string()]))
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        Some(("xdg-open", vec![url.to_string()]))
    }
}

/// Open `url` in the user's browser, for the links in the About dialog (#40).
/// Anything but a [safe URL](is_safe_external_url) is refused, so it never reaches
/// the system. This does not wait for the browser, so a slow one does not hold up
/// the editor.
pub fn open_external(url: &str) -> Result<(), String> {
    open_external_with(url, spawn_detached)
}

/// [`open_external`] with the start of the program passed in, so that a test can
/// check the rest without opening a browser.
fn open_external_with(
    url: &str,
    spawn: impl FnOnce(&str, &[String]) -> Result<(), String>,
) -> Result<(), String> {
    let (program, args) =
        opener_argv(url).ok_or_else(|| format!("Refusing to open unsafe URL: {url}"))?;
    spawn(program, &args)
}

/// Start `program` without waiting for it, so a slow browser does not hold up the
/// editor. Returns an error if it cannot be started. Separate from
/// [`open_external`], so that a test can run a harmless command.
///
/// A separate thread waits for the program to end. Without that, every opened
/// link would leave a dead process (a zombie) behind on Unix until the app closes.
/// The programs that open links end almost at once, so the thread does too.
fn spawn_detached(program: &str, args: &[String]) -> Result<(), String> {
    let child = std::process::Command::new(program)
        .args(args)
        .spawn()
        .map_err(|e| format!("Failed to open link: {e}"))?;
    std::thread::spawn(move || {
        let mut child = child;
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn write_then_read_roundtrip() {
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("subdir").join("test.txt");
        write_file(&path, "hello world").expect("write");
        assert!(path.exists());
        assert_eq!(read_file(&path).expect("read"), "hello world");
    }

    #[test]
    fn write_creates_nested_dirs() {
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("a").join("b").join("c.txt");
        assert!(!path.parent().unwrap().exists());
        write_file(&path, "nested").expect("write");
        assert_eq!(read_file(&path).expect("read"), "nested");
    }

    #[test]
    fn write_overwrites() {
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("over.txt");
        write_file(&path, "first").expect("w1");
        write_file(&path, "second").expect("w2");
        assert_eq!(read_file(&path).expect("read"), "second");
    }

    #[test]
    fn crlf_bytes_preserved_exactly() {
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("crlf.txt");
        let content = "line1\r\nline2\r\n";
        write_file(&path, content).expect("write");
        assert_eq!(fs::read(&path).expect("raw"), content.as_bytes());
    }

    #[test]
    fn tmp_sibling_uses_the_current_dir_when_path_has_no_parent() {
        let path = PathBuf::from("preferences.json");
        assert_eq!(tmp_sibling(&path), PathBuf::from("preferences.json.tmp"));
    }

    #[test]
    fn write_reports_an_error_when_a_parent_cannot_be_created() {
        let dir = tempdir().expect("tempdir");
        let blocked = dir.path().join("blocked");
        fs::write(&blocked, "x").expect("seed a file");
        let path = blocked.join("nested").join("child.txt");
        assert!(write_file(&path, "data").is_err());
    }

    #[test]
    fn atomic_write_then_read_roundtrip_and_creates_dirs() {
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("cfg").join("preferences.json");
        write_file_atomic(&path, "{\"v\":1}").expect("write");
        assert_eq!(read_file(&path).expect("read"), "{\"v\":1}");
    }

    #[test]
    fn atomic_write_reports_an_error_when_the_temp_file_cannot_be_created() {
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("preferences.json");
        let tmp = dir.path().join("preferences.json.tmp");
        fs::create_dir(&tmp).expect("reserve the temp path as a directory");
        assert!(write_file_atomic(&path, "data").is_err());
    }

    #[test]
    fn atomic_write_overwrites_and_leaves_no_temp() {
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("preferences.json");
        write_file_atomic(&path, "first").expect("w1");
        write_file_atomic(&path, "second").expect("w2");
        assert_eq!(read_file(&path).expect("read"), "second");
        // The temporary file was renamed and is gone.
        assert!(!dir.path().join("preferences.json.tmp").exists());
    }

    #[test]
    fn atomic_write_replaces_the_old_file_and_never_writes_into_it() {
        // Writing into the old file would leave half a file after a crash (#96). A
        // second name for it shows that it still holds the old content. An earlier
        // crash may have left half a temporary file, which must not matter.
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("preferences.json");
        let old = dir.path().join("old.json");
        fs::write(&path, "old").expect("seed file");
        fs::hard_link(&path, &old).expect("second name");
        fs::write(tmp_sibling(&path), "half").expect("seed temp");
        write_file_atomic(&path, "new").expect("write");
        assert_eq!(read_file(&path).expect("read"), "new");
        assert_eq!(read_file(&old).expect("read"), "old");
    }

    #[test]
    fn atomic_write_over_a_directory_errors_and_keeps_no_temp() {
        // A folder at `path` makes the rename fail. That must give an error, no
        // panic, and leave no temporary file.
        let dir = tempdir().expect("tempdir");
        let target = dir.path().join("preferences.json");
        fs::create_dir(&target).expect("make target a dir");
        assert!(write_file_atomic(&target, "data").is_err());
        assert!(!dir.path().join("preferences.json.tmp").exists());
    }

    #[test]
    fn read_missing_errors() {
        let dir = tempdir().expect("tempdir");
        assert!(read_file(&dir.path().join("nope.txt")).is_err());
    }

    #[test]
    fn read_file_as_utf8_still_errors_on_non_utf8() {
        // Text that is not UTF-8 stays an error here, because this reads the
        // preferences. Documents are read as bytes.
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("binary.bin");
        fs::write(&path, [0xFF, 0xFE, 0x00, 0x01]).expect("write bytes");
        assert!(read_file(&path).is_err());
    }

    #[test]
    fn read_file_bytes_reads_arbitrary_bytes_back_never_errors_on_content() {
        // A binary file must open (#59). So reading its bytes returns them as they
        // are, where `read_file` would give an error.
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("binary.bin");
        let bytes = [0xFF, 0xFE, 0x00, 0x01, 0x80, 0x9F];
        fs::write(&path, bytes).expect("write bytes");
        assert_eq!(read_file_bytes(&path).expect("read bytes"), bytes);
    }

    #[test]
    fn read_file_bytes_still_errors_on_io_failure() {
        // A missing file and a folder are errors. The content never is.
        let dir = tempdir().expect("tempdir");
        assert!(read_file_bytes(&dir.path().join("nope.bin")).is_err());
        assert!(read_file_bytes(dir.path()).is_err());
    }

    #[test]
    fn write_file_bytes_roundtrips_and_creates_dirs() {
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("nested").join("doc.txt");
        let bytes = *b"\xEF\xBB\xBFhi\r\n\xFF"; // UTF-8 BOM + "hi" + a Windows line ending + junk
        write_file_bytes(&path, &bytes).expect("write");
        assert_eq!(fs::read(&path).expect("raw"), bytes);
    }

    #[test]
    fn write_file_bytes_reports_an_error_when_a_parent_cannot_be_created() {
        let dir = tempdir().expect("tempdir");
        let blocked = dir.path().join("blocked");
        fs::write(&blocked, "x").expect("seed a file");
        let path = blocked.join("nested").join("child.bin");
        assert!(write_file_bytes(&path, b"data").is_err());
    }

    #[test]
    fn write_file_bytes_reports_an_error_when_the_write_itself_fails() {
        // The folder exists, so none has to be created, but `path` is itself a
        // folder. Writing to it must give an error, not a panic.
        let dir = tempdir().expect("tempdir");
        assert!(write_file_bytes(dir.path(), b"data").is_err());
    }

    #[test]
    fn safe_url_accepts_https_only() {
        assert!(is_safe_external_url(
            "https://github.com/PierreFouquet/notepad-extra"
        ));
        assert!(!is_safe_external_url("http://example.com"));
        assert!(!is_safe_external_url("file:///etc/passwd"));
        assert!(!is_safe_external_url("javascript:alert(1)"));
        assert!(!is_safe_external_url("https://")); // no host
        assert!(!is_safe_external_url("https://exa mple.com")); // whitespace
        assert!(!is_safe_external_url("https://example.com\u{7}")); // control
        assert!(!is_safe_external_url("")); // empty
        // A name before `@` hides the real host behind it, so both forms are
        // refused: a plain `user@host`, and `trusted.com@evil.com`.
        assert!(!is_safe_external_url("https://user@example.com"));
        assert!(!is_safe_external_url(
            "https://github.com@evil.example/path"
        ));
        // An `@` in the path is fine, the host is still github.com.
        assert!(is_safe_external_url("https://github.com/sponsors/@user"));
    }

    #[test]
    fn write_through_a_file_as_directory_errors() {
        let dir = tempdir().expect("tempdir");
        let file = dir.path().join("iamafile");
        fs::write(&file, "x").expect("seed file");
        // A file cannot hold a folder. That must give an error, not a panic.
        let nested = file.join("sub").join("child.txt");
        assert!(write_file(&nested, "data").is_err());
    }

    #[test]
    fn read_a_directory_errors_not_panics() {
        // Reading a folder as a file must give an error, not a panic (#29). A test
        // with file permissions would not work when it runs as root.
        let dir = tempdir().expect("tempdir");
        assert!(read_file(dir.path()).is_err());
    }

    // ---- External-link opener (#40) ----

    #[test]
    fn opener_argv_builds_a_command_for_safe_https() {
        // The program differs on each system, but the last argument is always the
        // URL as it is.
        let url = "https://github.com/PierreFouquet/notepad-extra";
        let (program, args) = opener_argv(url).expect("safe url maps to a command");
        assert!(!program.is_empty());
        assert_eq!(args.last().map(String::as_str), Some(url));
    }

    #[test]
    fn opener_argv_rejects_unsafe_urls() {
        // Anything but a proper https URL gives no command at all.
        assert!(opener_argv("http://example.com").is_none());
        assert!(opener_argv("file:///etc/passwd").is_none());
        assert!(opener_argv("javascript:alert(1)").is_none());
        assert!(opener_argv("").is_none());
    }

    #[test]
    fn open_external_refuses_unsafe_urls_without_spawning() {
        // An unsafe URL gives an error, and no program is started.
        // Without `xdg-open` there would be an error too, but another one.
        for url in ["javascript:alert(1)", "http://example.com", ""] {
            assert_eq!(
                open_external(url),
                Err(format!("Refusing to open unsafe URL: {url}"))
            );
        }
    }

    #[test]
    // `&spy` is used twice on purpose. With a closure for each call, the one for
    // the unsafe URL would never run and count as not covered. Clippy does not see
    // that it is used again.
    #[allow(clippy::needless_borrows_for_generic_args)]
    fn open_external_spawns_iff_the_url_is_safe() {
        // The URL is checked before anything is started: an unsafe one never gets
        // there, a safe one does, with the arguments from `opener_argv`. A stand-in
        // counts the calls, so no browser opens.
        let calls = std::cell::Cell::new(0u32);
        let forwarded = std::cell::RefCell::new(None);
        let spy = |program: &str, args: &[String]| {
            calls.set(calls.get() + 1);
            assert!(!program.is_empty());
            *forwarded.borrow_mut() = args.last().cloned();
            Ok(())
        };

        // An unsafe URL: refused, and nothing is started.
        assert!(open_external_with("javascript:alert(1)", &spy).is_err());
        assert_eq!(calls.get(), 0, "spawn must not run for an unsafe URL");

        // A safe URL: one start, with the URL as the last argument.
        let url = "https://github.com/PierreFouquet/notepad-extra";
        assert!(open_external_with(url, &spy).is_ok());
        assert_eq!(calls.get(), 1, "spawn runs once for a safe URL");
        assert_eq!(forwarded.borrow().as_deref(), Some(url));
    }

    #[test]
    fn open_external_propagates_spawn_failure() {
        // If the program cannot be started, that is an error, not a panic.
        let result = open_external_with(
            "https://example.com/ok",
            |_program: &str, _args: &[String]| Err("boom".to_string()),
        );
        assert_eq!(result, Err("boom".to_string()));
    }

    #[test]
    fn spawn_detached_launches_a_harmless_command() {
        // Really start a command, one that makes a folder. This returns without
        // waiting for it.
        let dir = tempdir().expect("tempdir");
        let made = dir.path().join("made");
        let path = made.to_str().unwrap().to_string();
        #[cfg(windows)]
        let (program, args) = ("cmd", vec!["/C".to_string(), "mkdir".to_string(), path]);
        #[cfg(not(windows))]
        let (program, args) = ("mkdir", vec![path]);
        assert_eq!(spawn_detached(program, &args), Ok(()));
        let started = std::time::Instant::now();
        while !made.is_dir() {
            assert!(started.elapsed().as_secs() < 30, "there is no folder");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    #[test]
    fn spawn_detached_maps_launch_failure_to_error() {
        // A program that does not exist gives an error, not a panic.
        assert!(spawn_detached("notepad-extra-nonexistent-program-xyz", &[]).is_err());
    }
}
