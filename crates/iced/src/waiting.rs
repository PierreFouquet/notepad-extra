//! The card that says what the app or a tab waits for before it closes (#452, #603,
//! ADR-0345), and the timers that bring it up.

use super::{Message, Shell, core, on_own_thread, theme};
use crate::pause::pause;
use iced::task::Handle;
use iced::{Element, Task};
use notepad_core::{TabId, Waiting};
use std::path::Path;
use std::time::Duration;

/// How long the app or a tab waits before the card appears.
const CARD_AFTER: Duration = Duration::from_secs(1);

/// How long the app waits before the card offers to quit anyway.
const OFFER_AFTER: Duration = Duration::from_secs(10);

/// How far a wait has come.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Waited {
    /// [`CARD_AFTER`] is over.
    Card,
    /// [`OFFER_AFTER`] is over.
    Offer,
}

/// The wait that goes on, if one does.
#[derive(Default)]
pub(super) struct Waits {
    /// The number of the newest wait, so that a timer of an earlier one counts for
    /// nothing.
    round: u64,
    now: Option<Wait>,
}

struct Wait {
    /// The tab that waits, or `None` for the app.
    of: Option<TabId>,
    /// How far it has come.
    waited: Option<Waited>,
    /// Ends its timers when it is dropped.
    _timers: Handle,
}

/// A message for [`Message::Waited`] after `delay`, which tests make a thousand times
/// shorter.
fn after(delay: Duration, round: u64, waited: Waited) -> Task<Message> {
    let delay = if cfg!(test) { delay / 1000 } else { delay };
    let sleep = on_own_thread(move || std::thread::sleep(delay));
    Task::perform(sleep, move |_| Message::Waited(round, waited))
}

/// What the card says. `offers` is whether it has the button that quits anyway.
fn words(waiting: &Waiting, offers: bool) -> String {
    let name = |path: &Path| core::text::isolated(core::text::basename(path)).into_owned();
    match waiting {
        Waiting::Tab(_, file) => format!(
            "Saving \u{201c}{}\u{201d}. Its tab closes when it is done.",
            name(file)
        ),
        Waiting::App(files) if files.is_empty() => {
            "Saving the settings. The app closes when it is done.".to_owned()
        }
        Waiting::App(files) => {
            let more = match files.len() {
                1 => String::new(),
                2 => " and 1 more file".to_owned(),
                n => format!(" and {} more files", n - 1),
            };
            let first = name(files[0]);
            let warning = if offers {
                " If you quit now, your changes may be lost."
            } else {
                ""
            };
            format!(
                "Saving \u{201c}{first}\u{201d}{more}. The app closes when it is done.{warning}"
            )
        }
    }
}

impl Shell {
    /// Begin to count when the app or a tab begins to wait, and stop when it waits no
    /// longer. A wait of the app that follows one of a tab is a new one. Returns the timers
    /// of a wait that begins.
    pub(super) fn count_the_wait(&mut self) -> Option<Task<Message>> {
        let of = self.core.waiting().map(|waiting| match waiting {
            Waiting::App(_) => None,
            Waiting::Tab(id, _) => Some(id),
        });
        if self.waits.now.as_ref().map(|wait| wait.of) == of {
            return None;
        }
        self.waits.now = None;
        let of = of?;
        self.waits.round += 1;
        let round = self.waits.round;
        let mut timers = vec![after(CARD_AFTER, round, Waited::Card)];
        // Only the app's card has a button.
        if of.is_none() {
            timers.push(after(OFFER_AFTER, round, Waited::Offer));
        }
        let (timers, handle) = Task::batch(timers).abortable();
        self.waits.now = Some(Wait {
            of,
            waited: None,
            _timers: handle.abort_on_drop(),
        });
        Some(timers)
    }

    /// [`Message::Waited`].
    pub(super) fn waited(&mut self, round: u64, waited: Waited) {
        if round == self.waits.round
            && let Some(wait) = &mut self.waits.now
        {
            wait.waited = wait.waited.max(Some(waited));
        }
    }

    /// How far the wait has come that the card is about, or `None` without a card.
    pub(super) fn waiting_shown(&self) -> Option<Waited> {
        self.waits.now.as_ref()?.waited
    }

    /// The card that says what is waited for, once the wait is long enough.
    pub(super) fn waiting_card(&self) -> Option<Element<'_, Message>> {
        let waited = self.waiting_shown()?;
        let waiting = self.core.waiting()?;
        let offers = waited == Waited::Offer && matches!(waiting, Waiting::App(_));
        let words = words(&waiting, offers);
        let chrome = self.chrome();
        let quit = offers.then(|| {
            chrome
                .button("Quit anyway", theme::danger(chrome.tokens))
                .on_press(Message::Core(core::Message::QuitAnyway))
        });
        Some(pause(words.clone(), self.question_bar(words, quit)))
    }

    /// The message that a timer of the wait that goes on sends.
    #[cfg(test)]
    pub(super) fn timer(&self, waited: Waited) -> Message {
        Message::Waited(self.waits.round, waited)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefs_file::PrefsFile;
    use crate::test_support::ui::after_the_pause;
    use crate::test_support::*;
    use iced_test::Simulator;

    fn shows(shell: &Shell, words: &str) -> bool {
        Simulator::new(shell.view()).find(words).is_ok()
    }

    const APP: &str = "Saving \u{201c}a.txt\u{201d}. The app closes when it is done.";
    const LOSE: &str = "Saving \u{201c}a.txt\u{201d}. The app closes when it is done. If you quit \
                        now, your changes may be lost.";
    const TAB: &str = "Saving \u{201c}a.txt\u{201d}. Its tab closes when it is done.";

    /// A window whose tab `a.txt` is being saved. The write never ends.
    fn saving() -> Shell {
        let (mut shell, _) = Shell::new();
        open_file(&mut shell, "/tmp/a.txt", "a");
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        shell
    }

    const QUIT: Message = Message::Core(core::Message::QuitRequested);

    #[test]
    fn the_app_says_after_a_while_what_it_waits_for_and_offers_to_quit_later() {
        let mut shell = saving();
        let _ = shell.update(QUIT);
        assert!(!shows(&shell, APP), "a quick save shows nothing");
        let card = shell.timer(Waited::Card);
        let _ = shell.update(card.clone());
        assert!(shows(&shell, APP));
        assert!(!shows(&shell, "Quit anyway"));
        let _ = shell.update(shell.timer(Waited::Offer));
        assert!(shows(&shell, LOSE));
        // The first timer, if it comes late, takes nothing back.
        let _ = shell.update(card);
        assert!(shows(&shell, LOSE));

        let mut ui = after_the_pause(Simulator::new(shell.view()));
        ui.click("Quit anyway").expect("the button");
        let messages: Vec<Message> = ui.into_messages().collect();
        let mut closes = false;
        for message in messages {
            closes |= outcome(shell.update(message)).1;
        }
        assert!(closes);
        assert!(!shows(&shell, LOSE), "nothing waits any more");
    }

    #[test]
    fn the_card_appears_by_itself() {
        let mut shell = saving();
        let mut sent = finish(shell.update(QUIT));
        sent.sort_by_key(|message| format!("{message:?}"));
        assert_eq!(
            format!("{sent:?}"),
            "[Waited(1, Card), Waited(1, Offer)]",
            "the two timers of the first wait"
        );
        for message in sent {
            let _ = shell.update(message);
        }
        assert!(shows(&shell, LOSE));
    }

    #[test]
    fn an_app_that_waits_for_nothing_has_no_timer() {
        let (mut shell, _) = Shell::new();
        assert_eq!(
            shell.update(Message::Core(core::Message::NewTab)).units(),
            0
        );
        let mut shell = saving();
        assert_eq!(
            shell.update(Message::Core(core::Message::ZoomIn)).units(),
            0
        );
    }

    #[test]
    fn a_tab_says_what_it_waits_for_and_has_no_button() {
        let mut shell = saving();
        let close = close_tab(&shell, 0);
        assert_eq!(shell.update(close).units(), 1, "one timer");
        let _ = shell.update(shell.timer(Waited::Card));
        assert!(shows(&shell, TAB));
        let _ = shell.update(shell.timer(Waited::Offer));
        assert!(shows(&shell, TAB) && !shows(&shell, "Quit anyway"));

        // Closing the window is another wait, and counts from then.
        let _ = shell.update(QUIT);
        assert!(!shows(&shell, TAB) && !shows(&shell, APP));
    }

    #[test]
    fn the_timer_of_a_wait_that_is_over_counts_for_nothing() {
        let mut shell = saving();
        let _ = shell.update(QUIT);
        let late = shell.timer(Waited::Offer);
        let id = shell.core.active_doc().id;
        let disk = fingerprint(Path::new("/tmp/a.txt"), b"a");
        let _ = shell.update(file_saved(id, "/tmp/a.txt", "a", Ok(disk)));
        let _ = shell.update(Message::Core(core::Message::SaveRequested));
        let _ = shell.update(QUIT);
        let _ = shell.update(late);
        assert!(!shows(&shell, APP) && !shows(&shell, LOSE));
    }

    #[test]
    fn the_card_counts_the_other_files_and_keeps_directions_to_the_names() {
        let path = |name: &'static str| Path::new(name);
        let two = Waiting::App(vec![path("/t/a"), path("/t/b")]);
        assert_eq!(
            words(&two, false),
            "Saving \u{201c}a\u{201d} and 1 more file. The app closes when it is done."
        );
        let three = Waiting::App(vec![path("/t/\u{5d0}"), path("/t/b"), path("/t/c")]);
        assert_eq!(
            words(&three, false),
            "Saving \u{201c}\u{2068}\u{5d0}\u{2069}\u{201d} and 2 more files. The app closes when \
             it is done."
        );
    }

    const SETTINGS: &str = "Saving the settings. The app closes when it is done.";

    /// A window whose settings are written to the file at `path`, and have just changed.
    fn zoomed(path: std::path::PathBuf) -> (Shell, Task<Message>) {
        let (mut shell, _) = Shell::new();
        shell.prefs_file = PrefsFile::at(Some(path));
        let write = shell.update(Message::Core(core::Message::ZoomIn));
        (shell, write)
    }

    /// Carry out `task` and what follows from it. Whether the app has ended.
    fn ends(shell: &mut Shell, task: Task<Message>) -> bool {
        let (messages, mut ended) = outcome(task);
        for message in messages {
            ended |= update_and_finish(shell, message);
        }
        ended
    }

    #[test]
    fn closing_waits_until_the_newest_settings_are_written() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("preferences.json");
        let (mut shell, write) = zoomed(path.clone());
        // Another change waits for the running write.
        let _ = shell.update(Message::Core(core::Message::ZoomIn));
        let quit = shell.update(QUIT);
        let _ = shell.update(shell.timer(Waited::Card));
        assert!(shows(&shell, SETTINGS));
        let _ = shell.update(shell.timer(Waited::Offer));
        assert!(shows(&shell, SETTINGS) && shows(&shell, "Quit anyway"));

        assert!(ends(&mut shell, write), "the app closes when it is written");
        let size = core::Preferences::default().font_size + 2;
        assert_eq!(PrefsFile::at(Some(path)).load().font_size, size);
        // The wait is over, and with it its timers.
        let (sent, ended) = outcome(quit);
        assert!(sent.is_empty() && !ended, "{sent:?}");
    }

    #[test]
    fn a_write_that_fails_does_not_keep_the_app_open() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("a file");
        std::fs::write(&file, "").expect("write");
        let (mut shell, write) = zoomed(file.join("preferences.json"));
        let (_, closes) = outcome(shell.update(QUIT));
        assert!(!closes);
        assert!(ends(&mut shell, write));
        assert_eq!(shell.error(), None);
    }

    #[test]
    fn the_end_of_an_older_write_does_not_count_while_another_runs() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (mut shell, _write) = zoomed(dir.path().join("preferences.json"));
        let _ = shell.update(QUIT);
        let (_, closes) = outcome(shell.update(Message::SettingsWritten));
        assert!(!closes);
    }
}
