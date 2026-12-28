//! The About panel and its links in the core (#40). [`apply`](super::apply) hands each of
//! their messages to one function here.
//!
//! Opening and closing the panel only changes a flag. A link becomes an `OpenUrl` effect only
//! if it is a safe `https` URL, so no other link reaches the system (ADR-0009).

#[cfg(doc)]
use super::Message;
use super::{Effect, State};

impl State {
    /// Whether the About panel is open (#40).
    pub fn about_open(&self) -> bool {
        self.about_open
    }
}

/// [`Message::AboutOpened`].
pub(super) fn open(state: &mut State) -> Vec<Effect> {
    state.about_open = true;
    vec![]
}

/// [`Message::AboutClosed`].
pub(super) fn close(state: &mut State) -> Vec<Effect> {
    state.about_open = false;
    vec![]
}

/// [`Message::OpenUrl`].
pub(super) fn open_url(url: String) -> Vec<Effect> {
    if crate::io::is_safe_external_url(&url) {
        vec![Effect::OpenUrl(url)]
    } else {
        vec![]
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Message, update};
    use super::*;

    #[test]
    fn about_panel_opens_and_closes_without_side_effects() {
        let mut s = State::default();
        assert!(!s.about_open(), "starts hidden");
        // The same message twice, as a double click can send it, changes nothing more.
        for _ in 0..2 {
            assert!(update(&mut s, Message::AboutOpened).is_empty());
            assert!(s.about_open());
        }
        for _ in 0..2 {
            assert!(update(&mut s, Message::AboutClosed).is_empty());
            assert!(!s.about_open());
        }
    }

    #[test]
    fn about_panel_does_not_disturb_the_buffer() {
        // The About panel only lies on top of the app. Opening and closing it must
        // not change the text, its unsaved state or the active tab.
        let mut s = State::default();
        update(&mut s, Message::Edited("keep me".into()));
        update(&mut s, Message::AboutOpened);
        update(&mut s, Message::AboutClosed);
        assert_eq!(s.active_doc().content(), "keep me");
        assert!(s.active_doc().dirty());
        assert_eq!(s.docs.len(), 1);
    }

    #[test]
    fn open_url_emits_an_effect_only_for_a_safe_https_link() {
        let mut s = State::default();
        let safe = "https://github.com/PierreFouquet/notepad-extra".to_string();
        assert_eq!(
            update(&mut s, Message::OpenUrl(safe.clone())),
            vec![Effect::OpenUrl(safe)]
        );
    }

    #[test]
    fn open_url_drops_unsafe_links_in_the_core() {
        // An unsafe link must not become an effect, so it never reaches the system
        // (ADR-0009).
        let mut s = State::default();
        for bad in [
            "http://example.com",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "https://exa mple.com",
            "",
        ] {
            assert!(
                update(&mut s, Message::OpenUrl(bad.to_string())).is_empty(),
                "unsafe URL {bad:?} must not produce an effect"
            );
        }
    }
}
