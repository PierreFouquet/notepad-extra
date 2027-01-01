//! Gives the keyboard to the text, unless the caret is in a field of the find bar (#221),
//! and carries out the shortcuts (ADR-0237) and Ctrl with the mouse wheel (#333).
//!
//! In iced the text loses the keyboard with every click beside it and with Escape, and it
//! does not have it at the start. The widget here is around the whole window and gives it
//! back. Why not a `focus` after each message: ADR-0332. It also keeps a key pressed with
//! Ctrl or Alt from typing (ADR-0227).

use crate::shortcuts::on_key;
use crate::text_editor::{Binding, KeyPress, Status};
use crate::{Message, on_window_event};
use iced::advanced::widget::operation::{Focusable, focusable::focus};
use iced::advanced::widget::{Id, Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Overlay, Shell, Widget, clipboard};
use iced::advanced::{input_method, layout, mouse, overlay, renderer};
use iced::keyboard::key::{Named, Physical};
use iced::keyboard::{self, Key, Modifiers};
use iced::{Element, Event, Length, Point, Rectangle, Renderer, Size, Theme, Vector};
use iced::{touch, window};
use iced_core::SmolStr;
use notepad_core::{self as core, TabId};
use std::env::consts::OS;

/// The id of the text.
pub const TEXT: Id = Id::new("text");

/// What is on the screen, as far as the keyboard depends on it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Screen {
    /// The active tab.
    pub document: TabId,
    /// The find bar is open.
    pub find_open: bool,
    /// The right-click menu or the list of tabs is open. Typing closes them (ADR-0332).
    pub menu_open: bool,
    /// A window that picks a file has been asked for and has not answered yet. Of all keys
    /// only the shortcuts of the app, Copy and Select All do something (#337).
    pub picking: bool,
    /// The About panel covers everything else. Of all keys only Escape does something.
    pub covered: bool,
}

/// Whether a key types its character while `held` is held down (ADR-0227). If it does,
/// it is no shortcut. `system` is what [`std::env::consts::OS`] says.
pub fn types(held: Modifiers, system: &str) -> bool {
    match system {
        "macos" => !held.intersects(Modifiers::CTRL | Modifiers::LOGO),
        // Ctrl and Alt together are AltGr there.
        "windows" => held.control() == held.alt(),
        _ => !held.intersects(Modifiers::CTRL | Modifiers::ALT),
    }
}

/// What a key does in the text: the same as in every editor of iced, Tab (#223), and the
/// keys that delete a word (#249). With another key than Shift held down, Tab is not for
/// the text.
pub fn in_the_text(press: KeyPress) -> Option<Binding<Message>> {
    let word = match press.key {
        Key::Named(Named::Backspace) => Some(false),
        Key::Named(Named::Delete) => Some(true),
        _ => None,
    };
    if press.key != Key::Named(Named::Tab) {
        let binding = Binding::from_key_press(press.clone());
        return match (binding, word) {
            (Some(Binding::Backspace | Binding::Delete), Some(forward))
                if press.modifiers.jump() =>
            {
                Some(Binding::Custom(Message::WordKeyPressed { forward }))
            }
            (binding, _) => binding,
        };
    }
    let shift = press.modifiers.shift();
    let for_the_text = matches!(press.status, Status::Focused { .. })
        && (press.modifiers - Modifiers::SHIFT).is_empty();
    for_the_text.then_some(Binding::Custom(Message::TabKeyPressed { shift }))
}

/// Put the widget that gives out the keyboard around `content`, the whole window.
pub fn keyboard<'a>(content: Element<'a, Message>, screen: Screen) -> Element<'a, Message> {
    Element::new(Keyboard {
        content,
        screen,
        keys_wait: false,
        clicks_wait: false,
        clicked: None,
        holds: false,
    })
}

/// While the app is busy, iced hands over several events at once. The widgets do not show
/// yet what the first of them did, so a letter typed right after Ctrl+F would go into the
/// text (#432). Such events wait until the window is made anew, with a new `Keyboard`.
struct Keyboard<'a> {
    content: Element<'a, Message>,
    screen: Screen,
    /// A click or a shortcut can have changed who gets the keys, and what is on the screen.
    keys_wait: bool,
    /// A key has changed what is on the screen.
    clicks_wait: bool,
    /// The last click. The second one of a double-click does not wait for it: it is for what
    /// the user saw, and not for what has moved there.
    clicked: Option<mouse::Click>,
    /// Something waits, and all that comes after it does too.
    holds: bool,
}

/// What is remembered from one event to the next.
#[derive(Default)]
struct State {
    /// The screen when the keyboard was last given out.
    seen: Option<Screen>,
    /// The events that wait until the window is made anew, in their order.
    waiting: Vec<Event>,
    /// Where the events so far have left the pointer, if they say so.
    pointer: Option<Point>,
    /// After a click a field of the find bar has the keyboard, and the button or the finger
    /// has not been let go yet. So a drag may be going on in it.
    may_drag: bool,
    /// The modifiers that are held down.
    held: Modifiers,
    /// How far the wheel has turned with Ctrl or Cmd held, and has not changed the text
    /// size yet.
    turned: f32,
    /// The key of the last first press and what it typed, if that was more than one letter.
    two_letters: Option<(Physical, SmolStr)>,
}

impl State {
    /// On Wayland only the first press of the key for `لا` types both letters, and each
    /// repeat a single character that looks the same (#676). So a repeat types what the
    /// first press has typed: `Some` is that repeat with the first text. A dead key before a
    /// letter also gives two letters, `'m` for example. There the repeat has the last of them
    /// and stays.
    fn as_the_first_press(&mut self, event: &Event) -> Option<Event> {
        let Event::Keyboard(keyboard::Event::KeyPressed {
            physical_key,
            repeat,
            text,
            ..
        }) = event
        else {
            return None;
        };
        if !repeat {
            let two = text.clone().filter(|text| letters(text).nth(1).is_some());
            self.two_letters = two.map(|text| (*physical_key, text));
            return None;
        }
        let (_, first) = self
            .two_letters
            .as_ref()
            .filter(|(key, _)| key == physical_key)?;
        if text.as_deref().is_some_and(|text| first.contains(text)) {
            return None;
        }
        let mut event = event.clone();
        if let Event::Keyboard(keyboard::Event::KeyPressed { text, .. }) = &mut event {
            *text = Some(first.clone());
        }
        Some(event)
    }
}

/// The way on a touchpad that is one step of a mouse wheel, as in the lists of iced.
const STEP_PIXELS: f32 = 60.0;

/// Where `event` leaves the pointer that was at `before`.
fn follow(before: Option<Point>, event: &Event) -> Option<Point> {
    match event {
        Event::Mouse(mouse::Event::CursorMoved { position })
        | Event::Touch(
            touch::Event::FingerPressed { position, .. }
            | touch::Event::FingerMoved { position, .. }
            | touch::Event::FingerLifted { position, .. }
            | touch::Event::FingerLost { position, .. },
        ) => Some(*position),
        // With another scale, the same place has other numbers.
        Event::Mouse(mouse::Event::CursorLeft) | Event::Window(window::Event::Rescaled(_)) => None,
        _ => before,
    }
}

/// The button of a click. To iced, a tap is one with the left button.
fn clicks(event: &Event) -> Option<mouse::Button> {
    match event {
        Event::Mouse(mouse::Event::ButtonPressed(button)) => Some(*button),
        Event::Touch(touch::Event::FingerPressed { .. }) => Some(mouse::Button::Left),
        _ => None,
    }
}

/// Whether `event` is Ctrl+C or Ctrl+X. They take what is selected in the text at once and
/// not with a message.
fn copies(event: &Event) -> bool {
    matches!(
        event,
        Event::Keyboard(keyboard::Event::KeyPressed { key, physical_key, modifiers, .. })
            if modifiers.command() && matches!(key.to_latin(*physical_key), Some('c' | 'x'))
    )
}

/// Whether `event` is Copy or Select All, which leave the text as it is.
fn only_reads(event: &Event) -> bool {
    matches!(
        event,
        Event::Keyboard(keyboard::Event::KeyPressed { key, physical_key, modifiers, .. })
            if modifiers.command() && matches!(key.to_latin(*physical_key), Some('a' | 'c'))
    )
}

/// Whether the press of `key` with `held` closes the right-click menu and the list of tabs
/// (ADR-0332). A modifier alone does not, and neither do a shortcut, F3 and Escape.
fn closes_a_menu(key: &Key, held: Modifiers) -> bool {
    use Named::{Alt, AltGraph, Control, Escape, F3, Meta, Shift, Super};
    types(held, OS)
        && !matches!(
            key,
            Key::Named(Shift | Control | Alt | AltGraph | Super | Meta | F3 | Escape)
        )
}

/// What a key types, without control characters such as the one that comes with Enter.
fn letters(typed: &str) -> impl Iterator<Item = char> {
    typed.chars().filter(|c| !c.is_control())
}

/// Finds out who has the keyboard, and sees to it that only one has it. The text does not
/// hear of a tap on a field (#351) and would keep it. The fields come before the text.
#[derive(Default)]
struct Look(Option<Id>);

impl Operation for Look {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn focusable(&mut self, id: Option<&Id>, _bounds: Rectangle, state: &mut dyn Focusable) {
        if state.is_focused() {
            match self.0 {
                None => self.0 = id.cloned(),
                Some(_) => state.unfocus(),
            }
        }
    }
}

impl Keyboard<'_> {
    /// If something else is on the screen since the last call, give the keyboard to the
    /// text if nobody has it, or if another document is shown.
    fn give_out(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer) {
        let state = tree.state.downcast_mut::<State>();
        let last = state.seen.replace(self.screen);
        if last == Some(self.screen) {
            return;
        }
        let content = self.content.as_widget_mut();
        let inner = &mut tree.children[0];
        let mut now = Look::default();
        content.operate(inner, layout, renderer, &mut now);
        let same_document = last.is_some_and(|last| last.document == self.screen.document);
        // Not if the text has it already: that would make the caret blink in a window
        // that is not in front.
        if now.0.is_none() || !same_document && now.0 != Some(TEXT) {
            content.operate(inner, layout, renderer, &mut focus(TEXT));
        }
    }

    /// Give `event` to the widget it is for, or carry out the shortcut that it is or what the
    /// window asks for.
    #[allow(clippy::too_many_arguments)] // as in `Widget::update`
    fn pass_on(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        mut cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let content = self.content.as_widget_mut();
        let state = tree.state.downcast_mut::<State>();
        let inner = &mut tree.children[0];
        let repeated = state.as_the_first_press(event);
        let event = repeated.as_ref().unwrap_or(event);
        if let Event::Keyboard(keyboard::Event::ModifiersChanged(held)) = event {
            state.held = *held;
            if !held.command() {
                state.turned = 0.0;
            }
        }
        let mut menu_open = false;
        // An open list or menu gets each event first. The shell does not know of a list. A
        // tooltip would count as one too, and nothing typed would reach the text while it is
        // shown (ADR-0332).
        if let Some(mut list) = content.overlay(inner, layout, renderer, viewport, Vector::ZERO) {
            let list = list.as_overlay_mut();
            let node = list.layout(renderer, viewport.size());
            let layout = Layout::new(&node);
            list.update(event, layout, cursor, renderer, clipboard, shell);
            if !shell.is_empty() {
                // This has closed it, so a second click is for what was behind it.
                self.clicked = None;
            }
            if shell.is_event_captured() {
                return;
            }
            menu_open = true;
            if list.mouse_interaction(layout, cursor, renderer) != mouse::Interaction::None {
                cursor = cursor.levitate();
            }
        }
        // With Ctrl or Cmd held, the wheel changes the text size, in the steps of `A−` and `A+`.
        if let Event::Mouse(mouse::Event::WheelScrolled { delta }) = event
            && state.held.command()
            && !menu_open
            && !self.screen.covered
        {
            state.turned += match delta {
                mouse::ScrollDelta::Lines { y, .. } => *y,
                mouse::ScrollDelta::Pixels { y, .. } => y / STEP_PIXELS,
            };
            while state.turned.abs() >= 1.0 {
                let step = state.turned.signum();
                state.turned -= step;
                shell.publish(Message::Core(if step > 0.0 {
                    core::Message::ZoomIn
                } else {
                    core::Message::ZoomOut
                }));
            }
            shell.capture_event();
            return;
        }
        let shortcut = matches!(
            event,
            Event::Keyboard(keyboard::Event::KeyPressed { modifiers, .. })
                if !types(*modifiers, OS)
        );
        // A key that must not type gets an empty text. With none at all, the editor would
        // take the 4 of the number pad for an arrow. A control character stays, because
        // the editor knows Delete by it.
        let mut silent;
        let word;
        let event = match event {
            Event::Keyboard(keyboard::Event::KeyPressed {
                text: Some(typed), ..
            }) if shortcut && !typed.starts_with(char::is_control) => {
                silent = event.clone();
                if let Event::Keyboard(keyboard::Event::KeyPressed { text, .. }) = &mut silent {
                    *text = Some(Default::default());
                }
                &silent
            }
            // The text and the fields take only the first letter of a key, but all letters
            // of a word from an input method (#368, ADR-0227).
            Event::Keyboard(keyboard::Event::KeyPressed {
                text: Some(typed), ..
            }) if letters(typed).nth(1).is_some() => {
                word = Event::InputMethod(input_method::Event::Commit(letters(typed).collect()));
                &word
            }
            _ => event,
        };
        // Of an input method only the finished word is typed. The rest goes through, or
        // the unfinished one would stay on the screen.
        let typed = matches!(
            event,
            Event::Keyboard(keyboard::Event::KeyPressed { .. })
                | Event::InputMethod(input_method::Event::Commit(_))
        );
        // Only a click or Escape can take the keyboard away. Every other event goes
        // straight through, and so does a key without Ctrl or Alt if no menu is open.
        let may_take_it = matches!(
            event,
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                | Event::Touch(touch::Event::FingerPressed { .. })
                | Event::Keyboard(keyboard::Event::KeyPressed {
                    key: Key::Named(Named::Escape),
                    ..
                })
        );
        let mut before = Look::default();
        if may_take_it || shortcut || typed && menu_open {
            content.operate(inner, layout, renderer, &mut before);
        }
        // Only here both the order of the keys and who has the keyboard are known
        // (ADR-0237).
        if let Event::Keyboard(keyboard::Event::KeyPressed {
            key,
            modified_key,
            physical_key,
            modifiers,
            ..
        }) = event
            && let at = before.0.as_ref()
            && let Some(message) = on_key(at, key, modified_key, *physical_key, *modifiers)
            && (!self.screen.covered || matches!(message, Message::Escape))
        {
            // These leave the keyboard where it is. They also come many times a second while
            // the key is held, more often than a long text can be drawn.
            self.keys_wait = !matches!(
                message,
                Message::Core(
                    core::Message::ZoomIn
                        | core::Message::ZoomOut
                        | core::Message::ZoomReset
                        | core::Message::Undo
                        | core::Message::Redo
                ) | Message::FindNext
                    | Message::FindPrev
            );
            shell.publish(message);
        }
        // They come here and not from a subscription, so that they stay behind what was
        // typed before them. Closing the window would throw it away without a question.
        if let Some(message) = on_window_event(event) {
            shell.publish(message);
        }
        // Before the window that picks a file is there, what is typed is meant for it (#337).
        if typed && self.screen.picking && !only_reads(event) {
            return;
        }
        let closes = self.screen.menu_open
            && match event {
                Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
                    closes_a_menu(key, *modifiers)
                }
                _ => typed,
            };
        if closes {
            shell.publish(Message::MenusDismissed);
            // The menu is on the screen until the window is made anew, and would still count
            // for the keys that come next.
            self.keys_wait = true;
        } else if typed && (self.screen.covered || menu_open && before.0 == Some(TEXT)) {
            return;
        }
        content.update(
            inner, event, layout, cursor, renderer, clipboard, shell, viewport,
        );
        if may_take_it {
            let mut after = Look::default();
            content.operate(inner, layout, renderer, &mut after);
            if after.0.is_none() {
                let mut give_back = focus(before.0.unwrap_or(TEXT));
                content.operate(inner, layout, renderer, &mut give_back);
                shell.request_redraw();
            }
            // A second finger beside the field does not end the drag of the first one.
            state.may_drag |= after.0.is_some_and(|who| who != TEXT);
        } else if matches!(
            event,
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                | Event::Touch(touch::Event::FingerLifted { .. } | touch::Event::FingerLost { .. })
        ) {
            state.may_drag = false;
        }
    }
}

impl Widget<Message, Theme, Renderer> for Keyboard<'_> {
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        // A finger comes without a movement, and what is behind an open list needs one to know
        // that something is above it (ADR-0273).
        if let Event::Touch(touch::Event::FingerPressed { position, .. }) = event {
            let position = *position;
            let comes = Event::Mouse(mouse::Event::CursorMoved { position });
            self.update(
                tree, &comes, layout, cursor, renderer, clipboard, shell, viewport,
            );
        }
        self.give_out(tree, layout, renderer);
        let state = tree.state.downcast_mut::<State>();
        let waiting = if self.holds {
            Vec::new()
        } else {
            std::mem::take(&mut state.waiting)
        };
        // A frame goes before what has waited. It would use up what that asks of the next one,
        // such as to show a caret that stays where it is (#284).
        let is_frame = matches!(event, Event::Window(window::Event::RedrawRequested(_)));
        let first = is_frame.then_some(event);
        let last = (!is_frame).then_some(event);
        for event in first.into_iter().chain(&waiting).chain(last) {
            let state = tree.state.downcast_mut::<State>();
            let pointer = follow(state.pointer, event);
            // iced only knows where the pointer is after everything that has arrived.
            let cursor = pointer.map_or(cursor, mouse::Cursor::Available);
            let click = clicks(event)
                .zip(cursor.position())
                .map(|(button, at)| mouse::Click::new(at, button, self.clicked));
            let waits = match event {
                // Without it, an input method would be switched off for a moment.
                Event::Window(window::Event::RedrawRequested(_)) => false,
                _ if self.holds => true,
                _ if copies(event) => !shell.is_empty(),
                Event::Keyboard(keyboard::Event::KeyPressed { .. }) | Event::InputMethod(_) => {
                    self.keys_wait
                }
                _ => click.is_some_and(|click| {
                    let single = click.kind() == mouse::click::Kind::Single;
                    self.clicks_wait || self.keys_wait && single
                }),
            };
            if waits {
                self.holds = true;
                state.waiting.push(event.clone());
                continue;
            }
            state.pointer = pointer;
            self.clicked = click.or(self.clicked);
            // With one shell for all, a widget that keeps one event for itself would hide
            // the next one from the others.
            let mut messages = Vec::new();
            let mut own = Shell::new(&mut messages);
            self.pass_on(
                tree, event, layout, cursor, renderer, clipboard, &mut own, viewport,
            );
            // Without a message the window is not made anew.
            if !own.is_empty() {
                match event {
                    Event::Keyboard(_) | Event::InputMethod(_) => {
                        self.clicks_wait = true;
                        // The key may have changed the text of the field. After a double-click
                        // a drag looks for the word where it was, and panics if that is behind
                        // the end now (#530). So the field sees the button let go. All other
                        // widgets see it too, but nobody has clicked: what they send is dropped.
                        if tree.state.downcast_ref::<State>().may_drag {
                            let button = mouse::Button::Left;
                            let let_go = Event::Mouse(mouse::Event::ButtonReleased(button));
                            self.content.as_widget_mut().update(
                                &mut tree.children[0],
                                &let_go,
                                layout,
                                cursor,
                                renderer,
                                clipboard,
                                &mut Shell::new(&mut Vec::new()),
                                viewport,
                            );
                        }
                    }
                    // Before the text is drawn again, it does not know where its lines are after
                    // the wheel, nor that a letter has to bring the caret back.
                    Event::Mouse(
                        mouse::Event::ButtonPressed(_)
                        | mouse::Event::ButtonReleased(_)
                        | mouse::Event::WheelScrolled { .. },
                    )
                    | Event::Touch(_)
                    | Event::Window(_) => self.keys_wait = true,
                    _ => {}
                }
            }
            // `Paste` in the right-click menu reads the clipboard here, at once. In the
            // background, what is typed after the click would overtake it (#525).
            shell.merge(own, |message| match message {
                Message::ContextPaste(None) => {
                    Message::ContextPaste(clipboard.read(clipboard::Kind::Standard))
                }
                other => other,
            });
        }
        // iced leaves an open list or menu out of this frame if it has taken one of these.
        if !waiting.is_empty() {
            shell.request_redraw();
        }
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        // First, so that a `focus` from the shell comes after it and counts.
        self.give_out(tree, layout, renderer);
        let content = self.content.as_widget_mut();
        let inner = &mut tree.children[0];
        content.operate(inner, layout, renderer, operation);
        // A `focus` for a field that is gone again takes the keyboard from the text (#526).
        let mut now = Look::default();
        content.operate(inner, layout, renderer, &mut now);
        if now.0.is_none() {
            content.operate(inner, layout, renderer, &mut focus(TEXT));
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        let content = self.content.as_widget_mut();
        let inner = &mut tree.children[0];
        let list = content.overlay(inner, layout, renderer, viewport, translation)?;
        Some(overlay::Element::new(Box::new(Above(list))))
    }
}

/// An open list or menu, or two of them. iced gives it all events that have arrived before the
/// window gets the first one. So it leaves them alone, and [`Keyboard::pass_on`] gives it each
/// one when its turn comes. None of them opens one of its own.
struct Above<'a>(overlay::Element<'a, Message, Theme, Renderer>);

impl Overlay<Message, Theme, Renderer> for Above<'_> {
    fn layout(&mut self, renderer: &Renderer, bounds: Size) -> layout::Node {
        self.0.as_overlay_mut().layout(renderer, bounds)
    }

    fn mouse_interaction(
        &self,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let list = self.0.as_overlay();
        list.mouse_interaction(layout, cursor, renderer)
    }

    fn draw(
        &self,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
    ) {
        let list = self.0.as_overlay();
        list.draw(renderer, theme, style, layout, cursor);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::{follow, types};
    use crate::pause::PAUSE;
    use crate::test_support::{file_read, keep, read_as, read_done};
    use crate::{FindField, Message, Shell, on_event};
    use iced::advanced::renderer::{Headless, Style};
    use iced::advanced::{Clipboard, InputMethod, clipboard, input_method};
    use iced::event::Status;
    use iced::keyboard::key::{Code, Named, Physical};
    use iced::keyboard::{Event as KeyEvent, Key, Modifiers};
    use iced::mouse::{Button, Cursor, Event::ButtonPressed, Event::ButtonReleased};
    use iced::mouse::{Event::CursorLeft, Event::CursorMoved, Event::WheelScrolled, ScrollDelta};
    use iced::{Color, Event, Font, Pixels, Point, Settings, Size, Vector};
    use iced::{touch, window};
    use iced_test::futures::futures::{FutureExt, StreamExt, executor::block_on};
    use iced_test::runtime::user_interface::{Cache, State, UserInterface};
    use iced_test::runtime::{Action, task};
    use iced_test::selector::{Bounded, Selector};
    use iced_test::{Simulator, simulator};
    use notepad_core::{self as core, DiskMeta, FileToRead};
    use proptest::collection::vec;
    use proptest::prelude::*;
    use proptest::{option, sample};
    use std::cell::Cell;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    const SIZE: Size = Size::new(1280.0, 800.0);
    /// A place in the text that no bar, menu or panel in these tests covers. Below it there
    /// is just enough room for the right-click menu.
    const IN_THE_TEXT: Point = Point::new(400.0, 650.0);
    /// The same at the height of its first line.
    const IN_THE_FIRST_LINE: Point = Point::new(400.0, 172.0);
    /// A place on the toolbar without a button.
    const BESIDE_THE_BUTTONS: Point = Point::new(900.0, 2.0);
    /// The upper part of the scrollbar beside a long text, with the find bar open.
    const ON_THE_SCROLLBAR: Point = Point::new(1277.0, 270.0);

    /// The app without its window. Unlike iced's `Simulator` it keeps what the widgets
    /// remember from one event to the next, and it moves the caret when the shell asks
    /// for that.
    pub(crate) struct App {
        pub(crate) shell: Shell,
        cache: Cache,
        renderer: iced::Renderer,
        cursor: Cursor,
        clipboard: Copied,
        /// The time of the last frame. Nothing here waits for a real clock.
        now: Instant,
    }

    impl App {
        pub(crate) fn start() -> Self {
            let renderer = block_on(<iced::Renderer as Headless>::new(
                Font::MONOSPACE,
                Pixels(16.0),
                None,
            ));
            let mut app = App {
                shell: Shell::new().0,
                cache: Cache::default(),
                renderer: renderer.expect("the software renderer"),
                cursor: Cursor::Unavailable,
                clipboard: Copied::default(),
                now: Instant::now(),
            };
            app.send(Message::WindowResized(SIZE.width));
            app
        }

        pub(crate) fn event(&mut self, event: Event) {
            self.events(&[event]);
        }

        /// One round of iced's own loop: the events that have arrived, all their messages,
        /// and then a new frame.
        pub(crate) fn events(&mut self, events: &[Event]) {
            if self.arrives(events) {
                self.draws();
            }
        }

        /// The same without the frame, which can come later. Whether it needs one.
        fn arrives(&mut self, events: &[Event]) -> bool {
            let messages = self.messages(events);
            let changed = !messages.is_empty();
            if changed {
                self.carry_out(messages);
            }
            changed
        }

        /// The messages of the widgets, then those of the shell's subscription. As in iced,
        /// the widgets only hear where the pointer is after all events.
        pub(crate) fn messages(&mut self, events: &[Event]) -> Vec<Message> {
            for event in events {
                match event {
                    Event::Mouse(CursorMoved { position })
                    | Event::Touch(touch::Event::FingerPressed { position, .. }) => {
                        self.cursor = Cursor::Available(*position);
                    }
                    Event::Mouse(CursorLeft) => self.cursor = Cursor::Unavailable,
                    _ => {}
                }
            }
            let mut messages = Vec::new();
            let (_, statuses) = self.widgets(events, &mut messages);
            for (event, status) in events.iter().zip(statuses) {
                messages.extend(on_event(event.clone(), status, window::Id::unique()));
            }
            messages
        }

        fn widgets(
            &mut self,
            events: &[Event],
            messages: &mut Vec<Message>,
        ) -> (State, Vec<Status>) {
            let mut ui = UserInterface::build(
                self.shell.view(),
                SIZE,
                std::mem::take(&mut self.cache),
                &mut self.renderer,
            );
            let updated = ui.update(
                events,
                self.cursor,
                &mut self.renderer,
                &mut self.clipboard,
                messages,
            );
            self.cache = ui.into_cache();
            updated
        }

        pub(crate) fn send(&mut self, message: Message) {
            self.carry_out(vec![message]);
            self.draws();
        }

        pub(crate) fn carry_out(&mut self, messages: Vec<Message>) {
            let mut operations = Vec::new();
            for message in messages {
                let Some(mut actions) = task::into_stream(self.shell.update(message)) else {
                    continue;
                };
                while let Some(Some(action)) = actions.next().now_or_never() {
                    if let Action::Widget(operation) = action {
                        operations.push(operation);
                    }
                }
            }
            let mut ui = UserInterface::build(
                self.shell.view(),
                SIZE,
                std::mem::take(&mut self.cache),
                &mut self.renderer,
            );
            for mut operation in operations {
                ui.operate(&self.renderer, operation.as_mut());
            }
            self.cache = ui.into_cache();
        }

        pub(crate) fn draws(&mut self) {
            let frame = self.frame();
            self.event(frame);
        }

        /// The next frame, 10 ms after the last one.
        pub(crate) fn frame(&mut self) -> Event {
            self.now += Duration::from_millis(10);
            Event::Window(window::Event::RedrawRequested(self.now))
        }

        /// Nothing happens for this long. As in iced, only the frames are drawn that the
        /// widgets have asked for.
        pub(crate) fn waits(&mut self, time: Duration) {
            let end = self.now + time;
            loop {
                match self.next_redraw() {
                    window::RedrawRequest::NextFrame if self.now < end => {}
                    // `next_redraw` takes a frame 10 ms later.
                    window::RedrawRequest::At(at) if at <= end => {
                        self.now = self.now.max(at - Duration::from_millis(10));
                    }
                    _ => break,
                }
            }
            self.now = end;
        }

        /// Nothing happens until the questions on the screen can be answered.
        pub(crate) fn pauses(&mut self) {
            self.waits(PAUSE + Duration::from_millis(50));
        }

        /// The app is busy for this long, and draws nothing.
        pub(crate) fn hangs(&mut self, time: Duration) {
            self.now += time;
        }

        /// Draws frames until no widget asks for the next one any more, but no more than `most`.
        /// As in iced, the widgets are built again only after a message. Returns how many frames
        /// changed the colours of the text, because iced paints all of it in those.
        pub(crate) fn paints(&mut self, most: usize) -> usize {
            let (mut frames, mut painted, mut due) = (0, 0, true);
            while due && frames < most {
                let mut messages = Vec::new();
                let mut ui = UserInterface::build(
                    self.shell.view(),
                    SIZE,
                    std::mem::take(&mut self.cache),
                    &mut self.renderer,
                );
                while due && frames < most && messages.is_empty() {
                    frames += 1;
                    assert!(frames < 10_000, "the window never comes to rest");
                    self.now += Duration::from_millis(10);
                    let text = self.shell.active_editor().drawn_text();
                    let (state, _) = ui.update(
                        &[Event::Window(window::Event::RedrawRequested(self.now))],
                        self.cursor,
                        &mut self.renderer,
                        &mut self.clipboard,
                        &mut messages,
                    );
                    due = match state {
                        State::Updated { redraw_request, .. } => {
                            redraw_request == window::RedrawRequest::NextFrame
                        }
                        State::Outdated => true,
                    };
                    let (theme, style) = (self.shell.theme(), Style::default());
                    ui.draw(&mut self.renderer, &theme, &style, self.cursor);
                    painted += usize::from(text.upgrade().is_none());
                }
                self.cache = ui.into_cache();
                if !messages.is_empty() {
                    self.carry_out(messages);
                    due = true;
                }
            }
            painted
        }

        /// 100 pixels in a row from `place` on, once no widget asks for the next frame any more.
        pub(crate) fn pixels_at(&mut self, place: Point) -> Vec<u8> {
            self.paints(usize::MAX);
            let size = Size::new(SIZE.width as u32, SIZE.height as u32);
            let picture = self.renderer.screenshot(size, 1.0, Color::WHITE);
            let at = 4 * (place.y as usize * size.width as usize + place.x as usize);
            picture[at..at + 400].to_vec()
        }

        /// When the widgets want to be drawn again, asked with a new frame.
        pub(crate) fn next_redraw(&mut self) -> window::RedrawRequest {
            let frame = self.frame();
            self.redraw_after(&[frame])
        }

        pub(crate) fn redraw_after(&mut self, events: &[Event]) -> window::RedrawRequest {
            match self.widgets(events, &mut Vec::new()).0 {
                State::Updated { redraw_request, .. } => redraw_request,
                State::Outdated => panic!("the events change nothing on the screen"),
            }
        }

        pub(crate) fn types(&mut self, text: &str) {
            simulator::typewrite(text).for_each(|event| self.event(event));
        }

        /// Tab, alone or with `held`. Like a letter it comes with a text.
        fn presses_tab(&mut self, held: Modifiers) {
            self.holds(held, tab());
        }

        fn presses(&mut self, key: Named) {
            simulator::tap_key(key, None).for_each(|event| self.event(event));
        }

        /// The key press `press` while `held` is held down.
        fn holds(&mut self, held: Modifiers, press: Event) {
            self.event(Event::Keyboard(KeyEvent::ModifiersChanged(held)));
            self.event(with(held, press));
            let none = Modifiers::NONE;
            self.event(Event::Keyboard(KeyEvent::ModifiersChanged(none)));
        }

        /// Ctrl, or Cmd on macOS, together with `key`.
        fn shortcut(&mut self, key: &str) {
            self.holds(Modifiers::COMMAND, character(key));
        }

        /// The same with the key at `place`, which types `letter`.
        fn shortcut_at(&mut self, place: Code, letter: &str) {
            self.holds(Modifiers::COMMAND, at_key(place, letter));
        }

        fn clicks_at(&mut self, place: Point) {
            click_at(place).for_each(|event| self.event(event));
        }

        /// Click on the widget with this text or id.
        fn clicks<S>(&mut self, on: S)
        where
            S: Selector + Send,
            S::Output: Bounded + Clone + Send + Sync + 'static,
        {
            let place = self.place_of(on);
            self.clicks_at(place);
        }

        /// Click on the widget with this text, and `events` right after that.
        fn clicks_and(&mut self, on: &str, events: &[Event]) {
            let click = click_at(self.place_of(on)).chain(events.iter().cloned());
            self.events(&click.collect::<Vec<_>>());
        }

        pub(crate) fn place_of<S>(&self, on: S) -> Point
        where
            S: Selector + Send,
            S::Output: Bounded + Clone + Send + Sync + 'static,
        {
            Simulator::with_size(Settings::default(), SIZE, self.shell.view())
                .find(on)
                .expect("it is on the screen")
                .bounds()
                .center()
        }

        /// The middle of the `×` of the card that says `words` in one line.
        pub(crate) fn close_of(&self, words: &str) -> Point {
            let y = self.place_of(words).y;
            let mut at = None;
            let mut ui = Simulator::with_size(Settings::default(), SIZE, self.shell.view());
            let _ = ui.find(|found: iced_test::selector::Candidate<'_>| {
                let bounds = found.bounds();
                use iced_test::selector::Candidate::Text;
                let closes = matches!(found, Text { content, .. } if content == "\u{d7}");
                if closes && (bounds.center_y() - y).abs() < 2.0 {
                    at = Some(bounds.center());
                }
                None::<()>
            });
            at.expect("a \u{d7} beside the words")
        }

        /// The entry with this text in the right-click menu, which has to be open and to begin
        /// at the pointer.
        fn menu_entry(&self, label: &str) -> Point {
            // The simulator says where it was before the menu was moved to the pointer.
            let menu = self.shell.context_menu.expect("the menu is open");
            self.place_of(label) + (menu - Point::ORIGIN)
        }

        /// The dropdown `Editor font:`. Its list covers none of the places in these tests.
        fn dropdown(&self) -> Point {
            self.place_of("Editor font:") + Vector::new(80.0, 0.0)
        }

        pub(crate) fn text(&self) -> &str {
            self.shell.core.active_doc().content()
        }

        /// The text is saved to `path`, as after a choice in the file dialog. The task that
        /// would write the file is dropped.
        fn saves_as(&mut self, path: &str) {
            let doc = self.shell.core.active_doc();
            let (id, path) = (doc.id, PathBuf::from(path));
            let done = Message::Saved {
                id,
                path: path.clone(),
                content: doc.content().to_string().into(),
                encoding: doc.encoding,
                result: Ok(DiskMeta {
                    modified: None,
                    len: 5,
                    hash: 5,
                }),
            };
            let path = Some(path);
            let _ = self.shell.update(Message::SavePicked { id, path });
            self.send(done);
        }
    }

    /// A clipboard for one test, and how often it was read.
    #[derive(Default)]
    struct Copied(String, Cell<usize>);

    impl Clipboard for Copied {
        fn read(&self, kind: clipboard::Kind) -> Option<String> {
            self.1.update(|reads| reads + 1);
            (kind == clipboard::Kind::Standard).then(|| self.0.clone())
        }

        fn write(&mut self, _: clipboard::Kind, contents: String) {
            self.0 = contents;
        }
    }

    /// The press of a key that types `c`.
    pub(crate) fn character(c: &str) -> Event {
        simulator::press_key(Key::Character(c.into()), Some(c.into()))
    }

    /// The press of the key at `place`, which types `c`.
    fn at_key(place: Code, c: &str) -> Event {
        let mut press = character(c);
        if let Event::Keyboard(KeyEvent::KeyPressed { physical_key, .. }) = &mut press {
            *physical_key = Physical::Code(place);
        }
        press
    }

    fn ctrl(key: &str) -> Event {
        with(Modifiers::COMMAND, character(key))
    }

    pub(crate) fn moved(position: Point) -> Event {
        Event::Mouse(CursorMoved { position })
    }

    pub(crate) fn click_at(place: Point) -> impl Iterator<Item = Event> {
        std::iter::once(moved(place)).chain(simulator::click())
    }

    fn drag(button: Button, from: Point, to: Point) -> [Event; 4] {
        let press = Event::Mouse(ButtonPressed(button));
        let release = Event::Mouse(ButtonReleased(button));
        [moved(from), press, moved(to), release]
    }

    pub(crate) fn tap(position: Point) -> [Event; 2] {
        let id = touch::Finger(0);
        let press = touch::Event::FingerPressed { id, position };
        [press, touch::Event::FingerLifted { id, position }].map(Event::Touch)
    }

    /// A press at `position`, a move to there and letting go, with a finger or the left button.
    fn pointer(finger: bool, position: Point) -> [Event; 3] {
        let id = touch::Finger(0);
        if finger {
            [
                touch::Event::FingerPressed { id, position },
                touch::Event::FingerMoved { id, position },
                touch::Event::FingerLifted { id, position },
            ]
            .map(Event::Touch)
        } else {
            let press = Event::Mouse(ButtonPressed(Button::Left));
            let release = Event::Mouse(ButtonReleased(Button::Left));
            [press, moved(position), release]
        }
    }

    /// A double-click at `place` with the finger or the button still down.
    fn double_click_held(finger: bool, place: Point) -> [Event; 4] {
        let [press, there, release] = pointer(finger, place);
        [there, press.clone(), release, press]
    }

    /// The same events as X11 sends them: each button that is pressed or let go also reports
    /// which keys are held.
    fn as_on_x11(events: &[Event]) -> Vec<Event> {
        let held = Event::Keyboard(KeyEvent::ModifiersChanged(Modifiers::NONE));
        let reported = |event: &Event| {
            let button = matches!(event, Event::Mouse(ButtonPressed(_) | ButtonReleased(_)));
            std::iter::once(event.clone()).chain(button.then(|| held.clone()))
        };
        events.iter().flat_map(reported).collect()
    }

    fn tab() -> Event {
        simulator::press_key(Named::Tab, Some("\t".into()))
    }

    /// The key press `press` with `held` held down.
    fn with(held: Modifiers, mut press: Event) -> Event {
        if let Event::Keyboard(KeyEvent::KeyPressed { modifiers, .. }) = &mut press {
            *modifiers = held;
        }
        press
    }

    const KEYS: usize = 28;

    /// One of [`KEYS`] events from the keyboard, most of them presses.
    fn key(which: usize) -> Event {
        let named = |key| simulator::press_key(key, None);
        match which {
            0 => ctrl("f"),
            1 => ctrl("h"),
            2 => ctrl("g"),
            3 => ctrl("n"),
            4 => ctrl("z"),
            5 => ctrl("y"),
            6 => ctrl("a"),
            7 => named(Named::F3),
            8 | 9 => named(Named::Escape),
            10 => named(Named::Enter),
            11 => named(Named::Backspace),
            12 => named(Named::ArrowLeft),
            13 => tab(),
            14 => Event::InputMethod(input_method::Event::Commit("é".into())),
            15 => character("2"),
            16 => ctrl("c"),
            17 => ctrl("x"),
            18 => ctrl("v"),
            19 | 20 => with(Modifiers::SHIFT, named(Named::ArrowLeft)),
            21 | 22 => character("b"),
            23 => character(TWO_LETTERS[0]),
            24 => ctrl("w"),
            25 => with(Modifiers::CTRL, tab()),
            _ => character("a"),
        }
    }

    /// Open a file, as after a choice in the file dialog.
    pub(crate) fn opened(path: &str, text: &str) -> Message {
        file_read(path, read_as(text))
    }

    /// Another program has written to the file of the active tab, so a question appears.
    pub(crate) fn changed_on_disk(app: &App) -> Message {
        let doc = app.shell.core.active_doc();
        Message::DiskChangeObserved {
            id: doc.id,
            path: doc.path.clone().expect("a file"),
            base: doc.disk_meta().copied(),
            meta: Ok(DiskMeta {
                modified: None,
                len: 9,
                hash: 9,
            }),
        }
    }

    #[test]
    fn typing_goes_into_the_text_from_the_start() {
        let mut app = App::start();
        app.types("abc");
        assert_eq!(app.text(), "abc");
    }

    #[test]
    fn typing_goes_into_the_text_after_a_click_anywhere_else() {
        let mut app = App::start();
        app.clicks_at(IN_THE_TEXT);
        app.types("a");
        app.clicks("Wrap");
        app.types("b");
        app.clicks_at(BESIDE_THE_BUTTONS);
        app.types("c");
        // Open a list and close it again.
        let dropdown = app.place_of("Language:") + Vector::new(80.0, 0.0);
        app.clicks_at(dropdown);
        app.clicks_at(dropdown);
        app.types("d");
        assert_eq!(app.text(), "abcd");
    }

    #[test]
    fn typing_goes_into_another_document_as_soon_as_it_is_on_screen() {
        let mut app = App::start();
        app.clicks("New");
        app.types("new");
        assert_eq!(app.text(), "new");
        app.send(opened("/tmp/notes.txt", ""));
        app.types("open");
        app.send(Message::TabSelected(0));
        app.clicks("notes.txt •");
        app.types("ed");
        assert_eq!(app.text(), "opened");
        app.send(Message::TabSelected(0));
        // The first `×` closes the first tab, and then the tab beside it is active.
        app.clicks("\u{00d7}");
        app.types("er");
        assert_eq!(app.text(), "newer");
    }

    #[test]
    fn another_document_takes_the_keyboard_from_the_find_bar() {
        let mut app = App::start();
        app.shortcut("f");
        app.types("find");
        // The file goes into the empty tab that is there from the start.
        app.send(opened("/tmp/notes.txt", ""));
        app.types("file");
        assert_eq!(app.text(), "file");
        app.shortcut("f");
        app.shortcut("n");
        app.types("new");
        assert_eq!(app.text(), "new");
        assert_eq!(app.shell.core.find.query, "find");
    }

    #[test]
    fn typing_goes_into_the_text_once_the_about_panel_is_closed() {
        let mut app = App::start();
        app.types("a");
        app.clicks("About");
        app.types("hidden");
        assert_eq!(app.text(), "a", "the panel covers the text");
        app.presses(Named::Escape);
        app.types("b");
        app.clicks("About");
        app.clicks("Close");
        app.types("c");
        assert_eq!(app.text(), "abc");
    }

    #[test]
    fn typing_goes_into_the_text_once_the_find_bar_is_closed() {
        let mut app = App::start();
        app.shortcut("f");
        app.presses(Named::Escape);
        app.types("a");
        app.shortcut("f");
        app.send(Message::Core(core::Message::FindClosed));
        app.types("b");
        app.shortcut("f");
        app.clicks("Find");
        app.types("c");
        assert_eq!(app.text(), "abc");
    }

    #[test]
    fn a_field_of_the_find_bar_keeps_the_keyboard() {
        let mut app = App::start();
        app.send(opened("/tmp/notes.txt", "a cat, a car"));
        app.shortcut("f");
        app.types("c");
        app.clicks("Next");
        app.types("a");
        app.clicks("Aa");
        app.types("r");
        app.clicks(FindField::Replace.id());
        app.types("b");
        app.send(changed_on_disk(&app));
        app.types("us");
        app.shortcut("g");
        app.types("1");
        app.presses(Named::Enter);
        app.types("2");
        assert_eq!(app.shell.core.find.query, "car");
        assert_eq!(app.shell.core.find.replacement, "bus");
        assert_eq!(app.shell.goto_input, "12");
        assert_eq!(app.text(), "a cat, a car");
    }

    #[test]
    fn escape_with_nothing_to_close_leaves_the_keyboard_with_the_text() {
        let mut app = App::start();
        app.types("a");
        app.presses(Named::Escape);
        app.types("b");
        assert_eq!(app.text(), "ab");
    }

    #[test]
    fn a_field_of_the_find_bar_keeps_the_keyboard_until_a_click_in_the_text() {
        let mut app = App::start();
        app.send(opened("/tmp/notes.txt", &"a cat\n".repeat(200)));
        app.shortcut("f");
        app.types("cat");
        app.clicks("Wrap");
        app.types("s");
        app.clicks_at(ON_THE_SCROLLBAR);
        app.types("a");
        // Open a list and close it again.
        let dropdown = app.place_of("Language:") + Vector::new(80.0, 0.0);
        app.clicks_at(dropdown);
        app.clicks_at(dropdown);
        app.types("n");
        app.clicks("About");
        app.clicks("Close");
        app.types("d");
        app.event(Event::Touch(touch::Event::FingerPressed {
            id: touch::Finger(0),
            position: BESIDE_THE_BUTTONS,
        }));
        app.types("s");
        assert_eq!(app.shell.core.find.query, "catsands");
        assert!(!app.shell.core.active_doc().dirty());
        app.clicks_at(IN_THE_TEXT);
        app.types("x");
        assert_eq!(app.shell.core.find.query, "catsands");
        assert!(app.shell.core.active_doc().dirty());
    }

    #[test]
    fn the_first_save_of_a_document_leaves_the_keyboard_in_the_find_bar() {
        let mut app = App::start();
        app.types("a cat");
        app.shortcut("f");
        app.types("c");
        app.saves_as("/tmp/notes.txt");
        app.types("at");
        assert_eq!(app.shell.core.find.query, "cat");
        assert_eq!(app.text(), "a cat");
    }

    #[test]
    fn the_find_bar_opened_right_after_a_new_tab_has_the_keyboard() {
        let mut app = App::start();
        // Both messages arrive before the widgets get another event.
        let _ = app.shell.update(Message::Core(core::Message::NewTab));
        app.send(Message::OpenFind(FindField::Find));
        app.types("a");
        assert_eq!(app.shell.core.find.query, "a");
    }

    #[test]
    fn a_shortcut_selects_the_text_that_is_in_its_field() {
        // Regression (#282): what was typed next was added to the old text.
        for (key, field) in [
            ("f", FindField::Find),
            ("h", FindField::Replace),
            ("g", FindField::GoTo),
        ] {
            let mut app = App::start();
            app.shortcut(key);
            app.types("old");
            app.shortcut(key);
            app.types("new");
            assert_eq!(app.shell.field_text(field), "new", "in the open bar");
            app.presses(Named::Escape);
            app.shortcut(key);
            app.types("newer");
            assert_eq!(app.shell.field_text(field), "newer", "after opening it");
            // In a busy app, the letters arrive together with the shortcut.
            let mut events = vec![ctrl(key)];
            events.extend(simulator::typewrite("newest"));
            app.events(&events);
            assert_eq!(app.shell.field_text(field), "newest", "in a busy app");
            app.presses(Named::Escape);
            app.events(&events);
            assert_eq!(
                app.shell.field_text(field),
                "newest",
                "opened in a busy app"
            );
        }
        // The button does what Ctrl+F does.
        let mut app = App::start();
        app.types("a cat");
        app.send(Message::ContextSelectAll);
        app.clicks("Find");
        app.types("dog");
        assert_eq!(app.shell.core.find.query, "dog");
        assert_eq!(app.text(), "a cat");
    }

    /// Click into the text and select `columns` of its first line.
    fn select(app: &mut App, columns: std::ops::Range<usize>) {
        app.clicks_at(IN_THE_TEXT);
        let at = |column| crate::text_editor::Position { line: 0, column };
        app.shell
            .active_editor_mut()
            .move_to(crate::text_editor::Cursor {
                position: at(columns.end),
                selection: Some(at(columns.start)),
            });
    }

    #[test]
    fn next_and_replace_start_at_the_caret() {
        // Regression (#231): each of them took the first match in the text.
        let mut app = App::start();
        app.types("foo foo foo foo foo");
        select(&mut app, 8..11);
        app.shortcut("h");
        app.types("X");
        app.clicks("Replace");
        assert_eq!(app.text(), "foo foo X foo foo");
        select(&mut app, 8..9);
        app.types("Y");
        app.presses(Named::F3);
        app.clicks("Replace");
        assert_eq!(app.text(), "foo foo Y X foo", "after an edit");
        app.shortcut("h");
        app.shortcut("z");
        app.presses(Named::Enter);
        assert_eq!(app.text(), "foo foo Y X foo", "after Undo");
    }

    #[test]
    fn ctrl_f_and_ctrl_h_take_over_newly_selected_text_while_the_bar_is_open() {
        // Regression (#231): the old search text stayed.
        let mut app = App::start();
        app.types("cat dog cat dog");
        app.shortcut("f");
        app.types("cat");
        select(&mut app, 12..15);
        app.shortcut("f");
        assert_eq!(app.shell.core.find.query, "dog");
        assert_eq!(app.shell.core.find.current, None);
        assert_eq!(app.shell.status().selection, 3, "the caret stays");
        app.presses(Named::F3);
        assert_eq!(app.shell.core.find.ordinal, 1, "from the last to the first");
        app.shortcut("z");
        assert_eq!(app.shell.core.find.query, "cat", "Undo in the field");

        // Ctrl+G only moves the caret.
        app.types("fox");
        select(&mut app, 4..7);
        app.shortcut("g");
        assert_eq!(app.shell.core.find.query, "catfox");

        // Ctrl+H takes the text over too, and the caret goes to `Replace with` (#508).
        select(&mut app, 4..7);
        app.shortcut("h");
        assert_eq!(app.shell.core.find.query, "dog");
        app.types("cow");
        assert_eq!(app.shell.core.find.replacement, "cow");

        // And from a field, neither does.
        select(&mut app, 0..3);
        app.shortcut("g");
        app.shortcut("f");
        app.types("fox");
        for key in ["h", "f"] {
            app.shortcut(key);
            assert_eq!(app.shell.core.find.query, "fox", "Ctrl+{key}");
        }

        // What a regular expression has found does not take its place.
        app.types("d.g");
        app.clicks(".*");
        app.clicks_at(IN_THE_TEXT);
        app.presses(Named::F3);
        app.shortcut("f");
        assert_eq!(app.shell.core.find.query, "d.g");

        // Taking over text ends "right after" a replacement (#224): Undo is for the field.
        let mut app = App::start();
        app.types("cat dog");
        app.shortcut("f");
        app.types("cat");
        app.shortcut("h");
        app.types("cow");
        app.presses(Named::Enter);
        select(&mut app, 4..7);
        app.shortcut("f");
        app.shortcut("z");
        assert_eq!(app.shell.core.find.query, "cat");
        assert_eq!(app.text(), "cow dog");

        // Undo brings the old text back, also if the new one goes on from it.
        let mut app = App::start();
        app.types("cat cats");
        app.shortcut("f");
        app.types("cat");
        select(&mut app, 4..8);
        app.shortcut("f");
        assert_eq!(app.shell.core.find.query, "cats");
        app.shortcut("z");
        assert_eq!(app.shell.core.find.query, "cat");
    }

    #[test]
    fn typing_does_not_reach_the_text_while_a_dropdown_is_open() {
        let mut app = App::start();
        app.types("abc");
        app.send(Message::ContextSelectAll);
        let dropdown = app.place_of("Language:") + Vector::new(80.0, 0.0);
        app.clicks_at(dropdown);
        app.types("x");
        app.presses(Named::Enter);
        app.event(Event::InputMethod(input_method::Event::Commit("x".into())));
        assert_eq!(app.text(), "abc", "the list is open");
        app.shortcut("f");
        app.types("abcb");
        assert_eq!(app.shell.core.find.query, "abcb", "a shortcut still works");
        app.presses(Named::Escape);
        app.clicks_at(dropdown);
        app.types("d");
        assert_eq!(
            app.text(),
            "d",
            "the list is closed, the text still selected"
        );
    }

    /// The right-click menu and the list of tabs, with all of the text selected behind them.
    fn with_a_menu(open: &Message) -> App {
        let mut app = App::start();
        for i in 0..30 {
            app.send(opened(&format!("/tmp/{i}.txt"), "abc"));
        }
        app.send(Message::ContextSelectAll);
        app.send(open.clone());
        app
    }

    fn menu_is_open(app: &App) -> bool {
        app.shell.context_menu.is_some() || app.shell.tabs_menu_open
    }

    const MENUS: [Message; 2] = [
        Message::ContextMenuOpened(Point::ORIGIN),
        Message::ToggleTabsMenu,
    ];

    #[test]
    fn a_key_closes_a_menu_and_then_does_what_it_always_does() {
        let word = || Event::InputMethod(input_method::Event::Commit("é".into()));
        let named = |key| simulator::press_key(key, None);
        for open in MENUS {
            for (press, left) in [
                (character("x"), "x"),
                (character(TWO_LETTERS[0]), TWO_LETTERS[0]),
                (word(), "é"),
                (named(Named::Backspace), ""),
                (tab(), "\t"),
            ] {
                let mut app = with_a_menu(&open);
                app.event(press.clone());
                assert!(!menu_is_open(&app), "{open:?}, {press:?}");
                assert_eq!(app.text(), left, "{open:?}, {press:?}");
            }
        }
    }

    #[test]
    fn modifiers_shortcuts_and_f3_leave_a_menu_open() {
        for open in MENUS {
            let mut app = with_a_menu(&open);
            for held in [
                Named::Shift,
                Named::Control,
                Named::Alt,
                Named::AltGraph,
                Named::Super,
                Named::Meta,
                Named::F3,
            ] {
                app.presses(held);
                assert!(menu_is_open(&app), "{open:?}, {held:?}");
            }
            for key in ["c", "v", "x", "a"] {
                app.shortcut(key);
                assert!(menu_is_open(&app), "{open:?}, Ctrl+{key}");
            }
            assert_eq!(app.text(), "abc", "{open:?}");
        }
    }

    #[test]
    fn a_key_with_a_menu_open_goes_to_the_field_that_has_the_caret() {
        let mut app = App::start();
        app.types("abc");
        app.shortcut("f");
        app.event(Event::Mouse(CursorMoved {
            position: IN_THE_TEXT,
        }));
        app.event(Event::Mouse(ButtonPressed(Button::Right)));
        app.event(Event::Mouse(ButtonReleased(Button::Right)));
        assert!(app.shell.context_menu.is_some(), "the menu is open");
        app.types("de");
        assert_eq!(app.shell.core.find.query, "de");
        assert_eq!(app.text(), "abc");
        assert!(!menu_is_open(&app));
    }

    /// The menu is still on the screen when the next key has arrived with the first one.
    #[test]
    fn keys_right_after_the_one_that_closes_a_menu_wait_until_it_is_gone() {
        for open in MENUS {
            let mut app = with_a_menu(&open);
            app.events(&[character("x"), ctrl("a"), character("y")]);
            app.draws();
            assert_eq!(app.text(), "y", "{open:?}");
        }
    }

    #[test]
    fn what_is_typed_after_a_right_click_is_not_lost() {
        let mut app = App::start();
        app.types("abc");
        app.event(Event::Mouse(CursorMoved {
            position: IN_THE_TEXT,
        }));
        app.event(Event::Mouse(ButtonPressed(Button::Right)));
        app.event(Event::Mouse(ButtonReleased(Button::Right)));
        assert!(app.shell.context_menu.is_some(), "the menu is open");
        app.types("def");
        assert_eq!(app.text(), "abcdef");
        assert!(!menu_is_open(&app));
    }

    /// #248
    #[test]
    fn ctrl_w_closes_the_active_tab_as_its_close_button_does() {
        let mut app = App::start();
        app.send(opened("/tmp/a.txt", "a"));
        app.send(opened("/tmp/b.txt", "b"));
        app.shortcut("f");
        app.types("q");
        app.shortcut("w");
        assert_eq!(app.shell.core.docs.len(), 1);
        assert_eq!(app.text(), "a");
        assert_eq!(
            app.shell.core.find.query, "q",
            "nothing else happens in the field"
        );
        app.types("x");
        app.shortcut("w");
        assert_eq!(
            app.shell.asks_to_close(),
            Some(app.shell.core.active_doc().id)
        );
        assert_eq!(
            app.shell.core.docs.len(),
            1,
            "unsaved changes are asked about first"
        );
        app.send(Message::CloseChoiceMade {
            id: app.shell.core.active_doc().id,
            choice: crate::CloseChoice::Discard,
        });
        assert_eq!(
            app.shell.core.docs.len(),
            1,
            "an empty tab takes the place of the last one"
        );
        assert_eq!(app.shell.core.active_doc().title(), "Untitled");
    }

    /// Ctrl+Tab, also on a Mac, and with Shift the other way.
    fn changes_tabs(app: &mut App, back: bool) {
        let shift = if back {
            Modifiers::SHIFT
        } else {
            Modifiers::NONE
        };
        app.presses_tab(Modifiers::CTRL | shift);
    }

    /// #248
    #[test]
    fn ctrl_tab_goes_through_all_tabs_and_types_nothing() {
        let mut app = App::start();
        for i in 0..30 {
            app.send(opened(&format!("/tmp/{i}.txt"), &format!("{i}")));
        }
        assert!(!app.shell.tab_split().overflow.is_empty());
        app.send(Message::ContextSelectAll);
        changes_tabs(&mut app, false);
        assert_eq!(app.text(), "0", "from the last to the first");
        changes_tabs(&mut app, true);
        assert_eq!(app.text(), "29", "and back");
        changes_tabs(&mut app, true);
        assert_eq!(app.text(), "28");
        app.shortcut("f");
        app.types("q");
        changes_tabs(&mut app, false);
        assert_eq!(app.text(), "29");
        assert_eq!(app.shell.core.find.query, "q");
        app.types("x");
        assert_eq!(
            app.text(),
            "x",
            "the keyboard is with the text, where all is selected"
        );
        let texts = app.shell.core.docs.iter().map(|doc| doc.content());
        assert!(texts.clone().all(|text| !text.contains('\t')));
    }

    /// #248
    #[test]
    fn with_one_tab_ctrl_tab_changes_nothing() {
        let mut app = App::start();
        app.types("cat cat");
        app.shortcut("f");
        app.types("cat");
        let find = app.shell.core.find.clone();
        for back in [false, true] {
            changes_tabs(&mut app, back);
        }
        assert_eq!(app.shell.core.find.current, find.current);
        assert_eq!(app.shell.core.find.query, "cat");
        assert_eq!(app.text(), "cat cat");
        app.types("s");
        assert_eq!(
            app.shell.core.find.query, "cats",
            "the field keeps the keyboard"
        );
    }

    /// #248
    #[test]
    fn what_is_typed_right_after_ctrl_tab_or_ctrl_w_goes_into_the_tab_that_comes() {
        for press in [with(Modifiers::CTRL, tab()), ctrl("w")] {
            let mut app = App::start();
            app.send(opened("/tmp/a.txt", "a"));
            app.send(opened("/tmp/b.txt", "b"));
            app.events(&[press, character("x")]);
            assert_eq!(app.text(), "xa");
        }
    }

    /// #337. The window that picks a file can crash and never answer.
    #[test]
    fn a_click_into_the_text_ends_the_wait_for_a_file_picker() {
        for ask in ["o", "s"] {
            let mut app = App::start();
            app.shortcut("f");
            app.send(Message::Core(core::Message::NewTab));
            app.shortcut(ask);
            // Clicks beside the text leave the wait as it is.
            app.clicks_at(BESIDE_THE_BUTTONS);
            app.clicks("Untitled");
            app.types("a");
            app.shortcut("f");
            app.types("b");
            assert_eq!(app.shell.core.find.query, "", "Ctrl+{ask}");
            assert_eq!(app.text(), "", "Ctrl+{ask}");
            let click: Vec<_> = click_at(IN_THE_TEXT).collect();
            app.events(&[click, vec![character("c")]].concat());
            assert_eq!(app.text(), "c", "Ctrl+{ask}");
        }
    }

    /// The window that picks a file answers. It was asked for after `round` clicks into the
    /// text had ended a wait.
    fn answered(round: u64, answer: Message) -> Message {
        let answer = Box::new(answer);
        Message::PickerAnswered { round, answer }
    }

    /// #337
    #[test]
    fn a_late_answer_does_not_end_the_wait_for_a_later_file_picker() {
        let mut app = App::start();
        app.shortcut("o");
        app.clicks_at(IN_THE_TEXT);
        app.shortcut("o");
        app.send(answered(0, opened("/tmp/late.txt", "late")));
        assert_eq!(app.text(), "late", "a late answer is handled as ever");
        app.types("x");
        assert_eq!(app.text(), "late", "the second window is still open");
        app.send(answered(1, Message::OpenPicked(None)));
        app.types("x");
        assert_eq!(app.text(), "xlate");
    }

    /// What is on its way to the text or a field while the window that picks a file has
    /// been asked for (#337).
    fn tries_to_type(app: &mut App) {
        app.types("my");
        app.event(Event::InputMethod(input_method::Event::Commit("n".into())));
        app.presses(Named::Enter);
        app.presses_tab(Modifiers::NONE);
        app.presses(Named::Backspace);
        app.shortcut("v");
        app.shortcut("x");
        app.send(Message::ContextPaste(Some("clip".into())));
    }

    #[test]
    fn nothing_is_typed_while_a_file_is_being_picked() {
        let id = |app: &App| app.shell.core.active_doc().id;
        for ask in ["s", "o"] {
            let mut app = App::start();
            app.types("abc");
            app.send(Message::ContextSelectAll);
            app.clipboard.0 = "clip".into();
            app.shortcut(ask);
            tries_to_type(&mut app);
            assert_eq!(app.text(), "abc", "Ctrl+{ask}");
            app.shortcut("f");
            tries_to_type(&mut app);
            assert!(app.shell.core.find.open, "a shortcut still works");
            assert_eq!(app.shell.core.find.query, "abc", "Ctrl+{ask}");
            app.presses(Named::Escape);
            let cancelled = match ask {
                "s" => Message::SavePicked {
                    id: id(&app),
                    path: None,
                },
                _ => Message::OpenPicked(None),
            };
            app.send(answered(0, cancelled));
            app.types("d");
            assert_eq!(app.text(), "d", "after Ctrl+{ask} was cancelled");
        }
    }

    #[test]
    fn letters_right_after_save_wait_for_every_file_picker() {
        let mut app = App::start();
        let presses = [ctrl("s"), character("m"), character("y")];
        app.events(&presses);
        assert_eq!(app.text(), "", "the same batch as Ctrl+S");
        app.shortcut("o");
        app.send(answered(0, Message::OpenPicked(None)));
        app.types("x");
        assert_eq!(app.text(), "", "the first window is still open");
        let id = app.shell.core.active_doc().id;
        app.send(answered(0, Message::SavePicked { id, path: None }));
        app.types("d");
        assert_eq!(app.text(), "d");
        app.clicks("Save");
        app.types("x");
        assert_eq!(app.text(), "d", "after a click on Save");
    }

    /// The wheel turned by `y` steps over `at`, as a mouse reports it.
    fn turns(app: &mut App, at: Point, y: f32) {
        let delta = ScrollDelta::Lines { x: 0.0, y };
        app.events(&[moved(at), Event::Mouse(WheelScrolled { delta })]);
    }

    /// The same as a touchpad reports it.
    fn swipes(app: &mut App, at: Point, y: f32) {
        let delta = ScrollDelta::Pixels { x: 0.0, y };
        app.events(&[moved(at), Event::Mouse(WheelScrolled { delta })]);
    }

    fn held(app: &mut App, modifiers: Modifiers) {
        app.event(Event::Keyboard(KeyEvent::ModifiersChanged(modifiers)));
    }

    fn size(app: &App) -> u16 {
        app.shell.core.preferences().font_size
    }

    /// #333
    #[test]
    fn ctrl_and_the_wheel_change_the_text_size() {
        let mut app = App::start();
        let usual = size(&app);
        turns(&mut app, IN_THE_TEXT, 1.0);
        assert_eq!(size(&app), usual, "without Ctrl");
        held(&mut app, Modifiers::COMMAND);
        let dropdown = app.dropdown();
        for place in [IN_THE_TEXT, BESIDE_THE_BUTTONS, dropdown] {
            turns(&mut app, place, 1.0);
            assert_eq!(size(&app), usual + 1, "{place:?}");
            turns(&mut app, place, -1.0);
            assert_eq!(size(&app), usual, "{place:?}");
        }
        turns(&mut app, IN_THE_TEXT, 2.0);
        assert_eq!(size(&app), usual + 2);
        held(&mut app, Modifiers::NONE);
        turns(&mut app, IN_THE_TEXT, 1.0);
        assert_eq!(size(&app), usual + 2, "Ctrl has been let go");
    }

    /// #333
    #[test]
    fn small_moves_on_a_touchpad_add_up_to_one_step() {
        let mut app = App::start();
        let usual = size(&app);
        held(&mut app, Modifiers::COMMAND);
        for _ in 0..2 {
            swipes(&mut app, IN_THE_TEXT, 25.0);
        }
        assert_eq!(size(&app), usual);
        swipes(&mut app, IN_THE_TEXT, 25.0);
        assert_eq!(size(&app), usual + 1);
        turns(&mut app, IN_THE_TEXT, -0.5);
        turns(&mut app, IN_THE_TEXT, -0.5);
        assert_eq!(size(&app), usual + 1, "what was left over goes first");
        turns(&mut app, IN_THE_TEXT, -0.5);
        assert_eq!(size(&app), usual);
        // What was left over is forgotten when Ctrl is let go.
        turns(&mut app, IN_THE_TEXT, 0.9);
        held(&mut app, Modifiers::NONE);
        held(&mut app, Modifiers::COMMAND);
        turns(&mut app, IN_THE_TEXT, 0.9);
        assert_eq!(size(&app), usual);
    }

    /// #333
    #[test]
    fn the_wheel_leaves_the_text_size_alone_while_something_is_open() {
        type Open = fn(&mut App);
        let open: [(&str, Open); 4] = [
            ("a list", |app| {
                let dropdown = app.dropdown();
                app.clicks_at(dropdown);
            }),
            ("the right-click menu", |app| {
                app.send(Message::ContextMenuOpened(Point::ORIGIN))
            }),
            ("the list of tabs", |app| {
                for i in 0..30 {
                    app.send(opened(&format!("/tmp/{i}.txt"), "abc"));
                }
                app.send(Message::ToggleTabsMenu);
            }),
            ("the About panel", |app| app.clicks("About")),
        ];
        for (what, open) in open {
            let mut app = App::start();
            let usual = size(&app);
            let dropdown = app.dropdown();
            open(&mut app);
            held(&mut app, Modifiers::COMMAND);
            for place in [IN_THE_TEXT, BESIDE_THE_BUTTONS, dropdown] {
                let delta = ScrollDelta::Lines { x: 0.0, y: 1.0 };
                let sent = app.messages(&[moved(place), Event::Mouse(WheelScrolled { delta })]);
                let only_scrolls =
                    |message: &Message| matches!(message, Message::ScrollNudge | Message::Edit(_));
                assert!(sent.iter().all(only_scrolls), "{what}, {place:?}: {sent:?}");
                assert_eq!(size(&app), usual, "{what}, {place:?}");
            }
        }
    }

    /// The repeat of the key at `place`, which is held down and types `c`.
    fn held_down(place: Code, c: &str) -> Event {
        let mut press = at_key(place, c);
        if let Event::Keyboard(KeyEvent::KeyPressed { repeat, .. }) = &mut press {
            *repeat = true;
        }
        press
    }

    /// #676. As on Wayland: only the first press types both letters, and each repeat the one
    /// character that looks the same.
    #[test]
    fn a_key_that_types_two_letters_types_the_same_while_it_is_held() {
        let (two, one) = ("\u{644}\u{627}", "\u{fefb}");
        let press = || at_key(Code::KeyB, two);
        let repeat = || held_down(Code::KeyB, one);
        let mut app = App::start();
        app.events(&[press(), repeat()]);
        app.event(repeat());
        assert_eq!(app.text(), two.repeat(3));

        app.shortcut("f");
        app.events(&[press(), repeat()]);
        assert_eq!(app.shell.core.find.query, two.repeat(2));

        // A dead key and a letter come as one press, and the repeat is the letter alone.
        let mut app = App::start();
        app.events(&[at_key(Code::KeyM, "'m"), held_down(Code::KeyM, "m")]);
        assert_eq!(app.text(), "'mm");

        // Another key, and what is then held down, are left as they are.
        let mut app = App::start();
        app.events(&[press(), at_key(Code::KeyX, "x"), held_down(Code::KeyX, "x")]);
        app.event(held_down(Code::KeyB, one));
        assert_eq!(app.text(), format!("{two}xx{one}"));
    }

    /// Each message would build the window again and paint all of the text (#670).
    #[test]
    fn moving_the_pointer_over_the_text_asks_for_nothing() {
        let mut app = App::start();
        let messages = app.messages(&[moved(IN_THE_TEXT), moved(IN_THE_FIRST_LINE)]);
        assert!(messages.is_empty(), "{messages:?}");
        // The frame asks for one when the caret blinks next, and the movement for none.
        let frame = app.frame();
        let redraw = app.redraw_after(&[frame, moved(IN_THE_TEXT)]);
        assert!(matches!(redraw, window::RedrawRequest::At(_)), "{redraw:?}");
    }

    /// The pointer often stays where it is after the click that closes the menu.
    #[test]
    fn a_right_click_right_after_closing_the_menu_opens_it_at_the_pointer() {
        let right_click = Event::Mouse(ButtonPressed(Button::Right));
        let up = Vector::new(0.0, -40.0);
        let position = IN_THE_TEXT + up;

        let mut app = App::start();
        app.event(moved(IN_THE_TEXT));
        app.event(right_click.clone());
        let first = app.shell.context_menu.expect("the menu is open");
        app.clicks_at(position);
        assert_eq!(app.shell.context_menu, None);
        app.event(right_click);
        assert_eq!(app.shell.context_menu, Some(first + up));
    }

    #[test]
    fn typing_does_not_reach_a_field_behind_the_about_panel() {
        let mut app = App::start();
        app.types("cat");
        app.shortcut("f");
        app.types("cat");
        app.shortcut("h");
        app.clicks("About");
        app.types("dog");
        app.presses(Named::Enter);
        assert_eq!(app.shell.core.find.replacement, "");
        assert_eq!(app.text(), "cat");
    }

    /// #226
    #[test]
    fn no_shortcut_does_anything_behind_the_about_panel() {
        const COMMAND: Modifiers = Modifiers::COMMAND;
        let held = [
            Modifiers::NONE,
            Modifiers::SHIFT,
            Modifiers::CTRL,
            Modifiers::ALT,
            Modifiers::LOGO,
            COMMAND | Modifiers::SHIFT,
            COMMAND | Modifiers::ALT,
        ];
        let named = [
            Named::F1,
            Named::F2,
            Named::F3,
            Named::F5,
            Named::Enter,
            Named::Tab,
            Named::Insert,
            Named::Delete,
            Named::PageDown,
        ];
        let presses: Vec<_> = (' '..='~')
            .map(|c| character(&c.to_string()))
            .chain(named.map(|key| simulator::press_key(key, None)))
            .flat_map(|press| held.map(|held| with(held, press.clone())))
            .collect();
        let mut app = App::start();
        app.types("cat");
        // Without the panel the same presses do something, so they do arrive.
        for covered in [false, true] {
            if covered {
                app.clicks("About");
            }
            let messages = app.messages(&presses);
            assert_eq!(messages.is_empty(), covered, "{messages:?}");
        }
    }

    /// While the app is busy, several keys arrive at once.
    #[test]
    fn keys_right_after_the_escape_that_closes_the_about_panel_are_not_lost() {
        let mut app = App::start();
        app.types("cat");
        app.clicks("About");
        let escape = simulator::press_key(Named::Escape, None);
        let undo = with(Modifiers::COMMAND, character("z"));
        app.events(&[escape, undo, character("y")]);
        assert!(!app.shell.core.about_open());
        assert_eq!(app.text(), "y");
    }

    /// #460
    #[test]
    fn the_question_about_quitting_is_not_behind_the_about_panel() {
        let mut app = App::start();
        app.types("cat");
        app.clicks("About");
        app.event(Event::Window(window::Event::CloseRequested));
        assert!(!app.shell.core.about_open());
        assert!(app.shell.asks_to_quit().is_some());
        app.pauses();
        app.clicks("Cancel");
        assert!(app.shell.asks_to_quit().is_none(), "one click is enough");
    }

    /// #249: the window gives the widget the keys that are held with a click, and the keys
    /// that delete a word.
    #[test]
    fn shift_and_a_click_select_and_a_word_can_be_deleted() {
        let mut app = App::start();
        app.types("one two");
        let jump = if cfg!(target_os = "macos") {
            Modifiers::ALT
        } else {
            Modifiers::CTRL
        };
        let backspace = simulator::press_key(Named::Backspace, None);
        app.holds(jump, backspace);
        assert_eq!(app.text(), "one ");
        app.types("three");
        app.presses(Named::Home);
        app.event(Event::Keyboard(KeyEvent::ModifiersChanged(
            Modifiers::SHIFT,
        )));
        app.clicks_at(IN_THE_FIRST_LINE);
        app.event(Event::Keyboard(KeyEvent::ModifiersChanged(Modifiers::NONE)));
        app.types("x");
        assert_eq!(app.text(), "x");
    }

    /// #249: on a busy app, the key that deletes a word comes with the key that selected,
    /// before the editor has done that. It still deletes only the selection.
    #[test]
    fn a_word_key_right_after_a_selecting_key_deletes_only_the_selection() {
        let jump = if cfg!(target_os = "macos") {
            Modifiers::ALT
        } else {
            Modifiers::CTRL
        };
        let mut app = App::start();
        app.types("one two three");
        app.presses(Named::Home);
        app.presses(Named::End);
        let select = with(
            Modifiers::SHIFT,
            simulator::press_key(Named::ArrowLeft, None),
        );
        let delete = with(jump, simulator::press_key(Named::Backspace, None));
        app.events(&[select, delete]);
        assert_eq!(app.text(), "one two thre");
    }

    /// #249: Ctrl+Backspace and Ctrl+Delete, with Option on macOS, delete as far as the arrow
    /// keys go with the same key held.
    #[test]
    fn a_word_is_deleted_with_the_key_that_moves_by_words() {
        let jump = if cfg!(target_os = "macos") {
            Modifiers::ALT
        } else {
            Modifiers::CTRL
        };
        let key = |key| simulator::press_key(key, None);
        let mut app = App::start();
        app.types("one two three four");
        app.holds(jump, key(Named::Backspace));
        assert_eq!(app.text(), "one two three ");
        app.presses(Named::Home);
        app.holds(jump, key(Named::Delete));
        assert_eq!(app.text(), " two three ");
        app.holds(jump, key(Named::Delete));
        assert_eq!(app.text(), " three ");
        // At the start of the text there is nothing before the caret.
        app.holds(jump, key(Named::Backspace));
        assert_eq!(app.text(), " three ");
    }

    #[test]
    fn a_click_beside_the_about_panel_only_closes_it() {
        let mut app = App::start();
        app.types("cat");
        app.event(Event::Window(window::Event::CloseRequested));
        app.clicks("About");
        app.pauses();
        app.clicks("Cancel");
        assert!(!app.shell.core.about_open());
        assert!(
            app.shell.asks_to_quit().is_some(),
            "the click was for the panel"
        );
    }

    #[test]
    fn the_caret_does_not_blink_after_opening_a_file_behind_another_window() {
        let mut app = App::start();
        app.event(Event::Window(window::Event::Unfocused));
        app.send(opened("/tmp/notes.txt", "a"));
        assert_eq!(app.next_redraw(), window::RedrawRequest::Wait);
        app.event(Event::Window(window::Event::Focused));
        assert_ne!(app.next_redraw(), window::RedrawRequest::Wait);
    }

    /// #222
    #[test]
    fn a_key_with_ctrl_cmd_or_alt_types_nothing_in_the_text() {
        let mut app = App::start();
        app.types("a");
        for key in ["1", ".", "="] {
            app.shortcut(key);
        }
        // A letter that is no shortcut, on a Russian keyboard.
        app.shortcut_at(Code::KeyE, "у");
        assert_eq!(app.text(), "a");
        app.holds(Modifiers::ALT, character("f"));
        // Option on a Mac types.
        let typed = if cfg!(target_os = "macos") { "af" } else { "a" };
        assert_eq!(app.text(), typed);
    }

    /// Keys that type two or more characters: one on an Arabic keyboard, a letter with an accent
    /// of its own, and one on a Breton keyboard.
    const TWO_LETTERS: [&str; 3] = ["\u{644}\u{627}", "q\u{303}", "c\u{2019}h"];

    /// #368
    #[test]
    fn a_key_that_types_two_letters_types_both() {
        for two in TWO_LETTERS {
            let mut app = App::start();
            app.types("a");
            app.event(character(two));
            app.holds(Modifiers::SHIFT, character(two));
            app.types("b");
            assert_eq!(app.text(), format!("a{two}{two}b"));
            app.shortcut("z");
            assert_eq!(app.text(), "", "it is all one step");
            app.types("cat");
            select(&mut app, 1..3);
            app.event(character(two));
            assert_eq!(app.text(), format!("c{two}"), "in place of a selection");
            app.shortcut("z");
            assert_eq!(app.text(), "cat");
        }
    }

    /// #368
    #[test]
    fn a_key_that_types_two_letters_types_both_in_a_field_of_the_find_bar() {
        for two in TWO_LETTERS {
            for (shortcut, field) in FIELDS {
                let mut app = App::start();
                app.shortcut(shortcut);
                app.types("a");
                app.event(character(two));
                app.types("b");
                assert_eq!(app.shell.field_text(field), format!("a{two}b"));
                app.shortcut("z");
                assert_eq!(app.shell.field_text(field), "", "one step in {field:?}");
                app.types("cat");
                app.shortcut("a");
                app.event(character(two));
                assert_eq!(app.shell.field_text(field), two, "in place of a selection");
                app.shortcut("z");
                assert_eq!(app.shell.field_text(field), "cat");
                assert_eq!(app.text(), "");
            }
        }
    }

    /// #368
    #[test]
    fn a_key_that_types_two_letters_types_nothing_where_a_letter_does_not() {
        let two = || character(TWO_LETTERS[0]);
        let mut app = App::start();
        app.types("a");
        app.holds(Modifiers::COMMAND, two());
        let dropdown = app.place_of("Language:") + Vector::new(80.0, 0.0);
        app.clicks_at(dropdown);
        app.event(two());
        app.clicks_at(dropdown);
        app.shortcut("f");
        app.holds(Modifiers::COMMAND, two());
        app.clicks("About");
        app.event(two());
        app.presses(Named::Escape);
        assert_eq!(app.shell.core.find.query, "");
        assert_eq!(app.text(), "a");
    }

    /// #368
    #[test]
    fn a_control_character_is_not_one_of_the_letters_of_a_key() {
        let mut app = App::start();
        app.event(character("\u{b4}x\r"));
        assert_eq!(app.text(), "\u{b4}x");
        // On Windows, Enter comes with an accent that still waits for its letter. One letter and
        // a control character are no word, so it stays Enter. That the accent is lost is #682.
        app.event(simulator::press_key(Named::Enter, Some("\u{b4}\r".into())));
        assert_eq!(app.text(), "\u{b4}x\n");
    }

    /// #223
    #[test]
    fn tab_types_a_tab_as_any_key_types_its_letter() {
        let mut app = App::start();
        app.types("a");
        app.presses_tab(Modifiers::NONE);
        app.types("b");
        assert_eq!(app.text(), "a\tb");
        app.shortcut("z");
        assert_eq!(app.text(), "", "it is all one step");
        app.shortcut("y");
        // In place of a selection in one line.
        app.presses(Named::Enter);
        app.types("cat");
        for _ in 0..2 {
            app.holds(
                Modifiers::SHIFT,
                simulator::press_key(Named::ArrowLeft, None),
            );
        }
        app.presses_tab(Modifiers::NONE);
        assert_eq!(app.text(), "a\tb\nc\t");
    }

    /// #223
    #[test]
    fn shift_tab_in_one_line_takes_a_level_from_that_line() {
        let mut app = App::start();
        let selected = |app: &App| app.shell.active_editor().selection();
        app.send(opened("/tmp/notes.txt", "\tone\n\t    two\n\tsix"));
        app.presses(Named::ArrowDown);
        app.presses(Named::End);
        app.presses_tab(Modifiers::SHIFT);
        assert_eq!(app.text(), "\tone\n    two\n\tsix");
        // The caret is still behind the word, and the selection stays with its text.
        let select = simulator::press_key(Named::ArrowLeft, None);
        app.holds(Modifiers::SHIFT, select.clone());
        app.presses_tab(Modifiers::SHIFT);
        assert_eq!(app.text(), "\tone\ntwo\n\tsix");
        assert_eq!(selected(&app).as_deref(), Some("o"));
        app.presses_tab(Modifiers::SHIFT);
        assert_eq!(app.text(), "\tone\ntwo\n\tsix", "nothing is left to take");
        app.holds(Modifiers::SHIFT, select);
        assert_eq!(selected(&app).as_deref(), Some("wo"));
        app.shortcut("z");
        assert_eq!(
            app.text(),
            "\tone\n    two\n\tsix",
            "each press is one step"
        );
    }

    /// #223
    #[test]
    fn tab_and_shift_tab_move_the_selected_lines_and_can_be_pressed_again() {
        // The editor ends a line at a single `\r` too, and an empty line gets no tab.
        for end in ["\n", "\r"] {
            let text = |tabs: &str| format!("{tabs}one{end}{end}{tabs}two{end}six");
            let mut app = App::start();
            app.send(opened("/tmp/notes.txt", &text("")));
            // From inside the first line to the start of the last, which stays.
            app.presses(Named::ArrowRight);
            let down = Named::ArrowDown;
            for key in [down, down, down, Named::Home] {
                app.holds(Modifiers::SHIFT, simulator::press_key(key, None));
            }
            for (held, tabs) in [
                (Modifiers::NONE, "\t"),
                (Modifiers::NONE, "\t\t"),
                (Modifiers::SHIFT, "\t"),
                (Modifiers::SHIFT, ""),
                (Modifiers::SHIFT, ""),
            ] {
                app.presses_tab(held);
                assert_eq!(app.text(), text(tabs), "after Tab with {held:?}");
                assert_eq!(app.shell.active_editor().text(), app.text());
                // The selection comes with `\n` in place of each `\r`.
                let lines = app.text().strip_suffix("six").unwrap().replace('\r', "\n");
                assert_eq!(app.shell.active_editor().selection(), Some(lines));
            }
            app.shortcut("z");
            assert_eq!(app.text(), text("\t"), "one Undo takes back one press");
        }
    }

    /// While the app is busy, several keys arrive at once.
    #[test]
    fn tab_right_after_select_all_indents_all_lines() {
        let mut app = App::start();
        app.send(opened("/tmp/notes.txt", "one\ntwo"));
        app.events(&[with(Modifiers::COMMAND, character("a")), tab()]);
        assert_eq!(app.text(), "\tone\n\ttwo");
    }

    /// #223
    #[test]
    fn tab_does_nothing_to_the_text_when_it_is_not_for_the_text() {
        type Change = fn(&mut App);
        let open_list: Change = |app| {
            let dropdown = app.place_of("Language:") + Vector::new(80.0, 0.0);
            app.clicks_at(dropdown);
        };
        let places: [(&str, Change); 5] = [
            ("the search field", |app| app.shortcut("f")),
            ("the replacement field", |app| app.shortcut("h")),
            ("the line field", |app| app.shortcut("g")),
            ("an open list", open_list),
            ("the About panel", |app| app.clicks("About")),
        ];
        for (place, go) in places {
            for select_all in [false, true] {
                let mut app = App::start();
                app.send(opened("/tmp/0.txt", "\tone\n\ttwo"));
                if select_all {
                    app.send(Message::ContextSelectAll);
                }
                go(&mut app);
                for held in [Modifiers::NONE, Modifiers::SHIFT] {
                    app.presses_tab(held);
                    assert_eq!(app.text(), "\tone\n\ttwo", "{place}");
                }
                assert!(!app.shell.core.find.query.contains('\t'), "{place}");
                assert!(!app.shell.core.find.replacement.contains('\t'), "{place}");
                assert_eq!(app.shell.goto_input, "", "{place}");
            }
        }
        // Ctrl+Tab changes tabs (#248), of which there is one here. Alt+Tab and the like are for
        // the system.
        let mut app = App::start();
        app.send(opened("/tmp/notes.txt", "\tone\n\ttwo"));
        for select_all in [false, true] {
            if select_all {
                app.send(Message::ContextSelectAll);
            }
            for held in [Modifiers::CTRL, Modifiers::ALT, Modifiers::LOGO] {
                for held in [held, held | Modifiers::SHIFT] {
                    app.presses_tab(held);
                    assert_eq!(app.text(), "\tone\n\ttwo", "with {held:?}");
                }
            }
        }
    }

    /// The text can still be edited while a question is shown.
    #[test]
    fn tab_types_a_tab_while_a_question_is_shown() {
        let mut app = App::start();
        app.send(opened("/tmp/notes.txt", "a"));
        app.send(changed_on_disk(&app));
        app.presses_tab(Modifiers::NONE);
        assert_eq!(app.text(), "\ta");
    }

    /// #225
    #[test]
    fn a_shortcut_types_nothing_into_a_field_of_the_find_bar() {
        let mut app = App::start();
        for field in ["f", "h", "g"] {
            app.shortcut(field);
            app.types("7");
            for key in ["=", "-", field, "1", "."] {
                app.shortcut(key);
            }
        }
        assert_eq!(app.shell.core.find.query, "7");
        assert_eq!(app.shell.core.find.replacement, "7");
        assert_eq!(app.shell.goto_input, "7");
        assert_eq!(app.text(), "");
    }

    #[test]
    fn a_shortcut_works_once_whatever_is_open() {
        let mut app = App::start();
        app.send(opened("/tmp/notes.txt", "a cat"));
        let dropdown = app.place_of("Language:") + Vector::new(80.0, 0.0);
        let size = app.shell.core.preferences().font_size;
        let zooms = |app: &mut App, when: &str| {
            app.shortcut("=");
            assert_eq!(app.shell.core.preferences().font_size, size + 1, "{when}");
            app.shortcut("0");
            assert_eq!(app.shell.core.preferences().font_size, size, "{when}");
        };
        zooms(&mut app, "at the start");
        app.clicks_at(dropdown);
        zooms(&mut app, "with a list open");
        app.clicks_at(dropdown);
        app.send(Message::ContextMenuOpened(Point::ORIGIN));
        zooms(&mut app, "with a menu open");
        app.send(Message::MenusDismissed);
        app.shortcut("f");
        zooms(&mut app, "in a field");
        app.send(changed_on_disk(&app));
        zooms(&mut app, "with a question");
        app.clicks("About");
        app.presses(Named::Escape);
        assert!(!app.shell.core.about_open());
        assert!(app.shell.core.find.open, "one Escape closes one thing");
        app.presses(Named::Escape);
        assert!(!app.shell.core.find.open);
    }

    /// #367. With Num Lock on, iced hands over Insert as the key and 0 as what it types.
    #[test]
    fn ctrl_and_0_on_the_number_pad_bring_the_normal_size_back() {
        let mut app = App::start();
        let size = app.shell.core.preferences().font_size;
        app.shortcut("=");
        assert_ne!(app.shell.core.preferences().font_size, size);
        app.holds(
            Modifiers::COMMAND,
            Event::Keyboard(KeyEvent::KeyPressed {
                key: Key::Named(Named::Insert),
                modified_key: Key::Character("0".into()),
                physical_key: Physical::Code(Code::Numpad0),
                location: iced::keyboard::Location::Numpad,
                modifiers: Modifiers::NONE,
                text: Some("0".into()),
                repeat: false,
            }),
        );
        assert_eq!(app.shell.core.preferences().font_size, size);
        assert_eq!(app.text(), "");
    }

    /// #432
    #[test]
    fn what_is_typed_right_after_a_shortcut_goes_to_where_the_caret_is_then() {
        let escape = simulator::press_key(Named::Escape, None);
        let word = Event::InputMethod(input_method::Event::Commit("dög".into()));
        let mut app = App::start();
        app.types("cow");
        app.events(&[ctrl("g"), character("1"), ctrl("f"), character("a")]);
        assert_eq!(app.shell.goto_input, "1");
        assert_eq!(app.shell.core.find.query, "a");
        // If the shortcut does something to the text in the field, that comes first.
        app.events(&[ctrl("f"), character("d")]);
        app.types("og");
        let query = &app.shell.core.find.query;
        assert!(query.ends_with("dog"), "{query}");
        app.events(&[ctrl("h"), word]);
        assert_eq!(app.shell.core.find.replacement, "dög");
        app.events(&[ctrl("z"), character("x")]);
        assert_eq!(app.shell.core.find.replacement, "x");
        assert_eq!(app.text(), "cow");
        app.events(&[escape, character("!")]);
        assert_eq!(app.text(), "cow!");
        let mut events = vec![ctrl("f")];
        events.extend(click_at(IN_THE_TEXT).chain([character("?")]));
        app.events(&events);
        assert_eq!(app.text(), "cow!?");
        app.shortcut("f");
        app.events(&[ctrl("n"), character("n")]);
        assert_eq!(app.text(), "n");
    }

    /// #432
    #[test]
    fn what_is_typed_right_after_a_click_goes_to_where_the_caret_is_then() {
        let mut app = App::start();
        app.types("cat");
        app.clicks_and("About", &[with(Modifiers::COMMAND, character("n"))]);
        assert!(app.shell.core.about_open());
        assert_eq!(app.shell.core.docs.len(), 1);
        app.clicks_and("Close", &[character("s")]);
        assert_eq!(app.text(), "cats");
        // Beside the panel, pressing the button is enough to close it.
        app.clicks("About");
        let press = Event::Mouse(ButtonPressed(Button::Left));
        app.events(&[moved(IN_THE_TEXT), press, character("!")]);
        assert_eq!(app.text(), "cats!");
        let word = Event::InputMethod(input_method::Event::Commit("a".into()));
        app.clicks_and("Find", &[word]);
        assert_eq!(app.shell.core.find.query, "a");
        assert_eq!(app.text(), "cats!");
        // The second click closes the bar again, after the letter.
        let mut app = App::start();
        let mut events = vec![character("b")];
        events.extend(simulator::click());
        app.clicks_and("Find", &events);
        assert_eq!(app.shell.core.find.query, "b");
        assert!(!app.shell.core.find.open);
        // A tap is a click too.
        let mut app = App::start();
        let tap = tap(app.place_of("Find"));
        app.events(&[&tap[..], &[character("c")]].concat());
        assert_eq!(app.shell.core.find.query, "c");
    }

    /// #432. The list keeps the click on one of its entries for itself, and the pointer.
    #[test]
    fn what_is_typed_right_after_a_choice_from_a_list_goes_into_the_text() {
        let mut app = App::start();
        let dropdown = app.place_of("Language:") + Vector::new(80.0, 0.0);
        app.clicks_at(dropdown);
        let entry = dropdown + Vector::new(0.0, 80.0);
        assert!(
            app.messages(&[moved(entry)]).is_empty(),
            "the text is below"
        );
        let click = simulator::click().chain([character("a"), character("b")]);
        let messages = app.messages(&click.collect::<Vec<_>>());
        // The list is closed when the button is let go, and the text hears of that.
        assert!(
            matches!(messages[..], [Message::SetLanguage(_)]),
            "{messages:?}"
        );
        app.carry_out(messages);
        app.draws();
        assert_eq!(app.text(), "ab");
    }

    /// #432. No message tells that a click has opened or closed a list.
    #[test]
    fn what_is_typed_right_after_a_click_on_a_dropdown_goes_where_it_does_later() {
        for (beside, button) in [
            (false, Button::Left),
            (true, Button::Left),
            (true, Button::Right),
        ] {
            let mut app = App::start();
            app.types("abc");
            app.shortcut("a");
            let dropdown = app.dropdown();
            let opens = click_at(dropdown).chain([character("x")]);
            app.events(&opens.collect::<Vec<_>>());
            assert_eq!(app.text(), "abc", "the list is open");
            let press = Event::Mouse(ButtonPressed(button));
            let place = if beside { BESIDE_THE_BUTTONS } else { dropdown };
            app.events(&[moved(place), press, character("d")]);
            assert_eq!(app.text(), "d", "the {button:?} button closes the list");
        }
    }

    /// #432. A line that has just changed has no place on the screen until the next frame,
    /// so the click went to a line above it.
    #[test]
    fn a_click_right_after_a_key_goes_to_the_place_that_the_key_has_left() {
        for (keys, text) in [
            (vec![character("a")], "one\ntwoa!"),
            (vec![ctrl("z")], "one\n!"),
            (
                vec![Event::InputMethod(input_method::Event::Commit("é".into()))],
                "one\ntwoé!",
            ),
        ] {
            let mut app = App::start();
            app.types("one");
            app.presses(Named::Enter);
            app.types("two");
            let click = click_at(IN_THE_TEXT).chain([character("!")]);
            app.events(&keys.into_iter().chain(click).collect::<Vec<_>>());
            assert_eq!(app.text(), text);
        }
        // A tap on a button that the key has brought.
        let mut app = App::start();
        app.shortcut("f");
        let tap = tap(app.place_of("Aa"));
        let mut app = App::start();
        app.events(&[&[ctrl("f")], &tap[..]].concat());
        assert!(app.shell.core.find.options.case_sensitive);
    }

    /// #432. Nothing is drawn after such a click, so the key must not wait for that.
    #[test]
    fn what_is_typed_right_after_a_click_that_does_nothing_is_typed_at_once() {
        let mut app = App::start();
        let mut events: Vec<_> = click_at(BESIDE_THE_BUTTONS).collect();
        assert!(app.messages(&events).is_empty());
        events.push(character("a"));
        app.events(&events);
        assert_eq!(app.text(), "a");
    }

    /// With 20,000 lines, 100 steps of zooming took 7 s when each of them was drawn (debug
    /// build).
    #[test]
    fn a_shortcut_that_is_held_does_not_wait_for_each_step_to_be_drawn() {
        let f3 = simulator::press_key(Named::F3, None);
        let back = with(Modifiers::SHIFT, f3.clone());
        for press in [
            ctrl("="),
            ctrl("-"),
            ctrl("0"),
            ctrl("z"),
            ctrl("y"),
            f3,
            back,
        ] {
            assert_eq!(App::start().messages(&vec![press; 9]).len(), 9);
        }
    }

    /// #432. iced only says where the pointer is after everything that has arrived, and by
    /// the time a click has waited, the pointer can be somewhere else again.
    #[test]
    fn a_click_or_a_drag_counts_where_it_was_made() {
        let word = "o".repeat(100);
        let text = format!("{word}\ntwo\nsix");
        // Do that, alone and right after a key that makes it wait, and go away. `at_once` is
        // how many events arrive together. A frame comes only at the end.
        let after = |does: &[Event], at_once: usize| {
            let key = simulator::press_key(Named::Home, None);
            [vec![], vec![key]].map(|before| {
                let mut app = App::start();
                app.send(opened("/tmp/notes.txt", &text));
                let events = [&before, does, &[moved(BESIDE_THE_BUTTONS)]].concat();
                for events in events.chunks(at_once) {
                    app.arrives(events);
                }
                app.draws();
                app
            })
        };
        let selected = |app: App| app.shell.active_editor().selection();
        let click: Vec<_> = click_at(IN_THE_TEXT).collect();
        let tap = tap(App::start().place_of("Find"));
        let drag = drag(Button::Left, IN_THE_TEXT, IN_THE_FIRST_LINE);
        for at_once in [2, 3, 9] {
            for mut app in after(&click, at_once) {
                app.types("!");
                assert_eq!(app.text(), format!("{text}!"), "{at_once} at once");
            }
            for app in after(&tap, at_once) {
                assert!(app.shell.core.find.open, "{at_once} at once");
            }
            for app in after(&drag, at_once) {
                let selected = selected(app).expect("a drag selects");
                assert!(
                    selected.ends_with("o\ntwo\nsix"),
                    "{selected}, {at_once} at once"
                );
            }
        }
        let twice = click_at(IN_THE_FIRST_LINE).chain(simulator::click());
        for app in after(&twice.collect::<Vec<_>>(), 9) {
            assert_eq!(selected(app).as_ref(), Some(&word), "a double click");
        }
        // Outside the window there is nothing to click on.
        let mut app = App::start();
        app.types("cat");
        app.presses(Named::Home);
        app.events(&[moved(IN_THE_TEXT), Event::Mouse(CursorLeft)]);
        app.events(&simulator::click().collect::<Vec<_>>());
        app.types("s");
        assert_eq!(app.text(), "scat");
        // With another scale of the screen, the pointer is at another place without moving.
        app.event(moved(BESIDE_THE_BUTTONS));
        app.event(Event::Window(window::Event::Rescaled(2.0)));
        app.cursor = Cursor::Available(IN_THE_TEXT);
        app.events(&simulator::click().collect::<Vec<_>>());
        app.types("s");
        assert_eq!(app.text(), "scats");
    }

    /// #358. The text holds `\n`, and what goes to the clipboard is what the system expects.
    #[test]
    fn ctrl_c_and_ctrl_x_copy_the_line_breaks_of_the_system() {
        let lines = if cfg!(windows) {
            "one\r\ntwo"
        } else {
            "one\ntwo"
        };
        for key in ["c", "x"] {
            let mut app = App::start();
            app.clipboard.0 = "one\ntwo".into();
            app.events(&[ctrl("v"), ctrl("a"), ctrl(key)]);
            assert_eq!(app.clipboard.0, lines, "Ctrl+{key}");
        }
    }

    /// #432. They take what is selected at once, so they have to wait for every message.
    #[test]
    fn ctrl_c_and_ctrl_x_take_what_the_keys_before_them_have_selected() {
        let shift_left = with(
            Modifiers::SHIFT,
            simulator::press_key(Named::ArrowLeft, None),
        );
        let russian_x = with(Modifiers::COMMAND, at_key(Code::KeyX, "ч"));
        let press = Event::Mouse(ButtonPressed(Button::Left));
        let start = |events: &[Event]| {
            let mut app = App::start();
            app.types("one two");
            app.event(shift_left.clone());
            app.events(events);
            (app.text().to_string(), app.clipboard.0)
        };
        for (events, text, copied) in [
            (vec![ctrl("a"), ctrl("x")], "", "one two"),
            (vec![ctrl("a"), russian_x], "", "one two"),
            (vec![ctrl("a"), ctrl("c")], "one two", "one two"),
            (vec![shift_left.clone(), ctrl("c")], "one two", "wo"),
            (vec![character("a"), ctrl("c")], "one twa", ""),
            (vec![ctrl("x"), ctrl("x")], "one tw", "o"),
            (
                vec![ctrl("a"), ctrl("x"), ctrl("v"), ctrl("v")],
                "one twoone two",
                "one two",
            ),
            (
                vec![
                    moved(IN_THE_TEXT),
                    press,
                    moved(IN_THE_FIRST_LINE),
                    ctrl("c"),
                ],
                "one two",
                "",
            ),
        ] {
            let got = start(&events);
            assert_eq!(got, (text.into(), copied.into()), "{events:?}");
        }
        // The end of a drag that has begun before.
        let mut app = App::start();
        app.types("one two");
        let at_the_start = Point::new(0.0, IN_THE_FIRST_LINE.y);
        let [from, press, to, _] = drag(Button::Left, IN_THE_TEXT, at_the_start);
        app.events(&[from, press]);
        app.events(&[to, ctrl("c")]);
        assert_eq!(app.clipboard.0, "one two");
    }

    /// #432. The window was asked to close before the letter was in the text, and closed
    /// without a question.
    #[test]
    fn closing_the_window_asks_about_what_was_typed_right_before() {
        let close = || Event::Window(window::Event::CloseRequested);
        let click: Vec<_> = click_at(IN_THE_TEXT).collect();
        for before in [vec![], vec![ctrl("n")], vec![ctrl("n"); 9], click] {
            let mut app = App::start();
            let events = [before, vec![character("a"), close()]].concat();
            app.events(&events);
            assert_eq!(app.text(), "a", "{events:?}");
            let asked = app.shell.asks_to_quit().map(|ids| ids.len());
            assert_eq!(asked, Some(1), "{events:?}");
        }
    }

    /// Regression (#448). The letter and the click arrive while the window still says
    /// "1 unsaved document.", and that one may be saved at the same moment.
    #[test]
    fn discard_all_right_after_a_letter_in_another_tab_asks_again() {
        for is_saved in [false, true] {
            let mut app = App::start();
            app.send(opened("/tmp/notes.txt", "cat"));
            app.types("a");
            let id = app.shell.core.active_doc().id;
            let content = app.text().to_owned();
            let _ = app
                .shell
                .update(Message::Core(core::Message::SaveRequested));
            app.event(ctrl("n"));
            app.event(Event::Window(window::Event::CloseRequested));
            app.pauses();
            let place = app.place_of("Discard all");
            let events: Vec<_> = [character("x")]
                .into_iter()
                .chain(click_at(place))
                .collect();
            let mut messages = app.messages(&events);
            if is_saved {
                messages.push(Message::Saved {
                    id,
                    path: "/tmp/notes.txt".into(),
                    content: content.into(),
                    encoding: Default::default(),
                    result: Ok(read_as("").expect("a text").0),
                });
            }
            app.carry_out(messages);
            app.draws();
            let asked = app.shell.asks_to_quit().map(|ids| ids.len());
            assert_eq!(asked, Some(if is_saved { 1 } else { 2 }), "{is_saved}");
            // The next answer is about all that is unsaved.
            app.pauses();
            app.clicks_at(place);
            assert_eq!(app.shell.asks_to_quit(), None);
        }
    }

    /// #448. A letter in the document that was counted leaves the answer as it was.
    #[test]
    fn discard_all_right_after_a_letter_in_the_same_tab_quits() {
        let mut app = App::start();
        app.types("cat");
        app.event(Event::Window(window::Event::CloseRequested));
        app.pauses();
        let place = app.place_of("Discard all");
        let mut events = vec![character("x")];
        events.extend(click_at(place));
        app.events(&events);
        assert_eq!(app.text(), "catx");
        assert_eq!(app.shell.asks_to_quit(), None);
    }

    /// #448. The click on "Discard all" waits for the letter, and then for the click on "Wrap".
    #[test]
    fn discard_all_that_waits_twice_is_about_what_the_window_said_first() {
        let mut app = App::start();
        app.types("a");
        app.event(ctrl("n"));
        app.event(Event::Window(window::Event::CloseRequested));
        app.pauses();
        let mut events = vec![character("x")];
        events.extend(click_at(app.place_of("Wrap")));
        events.push(character("y"));
        events.extend(click_at(app.place_of("Discard all")));
        app.events(&events);
        app.draws();
        assert_eq!(app.text(), "xy");
        let asked = app.shell.asks_to_quit().map(|ids| ids.len());
        assert_eq!(asked, Some(2));
    }

    /// #448. A click from before there was a question is no answer to it.
    #[test]
    fn a_click_right_after_ctrl_q_does_not_discard_anything() {
        let mut app = App::start();
        app.types("cat");
        app.event(Event::Window(window::Event::CloseRequested));
        let place = app.place_of("Discard all");
        app.pauses();
        app.clicks("Cancel");
        let mut events = vec![ctrl("q")];
        events.extend(click_at(place));
        app.events(&events);
        assert!(app.shell.asks_to_quit().is_some());
    }

    /// #432. Dropping a file that is open goes to its tab, and a new size of the window
    /// closes the menu.
    #[test]
    fn what_the_window_reports_keeps_its_place_between_the_keys() {
        let mut app = App::start();
        app.send(opened("/tmp/notes.txt", "abc"));
        let dropped = Event::Window(window::Event::FileDropped("/tmp/notes.txt".into()));
        app.events(&[ctrl("n"), character("a"), dropped.clone()]);
        assert_eq!(app.text(), "abc");
        assert_eq!(app.shell.core.docs.last().unwrap().content(), "a");
        // Another tab in front takes the keyboard away from the search field.
        app.shortcut("n");
        app.shortcut("f");
        app.events(&[dropped, character("d")]);
        assert_eq!(app.text(), "dabc");

        let mut app = App::start();
        app.send(Message::ContextMenuOpened(Point::ORIGIN));
        let resized = Event::Window(window::Event::Resized(SIZE));
        app.events(&[resized, character("a")]);
        assert_eq!(app.text(), "a");
    }

    /// The second click must not hit what was behind the button.
    #[test]
    fn a_double_click_goes_to_what_was_there() {
        let twice = [simulator::click(), simulator::click()].map(Vec::from_iter);
        let twice = twice.concat();
        for clicks in [as_on_x11(&twice), twice] {
            let mut app = App::start();
            app.types("cat");
            app.presses(Named::Home);
            app.clicks("About");
            app.event(moved(app.place_of("Close")));
            app.events(&clicks);
            app.types("s");
            assert_eq!(app.text(), "scat", "{clicks:?}");
        }
    }

    /// #432
    #[test]
    fn a_click_right_after_another_one_goes_to_what_is_there_then() {
        let start = || {
            let mut app = App::start();
            app.types("one two");
            app.shortcut("a");
            app
        };
        let about = || {
            let mut app = start();
            app.clicks("About");
            app
        };
        // The second one closes the panel, takes the caret out of the field, and is for the
        // text again.
        for (on, start) in [
            ("About", &start as &dyn Fn() -> App),
            ("Find", &start),
            ("Close", &about),
        ] {
            let clicks = click_at(start().place_of(on)).chain(click_at(IN_THE_TEXT));
            let events: Vec<_> = clicks.chain(["a", "b"].map(character)).collect();
            for events in [as_on_x11(&events), events] {
                assert_eq!(
                    busy(start, &events),
                    idle(start, &events),
                    "{on}: {events:?}"
                );
            }
        }
        // With another button it is no double-click, and opens the menu of the text.
        let mut app = about();
        let press = Event::Mouse(ButtonPressed(Button::Right));
        app.clicks_and("Close", &[press]);
        assert!(app.shell.context_menu.is_some());
    }

    /// #432 and #335. iced gives an open list or menu all that has arrived before anything
    /// else gets it, and tells it where the pointer is after that.
    #[test]
    fn a_click_in_an_open_menu_keeps_its_place_and_its_turn() {
        let text = || {
            let mut app = App::start();
            app.types("one two");
            app.shortcut("a");
            app
        };
        let menu = || {
            let mut app = text();
            app.event(moved(IN_THE_TEXT));
            app.event(Event::Mouse(ButtonPressed(Button::Right)));
            app
        };
        let list = || {
            let mut app = text();
            app.clicks_at(app.dropdown());
            app
        };
        let in_the_list = list().dropdown() + Vector::new(0.0, 80.0);
        let beside = IN_THE_TEXT + Vector::new(200.0, 0.0);
        let mut in_the_menu = vec![beside];
        let entries = ["Cut", "Copy", "Paste", "Select All"];
        in_the_menu.extend(entries.map(|entry| menu().menu_entry(entry)));

        let click = |at| click_at(at).collect::<Vec<_>>();
        let letter = [character("a")];
        let keys = [character("x"), simulator::press_key(Named::Backspace, None)];
        for (start, places) in [
            (&menu as &dyn Fn() -> App, &in_the_menu),
            (&list, &vec![beside, in_the_list]),
        ] {
            for (n, &place) in places.iter().enumerate() {
                let next = places[(n + 1) % places.len()];
                for events in [
                    [&keys, &click(place)[..], &letter].concat(),
                    [&[ctrl("z")], &click(place)[..], &letter].concat(),
                    [click(place), click(IN_THE_FIRST_LINE), letter.to_vec()].concat(),
                    [&click(place)[..], &[moved(next)]].concat(),
                ] {
                    assert_eq!(busy(start, &events), idle(start, &events), "{events:?}");
                }
            }
        }
        // The menu or the list opens with the click before.
        let [from, press, ..] = drag(Button::Right, IN_THE_TEXT, IN_THE_TEXT);
        for (opens, then) in [
            (vec![from, press], in_the_menu[1]),
            (click(list().dropdown()), in_the_list),
        ] {
            let events = [opens, click(then), letter.to_vec()].concat();
            assert_eq!(busy(&text, &events), idle(&text, &events), "{events:?}");
        }
        // A double-click pastes once.
        let paste = click(in_the_menu[3]);
        let messages = menu().messages(&[paste.clone(), paste].concat());
        let pastes = messages
            .iter()
            .filter(|m| matches!(m, Message::ContextPaste(_)));
        assert_eq!(pastes.count(), 1, "{messages:?}");
    }

    /// #525. The clipboard was read in the background, and the `x` overtook it.
    #[test]
    fn what_is_typed_right_after_paste_in_the_menu_comes_after_the_pasted_text() {
        let mut app = App::start();
        app.types("start ");
        app.clipboard = Copied("END".to_owned(), Cell::default());
        app.event(moved(IN_THE_TEXT));
        app.event(Event::Mouse(ButtonPressed(Button::Right)));
        let paste = click_at(app.menu_entry("Paste"));
        app.events(&paste.chain([character("x")]).collect::<Vec<_>>());
        assert_eq!(app.text(), "start ENDx");
        // Each time, the app can stand still until another program answers.
        assert_eq!(app.clipboard.1.get(), 1, "the clipboard is read once");
    }

    /// #529. The second click closed the tab that had taken the place.
    #[test]
    fn a_double_click_on_the_close_button_of_a_tab_closes_one_tab() {
        let names = ["one.txt", "two.txt", "six.txt"];
        for (n, name) in names.into_iter().enumerate() {
            let mut app = App::start();
            for name in names {
                app.send(opened(&format!("/tmp/{name}"), ""));
            }
            // The first `×` is the one of `one.txt`, and the names are equally long.
            let close = app.place_of("\u{00d7}") + (app.place_of(name) - app.place_of("one.txt"));
            let clicks: Vec<_> = click_at(close).chain(simulator::click()).collect();
            app.arrives(&clicks);
            let open = app.shell.core.docs.iter().map(|doc| doc.title());
            let mut left = names.to_vec();
            left.remove(n);
            assert_eq!(open.collect::<Vec<_>>(), left);
        }
    }

    /// #335. The other tab was closed.
    #[test]
    fn a_click_on_a_tab_is_none_on_the_one_that_the_pointer_goes_to() {
        let mut app = App::start();
        app.send(opened("/tmp/one.txt", "one"));
        app.send(opened("/tmp/two.txt", "two"));
        let [one, two] = ["one.txt", "two.txt"].map(|name| app.place_of(name));
        // The first `×` is the one of `one.txt`.
        let close_two = app.place_of("\u{00d7}") + (two - one);
        app.clicks_and("one.txt", &[moved(close_two)]);
        assert_eq!((app.shell.core.docs.len(), app.text()), (2, "one"));
    }

    #[test]
    fn the_pointer_is_where_the_finger_is() {
        let (id, position) = (touch::Finger(0), IN_THE_TEXT);
        for event in [
            touch::Event::FingerPressed { id, position },
            touch::Event::FingerMoved { id, position },
            touch::Event::FingerLifted { id, position },
            touch::Event::FingerLost { id, position },
        ] {
            let at = follow(Some(BESIDE_THE_BUTTONS), &Event::Touch(event));
            assert_eq!(at, Some(IN_THE_TEXT), "{event:?}");
        }
    }

    /// Switched off for a moment, it would lose the word that is being put together.
    #[test]
    fn an_input_method_stays_on_while_keys_wait() {
        let mut app = App::start();
        app.arrives(&vec![[ctrl("n"), character("a")]; 5].concat());
        for _ in 0..5 {
            let mut messages = Vec::new();
            let frame = app.frame();
            let (state, _) = app.widgets(&[frame], &mut messages);
            let State::Updated { input_method, .. } = state else {
                panic!("a frame changes nothing on the screen");
            };
            assert!(matches!(input_method, InputMethod::Enabled { .. }));
            app.carry_out(messages);
        }
        assert_eq!(app.text(), "a");
    }

    /// iced leaves an open menu out of a frame in which something in it was pressed.
    #[test]
    fn an_open_menu_stays_on_the_screen_after_a_click_in_it_has_waited() {
        let mut app = App::start();
        app.event(moved(IN_THE_TEXT));
        app.event(Event::Mouse(ButtonPressed(Button::Right)));
        let on_copy = app.menu_entry("Copy");
        let label = on_copy - Vector::new(70.0, 0.0);
        let text = app.pixels_at(label + Vector::new(300.0, 0.0));
        assert!(app.pixels_at(label) != text);
        // The button is still held down.
        let press = Event::Mouse(ButtonPressed(Button::Left));
        app.arrives(&[ctrl("0"), moved(on_copy), press]);
        assert!(app.pixels_at(label) != text, "the menu is gone");
    }

    /// The wheel stops at the first line, but only once the text is laid out again. Until
    /// then a click went to a line above, and a letter did not bring the caret back (#527).
    #[test]
    fn what_comes_right_after_the_wheel_is_for_the_view_that_it_leaves() {
        let start = || {
            let mut app = App::start();
            app.send(opened("/tmp/notes.txt", &"a\n".repeat(200)));
            app
        };
        let wheel = |y| {
            let delta = iced::mouse::ScrollDelta::Lines { x: 0.0, y };
            Event::Mouse(iced::mouse::Event::WheelScrolled { delta })
        };
        let events = [moved(IN_THE_TEXT), wheel(1.0)].into_iter();
        let events: Vec<_> = events.chain(simulator::click()).collect();
        assert_eq!(busy(&start, &events), idle(&start, &events));

        let events = [moved(IN_THE_TEXT), wheel(-30.0), character("x")];
        let after = [true, false].map(|at_once| {
            let mut app = start();
            // The caret in the second line.
            app.clicks_at(IN_THE_FIRST_LINE + Vector::new(0.0, 25.0));
            for events in events.chunks(if at_once { events.len() } else { 1 }) {
                app.events(events);
            }
            // One more click shows which lines are in view.
            app.clicks_at(IN_THE_TEXT);
            state_of(&mut app)
        });
        assert_eq!(after[0], after[1]);
    }

    /// What has waited is given out together with a frame. That must not use up what it asks of
    /// the next one: to show a caret that stays where it is (#284), and not to follow a click
    /// sideways (#229).
    #[test]
    fn what_has_waited_moves_the_view_as_it_does_in_an_idle_app() {
        let named = |key| simulator::press_key(key, None);
        let to_the_end = vec![
            with(Modifiers::COMMAND, character("a")),
            named(Named::ArrowRight),
        ];
        let wheel = |y| {
            let delta = iced::mouse::ScrollDelta::Lines { x: 0.0, y };
            Event::Mouse(iced::mouse::Event::WheelScrolled { delta })
        };
        let in_the_second_line = IN_THE_FIRST_LINE + Vector::new(0.0, 25.0);
        let click = click_at(in_the_second_line).collect::<Vec<_>>();
        let many = "a\n".repeat(200);
        let long = "0123456789".repeat(60);
        let long = format!("{long}\nshort\n{long}\n");
        for (text, before, events) in [
            (&many, to_the_end, vec![wheel(30.0), named(Named::Delete)]),
            (&many, vec![], vec![wheel(-30.0), named(Named::Backspace)]),
            (
                &long,
                vec![named(Named::End)],
                [vec![named(Named::ArrowLeft)], click].concat(),
            ),
        ] {
            let [busy, idle] = [events.len(), 1].map(|at_once| {
                let mut app = App::start();
                app.send(opened("/tmp/notes.txt", text));
                app.event(moved(IN_THE_TEXT));
                before.iter().for_each(|event| app.event(event.clone()));
                events.chunks(at_once).for_each(|events| app.events(events));
                app.draws();
                // One more click tells which part of the text is in view.
                app.clicks_at(IN_THE_FIRST_LINE);
                app.shell.active_editor().cursor()
            });
            assert_eq!(busy, idle, "{before:?}, then {events:?}");
        }
    }

    /// #526. What the shell asks for the search field comes when the bar is closed again.
    #[test]
    fn typing_goes_where_it_should_after_a_double_click_on_find() {
        let start = || {
            let mut app = App::start();
            app.types("cat");
            app.event(moved(app.place_of("Find")));
            app
        };
        let click = simulator::click().collect::<Vec<_>>();
        let [from, press, ..] = drag(Button::Right, IN_THE_TEXT, IN_THE_TEXT);
        for (what, then) in [
            ("nothing", vec![]),
            ("the bar once more", click.clone()),
            ("the right-click menu", vec![from, press]),
            (
                "a question",
                vec![Event::Window(window::Event::CloseRequested)],
            ),
        ] {
            let events = [click.clone(), click.clone(), then].concat();
            assert_eq!(busy(&start, &events), idle(&start, &events), "{what}");
        }
    }

    /// The shortcut for each field of the find bar.
    const FIELDS: [(&str, FindField); 3] = [
        ("f", FindField::Find),
        ("h", FindField::Replace),
        ("g", FindField::GoTo),
    ];

    /// #544. The text does not hear of a tap, and went on typing too.
    #[test]
    fn a_tap_on_a_field_takes_the_keyboard_from_the_text() {
        for (shortcut, field) in FIELDS {
            let mut app = App::start();
            app.shortcut(shortcut);
            app.clicks_at(IN_THE_TEXT);
            app.types("a");
            app.events(&tap(app.place_of(field.id())));
            app.types("b");
            assert_eq!(app.shell.field_text(field), "b", "{field:?}");
            assert_eq!(app.text(), "a", "{field:?}");
        }
    }

    /// #530. iced's field went on with the drag, looked for the word where it had been, and
    /// panicked if the text did not reach that far any more. Otherwise it selected something.
    #[test]
    fn a_key_that_changes_a_field_ends_the_drag_there() {
        type Key = fn(&mut App);
        let keys: [(&str, Key, &str); 8] = [
            ("Delete", |app| app.presses(Named::Delete), "a !"),
            ("Backspace", |app| app.presses(Named::Backspace), "a !"),
            ("a letter", |app| app.types("c"), "a c!"),
            ("Ctrl+X", |app| app.shortcut("x"), "a !"),
            (
                "Ctrl+V",
                |app| {
                    app.clipboard.0 = "c".into();
                    app.shortcut("v");
                },
                "a c!",
            ),
            ("an input method", |app| app.event(key(14)), "a é!"),
            // The first letter took the place of what was there, as a step of its own.
            ("Ctrl+Z", |app| app.shortcut("z"), "a!"),
            ("Enter", |app| app.presses(Named::Enter), "a !"),
        ];
        for finger in [false, true] {
            for (shortcut, field) in FIELDS {
                let mut app = App::start();
                for (n, (what, press, expected)) in keys.iter().enumerate() {
                    app.shortcut(shortcut);
                    app.types("a bb");
                    // Behind the text, so this selects the last word. At the same place, the
                    // next one would go on with this one.
                    let end = app.place_of(field.id()) + Vector::new((n % 2) as f32 * 8.0, 0.0);
                    app.events(&double_click_held(finger, end));
                    press(&mut app);
                    let [_, to_the_left, let_go] = pointer(finger, end - Vector::new(90.0, 0.0));
                    app.event(to_the_left);
                    app.event(let_go);
                    app.types("!");
                    let text = app.shell.field_text(field);
                    assert_eq!(text, *expected, "{what} in {field:?}, finger: {finger}");
                }
            }
        }
    }

    /// #530. The key is for the text here, and the shell then changes the field.
    #[test]
    fn a_word_taken_over_during_a_drag_in_the_field_ends_it() {
        let mut app = App::start();
        app.shortcut("f");
        app.types("cat dog");
        let end = app.place_of(FindField::Find.id());
        app.events(&double_click_held(false, end));
        // It has taken a while to open.
        app.send(opened("/tmp/notes.txt", "a"));
        app.shortcut("a");
        app.shortcut("f");
        app.event(moved(end - Vector::new(90.0, 0.0)));
        assert_eq!(app.shell.core.find.query, "a");
        app.types("b");
        assert_eq!(app.shell.core.find.query, "b");
    }

    /// #530. For the field, the first finger or the left button is still down. A press before
    /// the drag can have given the keyboard to the text.
    #[test]
    fn a_drag_in_a_field_ends_with_a_key_also_after_a_press_somewhere_else() {
        let second = Event::Touch(touch::Event::FingerPressed {
            id: touch::Finger(1),
            position: BESIDE_THE_BUTTONS,
        });
        // On the way there the pointer selects nothing more in the field.
        let to_the_right = IN_THE_TEXT + Vector::new(400.0, 0.0);
        let right_click = drag(Button::Right, to_the_right, to_the_right).to_vec();
        for (finger, before, after, expected) in [
            // This puts the caret at the end.
            (true, vec![], vec![second], "cat do!"),
            // This opens a menu in front of all else.
            (false, vec![], right_click, "cat !"),
            (true, click_at(IN_THE_TEXT).collect(), vec![], "cat !"),
        ] {
            let mut app = App::start();
            app.shortcut("f");
            app.types("cat dog");
            app.events(&before);
            let end = app.place_of(FindField::Find.id());
            app.events(&double_click_held(finger, end));
            app.events(&after);
            app.presses(Named::Backspace);
            app.event(pointer(finger, end - Vector::new(90.0, 0.0))[1].clone());
            app.types("!");
            assert_eq!(app.shell.core.find.query, expected, "finger: {finger}");
        }
    }

    /// The widgets see the button let go, and one of them may be a button that is held.
    #[test]
    fn a_key_that_ends_a_drag_in_a_field_clicks_nothing() {
        let mut app = App::start();
        app.shortcut("f");
        app.clicks("About");
        let link = app.place_of("License");
        app.events(&[moved(link), Event::Mouse(ButtonPressed(Button::Left))]);
        let sent = app.messages(&[simulator::press_key(Named::Escape, None)]);
        assert!(matches!(sent[..], [Message::Escape]), "{sent:?}");

        // The same with a menu in front, where a finger is on an entry.
        let mut app = App::start();
        app.shortcut("f");
        app.types("cat dog");
        let end = app.place_of(FindField::Find.id());
        app.events(&double_click_held(false, end));
        let to_the_right = IN_THE_TEXT + Vector::new(400.0, 0.0);
        let [there, right, ..] = drag(Button::Right, to_the_right, to_the_right);
        app.events(&[there, right]);
        let [press, ..] = pointer(true, app.menu_entry("Select All"));
        app.event(press);
        // With a modifier, the key leaves the menu open.
        let erase = simulator::press_key(Named::Backspace, None);
        app.holds(Modifiers::COMMAND, erase);
        assert!(app.shell.context_menu.is_some(), "nothing was chosen");
        app.event(moved(end - Vector::new(90.0, 0.0)));
        app.types("!");
        assert_eq!(app.shell.core.find.query, "cat !");
    }

    /// Many press Ctrl for Ctrl+C a little before they let go of the button.
    #[test]
    fn a_key_that_changes_nothing_leaves_a_drag_in_a_field_alone() {
        let mut app = App::start();
        app.shortcut("f");
        app.types("cat dog");
        let end = app.place_of(FindField::Find.id());
        app.events(&double_click_held(false, end));
        app.event(simulator::press_key(Named::Control, None));
        app.shortcut("c");
        assert_eq!(app.clipboard.0, "dog");
        app.event(moved(end - Vector::new(90.0, 0.0)));
        app.shortcut("c");
        assert_eq!(app.clipboard.0, "cat dog");
    }

    /// Our own text area keeps no number that could be behind the end.
    #[test]
    fn a_drag_in_the_text_goes_on_after_a_letter() {
        let mut app = App::start();
        app.types("one two");
        let [press, there, let_go] = pointer(false, IN_THE_TEXT);
        app.events(&[there, press]);
        app.types("s");
        app.event(moved(Point::new(0.0, IN_THE_FIRST_LINE.y)));
        app.event(let_go);
        app.types("!");
        assert_eq!(app.text(), "!");
    }

    /// Only a drag in a field ends with a letter, and not a click on a button.
    #[test]
    fn a_click_counts_when_the_button_is_let_go_and_not_at_a_letter_before_that() {
        let mut app = App::start();
        app.shortcut("f");
        let field = app.place_of(FindField::Find.id());
        let (id, position) = (touch::Finger(0), field);
        let lost = Event::Touch(touch::Event::FingerLost { id, position });
        let on = |app: &App| app.shell.core.find.options.case_sensitive;
        for (finger, end) in [(false, None), (true, None), (true, Some(lost))] {
            let [press, there, let_go] = pointer(finger, field);
            app.events(&[there, press, end.unwrap_or(let_go)]);
            let before = on(&app);
            let [press, there, _] = pointer(false, app.place_of("Aa"));
            app.events(&[there, press]);
            app.types("a");
            assert_eq!(on(&app), before, "after the letter");
            // The letter can move the button, by how much depends on the font.
            let [_, there, let_go] = pointer(false, app.place_of("Aa"));
            app.events(&[there, let_go]);
            assert_eq!(on(&app), !before, "after the click");
        }
        assert_eq!(app.shell.core.find.query, "aaa");
    }

    /// Half a minute with a mouse that reports 1,000 times a second. This takes 0.1 s in a debug
    /// build. While each event copied all that waited before it, it took more than 20 s.
    #[test]
    fn many_moves_behind_a_click_that_waits_cost_little() {
        let mut app = App::start();
        let mut events = vec![character("a")];
        events.extend(click_at(IN_THE_TEXT));
        events.extend((0..32_000).map(|i| moved(IN_THE_TEXT - Vector::new((i % 300) as f32, 0.0))));
        let start = Instant::now();
        app.messages(&events);
        let took = start.elapsed();
        assert!(took < Duration::from_secs(5), "{took:?}");
    }

    /// #432. While the app draws, more keys can come.
    #[test]
    fn keys_that_wait_come_before_new_ones() {
        let mut app = App::start();
        let find = with(Modifiers::COMMAND, character("f"));
        let messages = app.messages(&[find, character("d")]);
        app.carry_out(messages);
        app.types("og");
        assert_eq!(app.shell.core.find.query, "dog");
    }

    /// All texts, what is copied and what is open, and at the end a letter for whoever has
    /// the keyboard.
    fn state_of(app: &mut App) -> String {
        let asked = app.shell.asks_to_quit();
        app.types("!");
        let core = &app.shell.core;
        let texts: Vec<_> = core.docs.iter().map(|doc| doc.content()).collect();
        let find = &core.find;
        format!(
            "{texts:?} {} {} {:?} {:?} {:?} {} {:?} {asked:?}",
            core.active,
            find.open,
            find.query,
            find.replacement,
            app.shell.goto_input,
            core.about_open(),
            app.clipboard.0,
        )
    }

    /// The app after all `events` have arrived at once.
    fn busy(start: &dyn Fn() -> App, events: &[Event]) -> String {
        let mut app = start();
        app.events(events);
        state_of(&mut app)
    }

    /// The app after the `events` have arrived one by one.
    fn idle(start: &dyn Fn() -> App, events: &[Event]) -> String {
        let mut app = start();
        events.iter().for_each(|event| app.event(event.clone()));
        state_of(&mut app)
    }

    /// #432. Each group of events arrives at once in one app, and one by one in the other.
    /// At the end the window is asked to close.
    #[test]
    fn a_busy_app_does_the_same_as_an_idle_one() {
        let mut app = App::start();
        let mut places = vec![app.dropdown(), app.place_of("Find"), app.place_of("About")];
        // An entry of its list, and one of the menu that a right-click opens.
        places.push(app.dropdown() + Vector::new(0.0, 80.0));
        app.event(moved(IN_THE_TEXT));
        app.event(Event::Mouse(ButtonPressed(Button::Right)));
        places.push(app.menu_entry("Select All"));
        let mut app = App::start();
        app.clicks("About");
        places.push(app.place_of("Close"));
        places.extend([IN_THE_TEXT, IN_THE_FIRST_LINE, BESIDE_THE_BUTTONS]);
        let place = sample::select(places);
        let keys = vec(0..KEYS, 0..4);
        let button = prop_oneof![3 => Just(Button::Left), 1 => Just(Button::Right)];
        // It is pressed at one place and let go there or at another one.
        let drags = (button, place.clone(), option::weighted(0.3, place.clone()));
        let clicks = vec((drags, keys.clone()), 0..4);
        // Where the pointer goes before the next frame, and whether that comes before the
        // next group.
        let then = (option::of(place), any::<bool>());
        let groups = vec((keys, clicks, then), 1..6);
        // One case takes 0.3 s in a debug build.
        let config = ProptestConfig::with_cases(32);
        proptest!(config, |(groups in groups, x11: bool)| {
            let [mut busy, mut idle] = [(); 2].map(|()| {
                let mut app = App::start();
                app.send(opened("/tmp/notes.txt", "one two"));
                app
            });
            let last = groups.len() - 1;
            let mut clicked = 0;
            for (n, (keys, clicks, (pointer, frame))) in groups.into_iter().enumerate() {
                let mut events: Vec<_> = keys.into_iter().map(key).collect();
                for ((button, from, to), keys) in clicks {
                    // Two clicks at the same place could be a double-click. No two of these are.
                    let aside = Vector::new((clicked % 5) as f32 - 2.0, (clicked / 5) as f32 - 1.0);
                    clicked += 1;
                    let from = from + aside * 7.0;
                    events.extend(drag(button, from, to.unwrap_or(from)));
                    events.extend(keys.into_iter().map(key));
                }
                if x11 {
                    events = as_on_x11(&events);
                }
                if n == last {
                    events.push(Event::Window(window::Event::CloseRequested));
                }
                busy.arrives(&events);
                let pointer = pointer.map(moved);
                busy.arrives(pointer.as_slice());
                if frame || n == last {
                    busy.draws();
                }
                events.into_iter().chain(pointer).for_each(|event| idle.event(event));
            }
            prop_assert_eq!(state_of(&mut busy), state_of(&mut idle));
        });
    }

    /// #530. In a second app, the button or the finger is let go right before each key that
    /// does something. In the first one it stays down, and the keys do the same.
    #[test]
    fn a_key_during_a_drag_in_a_field_is_like_one_after_it() {
        let mut app = App::start();
        app.shortcut("f");
        let mut places = FIELDS.map(|(_, field)| app.place_of(field.id())).to_vec();
        places.push(IN_THE_TEXT);
        // From the middle of a field to its sides. The one for the line is the smallest.
        let widths = [210.0, 210.0, 60.0, 210.0];
        let at = |which: usize, x: f32| places[which] + Vector::new(widths[which] * x, 0.0);
        // The pointer moves, perhaps with a right-click there, or a key is pressed.
        let step = prop_oneof![
            (0..4usize, -0.5..0.5f32, any::<bool>()).prop_map(Ok),
            (0..KEYS).prop_map(Err)
        ];
        let drag = (-0.5..0.5f32, any::<[bool; 3]>(), vec(step, 1..6));
        // Each field once. Two clicks at the same place could be a double-click or not.
        let drags = (Just([0, 1, 2]).prop_shuffle(), vec(drag, 1..4));
        let config = ProptestConfig::with_cases(32);
        proptest!(config, |((fields, drags) in drags)| {
            let mut apps = [App::start(), App::start()];
            for (field, (x, [twice, finger, from_text], steps)) in fields.into_iter().zip(drags) {
                let press = double_click_held(finger, at(field, x));
                let [_, _, let_go] = pointer(finger, at(field, x));
                for app in &mut apps {
                    app.shortcut(FIELDS[field].0);
                    app.types("cat, dog");
                    if from_text {
                        app.clicks_at(IN_THE_TEXT + Vector::new(20.0 * field as f32, 0.0));
                    }
                    app.events(if twice { &press } else { &press[..2] });
                }
                for step in steps {
                    match step {
                        Ok((which, x, right)) => {
                            let [_, to, _] = pointer(finger, at(which, x));
                            let right = right.then_some(Event::Mouse(ButtonPressed(Button::Right)));
                            let events: Vec<_> = [to].into_iter().chain(right).collect();
                            apps.iter_mut().for_each(|app| app.events(&events));
                        }
                        Err(which) => {
                            let press = key(which);
                            let held = match press {
                                Event::Keyboard(KeyEvent::KeyPressed { modifiers, .. }) => modifiers,
                                _ => Modifiers::NONE,
                            };
                            let held = Event::Keyboard(KeyEvent::ModifiersChanged(held));
                            apps.iter_mut().for_each(|app| app.event(held.clone()));
                            let [down, up] = &mut apps;
                            if down.arrives(std::slice::from_ref(&press)) {
                                up.event(let_go.clone());
                            }
                            down.draws();
                            up.event(press);
                        }
                    }
                }
                let none = Event::Keyboard(KeyEvent::ModifiersChanged(Modifiers::NONE));
                let [down, up] = apps.each_mut().map(|app| {
                    app.events(&[let_go.clone(), none.clone()]);
                    state_of(app)
                });
                prop_assert_eq!(down, up);
            }
        });
    }

    /// While the app is busy, several keys arrive at once.
    #[test]
    fn a_letter_typed_right_after_undo_is_not_what_it_takes_back() {
        let mut app = App::start();
        app.types("cat");
        let undo = with(Modifiers::COMMAND, character("z"));
        app.events(&[undo, character("y")]);
        assert_eq!(app.text(), "y");
    }

    /// The same with Escape and a shortcut of the find bar: it opens the bar again.
    #[test]
    fn a_find_shortcut_right_after_escape_opens_the_bar_again() {
        let escape = simulator::press_key(Named::Escape, None);
        for (key, field) in [
            ("f", FindField::Find),
            ("h", FindField::Replace),
            ("g", FindField::GoTo),
        ] {
            let mut app = App::start();
            app.shortcut("f");
            app.events(&[escape.clone(), with(Modifiers::COMMAND, character(key))]);
            assert!(app.shell.core.find.open, "Ctrl+{key}");
            app.types("dog");
            assert_eq!(app.shell.field_text(field), "dog", "Ctrl+{key}");
        }
    }

    /// The same with Escape: it closes the find bar, so Undo and Redo are for the text.
    #[test]
    fn undo_and_redo_right_after_escape_are_for_the_text() {
        let escape = simulator::press_key(Named::Escape, None);
        let mut app = ready_to_replace();
        app.clicks("All");
        app.types("s");
        assert_eq!(app.text(), "dog dog");
        for (key, text) in [("z", "cat cat"), ("y", "dog dog")] {
            app.shortcut("h");
            let press = with(Modifiers::COMMAND, character(key));
            app.events(&[escape.clone(), press]);
            assert_eq!(app.text(), text);
            assert_eq!(app.shell.core.find.replacement, "dogs");
        }
    }

    /// #224
    #[test]
    fn undo_and_redo_change_the_field_with_the_caret_and_nothing_else() {
        let texts = |app: &App| {
            let find = &app.shell.core.find;
            [
                find.query.clone(),
                find.replacement.clone(),
                app.shell.goto_input.clone(),
                app.text().to_owned(),
            ]
        };
        // There is something to undo and to redo in the document too.
        let mut app = App::start();
        app.types("a");
        app.presses(Named::Enter);
        app.types("cat");
        app.shortcut("z");
        assert_eq!(app.text(), "a\n");
        for (field, shortcut) in ["f", "h", "g"].into_iter().enumerate() {
            app.shortcut(shortcut);
            app.types("ca");
            app.presses(Named::Backspace);
            let mut expected = texts(&app);
            assert_eq!(expected[field], "c");
            let shift = Modifiers::COMMAND | Modifiers::SHIFT;
            for (held, key, text) in [
                (Modifiers::COMMAND, "z", "ca"),
                (Modifiers::COMMAND, "z", ""),
                (Modifiers::COMMAND, "z", ""),
                (Modifiers::COMMAND, "y", "ca"),
                (shift, "z", "c"),
                (shift, "z", "c"),
            ] {
                app.holds(held, character(key));
                expected[field] = text.to_owned();
                assert_eq!(texts(&app), expected, "after {held:?} and {key}");
            }
        }
    }

    #[test]
    fn the_undo_button_changes_the_document_while_the_caret_is_in_a_field() {
        let mut app = App::start();
        app.types("a cat");
        app.shortcut("f");
        app.types("dog");
        app.clicks("Undo");
        assert_eq!(app.text(), "");
        assert_eq!(app.shell.core.find.query, "dog");
        app.clicks("Redo");
        assert_eq!(app.text(), "a cat");
        app.shortcut("z");
        assert_eq!(app.text(), "a cat", "the field still has the caret");
        assert_eq!(app.shell.core.find.query, "");
        app.clicks_at(IN_THE_TEXT);
        app.shortcut("z");
        assert_eq!(app.text(), "", "now the text has it");
    }

    /// `cat cat` in the text, `cat` in the search field, and the caret behind `dog` in
    /// the field for the replacement.
    fn ready_to_replace() -> App {
        let mut app = App::start();
        app.types("cat cat");
        app.shortcut("f");
        app.types("cat");
        app.shortcut("h");
        app.types("dog");
        app
    }

    #[test]
    fn undo_and_redo_right_after_a_replacement_are_for_the_replacement() {
        let mut app = ready_to_replace();
        // The third one finds nothing to replace.
        for _ in 0..3 {
            app.presses(Named::Enter);
        }
        let states = |app: &App| [app.text(), &app.shell.core.find.replacement].map(str::to_owned);
        assert_eq!(states(&app), ["dog dog", "dog"]);
        for (key, text, field) in [
            ("z", "dog cat", "dog"),
            ("z", "cat cat", "dog"),
            ("y", "dog cat", "dog"),
            ("y", "dog dog", "dog"),
            ("z", "dog cat", "dog"),
            ("z", "cat cat", "dog"),
            // The typing in the text is older than the replacements.
            ("z", "cat cat", ""),
            ("y", "cat cat", "dog"),
            ("y", "cat cat", "dog"),
        ] {
            app.shortcut(key);
            assert_eq!(states(&app), [text, field], "after {key}");
        }
        app.clicks("All");
        app.shortcut("f");
        app.shortcut("z");
        assert_eq!(states(&app), ["cat cat", "dog"], "in the other field too");
    }

    /// Only what has happened since the last change of a field is taken back.
    #[test]
    fn undo_does_not_go_on_from_one_replacement_to_an_older_one() {
        let mut app = ready_to_replace();
        app.presses(Named::Enter);
        app.types("s");
        app.presses(Named::Enter);
        assert_eq!(app.text(), "dog dogs");
        for _ in 0..3 {
            app.shortcut("z");
            assert_eq!(app.text(), "dog cat");
        }
        assert_eq!(app.shell.core.find.replacement, "");
    }

    #[test]
    fn after_a_change_undo_in_a_field_is_no_longer_for_the_replacement() {
        type Change = fn(&mut App);
        let changes: [(&str, Change); 8] = [
            ("typing in a field", |app| app.types("s")),
            ("typing in the text", |app| {
                app.clicks_at(IN_THE_TEXT);
                app.types("s");
            }),
            ("undo in the text", |app| {
                app.clicks_at(IN_THE_TEXT);
                app.presses(Named::Enter);
                app.shortcut("z");
            }),
            ("a text operation", |app| {
                app.send(Message::SelectTextOp("UPPERCASE".into()));
            }),
            ("another tab", |app| app.send(Message::TabSelected(0))),
            ("another tab and back", |app| {
                app.send(Message::TabSelected(0));
                app.send(Message::TabSelected(1));
            }),
            // The numbers of the steps start anew, so this one has that of the replacement.
            ("a reload and a text operation", |app| {
                let file = FileToRead {
                    tab: Some(app.shell.core.active_doc().id),
                    ..FileToRead::opening("/tmp/notes.txt")
                };
                app.send(read_done(file, read_as(b"a fox")));
                assert_eq!(app.text(), "a fox");
                app.send(Message::SelectTextOp("UPPERCASE".into()));
            }),
            ("a new find bar", |app| app.presses(Named::Escape)),
        ];
        for (what, change) in changes {
            // The step in the first tab has the same number as the replacement.
            let mut app = App::start();
            app.types("a");
            app.send(opened("/tmp/notes.txt", "a cat"));
            app.shortcut("f");
            app.types("cat");
            app.shortcut("h");
            app.types("cats");
            app.presses(Named::Enter);
            assert_eq!(app.text(), "a cats");
            change(&mut app);
            app.shortcut("h");
            let text = app.text().to_owned();
            for key in ["z", "z", "y", "y"] {
                app.shortcut(key);
                assert_eq!(app.text(), text, "{key} after {what}");
            }
        }
    }

    #[test]
    fn undo_right_after_the_next_match_or_a_save_is_still_for_the_replacement() {
        let mut app = ready_to_replace();
        app.presses(Named::Enter);
        app.presses(Named::F3);
        app.shortcut("z");
        assert_eq!(app.text(), "cat cat", "after the next match");
        app.presses(Named::Enter);
        assert_eq!(app.text(), "dog cat");
        app.saves_as("/tmp/cats.txt");
        app.shortcut("z");
        assert_eq!(app.text(), "cat cat", "after a save");
    }

    #[test]
    fn undo_after_a_replacement_without_a_match_leaves_the_typing_before_it_alone() {
        let mut app = App::start();
        app.types("a fox");
        app.shortcut("f");
        app.types("cat");
        app.shortcut("h");
        app.types("dog");
        app.presses(Named::Enter);
        app.clicks("All");
        app.shortcut("z");
        assert_eq!(app.text(), "a fox");
        assert_eq!(app.shell.core.find.replacement, "");
    }

    #[test]
    fn undo_right_after_a_replacement_leaves_the_typing_before_it_alone() {
        let mut app = App::start();
        app.types("a cat");
        app.shortcut("f");
        app.types("cat");
        app.shortcut("h");
        app.types("cats");
        app.presses(Named::Enter);
        for _ in 0..3 {
            app.shortcut("z");
            assert!(app.text().starts_with("a cat"), "{}", app.text());
        }
    }

    #[test]
    fn escape_and_a_click_in_the_text_give_undo_to_the_text() {
        let mut app = ready_to_replace();
        app.clicks("All");
        app.types("s");
        app.presses(Named::Escape);
        app.shortcut("z");
        assert_eq!(app.text(), "cat cat");
        app.shortcut("h");
        app.clicks("All");
        assert_eq!(app.text(), "dogs dogs");
        app.types("!");
        app.clicks_at(IN_THE_TEXT);
        app.shortcut("z");
        assert_eq!(app.text(), "cat cat");
        assert_eq!(app.shell.core.find.replacement, "dogs!");
    }

    #[test]
    fn undo_in_a_field_puts_the_caret_behind_what_changed() {
        let mut app = App::start();
        app.shortcut("f");
        app.types("née cat");
        app.shortcut("a");
        app.presses(Named::Backspace);
        app.shortcut("z");
        app.types("s");
        assert_eq!(app.shell.core.find.query, "née cats");
        for _ in 0..5 {
            app.presses(Named::ArrowLeft);
        }
        app.presses(Named::Backspace);
        app.presses(Named::End);
        app.shortcut("z");
        app.types("!");
        assert_eq!(app.shell.core.find.query, "née! cats");
    }

    #[test]
    fn an_undone_search_text_is_searched_for_like_a_typed_one() {
        let mut app = App::start();
        app.send(opened("/tmp/notes.txt", "a cat, a car"));
        app.shortcut("f");
        app.types("ca");
        app.presses(Named::Backspace);
        app.types("ar");
        assert_eq!(app.shell.core.find.count, 1);
        app.shortcut("z");
        app.shortcut("z");
        assert_eq!(app.shell.core.find.query, "ca");
        assert_eq!(app.shell.core.find.count, 2);
        let selected = app.shell.active_editor().selection();
        assert_eq!(selected.as_deref(), Some("ca"));
    }

    #[test]
    fn what_can_be_undone_in_a_field_starts_anew_when_the_bar_opens() {
        let mut app = App::start();
        app.types("cat");
        app.shortcut("f");
        app.types("dog");
        app.presses(Named::Escape);
        app.shortcut("f");
        app.shortcut("z");
        assert_eq!(app.shell.core.find.query, "dog");
        assert_eq!(app.text(), "cat");
        app.types("s");
        app.shortcut("f");
        app.shortcut("z");
        assert_eq!(app.shell.core.find.query, "dog", "the bar was open already");
    }

    #[test]
    fn undo_in_a_field_works_with_a_russian_keyboard() {
        let mut app = App::start();
        app.types("cat");
        app.shortcut("f");
        app.types("dog");
        app.shortcut_at(Code::KeyZ, "я");
        assert_eq!(app.shell.core.find.query, "");
        assert_eq!(app.text(), "cat");
    }

    /// The app would end, and unsaved text with it.
    #[test]
    fn a_step_that_does_not_fit_the_field_does_nothing() {
        let mut app = App::start();
        app.shortcut("f");
        app.types("dog");
        // Nothing in the shell does this while the bar is open.
        let other = notepad_core::Message::FindOpenedWith("é".into());
        let _ = notepad_core::update(&mut app.shell.core, other);
        app.shortcut("z");
        assert_eq!(app.shell.core.find.query, "é");
    }

    #[test]
    fn select_all_copy_and_paste_work_with_a_russian_keyboard() {
        let mut app = App::start();
        app.types("cat ");
        app.shortcut_at(Code::KeyA, "ф");
        app.shortcut_at(Code::KeyC, "с");
        app.presses(Named::End);
        app.shortcut_at(Code::KeyV, "м");
        assert_eq!(app.text(), "cat cat ");
        app.shortcut_at(Code::KeyF, "а");
        app.types("dog");
        app.shortcut_at(Code::KeyA, "ф");
        app.shortcut_at(Code::KeyV, "м");
        assert_eq!(app.shell.core.find.query, "cat ");
    }

    #[test]
    fn a_key_that_is_no_character_keeps_its_meaning_with_ctrl_or_cmd() {
        let mut app = App::start();
        app.types("abc");
        // With Num Lock on, iced reports this key as an arrow that types a `4`.
        let number_pad_4 = simulator::press_key(Named::ArrowLeft, Some("4".into()));
        app.holds(Modifiers::COMMAND, number_pad_4);
        app.types("d");
        assert_eq!(app.text(), "abcd", "the caret has not moved");
        app.holds(
            Modifiers::COMMAND,
            simulator::press_key(Named::ArrowLeft, None),
        );
        app.types("e");
        assert_eq!(app.text(), "eabcd", "the arrow has moved it");
        app.shortcut("a");
        let delete = simulator::press_key(Named::Delete, Some("\u{7f}".into()));
        app.holds(Modifiers::COMMAND, delete);
        assert_eq!(app.text(), "");
    }

    #[test]
    fn which_keys_type_depends_on_the_system() {
        const CTRL: Modifiers = Modifiers::CTRL;
        const ALT: Modifiers = Modifiers::ALT;
        for (held, linux, windows, macos) in [
            (Modifiers::NONE, true, true, true),
            (Modifiers::SHIFT, true, true, true),
            (CTRL, false, false, false),
            // Option on a Mac.
            (ALT, false, false, true),
            // The same as AltGr on Windows.
            (CTRL | ALT, false, true, false),
        ] {
            for held in [held, held | Modifiers::SHIFT] {
                assert_eq!(types(held, "linux"), linux, "{held:?} on Linux");
                assert_eq!(types(held, "windows"), windows, "{held:?} on Windows");
                assert_eq!(types(held, "macos"), macos, "{held:?} on a Mac");
            }
        }
        assert!(!types(Modifiers::LOGO, "macos"), "Cmd on a Mac");
    }

    /// The editor widget itself remembers how far the text is scrolled sideways, what the
    /// highlighter has seen, and whether it has the keyboard. A click at the same place
    /// lands in the same column only if it still knows.
    #[test]
    fn what_comes_and_goes_around_the_text_does_not_reset_the_editor() {
        let mut app = App::start();
        for i in 0..30 {
            app.send(opened(&format!("/tmp/{i}.txt"), "a"));
        }
        let text = ("long ".repeat(200) + "\n").repeat(60);
        app.send(opened("/tmp/notes.txt", &text));
        // All lines are the same. Two clicks at one place would be a double-click, and that
        // puts the caret at the end of the word.
        let mut places = [IN_THE_TEXT, IN_THE_TEXT - Vector::new(0.0, 60.0)]
            .into_iter()
            .cycle();
        let mut click = |app: &mut App| {
            app.clicks_at(places.next().unwrap());
            app.shell.status().column
        };
        click(&mut app);
        app.presses(Named::End);
        let column = click(&mut app);
        assert!(column > 200, "scrolled to the end of the line");

        app.send(changed_on_disk(&app));
        assert_eq!(click(&mut app), column, "a question");
        for (what, message) in [
            ("no question", keep(&app.shell)),
            ("the find bar", Message::ToggleFind),
            ("no find bar", Message::ToggleFind),
            (
                "the right-click menu",
                Message::ContextMenuOpened(Point::ORIGIN),
            ),
            ("no right-click menu", Message::MenusDismissed),
            ("the list of tabs", Message::ToggleTabsMenu),
            ("no list of tabs", Message::ToggleTabsMenu),
            ("the About panel", Message::ToggleAbout),
            ("no About panel", Message::Core(core::Message::AboutClosed)),
            ("a dragged file", Message::FilesHovered),
            ("no dragged file", Message::FilesHoveredLeft),
        ] {
            app.send(message);
            // What covers the text would take the click, so look only once it is gone.
            if what.starts_with("no ") || what == "the find bar" {
                assert_eq!(click(&mut app), column, "{what}");
            }
        }
    }

    /// The shell reads the setting that belongs to each place. Colours, the font of the text
    /// and what the two font pickers show would need pictures, and have no test (ADR-0108).
    #[test]
    fn the_window_goes_by_the_right_settings() {
        // The caret's line and column after a click this far from the editor's top left corner.
        let click = |changes: &[Message], x: f32, y: f32| {
            let mut app = App::start();
            app.send(opened(
                "/tmp/notes.txt",
                &format!("{}\nend", "m ".repeat(300)),
            ));
            changes.iter().for_each(|change| app.send(change.clone()));
            let editor = Simulator::with_size(Settings::default(), SIZE, app.shell.view())
                .find(iced_test::selector::id(super::TEXT))
                .expect("the editor")
                .bounds();
            app.clicks_at(editor.position() + Vector::new(x, y));
            let caret = app.shell.active_editor().cursor().position;
            (caret.line, caret.column)
        };
        let (_, column) = click(&[], 200.0, 14.0);
        // The third row is below the text, unless the first line wraps.
        assert_eq!(click(&[], 200.0, 50.0).0, 1, "no wrapping");
        assert_eq!(
            click(&[Message::Core(core::Message::ToggleWordWrap)], 200.0, 50.0).0,
            0
        );
        let without_numbers = click(
            &[Message::Core(core::Message::ToggleLineNumbers)],
            200.0,
            14.0,
        );
        assert!(without_numbers.1 > column, "the text moves to the left");
        let larger = [
            Message::Core(core::Message::ZoomIn),
            Message::Core(core::Message::ZoomIn),
            Message::Core(core::Message::ZoomIn),
        ];
        assert!(click(&larger, 200.0, 14.0).1 < column, "larger letters");

        let mut app = App::start();
        for change in [
            Message::Core(core::Message::ZoomIn),
            Message::Core(core::Message::ToggleTheme),
            Message::Core(core::Message::SetEditorFont("One".into())),
            Message::Core(core::Message::SetUiFont("Two".into())),
        ] {
            app.send(change);
        }
        app.place_of("15 pt");
        app.place_of("\u{2600} Light");
        assert_eq!(app.shell.tokens().app_bg, crate::theme::DARK.app_bg);
        assert_eq!(app.shell.core.preferences().ui_font, "Two");
    }
}
