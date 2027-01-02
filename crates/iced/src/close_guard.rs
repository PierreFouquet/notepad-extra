//! No second click on a `×` in the same place for a moment (#542, ADR-0327).
//!
//! When a tab closes, the next one moves into its place, and its `×` can be under the pointer
//! for the second click of a double click.

use crate::pause::Seen;
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget};
use iced::advanced::{layout, mouse, renderer};
use iced::{Element, Event, Length, Point, Rectangle, Renderer, Size, Theme};
use iced::{touch, window};
use std::cell::Cell;
use std::time::Duration;

/// How long after the next tab is on the screen a click in the same place does nothing.
const AGAIN: Duration = Duration::from_millis(300);

/// How far away is the same place. iced tells a double click by this distance.
const NEAR: f32 = 6.0;

/// The last click on a `×`. It outlives the tab that it closed.
#[derive(Clone, Copy)]
pub struct Closed {
    at: Point,
    seen: Seen,
}

/// `close` as a button that a click does not reach if it is too soon after `last`.
pub fn guard<'a, Message: 'a>(
    last: &'a Cell<Option<Closed>>,
    close: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    Element::new(Guard {
        close: close.into(),
        last,
    })
}

struct Guard<'a, Message> {
    close: Element<'a, Message>,
    last: &'a Cell<Option<Closed>>,
}

impl<Message> Widget<Message, Theme, Renderer> for Guard<'_, Message> {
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
        let at = cursor.position_over(layout.bounds());
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerPressed { .. })
                if at.is_some_and(|at| {
                    let last = self.last.get();
                    last.is_some_and(|last| {
                        !matches!(last.seen, Seen::Ready) && last.at.distance(at) < NEAR
                    })
                }) =>
            {
                // The button does not go down, so letting go does nothing.
                shell.capture_event();
                return;
            }
            Event::Window(window::Event::RedrawRequested(now)) => {
                if let Some(mut last) = self.last.get() {
                    last.seen = last.seen.after_frame(*now, AGAIN);
                    self.last.set(Some(last));
                    shell.request_redraw_at(last.seen.next_frame(AGAIN));
                }
            }
            _ => {}
        }
        self.close.as_widget_mut().update(
            tree, event, layout, cursor, renderer, clipboard, shell, viewport,
        );
        // A button captures the release only if it was pressed, and with the pointer over it
        // that is a click.
        let released = matches!(
            event,
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                | Event::Touch(touch::Event::FingerLifted { .. })
        );
        if let Some(at) = at
            && released
            && shell.is_event_captured()
        {
            let seen = Seen::NotYet;
            self.last.set(Some(Closed { at, seen }));
        }
    }

    // The rest is only handed on.

    fn tag(&self) -> tree::Tag {
        self.close.as_widget().tag()
    }

    fn state(&self) -> tree::State {
        self.close.as_widget().state()
    }

    fn children(&self) -> Vec<Tree> {
        self.close.as_widget().children()
    }

    fn diff(&self, tree: &mut Tree) {
        self.close.as_widget().diff(tree);
    }

    fn size(&self) -> Size<Length> {
        self.close.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.close.as_widget_mut().layout(tree, renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let close = self.close.as_widget_mut();
        close.operate(tree, layout, renderer, operation);
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let close = self.close.as_widget();
        close.mouse_interaction(tree, layout, cursor, viewport, renderer)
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
        let close = self.close.as_widget();
        close.draw(tree, renderer, theme, style, layout, cursor, viewport);
    }
}
