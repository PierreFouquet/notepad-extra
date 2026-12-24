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
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::process::ExitCode;

/// The exit code Rust itself gives a process whose main thread panicked. Kept, so
/// a script or a packaging smoke sees the same code as before the panic was caught.
const PANIC_EXIT_CODE: u8 = 101;

/// Run the app and pass the reason to `report` if it ends in an error or a panic.
///
/// Unwinding is safe to assert here: nothing of the app is used after a panic, only
/// the message it left. winit catches a panic inside its Windows and macOS callbacks
/// and resumes it from the event loop, so those reach this function too.
pub fn run<E: Display>(app: impl FnOnce() -> Result<(), E>, report: impl FnOnce(&str)) -> ExitCode {
    match catch_unwind(AssertUnwindSafe(app)) {
        Ok(Ok(())) => ExitCode::SUCCESS,
        Ok(Err(error)) => {
            let reason = error.to_string();
            eprintln!("notepad-extra: {reason}");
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
///
/// On Linux `rfd` starts `zenity` for this. Without it no dialog appears, and the
/// message on stderr, which desktops started by systemd keep in the user's journal,
/// is what remains.
pub fn show_dialog(reason: &str) {
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("Notepad Extra")
        .set_description(dialog_text(reason))
        .show();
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

    #[test]
    fn the_dialog_names_the_reason_and_where_to_report_it() {
        let text = dialog_text("no display");
        assert!(text.contains("\n\nno display\n\n"), "{text}");
        assert!(
            text.ends_with("https://github.com/PierreFouquet/notepad-extra/issues"),
            "{text}"
        );
    }
}
