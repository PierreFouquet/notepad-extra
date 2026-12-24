//! Make a failed start, or a crash, visible (#187).
//!
//! iced and winit panic when the app cannot open a display, load a system library
//! or create its window, and a panic message goes to stderr. An app started from a
//! menu, an icon or an installer has no terminal, and a Windows release has no
//! console at all (#185), so the user would only see that nothing happens.
//!
//! [`run`] is the one place that catches such an end: `main` hands it the whole
//! app, and it turns an error return or a panic into a native error dialog plus a
//! failing exit code. The dialog is a parameter, so the tests need no window.

use std::any::Any;
use std::cell::RefCell;
use std::error::Error;
use std::io::Write as _;
use std::panic::{self, AssertUnwindSafe, catch_unwind};
#[cfg(not(any(windows, target_os = "macos")))]
use std::process::Command;
use std::process::ExitCode;
use std::sync::Once;
#[cfg(not(any(windows, target_os = "macos")))]
use std::time::{Duration, Instant};

/// The exit code Rust itself gives a process whose main thread panicked. Kept, so
/// a script or a packaging smoke sees the same code as before the panic was caught.
const PANIC_EXIT_CODE: u8 = 101;

thread_local! {
    /// Where the last panic on this thread happened. Only a panic hook learns that.
    static PANICKED_AT: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Run the app and pass the reason to `report` if it ends in an error or a panic.
///
/// Unwinding is safe to assert here: nothing of the app is used after a panic, only
/// the message it left. winit catches a panic inside its Windows callbacks, and on
/// macOS inside its run-loop callbacks, where iced creates the window and handles
/// events, and resumes it from the event loop, so those reach this function too. A
/// panic while AppKit itself asks for a redraw cannot cross AppKit's frames and aborts
/// the process; macOS then shows its own "quit unexpectedly" dialog. A panic on another
/// thread ends that thread and not the app, and is only written to stderr.
pub fn run<E: Error>(app: impl FnOnce() -> Result<(), E>, report: impl FnOnce(&str)) -> ExitCode {
    // Once, for the tests: they call this side by side, and between the two steps a panic
    // in another one would lose its place.
    static HOOK: Once = Once::new();
    HOOK.call_once(|| {
        let write_to_stderr = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            write_to_stderr(info);
            let place = info.location().map(ToString::to_string);
            PANICKED_AT.set(place.unwrap_or_default());
        }));
    });
    match catch_unwind(AssertUnwindSafe(app)) {
        Ok(Ok(())) => ExitCode::SUCCESS,
        Ok(Err(error)) => {
            // The text of an `iced::Error` is a fixed sentence, and what caused it is
            // only in the debug form.
            let reason = format!("{error} ({error:?})");
            // Not `eprintln!`, which panics when nobody reads stderr any more, and
            // would do so before the dialog.
            let _ = writeln!(std::io::stderr(), "notepad-extra: {reason}");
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

/// The text of a panic. `panic!` carries a `&str` when its message is a literal and
/// a `String` when it is formatted; anything else has no text to show.
fn panic_message(payload: &(dyn Any + Send)) -> &str {
    payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("unknown error")
}

/// As much of `text` as a dialog can show, since a panic can quote anything, such as a
/// whole document. Linux starts no program with a NUL or more than 128 KiB in one
/// argument, Windows ends its text at a NUL, and a dialog larger than the screen hides
/// its button.
fn excerpt(text: &str) -> String {
    let lines: Vec<&str> = text.lines().take(10).collect();
    let text = lines.join("\n").replace('\0', " ");
    text.chars().take(1000).collect()
}

/// The body of the error dialog: what happened, why, and where to report it. The
/// address is only text, since the app itself never uses the network.
fn dialog_text(reason: &str) -> String {
    format!(
        "Notepad Extra has to close because of an error:\n\n{reason}\n\n\
         Please report it at {}/issues",
        env!("CARGO_PKG_REPOSITORY")
    )
}

/// Show `reason` in a native error dialog and wait until it is dismissed.
#[cfg(any(windows, target_os = "macos"))]
pub fn show_dialog(reason: &str) {
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("Notepad Extra")
        .set_description(dialog_text(reason))
        .show();
}

/// Show `reason` through the first dialog program that works on this desktop, and wait
/// until it is dismissed. On X11 the editor's window stays on the screen, frozen, for as
/// long as that.
///
/// Linux has no error dialog of its own to call. `rfd` starts `zenity` and gives up
/// without it, but a KDE desktop has `kdialog` instead, so the programs are started
/// from here. With none of them the message stays on stderr, which desktops started
/// by systemd keep in the user's journal.
#[cfg(not(any(windows, target_os = "macos")))]
pub fn show_dialog(reason: &str) {
    run_first_working(
        dialog_commands(&dialog_text(reason)),
        Duration::from_secs(1),
    );
}

/// The programs that can show `text`, best first: the dialogs of the GTK desktops
/// (GNOME, Cinnamon, Xfce, MATE) and of KDE, then a notification, which nearly every
/// desktop can show but which holds less text and is easier to miss.
#[cfg(not(any(windows, target_os = "macos")))]
fn dialog_commands(text: &str) -> [Command; 3] {
    let command = |program: &str, args: &[&str]| {
        let mut command = Command::new(program);
        command.args(args);
        command
    };
    const TITLE: &str = "Notepad Extra";
    [
        // --no-markup: the text is not Pango markup, and a path may hold a `<`.
        command(
            "zenity",
            &["--error", "--no-markup", "--title", TITLE, "--text", text],
        ),
        command("kdialog", &["--title", TITLE, "--error", text]),
        command("notify-send", &["--urgency=critical", "--", TITLE, text]),
    ]
}

/// Run `commands` one after the other until one has shown its message. Returns whether
/// one did.
///
/// A dialog that cannot open a display ends in an error, while a notification may still
/// reach the user. One that is closed without its button ends in an error as well, and
/// must not be followed by another. The time tells them apart: a failure to start takes
/// less than `at_once`, reading and closing a dialog takes more.
#[cfg(not(any(windows, target_os = "macos")))]
fn run_first_working(commands: impl IntoIterator<Item = Command>, at_once: Duration) -> bool {
    commands.into_iter().any(|mut command| {
        let started = Instant::now();
        command
            .status()
            .is_ok_and(|status| status.success() || started.elapsed() >= at_once)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Child, Command, Output, Stdio};

    /// Run `app` and return its exit code with everything it reported. `ExitCode`
    /// has no `PartialEq`, so codes are compared by their `Debug` form.
    fn outcome(app: impl FnOnce() -> iced::Result) -> (String, Vec<String>) {
        let mut reports = Vec::new();
        let code = run(app, |reason| reports.push(reason.to_owned()));
        (format!("{code:?}"), reports)
    }

    fn code(code: ExitCode) -> String {
        format!("{code:?}")
    }

    /// An error of the one kind that reaches `main` as a return: iced panics when it
    /// cannot create a window.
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
            // With its place, without which nobody could find the cause of a crash.
            let expected = format!("{message} ({}:", file!());
            assert!(reason.starts_with(&expected), "{reason}");
        }

        // A formatted message is a `String` payload, the form `expect` produces for
        // the "Create event loop: …" panic a missing library ends in (#186).
        let library = "libX11-xcb.so.1";
        check(
            || panic!("Create event loop: {library} is missing"),
            "Create event loop: libX11-xcb.so.1 is missing",
        );
        // A literal message is a `&'static str` payload.
        check(|| panic!("plain"), "plain");
        // A payload without text still ends in a report, not in silence.
        check(|| panic::panic_any(7_u8), "unknown error");
    }

    /// Run the test `name` of this module again, in a process of its own that `IN_CHILD`
    /// marks and `configure` prepares, and return what it wrote. For what belongs to a
    /// whole process, such as its stderr and its environment.
    fn run_in_child(name: &str, configure: impl FnOnce(&mut Command)) -> Output {
        let mut child = Command::new(std::env::current_exe().unwrap());
        child
            .args([&format!("failure::tests::{name}"), "--exact", "--nocapture"])
            .env(IN_CHILD, "1")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        configure(&mut child);
        let output = child.spawn().and_then(Child::wait_with_output).unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "{stdout}");
        assert!(stdout.contains("1 passed"), "it ran no test: {stdout}");
        output
    }

    const IN_CHILD: &str = "NOTEPAD_EXTRA_TEST_IN_CHILD";

    /// The reason goes to stderr, where a terminal, the journal and the packaging
    /// smokes find it. `eprintln!` would panic once nobody reads stderr any more, and
    /// end the app before its dialog.
    #[test]
    fn an_error_return_is_written_to_stderr_and_reported_even_if_that_is_closed() {
        const NAME: &str =
            "an_error_return_is_written_to_stderr_and_reported_even_if_that_is_closed";
        if std::env::var_os(IN_CHILD).is_some() {
            assert_eq!(outcome(no_threads).1.len(), 1);
            return;
        }
        let stderr = run_in_child(NAME, |_| ()).stderr;
        let stderr = String::from_utf8_lossy(&stderr);
        assert!(
            stderr.lines().any(|line| line.starts_with("notepad-extra: ")
                && line.contains("no more threads")),
            "{stderr}"
        );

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
    fn a_reason_too_long_for_a_dialog_is_cut_but_keeps_the_place() {
        // No dialog program starts with this, and no screen has room for it.
        let long = format!("a\0b{}", "é".repeat(200_000));
        let reason = &outcome(|| panic!("{long}")).1[0];
        let (message, place) = reason.split_once(" (").expect("no place");
        assert_eq!(message, format!("a b{}", "é".repeat(997)));
        assert!(place.starts_with(file!()), "{place}");

        let lines = "line\n".repeat(500);
        let reason = &outcome(|| panic!("{lines}")).1[0];
        assert_eq!(reason.lines().count(), 10, "{reason}");

        // An error return goes the same way. It is short of `long` because the test harness
        // does not hold back what `run` writes to stderr.
        let reason = &outcome(|| {
            let cause = std::io::Error::other("é".repeat(1000));
            Err(iced::Error::ExecutorCreationFailed(cause))
        })
        .1[0];
        assert_eq!(reason.chars().count(), 1000);
    }

    /// Every Linux dialog program gets the whole text as one argument, so a reason
    /// with spaces or a leading `-` cannot turn into options.
    #[cfg(not(any(windows, target_os = "macos")))]
    #[test]
    fn linux_asks_zenity_then_kdialog_then_a_notification() {
        let text = dialog_text("--help <b>");
        let commands = dialog_commands(&text);
        let commands = commands.map(|command| {
            let words = std::iter::once(command.get_program()).chain(command.get_args());
            let words: Vec<_> = words.map(|word| word.to_str().unwrap()).collect();
            words.join("|")
        });
        assert_eq!(
            commands,
            [
                // zenity reads its text as markup unless told not to, and shows a general
                // message instead of the reason when that fails to parse.
                format!("zenity|--error|--no-markup|--title|Notepad Extra|--text|{text}"),
                format!("kdialog|--title|Notepad Extra|--error|{text}"),
                format!("notify-send|--urgency=critical|--|Notepad Extra|{text}"),
            ]
        );
    }

    /// The whole way, with programs that stand in for the real ones: a zenity that cannot
    /// open its window, and a kdialog that can.
    #[cfg(not(any(windows, target_os = "macos")))]
    #[test]
    fn a_failing_zenity_is_followed_by_kdialog() {
        if std::env::var_os(IN_CHILD).is_some() {
            show_dialog("no display");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        // Written by a shell and not by this process, where another test that is starting a
        // program could hold them open for writing, and the system would not run them.
        let script = r##"printf '#!/bin/sh\nexit 1\n' >zenity
            printf '#!/bin/sh\necho "kdialog shows: $*"\n' >kdialog
            chmod +x zenity kdialog"##;
        let mut shell = Command::new("sh");
        let written = shell.args(["-c", script]).current_dir(&dir).status();
        assert!(written.unwrap().success());
        let output = run_in_child("a_failing_zenity_is_followed_by_kdialog", |child| {
            child.env("PATH", dir.path());
        });
        let stdout = String::from_utf8_lossy(&output.stdout);
        let shown = "kdialog shows: --title Notepad Extra --error Notepad Extra has to close";
        assert!(stdout.contains(shown), "{stdout}");
    }

    /// A dialog program that is missing or cannot open its window is followed by the
    /// next one, and one that has shown the message by none.
    #[cfg(not(any(windows, target_os = "macos")))]
    #[test]
    fn dialog_programs_are_tried_until_one_shows_the_message() {
        let dir = tempfile::tempdir().unwrap();
        let missing = || Command::new(dir.path().join("not-installed"));
        let fails = || {
            let mut command = Command::new("sh");
            command.args(["-c", "exit 1"]);
            command
        };
        let touch = |name: &str| {
            let mut command = Command::new("touch");
            command.arg(dir.path().join(name));
            command
        };
        let ran = |name: &str| dir.path().join(name).exists();

        // With this limit every failure counts as one to start.
        let always = Duration::MAX;
        assert!(run_first_working(
            [missing(), fails(), touch("third"), touch("fourth")],
            always
        ));
        assert!(ran("third"));
        assert!(!ran("fourth"), "a second dialog opened");
        assert!(!run_first_working([missing(), fails()], always));

        // With this one every failure comes from a dialog the user has closed.
        assert!(run_first_working([fails(), touch("next")], Duration::ZERO));
        assert!(!ran("next"), "a second dialog opened");
    }
}
