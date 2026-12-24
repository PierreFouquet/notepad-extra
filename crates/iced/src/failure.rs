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
use std::fmt::Display;
use std::io::Write as _;
use std::panic::{AssertUnwindSafe, catch_unwind};
#[cfg(not(any(windows, target_os = "macos")))]
use std::process::Command;
use std::process::ExitCode;

/// The exit code Rust itself gives a process whose main thread panicked. Kept, so
/// a script or a packaging smoke sees the same code as before the panic was caught.
const PANIC_EXIT_CODE: u8 = 101;

/// Run the app and pass the reason to `report` if it ends in an error or a panic.
///
/// Unwinding is safe to assert here: nothing of the app is used after a panic, only
/// the message it left. winit catches a panic inside its Windows callbacks, and inside
/// most of its macOS ones, and resumes it from the event loop, so those reach this
/// function too. A panic while AppKit itself asks for a redraw cannot cross AppKit's
/// frames and aborts the process; macOS then shows its own "quit unexpectedly" dialog.
pub fn run<E: Display>(app: impl FnOnce() -> Result<(), E>, report: impl FnOnce(&str)) -> ExitCode {
    match catch_unwind(AssertUnwindSafe(app)) {
        Ok(Ok(())) => ExitCode::SUCCESS,
        Ok(Err(error)) => {
            let reason = error.to_string();
            // Not `eprintln!`, which panics when nobody reads stderr any more, and
            // would do so before the dialog.
            let _ = writeln!(std::io::stderr(), "notepad-extra: {reason}");
            report(&reason);
            ExitCode::FAILURE
        }
        // The panic hook has already written the message and its location to stderr.
        Err(payload) => {
            report(panic_message(payload.as_ref()));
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

/// Show `reason` through the first dialog program this desktop has.
///
/// Linux has no error dialog of its own to call. `rfd` starts `zenity` and gives up
/// without it, but a KDE desktop has `kdialog` instead, so the programs are started
/// from here. With none of them installed the message stays on stderr, which
/// desktops started by systemd keep in the user's journal.
#[cfg(not(any(windows, target_os = "macos")))]
pub fn show_dialog(reason: &str) {
    run_first_installed(dialog_commands(&dialog_text(reason)));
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

/// Run the first of `commands` whose program exists and wait for it to end. Returns
/// whether there was one.
#[cfg(not(any(windows, target_os = "macos")))]
fn run_first_installed(commands: impl IntoIterator<Item = Command>) -> bool {
    commands
        .into_iter()
        .any(|mut command| command.status().is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Run `app` and return its exit code with everything it reported. `ExitCode`
    /// has no `PartialEq`, so codes are compared by their `Debug` form.
    fn outcome(app: impl FnOnce() -> Result<(), String>) -> (String, Vec<String>) {
        let mut reports = Vec::new();
        let code = run(app, |reason| reports.push(reason.to_owned()));
        (format!("{code:?}"), reports)
    }

    fn code(code: ExitCode) -> String {
        format!("{code:?}")
    }

    #[test]
    fn a_normal_exit_reports_nothing() {
        assert_eq!(outcome(|| Ok(())), (code(ExitCode::SUCCESS), vec![]));
    }

    #[test]
    fn an_error_return_is_reported_and_fails() {
        assert_eq!(
            outcome(|| Err("no graphics adapter".to_owned())),
            (
                code(ExitCode::FAILURE),
                vec!["no graphics adapter".to_owned()]
            )
        );
    }

    #[test]
    fn a_panic_is_reported_with_its_message_and_keeps_rusts_exit_code() {
        // A formatted message is a `String` payload, the form `expect` produces for
        // the "Create event loop: …" panic a missing library ends in (#186).
        let library = "libX11-xcb.so.1";
        assert_eq!(
            outcome(|| panic!("Create event loop: {library} is missing")),
            (
                code(ExitCode::from(101)),
                vec!["Create event loop: libX11-xcb.so.1 is missing".to_owned()]
            )
        );
        // A literal message is a `&'static str` payload.
        assert_eq!(outcome(|| panic!("plain")).1, ["plain"]);
        // A payload without text still ends in a report, not in silence.
        assert_eq!(outcome(|| std::panic::panic_any(7_u8)).1, ["unknown error"]);
    }

    /// `eprintln!` panics once nobody reads stderr any more, which would end the app
    /// before its dialog. stderr belongs to the whole process, so the test runs itself
    /// again in one that has a closed pipe there.
    #[test]
    fn a_closed_stderr_does_not_keep_the_reason_from_being_reported() {
        const IN_CHILD: &str = "NOTEPAD_EXTRA_TEST_CLOSED_STDERR";
        if std::env::var_os(IN_CHILD).is_some() {
            assert_eq!(outcome(|| Err("no display".to_owned())).1, ["no display"]);
            return;
        }
        let (reader, writer) = std::io::pipe().unwrap();
        drop(reader);
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "failure::tests::a_closed_stderr_does_not_keep_the_reason_from_being_reported",
                "--exact",
                "--nocapture",
            ])
            .env(IN_CHILD, "1")
            .stderr(writer)
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&child.stdout);
        assert!(child.status.success(), "{stdout}");
        assert!(
            stdout.contains("1 passed"),
            "the child ran no test: {stdout}"
        );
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

    /// Every Linux dialog program gets the whole text as one argument, so a reason
    /// with spaces or a leading `-` cannot turn into options.
    #[cfg(not(any(windows, target_os = "macos")))]
    #[test]
    fn linux_asks_zenity_then_kdialog_then_a_notification() {
        let text = dialog_text("--help <b>");
        let commands = dialog_commands(&text);
        let programs: Vec<_> = commands.iter().map(Command::get_program).collect();
        assert_eq!(programs, ["zenity", "kdialog", "notify-send"]);
        for command in &commands {
            assert_eq!(
                command.get_args().last().and_then(|arg| arg.to_str()),
                Some(text.as_str()),
                "{command:?}"
            );
        }
        // zenity reads its text as markup unless told not to, and shows nothing at all
        // when that fails to parse.
        assert!(commands[0].get_args().any(|arg| arg == "--no-markup"));
    }

    /// A desktop without the first program gets the next one, and only one of them.
    #[cfg(not(any(windows, target_os = "macos")))]
    #[test]
    fn a_missing_dialog_program_falls_through_to_the_next_installed_one() {
        let dir = tempfile::tempdir().unwrap();
        let touch = |name: &str| {
            let mut command = Command::new("touch");
            command.arg(dir.path().join(name));
            command
        };
        let missing = || Command::new(dir.path().join("not-installed"));

        assert!(run_first_installed([
            missing(),
            touch("second"),
            touch("third")
        ]));
        assert!(dir.path().join("second").exists());
        assert!(!dir.path().join("third").exists(), "a second dialog opened");

        assert!(!run_first_installed([missing()]));
    }
}
