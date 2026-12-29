//! The file of the settings (#38): where it is on each system, and that only one write of it
//! runs at a time (ADR-0052).

use crate::fonts;
use iced::Task;
use notepad_core as core;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// The file of the settings, as one run of the app uses it.
pub struct PrefsFile {
    /// `None` if the system names no folder for settings.
    path: Option<PathBuf>,
    /// Shared with the running write.
    writes: Arc<Mutex<Writes>>,
}

#[derive(Default)]
struct Writes {
    /// Whether a write runs.
    running: bool,
    /// The newest settings that no write has taken yet.
    waiting: Option<core::Preferences>,
}

impl Writes {
    /// Take what waits. With nothing left, no write runs any more. Both happen under one
    /// lock: a change that came in between would never be written.
    fn next(&mut self) -> Option<core::Preferences> {
        let next = self.waiting.take();
        self.running = next.is_some();
        next
    }
}

impl PrefsFile {
    /// The user's file: `notepad-extra/preferences.json` in the user's folder for settings,
    /// which is found through the environment (ADR-0169).
    pub fn of_user() -> Self {
        // A test must not reach the settings of the person who runs it.
        #[cfg(test)]
        if std::env::var_os(crate::failure::tests::IN_CHILD).is_none() {
            return Self::at(None);
        }
        Self::at(config_path())
    }

    /// The file at `path`. Without a path the app works, but the settings are not saved.
    pub fn at(path: Option<PathBuf>) -> Self {
        PrefsFile {
            path,
            writes: Default::default(),
        }
    }

    /// The saved settings, or the defaults on *any* failure: no folder for settings, no
    /// file, a file that cannot be read, or broken JSON. So bad settings can never keep
    /// the app from starting.
    pub fn load(&self) -> core::Preferences {
        let Some(Ok(text)) = self.path.as_deref().map(core::io::read_file) else {
            return core::Preferences::default();
        };
        // `from_json` deals with broken contents.
        let mut prefs = core::Preferences::from_json(&text);
        // Version 0.6.1 and older offered this font. In it no label can be read (#280).
        for font in [&mut prefs.editor_font, &mut prefs.ui_font] {
            if font == fonts::SYMBOL_FAMILY {
                *font = fonts::BUNDLED_FAMILY.to_string();
            }
        }
        prefs
    }

    /// Write `prefs` in the background, with a task that has to be run and gives nothing.
    /// Only one write runs at a time, and the newest settings are the ones written last
    /// (ADR-0052): while a write runs, the task is empty, and the running one goes on with
    /// them. Missing folders are made. A failure is not reported (ADR-0051). Without a
    /// path, nothing happens.
    pub fn save<T: Send + 'static>(&self, prefs: core::Preferences) -> Task<T> {
        let Some(path) = self.path.clone() else {
            return Task::none();
        };
        let mut writes = self.writes.lock().unwrap();
        writes.waiting = Some(prefs);
        if writes.running {
            return Task::none();
        }
        writes.running = true;
        let writes = Arc::clone(&self.writes);
        Task::future(async move {
            write_all(&writes, |prefs| {
                // A temporary file takes the place of the real one, so a crash cannot
                // leave half a file, which would reset all settings (ADR-0052).
                let _ = core::io::write_file_atomic(&path, &prefs.to_json());
            });
        })
        .discard()
    }
}

/// Hand `write` what waits, one after the other, until nothing waits. The lock is free
/// while `write` runs, because [`PrefsFile::save`] takes it on the thread that draws.
fn write_all(writes: &Mutex<Writes>, mut write: impl FnMut(core::Preferences)) {
    loop {
        // Not `while let`, which would keep the lock while `write` runs.
        let next = writes.lock().unwrap().next();
        let Some(prefs) = next else { return };
        write(prefs);
    }
}

/// Where the user's file is, or `None` if there is no folder for settings.
fn config_path() -> Option<PathBuf> {
    let mut dir = config_dir()?;
    dir.push("notepad-extra");
    dir.push("preferences.json");
    Some(dir)
}

/// The system's folder for the settings of the user.
///
/// * **Windows:** `%APPDATA%`.
/// * **macOS:** `$HOME/Library/Application Support`.
/// * **Linux and others:** `$XDG_CONFIG_HOME` if it is an absolute path, as the XDG
///   spec demands, else `$HOME/.config`.
#[cfg(target_os = "windows")]
fn config_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

#[cfg(target_os = "macos")]
fn config_dir() -> Option<PathBuf> {
    home_dir().map(|h| h.join("Library").join("Application Support"))
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn config_dir() -> Option<PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
        let path = PathBuf::from(xdg);
        // The XDG spec says a relative $XDG_CONFIG_HOME must be ignored.
        if path.is_absolute() {
            return Some(path);
        }
    }
    home_dir().map(|h| h.join(".config"))
}

/// The user's home folder from `$HOME`, or `None` if it is unset or empty. Windows does
/// not need this, because it has `%APPDATA%`.
#[cfg(not(target_os = "windows"))]
fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::finish;

    fn size(font_size: u16) -> core::Preferences {
        core::Preferences {
            font_size,
            ..Default::default()
        }
    }

    #[test]
    fn settings_changed_during_a_write_wait_for_it_and_the_newest_are_saved() {
        // While the settings are being written, more changes must not start more
        // writes, and the newest are the ones in the file afterwards (#96, ADR-0052).
        let dir = tempfile::tempdir().expect("tempdir");
        let file = PrefsFile::at(Some(dir.path().join("preferences.json")));

        let first = file.save::<()>(size(15));
        for font_size in [16, 18] {
            let write = file.save::<()>(size(font_size));
            assert_eq!(write.units(), 0, "a second write at the same time");
        }
        assert!(finish(first).is_empty());
        assert_eq!(file.load(), size(18), "not the newest settings");

        // Nothing runs any more, so the next change is written again.
        finish(file.save::<()>(size(20)));
        assert_eq!(file.load(), size(20));
    }

    #[test]
    fn changes_during_a_write_are_written_next_and_only_the_newest() {
        let file = PrefsFile::at(Some("not written".into()));
        // The task is not run: `write_all` stands in for it, with a `write` of its own.
        let _task = file.save::<()>(size(15));
        let mut written = Vec::new();
        write_all(&file.writes, |prefs| {
            assert!(file.writes.try_lock().is_ok(), "locked during a write");
            if written.is_empty() {
                for font_size in [16, 18] {
                    let write = file.save::<()>(size(font_size));
                    assert_eq!(write.units(), 0, "a second write at the same time");
                }
            }
            written.push(prefs.font_size);
        });
        assert_eq!(written, [15, 18]);
        let next = file.save::<()>(size(20));
        assert_eq!(next.units(), 1, "nothing is written any more");
    }

    #[test]
    fn a_write_replaces_the_old_file_and_always_ends() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("notepad-extra").join("preferences.json");
        let save = |path, prefs| {
            let file = PrefsFile::at(path);
            finish(file.save::<()>(prefs));
            assert!(
                !file.writes.lock().unwrap().running,
                "no other write would ever start"
            );
        };
        save(Some(path.clone()), core::Preferences::default());
        // The file gets a second name, to see that it is replaced and not written over
        // (ADR-0052).
        let old = dir.path().join("old.json");
        std::fs::hard_link(&path, &old).expect("second name");

        save(Some(path.clone()), size(18));
        // A save that fails has to end as well, or no other would ever start (ADR-0051).
        save(None, core::Preferences::default());
        save(Some(old.join("below-a-file")), core::Preferences::default());

        assert_eq!(PrefsFile::at(Some(path)).load(), size(18));
        assert_eq!(
            PrefsFile::at(Some(old)).load(),
            core::Preferences::default()
        );
    }

    /// Version 0.6.1 could save it (#280).
    #[test]
    fn saved_settings_with_the_font_for_iceds_symbols_get_the_built_in_one() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("preferences.json");
        let load = |editor: &str, ui: &str| {
            let saved = core::Preferences {
                editor_font: editor.to_string(),
                ui_font: ui.to_string(),
                ..core::Preferences::default()
            };
            std::fs::write(&path, saved.to_json()).expect("write the settings");
            let loaded = PrefsFile::at(Some(path.clone())).load();
            [loaded.editor_font, loaded.ui_font]
        };
        let built_in = fonts::BUNDLED_FAMILY;
        assert_eq!(load("Iced-Icons", "Inter"), [built_in, "Inter"]);
        assert_eq!(load("Inter", "Iced-Icons"), ["Inter", built_in]);
    }

    #[test]
    fn a_missing_config_loads_defaults_like_first_run() {
        // Without a settings file, because there is none yet or it was deleted, the app
        // has to start with the defaults and must not fail.
        let dir = tempfile::tempdir().expect("tempdir");
        let missing = dir.path().join("does-not-exist.json");

        let file = PrefsFile::at(Some(missing));
        assert_eq!(file.load(), core::Preferences::default());
    }

    #[test]
    fn a_corrupt_config_loads_defaults_without_panicking() {
        // A broken settings file, for example one that was cut off, must not keep the
        // app from starting. It starts with the defaults.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("preferences.json");
        std::fs::write(&path, "{ this is not valid json").expect("write junk");

        let file = PrefsFile::at(Some(path));
        assert_eq!(file.load(), core::Preferences::default());
    }

    #[test]
    fn a_test_gets_no_path_to_the_users_file() {
        assert_eq!(PrefsFile::of_user().path, None);
    }

    /// The folders of ADR-0169, each set to another place, so that the path of another system
    /// does not pass, and the variables that are missing or empty.
    #[test]
    fn the_settings_file_is_in_the_folder_that_this_system_has_for_them() {
        use crate::failure::tests::{IN_CHILD, run_in_child};
        const NAME: &str =
            "prefs_file::tests::the_settings_file_is_in_the_folder_that_this_system_has_for_them";
        const EXPECTED: &str = "NOTEPAD_EXTRA_TEST_EXPECTED";
        if std::env::var_os(IN_CHILD).is_some() {
            assert_eq!(config_path(), std::env::var_os(EXPECTED).map(PathBuf::from));
            return;
        }
        let root = tempfile::tempdir().unwrap();
        let [home, appdata, xdg] = ["home", "appdata", "xdg"].map(|name| root.path().join(name));
        // The folder without `$XDG_CONFIG_HOME`, and the one with it.
        let own = if cfg!(target_os = "windows") {
            appdata.clone()
        } else if cfg!(target_os = "macos") {
            home.join("Library/Application Support")
        } else {
            home.join(".config")
        };
        let on_linux = !cfg!(any(target_os = "windows", target_os = "macos"));
        let with_xdg = if on_linux { xdg.clone() } else { own.clone() };
        let (empty, relative) = (PathBuf::new(), PathBuf::from("relative"));
        let set = Some([&home, &appdata]);
        // `$HOME` and `%APPDATA%`, `$XDG_CONFIG_HOME`, and the folder. `None`: not there.
        for (user, xdg, folder) in [
            (set, Some(&xdg), Some(&with_xdg)),
            // A relative `$XDG_CONFIG_HOME` does not count.
            (set, Some(&relative), Some(&own)),
            (set, None, Some(&own)),
            (Some([&empty, &empty]), None, None),
            (None, None, None),
        ] {
            run_in_child(NAME, |child| {
                for name in ["HOME", "APPDATA", "XDG_CONFIG_HOME", EXPECTED] {
                    child.env_remove(name);
                }
                let user = user.into_iter().flatten();
                child.envs(["HOME", "APPDATA"].into_iter().zip(user));
                child.envs(xdg.map(|xdg| ("XDG_CONFIG_HOME", xdg)));
                let file = folder.map(|f| f.join("notepad-extra").join("preferences.json"));
                child.envs(file.map(|file| (EXPECTED, file)));
            });
        }
    }
}
