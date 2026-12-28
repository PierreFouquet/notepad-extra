//! The file of the settings (#38): where it is on each system, and that only one write of it
//! runs at a time (ADR-0052).

use crate::fonts;
use iced::Task;
use notepad_core as core;
use std::path::PathBuf;

/// The file of the settings, as one run of the app uses it.
pub struct PrefsFile {
    /// `None` if the system names no folder for settings.
    path: Option<PathBuf>,
    /// Whether a write runs.
    writing: bool,
    /// The newest settings that came while a write ran.
    waiting: Option<core::Preferences>,
}

impl PrefsFile {
    /// The user's file: `notepad-extra/preferences.json` in the user's folder for settings,
    /// which is found through the environment (ADR-0169).
    pub fn of_user() -> Self {
        Self::at(config_path())
    }

    /// The file at `path`. Without a path the app works, but the settings are not saved.
    pub fn at(path: Option<PathBuf>) -> Self {
        PrefsFile {
            path,
            writing: false,
            waiting: None,
        }
    }

    /// The saved settings, or the defaults on *any* failure: no folder for settings, no
    /// file, a file that cannot be read, or broken JSON. So bad settings can never keep
    /// the app from starting.
    pub fn load(&self) -> core::Preferences {
        let Some(Ok(text)) = self.path.as_deref().map(core::io::read_file) else {
            return core::Preferences::default();
        };
        // Broken contents are dealt with in here.
        let mut prefs = core::Preferences::from_json(&text);
        // Version 0.6.1 and older offered this font. In it no label can be read (#280).
        for font in [&mut prefs.editor_font, &mut prefs.ui_font] {
            if font == fonts::SYMBOL_FAMILY {
                *font = fonts::BUNDLED_FAMILY.to_string();
            }
        }
        prefs
    }

    /// Write `prefs` in the background. When the write has ended, the task gives one value,
    /// also if it failed or there is no folder (ADR-0051), and [`PrefsFile::written`] has
    /// to be called then. While a write runs, the task is empty and `prefs` waits, in place
    /// of what waited before (ADR-0052).
    pub fn save(&mut self, prefs: core::Preferences) -> Task<()> {
        if self.writing {
            self.waiting = Some(prefs);
            Task::none()
        } else {
            self.writing = true;
            write_task(self.path.clone(), prefs)
        }
    }

    /// The running write has ended. Writes what has waited for it, as
    /// [`PrefsFile::save`] does.
    pub fn written(&mut self) -> Task<()> {
        self.writing = false;
        match self.waiting.take() {
            Some(prefs) => self.save(prefs),
            None => Task::none(),
        }
    }
}

/// Write the settings. They go to a temporary file first, which then takes the place of
/// the real one. So a crash cannot leave half a file, which would reset all settings
/// (#96, ADR-0052). Missing folders are made.
///
/// The task has to give its value even without a path or after a failure (ADR-0051).
/// Without it, no other write would ever start.
fn write_task(path: Option<PathBuf>, prefs: core::Preferences) -> Task<()> {
    match path {
        Some(path) => Task::perform(
            async move { core::io::write_file_atomic(&path, &prefs.to_json()) },
            |_| (),
        ),
        None => Task::done(()),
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
    use crate::tests::finish;

    #[test]
    fn concurrent_pref_writes_coalesce_to_the_latest_snapshot() {
        // While the settings are being written, more changes must not start more
        // writes. Only the newest are kept, and they are written when the running write
        // is done (#96, ADR-0052).
        let dir = tempfile::tempdir().expect("tempdir");
        let mut file = PrefsFile::at(Some(dir.path().join("preferences.json")));
        let a = core::Preferences {
            font_size: 14,
            ..Default::default()
        };
        let b = core::Preferences {
            font_size: 16,
            ..Default::default()
        };
        let c = core::Preferences {
            font_size: 18,
            ..Default::default()
        };

        // The first change: nothing is being written, so this one is.
        let first = file.save(a.clone());
        assert!(file.writing);
        assert!(file.waiting.is_none());

        // Two more while that runs. They start no write, and only the *latest* is kept.
        for prefs in [b, c.clone()] {
            let write = file.save(prefs);
            assert_eq!(write.units(), 0, "a second write at the same time");
        }
        assert_eq!(file.waiting.as_ref(), Some(&c));

        // The write is done, and the next start would read it. Now the one that was kept
        // is written, and nothing waits any more.
        assert_eq!(finish(first).len(), 1);
        assert_eq!(file.load(), a);
        let second = file.written();
        assert_eq!(finish(second).len(), 1);
        assert_eq!(file.load(), c, "not the newest settings");
        assert!(file.writing);
        assert!(file.waiting.is_none());

        // That write is done as well, and nothing waits, so nothing is written any
        // more.
        assert_eq!(file.written().units(), 0);
        assert!(!file.writing);
        assert!(file.waiting.is_none());
    }

    #[test]
    fn a_write_replaces_the_old_file_and_always_ends() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("notepad-extra").join("preferences.json");
        let save = |path, prefs| {
            let write = PrefsFile::at(path).save(prefs);
            assert_eq!(finish(write).len(), 1);
        };
        save(Some(path.clone()), core::Preferences::default());
        // The file gets a second name, to see that it is replaced and not written over
        // (ADR-0052).
        let old = dir.path().join("old.json");
        std::fs::hard_link(&path, &old).expect("second name");

        let new = core::Preferences {
            font_size: 18,
            ..Default::default()
        };
        save(Some(path.clone()), new.clone());
        // A save that fails has to end as well, or no other would ever start (ADR-0051).
        save(None, core::Preferences::default());
        save(Some(old.join("below-a-file")), core::Preferences::default());

        assert_eq!(PrefsFile::at(Some(path)).load(), new);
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
    fn config_path_lands_in_a_per_user_notepad_extra_dir() {
        // On every system the settings are in `.../notepad-extra/preferences.json`, in
        // a folder of the user. (In CI there is always a HOME or an APPDATA.)
        let path = config_path().expect("a config path in the test environment");
        assert_eq!(path.file_name().unwrap(), "preferences.json");
        assert_eq!(path.parent().unwrap().file_name().unwrap(), "notepad-extra");
    }

    /// The folders of ADR-0169, each set to another place, so that the path of another system
    /// does not pass.
    #[test]
    fn the_settings_file_is_in_the_folder_that_this_system_has_for_them() {
        use crate::failure::tests::{IN_CHILD, run_in_child};
        const NAME: &str =
            "prefs_file::tests::the_settings_file_is_in_the_folder_that_this_system_has_for_them";
        if std::env::var_os(IN_CHILD).is_some() {
            let var = |name| PathBuf::from(std::env::var_os(name).unwrap());
            let folder = if cfg!(target_os = "windows") {
                var("APPDATA")
            } else if cfg!(target_os = "macos") {
                var("HOME").join("Library/Application Support")
            } else if var("XDG_CONFIG_HOME").is_absolute() {
                var("XDG_CONFIG_HOME")
            } else {
                var("HOME").join(".config")
            };
            let file = folder.join("notepad-extra").join("preferences.json");
            assert_eq!(config_path(), Some(file));
            return;
        }
        let root = tempfile::tempdir().unwrap();
        // A relative `$XDG_CONFIG_HOME` does not count.
        for xdg in [root.path().join("xdg"), PathBuf::from("relative")] {
            run_in_child(NAME, |child| {
                child
                    .env("HOME", root.path().join("home"))
                    .env("APPDATA", root.path().join("appdata"))
                    .env("XDG_CONFIG_HOME", &xdg);
            });
        }
    }
}
