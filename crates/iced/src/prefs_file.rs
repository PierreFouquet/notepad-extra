//! The file of the settings (#38): where it is on each system, and that only one write of it
//! runs at a time (ADR-0052).

use crate::{fonts, on_own_thread};
use iced::Task;
use notepad_core as core;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// The file of the settings, as one run of the app uses it.
pub struct PrefsFile {
    /// `None` if the system names no folder for settings.
    path: Option<PathBuf>,
    /// Whether the file is in the folder `data` beside the app, which the app never makes
    /// (ADR-0357).
    portable: bool,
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
        match portable_dir() {
            Some(data) => PrefsFile {
                portable: true,
                ..Self::at(Some(data.join("preferences.json")))
            },
            None => Self::at(config_path()),
        }
    }

    /// The file at `path`. Without a path the app works, but the settings are not saved.
    pub fn at(path: Option<PathBuf>) -> Self {
        PrefsFile {
            path,
            portable: false,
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

    /// Write `prefs` in the background, with a task that has to be run, and that gives `()`
    /// when nothing is left to write, whether the writes have worked or not. Only one write
    /// runs at a time, and the newest settings are the ones written last
    /// (ADR-0052): while a write runs, the task is empty, and the running one goes on with
    /// them. Missing folders are made, but not the folder `data` of a portable app. A failure
    /// is not reported (ADR-0051). Without a path, nothing happens.
    pub fn save(&self, prefs: core::Preferences) -> Task<()> {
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
        let portable = self.portable;
        // On a thread of its own, so that a drive that hangs holds up nothing else.
        Task::future(async move {
            let shared = Arc::clone(&writes);
            let written = on_own_thread(move || {
                write_all(&shared, |prefs| {
                    if portable && !path.parent().is_some_and(Path::is_dir) {
                        return;
                    }
                    // A temporary file takes the place of the real one, so a crash cannot
                    // leave half a file, which would reset all settings (ADR-0052).
                    let _ = core::io::write_file_atomic(&path, &prefs.to_json());
                });
            });
            // Without a thread, nothing is written, and the app must not wait for it.
            if written.await.is_none() {
                let mut writes = writes.lock().unwrap();
                (writes.running, writes.waiting) = (false, None);
            }
        })
    }

    /// Whether settings are still to be written.
    pub fn is_writing(&self) -> bool {
        self.writes.lock().unwrap().running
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

/// The folder `data` beside the app, if there is one (ADR-0357).
fn portable_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let appimage = std::env::var_os("APPIMAGE").map(PathBuf::from);
    let appdir = std::env::var_os("APPDIR").map(PathBuf::from);
    let data = folder_of_app(&exe, appimage, appdir)?.join("data");
    data.is_dir().then_some(data)
}

/// The folder that the user sees the app in, if `exe` is the program that runs.
fn folder_of_app(
    exe: &Path,
    appimage: Option<PathBuf>,
    appdir: Option<PathBuf>,
) -> Option<PathBuf> {
    // The program in an AppImage runs from a folder of its own, `$APPDIR`. Without that
    // check, `$APPIMAGE` could be that of another app that has started this one.
    let in_appimage = appdir
        .and_then(|dir| dir.canonicalize().ok())
        .zip(exe.canonicalize().ok())
        .is_some_and(|(dir, exe)| exe.starts_with(dir));
    if let Some(file) = appimage.filter(|_| in_appimage) {
        return file.parent().map(Path::to_path_buf);
    }
    // On a Mac the program is `Notepad Extra.app/Contents/MacOS/notepad-extra`.
    let folder = exe.parent()?;
    let bundle = folder
        .ancestors()
        .nth(2)
        .filter(|app| app.extension().is_some_and(|ext| ext == "app"))
        .filter(|app| folder == app.join("Contents").join("MacOS"));
    bundle.unwrap_or(exe).parent().map(Path::to_path_buf)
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

        let first = file.save(size(15));
        for font_size in [16, 18] {
            let write = file.save(size(font_size));
            assert_eq!(write.units(), 0, "a second write at the same time");
        }
        assert_eq!(finish(first), [()], "not told that all is written");
        assert!(!file.is_writing());
        assert_eq!(file.load(), size(18), "not the newest settings");

        // Nothing runs any more, so the next change is written again.
        finish(file.save(size(20)));
        assert_eq!(file.load(), size(20));
    }

    #[test]
    fn changes_during_a_write_are_written_next_and_only_the_newest() {
        let file = PrefsFile::at(Some("not written".into()));
        // The task is not run: `write_all` stands in for it, with a `write` of its own.
        let _task = file.save(size(15));
        let mut written = Vec::new();
        write_all(&file.writes, |prefs| {
            assert!(file.writes.try_lock().is_ok(), "locked during a write");
            if written.is_empty() {
                for font_size in [16, 18] {
                    let write = file.save(size(font_size));
                    assert_eq!(write.units(), 0, "a second write at the same time");
                }
            }
            written.push(prefs.font_size);
        });
        assert_eq!(written, [15, 18]);
        let next = file.save(size(20));
        assert_eq!(next.units(), 1, "nothing is written any more");
    }

    #[test]
    fn a_write_replaces_the_old_file_and_always_ends() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("notepad-extra").join("preferences.json");
        let save = |path, prefs| {
            let file = PrefsFile::at(path);
            finish(file.save(prefs));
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
    fn without_a_thread_nothing_is_written_and_nothing_waits() {
        let file = PrefsFile::at(Some("not written".into()));
        crate::test_support::NO_THREAD.set(true);
        let told = finish(file.save(size(15)));
        crate::test_support::NO_THREAD.set(false);
        assert_eq!(told, [()]);
        assert!(!file.is_writing());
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

    #[test]
    fn beside_the_app_is_where_the_user_sees_it() {
        let root = tempfile::tempdir().unwrap();
        let mounted = root.path().join("mounted");
        let inner = mounted.join("usr/bin");
        std::fs::create_dir_all(&inner).unwrap();
        let exe = inner.join("notepad-extra");
        std::fs::write(&exe, "").unwrap();
        let image = root.path().join("stick/notepad-extra.AppImage");
        let folder = |exe: &Path, image: Option<&PathBuf>, dir: Option<&Path>| {
            folder_of_app(exe, image.cloned(), dir.map(PathBuf::from)).unwrap()
        };

        assert_eq!(folder(&exe, None, None), inner);
        let stick = root.path().join("stick");
        assert_eq!(folder(&exe, Some(&image), Some(&mounted)), stick);
        // The variables of another AppImage, which has started this app.
        let other = root.path().join("other");
        std::fs::create_dir(&other).unwrap();
        assert_eq!(folder(&exe, Some(&image), Some(&other)), inner);
        assert_eq!(folder(&exe, Some(&image), None), inner);
        assert_eq!(folder(&exe, Some(&image), Some(Path::new(""))), inner);

        let apps = Path::new("apps");
        let bundled = apps.join("Notepad Extra.app/Contents/MacOS/notepad-extra");
        assert_eq!(folder(&bundled, None, None), apps);
        let not_bundled = apps.join("x.app/bin/MacOS/notepad-extra");
        assert_eq!(
            folder(&not_bundled, None, None),
            apps.join("x.app/bin/MacOS")
        );
    }

    /// With the folder `data` gone, the app does not make it again.
    #[test]
    fn a_portable_app_never_makes_its_folder() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let file = PrefsFile {
            portable: true,
            ..PrefsFile::at(Some(data.join("preferences.json")))
        };
        finish(file.save(size(18)));
        assert!(!data.exists());
        std::fs::create_dir(&data).unwrap();
        finish(file.save(size(18)));
        assert_eq!(file.load(), size(18));
    }

    /// A folder `data` beside the app holds the settings, and the user's folder is left
    /// alone (#24, ADR-0357). The app is an AppImage here, whose place the variables say.
    #[test]
    fn a_folder_data_beside_the_app_holds_the_settings() {
        use crate::failure::tests::{IN_CHILD, run_in_child};
        use crate::{Message, Shell};
        const NAME: &str = "prefs_file::tests::a_folder_data_beside_the_app_holds_the_settings";
        if std::env::var_os(IN_CHILD).is_some() {
            // As the app starts, and then the user zooms in.
            let prefs = PrefsFile::of_user().load();
            let (mut shell, _) = Shell::boot_with(prefs, Vec::new());
            finish(shell.update(Message::Core(core::Message::ZoomIn)));
            return;
        }
        let root = tempfile::tempdir().unwrap();
        let [home, stick] = ["home", "stick"].map(|name| root.path().join(name));
        let users_dir = if cfg!(target_os = "macos") {
            home.join("Library/Application Support")
        } else {
            home.join(".config")
        };
        let users = users_dir.join("notepad-extra").join("preferences.json");
        std::fs::create_dir_all(users.parent().unwrap()).unwrap();
        std::fs::create_dir(&stick).unwrap();
        std::fs::write(&users, size(30).to_json()).unwrap();
        let start = || {
            let exe = std::env::current_exe().unwrap();
            run_in_child(NAME, |child| {
                child
                    .env("HOME", &home)
                    .env("APPDATA", &users_dir)
                    .env("XDG_CONFIG_HOME", &users_dir)
                    .env("APPDIR", exe.parent().unwrap())
                    .env("APPIMAGE", stick.join("notepad-extra.AppImage"));
            });
        };
        let saved = |path: &std::path::Path| PrefsFile::at(Some(path.into())).load().font_size;

        // Without the folder, the app uses the user's file, and does not make the folder.
        start();
        assert_eq!(saved(&users), 31);
        assert!(!stick.join("data").exists());

        std::fs::create_dir(stick.join("data")).unwrap();
        let portable = stick.join("data").join("preferences.json");
        // The first start reads nothing of the user's, so it zooms in from the default.
        start();
        assert_eq!(saved(&portable), core::Preferences::default().font_size + 1);
        start();
        assert_eq!(saved(&portable), core::Preferences::default().font_size + 2);
        assert_eq!(saved(&users), 31, "the user's file was written");
    }
}
