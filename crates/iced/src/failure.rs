//! Shows an error dialog when the app cannot start or crashes (#187, ADR-0075).
//!
//! `main` hands the whole app to [`run`]. If it returns an error or panics, `run` shows
//! the dialog and returns an exit code for a failure. The dialog is a parameter, so the
//! tests need no window.
//!
//! The dialog has a button that copies a report (#711, ADR-0356).

use std::any::Any;
use std::cell::RefCell;
use std::error::Error;
use std::io::Write as _;
use std::panic::{self, AssertUnwindSafe, catch_unwind};
#[cfg(not(target_os = "macos"))]
use std::process::Command;
use std::process::ExitCode;
#[cfg(not(any(windows, target_os = "macos")))]
use std::process::{Output, Stdio};
use std::sync::Once;
#[cfg(not(any(windows, target_os = "macos")))]
use std::time::{Duration, Instant};

/// The exit code of a Rust program that panicked. We catch the panic, but scripts and the
/// packaging tests should still see it (ADR-0075).
const PANIC_EXIT_CODE: u8 = 101;

/// How each line starts that the app itself writes to stderr. The package tests look for it.
pub const PREFIX: &str = "notepad-extra: ";

thread_local! {
    /// Where the last panic on this thread happened. Only a panic hook learns that.
    static PANICKED_AT: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Run the app and pass the reason to `report` if it ends in an error or a panic.
///
/// Two kinds of panic do not get here. One on another thread ends only that thread, and
/// is written to stderr. One on macOS while the system asks the window to redraw itself
/// aborts the process, and macOS shows its own "quit unexpectedly" dialog. Other panics
/// inside callbacks of Windows and macOS do get here, because winit passes them on.
pub fn run<E: Error>(app: impl FnOnce() -> Result<(), E>, report: impl FnOnce(&str)) -> ExitCode {
    // Only once, because the tests call this at the same time. A panic in one of them
    // between `take_hook` and `set_hook` in another would lose its place.
    static HOOK: Once = Once::new();
    HOOK.call_once(|| {
        let write_to_stderr = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            write_to_stderr(info);
            let place = info.location().map(ToString::to_string);
            PANICKED_AT.set(place.unwrap_or_default());
        }));
    });
    // `AssertUnwindSafe` is right, because after a panic only its message is used.
    match catch_unwind(AssertUnwindSafe(app)) {
        Ok(Ok(())) => ExitCode::SUCCESS,
        Ok(Err(error)) => {
            // The text of an `iced::Error` is always the same sentence. The cause is
            // only in the debug form.
            let reason = format!("{error} ({error:?})");
            // Not `eprintln!`, which panics when nobody reads stderr any more, and
            // would do so before the dialog.
            let _ = writeln!(std::io::stderr(), "{PREFIX}{reason}");
            report(&excerpt(&reason));
            ExitCode::FAILURE
        }
        // The hook has already written this to stderr, which a Windows release lacks.
        Err(payload) => {
            let message = excerpt(panic_message(payload.as_ref()));
            report(&format!("{message} ({})", PANICKED_AT.take()));
            ExitCode::from(PANIC_EXIT_CODE)
        }
    }
}

/// The message of a panic. It is a `&str` or, if it was formatted, a `String`. Anything
/// else has no text to show.
fn panic_message(payload: &(dyn Any + Send)) -> &str {
    payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("unknown error")
}

/// As much of `text` as a dialog can show. A panic can quote anything, even a whole
/// document. But Linux starts no program with a NUL or more than 128 KiB in one
/// argument, Windows cuts a text at a NUL, and a dialog larger than the screen hides its
/// button.
fn excerpt(text: &str) -> String {
    let lines: Vec<&str> = text.lines().take(10).collect();
    let text = lines.join("\n").replace('\0', " ");
    text.chars().take(1000).collect()
}

/// The body of the error dialog: what happened, why, and where to report it. The
/// address is only text (ADR-0001).
fn dialog_text(reason: &str) -> String {
    format!(
        "Notepad Extra has to close because of an error:\n\n{reason}\n\n\
         Please report it at {}/issues",
        env!("CARGO_PKG_REPOSITORY")
    )
}

/// What `Copy` puts on the clipboard: what a report needs (ADR-0356).
fn report_text(reason: &str) -> String {
    format!(
        "Notepad Extra {}\n{} ({})\n\n{reason}",
        env!("NOTEPAD_EXTRA_VERSION"),
        system(),
        std::env::consts::ARCH
    )
}

/// The name and version of this system.
#[cfg(not(any(windows, target_os = "macos")))]
fn system() -> String {
    ["/etc/os-release", "/usr/lib/os-release"]
        .iter()
        .find_map(|file| pretty_name(&std::fs::read_to_string(file).ok()?))
        .unwrap_or_else(|| "Linux".to_owned())
}

/// The name that an `os-release` file gives its system.
#[cfg(not(any(windows, target_os = "macos")))]
fn pretty_name(os_release: &str) -> Option<String> {
    let value = os_release
        .lines()
        .find_map(|line| line.strip_prefix("PRETTY_NAME="))?;
    Some(value.trim_matches(['"', '\'']).to_owned())
}

#[cfg(windows)]
fn system() -> String {
    use std::os::windows::process::CommandExt as _;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let shell = std::env::var_os("ComSpec").unwrap_or_else(|| "cmd.exe".into());
    // `ver` says `Microsoft Windows [Version 10.0.26100.1]`. `/d` skips AutoRun.
    printed(
        Command::new(shell)
            .args(["/d", "/c", "ver"])
            .creation_flags(CREATE_NO_WINDOW),
    )
    .unwrap_or_else(|| "Windows".to_owned())
}

#[cfg(target_os = "macos")]
fn system() -> String {
    let version = printed(std::process::Command::new("/usr/bin/sw_vers").arg("-productVersion"));
    format!("macOS {}", version.unwrap_or_default())
        .trim_end()
        .to_owned()
}

/// What `command` prints, if it prints anything.
#[cfg(any(windows, target_os = "macos"))]
fn printed(command: &mut std::process::Command) -> Option<String> {
    let output = command.output().ok()?;
    let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    (!text.is_empty()).then_some(text)
}

/// Show the message about `reason` until it is closed. `show` returns whether the user
/// chose `Copy`, and `copy` whether the report is on the clipboard.
fn show_until_closed(
    reason: &str,
    mut show: impl FnMut(&str) -> bool,
    mut copy: impl FnMut(String) -> bool,
) {
    let message = dialog_text(reason);
    let mut text = message.clone();
    while show(&text) {
        let outcome = if copy(report_text(reason)) {
            "Copied. Paste it into your report before you close this message."
        } else {
            "Could not copy."
        };
        text = format!("{message}\n\n{outcome}");
    }
}

/// Show `reason` in a native error dialog and wait until it is dismissed.
pub fn show_dialog(reason: &str) {
    // `clipboard` lives until the message is closed: on Linux it hands out the text.
    show_until_closed(reason, show_message, clipboard());
}

#[cfg(windows)]
fn clipboard() -> impl FnMut(String) -> bool {
    |text| clipboard_win::set_clipboard_string(&text).is_ok()
}

#[cfg(target_os = "macos")]
fn clipboard() -> impl FnMut(String) -> bool {
    |text| clipboard_macos::Clipboard::new().is_ok_and(|mut board| board.write(text).is_ok())
}

/// The clipboard of X11. A Wayland program can copy only while a window of its own has
/// the focus, which the app no longer has. Through Xwayland, only some desktops pass the
/// text on, and the app cannot tell which, so there it does not copy (ADR-0356).
#[cfg(not(any(windows, target_os = "macos")))]
fn clipboard() -> impl FnMut(String) -> bool {
    let mut x11 = None;
    move |text| {
        if std::env::var_os("WAYLAND_DISPLAY").is_some_and(|name| !name.is_empty()) {
            return false;
        }
        if x11.is_none() {
            x11 = clipboard_x11::Clipboard::connect().ok();
        }
        x11.as_mut().is_some_and(|board| board.write(text).is_ok())
    }
}

/// Show `text` with the buttons `Copy` and `Close`, and return whether it was `Copy`.
/// Windows has these labels only with common controls 6, which the manifest of the exe
/// asks for (`windows_resource.rs`).
#[cfg(any(windows, target_os = "macos"))]
fn show_message(text: &str) -> bool {
    let answer = rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("Notepad Extra")
        .set_description(text)
        .set_buttons(rfd::MessageButtons::OkCancelCustom(
            "Copy".into(),
            "Close".into(),
        ))
        .show();
    answer == rfd::MessageDialogResult::Custom("Copy".into())
}

/// Show `text` with the first dialog program that works on this desktop, wait until it
/// is dismissed, and return whether the user chose `Copy`. On X11 the editor's window
/// stays on the screen until then, but frozen.
///
/// If none of them works, the message is only on stderr. Why not `rfd`: ADR-0172.
#[cfg(not(any(windows, target_os = "macos")))]
fn show_message(text: &str) -> bool {
    run_first_working(dialog_commands(text), Duration::from_secs(1)) == Some(true)
}

/// A dialog program, and how to tell from its end that the user chose `Copy`.
#[cfg(not(any(windows, target_os = "macos")))]
type Dialog = (Command, fn(&Output) -> bool);

/// The programs that can show `text`, best first (ADR-0172): the dialogs of the GTK
/// desktops (GNOME, Cinnamon, Xfce, MATE) and of KDE, then a notification, which has no
/// button.
#[cfg(not(any(windows, target_os = "macos")))]
fn dialog_commands(text: &str) -> [Dialog; 3] {
    let command = |program: &str, args: &[&str]| {
        let mut command = Command::new(program);
        command.args(args);
        command
    };
    const TITLE: &str = "Notepad Extra";
    [
        // --no-markup, because zenity would otherwise take a `<` in a path for markup.
        // It prints the label of the extra button.
        (
            command(
                "zenity",
                &[
                    "--error",
                    "--no-markup",
                    "--title",
                    TITLE,
                    "--text",
                    text,
                    "--ok-label",
                    "Close",
                    "--extra-button",
                    "Copy",
                ],
            ),
            |output| output.stdout.starts_with(b"Copy"),
        ),
        // `Copy` is the yes: a kdialog that fails ends like a no, which copies nothing.
        (
            command(
                "kdialog",
                &[
                    "--title",
                    TITLE,
                    "--warningyesno",
                    text,
                    "--yes-label",
                    "Copy",
                    "--no-label",
                    "Close",
                ],
            ),
            |output| output.status.success(),
        ),
        (
            command("notify-send", &["--urgency=critical", "--", TITLE, text]),
            |_| false,
        ),
    ]
}

/// Run `dialogs` one after the other until one has shown its message. Returns whether
/// the user chose `Copy` in it, or `None` if none has.
///
/// A program that cannot open its window ends in an error, and then the next one gets
/// its turn. But a dialog that the user closes without its button ends in an error as
/// well, and must not be followed by another. The time tells them apart: failing to open
/// takes less than `at_once`, and reading and closing a dialog takes longer.
#[cfg(not(any(windows, target_os = "macos")))]
fn run_first_working(dialogs: impl IntoIterator<Item = Dialog>, at_once: Duration) -> Option<bool> {
    dialogs.into_iter().find_map(|(mut command, copy_chosen)| {
        let started = Instant::now();
        let output = command.stderr(Stdio::inherit()).output().ok()?;
        let copy = copy_chosen(&output);
        (copy || output.status.success() || started.elapsed() >= at_once).then_some(copy)
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::process::{Child, Command, Output, Stdio};

    /// Run `app` and return its exit code and everything it reported. An `ExitCode`
    /// cannot be compared, so this is its `Debug` form.
    fn outcome(app: impl FnOnce() -> iced::Result) -> (String, Vec<String>) {
        let mut reports = Vec::new();
        let code = run(app, |reason| reports.push(reason.to_owned()));
        (format!("{code:?}"), reports)
    }

    fn code(code: ExitCode) -> String {
        format!("{code:?}")
    }

    /// The only kind of error that iced returns. When it cannot create a window, it
    /// panics.
    fn no_threads() -> iced::Result {
        let cause = std::io::Error::other("no more threads");
        Err(iced::Error::ExecutorCreationFailed(cause))
    }

    #[test]
    fn a_normal_exit_reports_nothing() {
        assert_eq!(outcome(|| Ok(())), (code(ExitCode::SUCCESS), vec![]));
    }

    #[test]
    fn an_error_return_is_reported_with_its_cause_and_fails() {
        let (exit_code, reports) = outcome(no_threads);
        assert_eq!(exit_code, code(ExitCode::FAILURE));
        let [reason] = reports.as_slice() else {
            panic!("not one report: {reports:?}");
        };
        assert!(reason.contains("executor could not be created"), "{reason}");
        assert!(reason.contains("no more threads"), "{reason}");
    }

    #[test]
    fn a_panic_is_reported_with_its_message_and_place_and_keeps_rusts_exit_code() {
        fn check(app: impl FnOnce() -> iced::Result, message: &str) {
            let (exit_code, reports) = outcome(app);
            assert_eq!(exit_code, code(ExitCode::from(101)));
            let [reason] = reports.as_slice() else {
                panic!("not one report: {reports:?}");
            };
            // Without the place in the code, nobody could find the cause of a crash.
            let expected = format!("{message} ({}:", file!());
            assert!(reason.starts_with(&expected), "{reason}");
        }

        // A formatted message. This is what a missing library leads to (#186).
        let library = "libX11-xcb.so.1";
        check(
            || panic!("Create event loop: {library} is missing"),
            "Create event loop: libX11-xcb.so.1 is missing",
        );
        // A fixed message.
        check(|| panic!("plain"), "plain");
        // Something that is not a text.
        check(|| panic::panic_any(7_u8), "unknown error");
    }

    /// Run the test `name`, given with its modules, again in a separate process and return
    /// what it wrote. This is for tests that need their own stderr or environment.
    /// `configure` sets those up. The test can tell by `IN_CHILD` that it is in the new
    /// process.
    pub(crate) fn run_in_child(name: &str, configure: impl FnOnce(&mut Command)) -> Output {
        let mut child = Command::new(std::env::current_exe().unwrap());
        child
            .args([name, "--exact", "--nocapture"])
            .env(IN_CHILD, "1")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        configure(&mut child);
        let output = child.spawn().and_then(Child::wait_with_output).unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        // With `--nocapture`, a test that fails says why on stderr.
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{stdout}{stderr}");
        assert!(stdout.contains("1 passed"), "it ran no test: {stdout}");
        output
    }

    pub(crate) const IN_CHILD: &str = "NOTEPAD_EXTRA_TEST_IN_CHILD";

    /// The reason goes to stderr too, where a terminal, the journal and the packaging
    /// tests find it. `eprintln!` would panic if nobody reads stderr any more, and the
    /// app would end without its dialog. Rust's own line for a panic has to be there as well.
    #[test]
    fn an_error_return_is_written_to_stderr_and_reported_even_if_that_is_closed() {
        const NAME: &str = "failure::tests::an_error_return_is_written_to_stderr_and_reported_even_if_that_is_closed";
        if std::env::var_os(IN_CHILD).is_some() {
            assert_eq!(outcome(no_threads).1.len(), 1);
            outcome(|| panic!("a panic"));
            return;
        }
        let stderr = run_in_child(NAME, |_| ()).stderr;
        let stderr = String::from_utf8_lossy(&stderr);
        assert!(
            stderr
                .lines()
                .any(|line| line.starts_with(PREFIX) && line.contains("no more threads")),
            "{stderr}"
        );
        // Rust words this one, and the panic hook has to leave it in place.
        assert!(stderr.contains("panicked at"), "{stderr}");

        let (reader, writer) = std::io::pipe().unwrap();
        drop(reader);
        run_in_child(NAME, |child| {
            child.stderr(writer);
        });
    }

    #[test]
    fn the_dialog_names_the_reason_and_where_to_report_it() {
        let text = dialog_text("no display");
        assert!(text.contains("\n\nno display\n\n"), "{text}");
        assert!(
            text.ends_with("https://github.com/PierreFouquet/notepad-extra/issues"),
            "{text}"
        );
    }

    #[test]
    fn the_message_shows_again_after_copy_until_it_is_closed() {
        let mut answers = [true, true, false].into_iter();
        let mut copies = [true, false].into_iter();
        let (mut shown, mut copied) = (Vec::new(), Vec::new());
        show_until_closed(
            "no display",
            |text| {
                shown.push(text.to_owned());
                answers.next().unwrap()
            },
            |report| {
                copied.push(report);
                copies.next().unwrap()
            },
        );
        let message = dialog_text("no display");
        let with = |outcome: &str| format!("{message}\n\n{outcome}");
        assert_eq!(
            shown,
            [
                message.clone(),
                with("Copied. Paste it into your report before you close this message."),
                with("Could not copy."),
            ]
        );
        assert_eq!(
            copied,
            [report_text("no display"), report_text("no display")]
        );
    }

    #[test]
    fn the_report_names_the_app_the_system_and_the_reason() {
        let report = report_text("no display");
        let lines: Vec<_> = report.lines().collect();
        let [app, system, "", "no display"] = lines[..] else {
            panic!("{report}");
        };
        assert_eq!(
            app,
            concat!("Notepad Extra ", env!("NOTEPAD_EXTRA_VERSION"))
        );
        let processor = format!(" ({})", std::env::consts::ARCH);
        let system = system.strip_suffix(&processor).expect(system);
        // A rolling Linux has no version to name.
        if cfg!(windows) {
            assert!(system.starts_with("Microsoft Windows"), "{system}");
        } else if cfg!(target_os = "macos") {
            assert!(
                system.starts_with("macOS 1") || system.starts_with("macOS 2"),
                "{system}"
            );
        } else {
            assert!(!system.is_empty());
        }
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    #[test]
    fn an_os_release_file_names_its_system() {
        let file = "NAME=\"LMDE\"\nPRETTY_NAME=\"LMDE 7 (gigi)\"\nVERSION_ID=7\n";
        assert_eq!(pretty_name(file).as_deref(), Some("LMDE 7 (gigi)"));
        assert_eq!(pretty_name("PRETTY_NAME=Void").as_deref(), Some("Void"));
        assert_eq!(pretty_name("NAME=x"), None);
    }

    #[test]
    fn a_reason_too_long_for_a_dialog_is_cut_but_keeps_the_place() {
        // A NUL, and far too much text.
        let long = format!("a\0b{}", "é".repeat(200_000));
        let reason = &outcome(|| panic!("{long}")).1[0];
        let (message, place) = reason.split_once(" (").expect("no place");
        assert_eq!(message, format!("a b{}", "é".repeat(997)));
        assert!(place.starts_with(file!()), "{place}");

        let lines = "line\n".repeat(500);
        let reason = &outcome(|| panic!("{lines}")).1[0];
        assert_eq!(reason.lines().count(), 10, "{reason}");

        // An error that is returned is cut as well. It is shorter than `long`, because
        // `run` writes it to stderr and the tests would show all of it.
        let reason = &outcome(|| {
            let cause = std::io::Error::other("é".repeat(1000));
            Err(iced::Error::ExecutorCreationFailed(cause))
        })
        .1[0];
        assert_eq!(reason.chars().count(), 1000);
    }

    /// Each program gets the whole text as one argument. Otherwise a reason with spaces
    /// or a `-` at the start could be taken for options.
    #[cfg(not(any(windows, target_os = "macos")))]
    #[test]
    fn linux_asks_zenity_then_kdialog_then_a_notification() {
        let text = dialog_text("--help <b>");
        let commands = dialog_commands(&text);
        let commands = commands.map(|(command, _)| {
            let words = std::iter::once(command.get_program()).chain(command.get_args());
            let words: Vec<_> = words.map(|word| word.to_str().unwrap()).collect();
            words.join("|")
        });
        assert_eq!(
            commands,
            [
                // Without --no-markup, zenity reads the text as markup. If that fails, it
                // shows a general message instead of the reason.
                format!(
                    "zenity|--error|--no-markup|--title|Notepad Extra|--text|{text}|\
                     --ok-label|Close|--extra-button|Copy"
                ),
                format!(
                    "kdialog|--title|Notepad Extra|--warningyesno|{text}|\
                     --yes-label|Copy|--no-label|Close"
                ),
                format!("notify-send|--urgency=critical|--|Notepad Extra|{text}"),
            ]
        );
    }

    /// `show_dialog` itself, with scripts in place of the real programs: a zenity that
    /// cannot open its window, and a kdialog that can.
    #[cfg(not(any(windows, target_os = "macos")))]
    #[test]
    fn a_failing_zenity_is_followed_by_kdialog() {
        const NAME: &str = "failure::tests::a_failing_zenity_is_followed_by_kdialog";
        if std::env::var_os(IN_CHILD).is_some() {
            show_dialog("no display");
            return;
        }
        // The kdialog is closed with `Close`, after long enough for a dialog that was read.
        let kdialog = r#"#!/bin/sh
            printf '%s' "$*" >log
            /bin/sleep 1.1
            exit 1
            "#;
        let dir = stand_ins(&[("zenity", "#!/bin/sh\nexit 1\n"), ("kdialog", kdialog)]);
        run_in_child(NAME, |child| {
            child.current_dir(dir.path()).env("PATH", dir.path());
        });
        let log = std::fs::read_to_string(dir.path().join("log")).unwrap();
        let shown = "--title Notepad Extra --warningyesno Notepad Extra has to close";
        assert!(log.contains(shown), "{log}");
    }

    /// zenity ends in an error with its extra button, and prints its label. That is no
    /// failure to open, however quickly it comes.
    #[cfg(not(any(windows, target_os = "macos")))]
    #[test]
    fn each_dialog_program_says_in_its_own_way_that_copy_was_chosen() {
        let [zenity, kdialog, notification] = dialog_commands("x").map(|(_, chosen)| chosen);
        let output = |script: &str| {
            let mut shell = Command::new("sh");
            shell.args(["-c", script]).output().unwrap()
        };
        let [copy, ok, close] = ["echo Copy; exit 1", "exit 0", "exit 1"].map(output);
        assert!(zenity(&copy) && !zenity(&ok) && !zenity(&close));
        assert!(kdialog(&ok) && !kdialog(&close));
        assert!(!notification(&ok));

        let mut pressed = (Command::new("sh"), zenity);
        pressed.0.args(["-c", "echo Copy; exit 1"]);
        assert_eq!(run_first_working([pressed], Duration::MAX), Some(true));
    }

    /// The whole of `show_dialog` with `Copy`: a kdialog that answers `Copy` once and then
    /// `Close`, and no display for a clipboard (#711).
    #[cfg(not(any(windows, target_os = "macos")))]
    #[test]
    fn after_copy_the_message_shows_again_and_says_how_it_went() {
        const NAME: &str =
            "failure::tests::after_copy_the_message_shows_again_and_says_how_it_went";
        if std::env::var_os(IN_CHILD).is_some() {
            show_dialog("no display");
            return;
        }
        // The first answer is yes, which is `Copy`. The second takes long enough for a
        // dialog that was read and closed.
        let kdialog = r#"#!/bin/sh
            printf 'SHOWN %s\n' "$*" >>log
            [ -e again ] || { : >again; exit 0; }
            /bin/sleep 1.1
            exit 1
            "#;
        let dir = stand_ins(&[("kdialog", kdialog)]);
        run_in_child(NAME, |child| {
            child.current_dir(dir.path()).env("PATH", dir.path());
            child.env_remove("DISPLAY").env_remove("WAYLAND_DISPLAY");
        });
        let log = std::fs::read_to_string(dir.path().join("log")).unwrap();
        let shown: Vec<_> = log.split("SHOWN ").skip(1).collect();
        assert_eq!(shown.len(), 2, "{log}");
        assert!(!shown[0].contains("Could not copy."), "{log}");
        assert!(shown[1].contains("no display"), "{log}");
        assert!(shown[1].contains("Could not copy."), "{log}");
    }

    /// A folder of programs, each a shell script of the given name.
    #[cfg(not(any(windows, target_os = "macos")))]
    fn stand_ins(programs: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (name, script) in programs {
            // A shell writes them, not this process. If another test started a program at
            // the same moment, that program could hold the files open for writing, and the
            // system would then refuse to run them.
            let mut shell = Command::new("sh");
            shell.args(["-c", r#"printf '%s' "$2" >"$1" && chmod +x "$1""#, "sh"]);
            let written = shell.args([name, script]).current_dir(&dir).status();
            assert!(written.unwrap().success());
        }
        dir
    }

    /// If a program is missing or cannot open its window, the next one is tried. After
    /// one that has shown the message, no other is.
    #[cfg(not(any(windows, target_os = "macos")))]
    #[test]
    fn dialog_programs_are_tried_until_one_shows_the_message() {
        let dir = tempfile::tempdir().unwrap();
        let dialog = |command| -> Dialog { (command, |_| false) };
        let missing = || dialog(Command::new(dir.path().join("not-installed")));
        let fails = || {
            let mut command = Command::new("sh");
            command.args(["-c", "exit 1"]);
            dialog(command)
        };
        let touch = |name: &str| {
            let mut command = Command::new("touch");
            command.arg(dir.path().join(name));
            dialog(command)
        };
        let ran = |name: &str| dir.path().join(name).exists();

        // With this limit, every failure counts as a program that could not open.
        let always = Duration::MAX;
        let shown = run_first_working(
            [missing(), fails(), touch("third"), touch("fourth")],
            always,
        );
        assert_eq!(shown, Some(false));
        assert!(ran("third"));
        assert!(!ran("fourth"), "a second dialog opened");
        assert_eq!(run_first_working([missing(), fails()], always), None);

        // With this one, every failure counts as a dialog that the user has closed.
        let closed = run_first_working([fails(), touch("next")], Duration::ZERO);
        assert_eq!(closed, Some(false));
        assert!(!ran("next"), "a second dialog opened");
    }
}
