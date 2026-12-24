//! Start on X11 when the Wayland display the environment names is gone (#192).
//!
//! winit takes Wayland whenever `WAYLAND_DISPLAY` is set, and if no compositor
//! answers there it fails without trying X11. The variable can outlive its
//! compositor: a user's systemd and D-Bus sessions keep the environment of an
//! earlier login, and hand it to whatever they start. In an X11 desktop the app then
//! ended before it had a window, where GTK and Qt programs fall back to X11.

use std::ffi::OsString;
use std::io::Write as _;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;

/// Replace this process with a copy of itself that has no `WAYLAND_DISPLAY`, if the
/// variable names a display that is gone and X11 is there to use. Otherwise, and if
/// the replacement fails, return and let the start take its course.
///
/// Starting again is the way to drop the variable because changing the environment
/// of a running process is `unsafe`, and iced does not pass on winit's own setting to
/// choose X11. The copy cannot loop: it no longer has the variable.
///
/// A failed replacement leaves SIGPIPE with its default action, so a start that then
/// fails as well, with a stderr nobody reads any more, ends there without a dialog.
pub fn leave_a_dead_wayland_display() {
    if !names_a_dead_wayland_display(|name| std::env::var_os(name)) {
        return;
    }
    if let Ok(program) = std::env::current_exe() {
        // `exec` returns only when it failed.
        let error = without_wayland_display(program, std::env::args_os().skip(1)).exec();
        let _ = writeln!(
            std::io::stderr(),
            "notepad-extra: cannot start again without WAYLAND_DISPLAY: {error}"
        );
    }
}

/// The command that starts `program` with the same arguments, so with the same files to
/// open, but without `WAYLAND_DISPLAY`.
fn without_wayland_display(program: PathBuf, args: impl Iterator<Item = OsString>) -> Command {
    let mut command = Command::new(program);
    command.args(args).env_remove("WAYLAND_DISPLAY");
    command
}

/// Whether `var`, a reader of environment variables, describes a session whose
/// Wayland display does not answer although an X11 display is named as well.
fn names_a_dead_wayland_display(var: impl Fn(&str) -> Option<OsString>) -> bool {
    // An empty variable counts as unset, for winit too.
    let set = |name: &str| var(name).filter(|value| !value.is_empty());
    // With WAYLAND_SOCKET the compositor passes a connection that is already open.
    if set("DISPLAY").is_none() || set("WAYLAND_SOCKET").is_some() {
        return false;
    }
    let Some(display) = set("WAYLAND_DISPLAY") else {
        return false;
    };
    // A bare name is a socket in the runtime directory; `join` keeps an absolute path
    // as it is. A relative path that cannot be placed names no display at all.
    let socket = PathBuf::from(set("XDG_RUNTIME_DIR").unwrap_or_default()).join(display);
    !socket.is_absolute() || UnixStream::connect(socket).is_err()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::{UnixDatagram, UnixListener};

    /// The verdict for a session with exactly these variables.
    fn is_dead(vars: &[(&str, &str)]) -> bool {
        names_a_dead_wayland_display(|name| {
            vars.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value.into())
        })
    }

    #[test]
    fn a_wayland_display_nobody_answers_at_is_dead_only_next_to_x11() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = ("XDG_RUNTIME_DIR", dir.path().to_str().unwrap());
        let (x11, wayland) = (("DISPLAY", ":0"), ("WAYLAND_DISPLAY", "wayland-0"));

        // No such socket, as after a login whose compositor has cleaned up.
        assert!(is_dead(&[x11, wayland, runtime]));
        // A bare name without a runtime directory to look in.
        assert!(is_dead(&[x11, wayland]));
        // Nor does winit look for a relative path in the working directory, even if a
        // compositor would answer there.
        let live = dir.path().join("live");
        let _compositor = UnixListener::bind(&live).unwrap();
        let up = "../".repeat(std::env::current_dir().unwrap().components().count());
        let relative = format!("{up}{}", &live.to_str().unwrap()[1..]);
        assert!(UnixStream::connect(&relative).is_ok());
        assert!(is_dead(&[x11, ("WAYLAND_DISPLAY", &relative)]));

        // A socket file that a crashed compositor left behind refuses connections. A
        // `UnixListener` would do so only once every copy of it is closed, and a child
        // process that another test is starting holds one for a moment.
        let socket = dir.path().join("wayland-0");
        drop(UnixDatagram::bind(&socket).unwrap());
        assert!(socket.exists());
        assert!(is_dead(&[x11, wayland, runtime]));

        // Without X11 there is nothing to fall back to, and the start has to fail
        // with winit's own message.
        assert!(!is_dead(&[wayland, runtime]));
        assert!(!is_dead(&[("DISPLAY", ""), wayland, runtime]));
    }

    #[test]
    fn the_new_start_opens_the_same_files_without_the_variable() {
        let command = without_wayland_display(
            "/usr/bin/notepad-extra".into(),
            ["a b.txt", "--", "c.rs"].map(OsString::from).into_iter(),
        );
        assert_eq!(command.get_program(), "/usr/bin/notepad-extra");
        assert!(command.get_args().eq(["a b.txt", "--", "c.rs"]));
        // `None` stands for a variable that the child does not inherit.
        assert!(command.get_envs().eq([("WAYLAND_DISPLAY".as_ref(), None)]));
    }

    #[test]
    fn a_live_or_absent_wayland_display_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = ("XDG_RUNTIME_DIR", dir.path().to_str().unwrap());
        let socket = dir.path().join("wayland-7");
        let _compositor = UnixListener::bind(&socket).unwrap();
        let x11 = ("DISPLAY", ":0");

        assert!(!is_dead(&[x11, ("WAYLAND_DISPLAY", "wayland-7"), runtime]));
        // An absolute path needs no runtime directory.
        let absolute = ("WAYLAND_DISPLAY", socket.to_str().unwrap());
        assert!(!is_dead(&[x11, absolute]));

        // A plain X11 session, with the variable missing or empty.
        assert!(!is_dead(&[x11, runtime]));
        assert!(!is_dead(&[x11, ("WAYLAND_DISPLAY", ""), runtime]));
        // An inherited connection, whatever the name next to it says.
        let dead = ("WAYLAND_DISPLAY", "gone");
        assert!(!is_dead(&[x11, dead, ("WAYLAND_SOCKET", "5"), runtime]));
    }
}
