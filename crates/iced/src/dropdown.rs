//! What the dropdowns of the app do differently from a `pick_list` of iced. Each one comes
//! from [`crate::chrome::Chrome::dropdown`], which gives it its look and calls [`guarded`].

use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Overlay, Shell, Widget};
use iced::advanced::{layout, mouse, overlay, renderer};
use iced::{Element, Event, Length, Rectangle, Renderer, Size, Theme, Vector};

/// `list` as a widget that does nothing with the mouse wheel while it is closed (#219), and
/// whose open list keeps the pointer and its clicks from what is beside it (#292). An open
/// list closes when `closes` changes (#419).
pub fn guarded<'a, Message: 'static>(
    list: impl Widget<Message, Theme, Renderer> + 'a,
    closes: u64,
) -> Element<'a, Message> {
    Element::new(Dropdown { list, closes })
}

/// A `pick_list` that gets some of its events differently, and whose list is an [`OpenList`].
struct Dropdown<W> {
    list: W,
    closes: u64,
}

/// The value of [`Dropdown::closes`] that the state of the `pick_list` was made with. That
/// state is the only child, because iced has no way to close its list but a new state.
struct Closes(u64);

impl<Message: 'static, W: Widget<Message, Theme, Renderer>> Widget<Message, Theme, Renderer>
    for Dropdown<W>
{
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
        let (event, cursor) = match event {
            // With Ctrl held, a `pick_list` picks its next entry when the wheel is turned
            // over it. An open list does not get its events from here, so it still scrolls.
            Event::Mouse(mouse::Event::WheelScrolled { .. }) => return,
            // A `pick_list` closes its list only for the left button. Without the pointer,
            // this press does not open a closed one.
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) => (
                &Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                mouse::Cursor::Unavailable,
            ),
            _ => (event, cursor),
        };
        let tree = &mut tree.children[0];
        self.list.update(
            tree, event, layout, cursor, renderer, clipboard, shell, viewport,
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
        let tree = &mut tree.children[0];
        let list = self
            .list
            .overlay(tree, layout, renderer, viewport, translation)?;
        Some(overlay::Element::new(Box::new(OpenList(list))))
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Closes>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Closes(self.closes))
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(
            &self.list as &dyn Widget<Message, Theme, Renderer>,
        )]
    }

    fn diff(&self, tree: &mut Tree) {
        let made = tree.state.downcast_mut::<Closes>();
        if made.0 != self.closes {
            made.0 = self.closes;
            tree.children = self.children();
        } else {
            tree.children[0].diff(&self.list as &dyn Widget<Message, Theme, Renderer>);
        }
    }

    // The rest is only handed on.

    fn size(&self) -> Size<Length> {
        self.list.size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.list.layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let tree = &mut tree.children[0];
        self.list.operate(tree, layout, renderer, operation);
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let tree = &tree.children[0];
        self.list
            .mouse_interaction(tree, layout, cursor, viewport, renderer)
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
        let tree = &tree.children[0];
        self.list
            .draw(tree, renderer, theme, style, layout, cursor, viewport);
    }
}

/// The open list of a [`Dropdown`]. iced gives it each event before the rest of the window.
struct OpenList<'a, Message>(overlay::Element<'a, Message, Theme, Renderer>);

impl<Message> Overlay<Message, Theme, Renderer> for OpenList<'_, Message> {
    /// Never `None`, or iced would also show the pointer to the widgets below. Without the
    /// pointer, a click is nowhere near any of them: the `pick_list` closes its list, and
    /// nothing else takes the click.
    fn mouse_interaction(
        &self,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.0
            .as_overlay()
            .mouse_interaction(layout, cursor, renderer)
            .max(mouse::Interaction::Idle)
    }

    fn update(
        &mut self,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
    ) {
        self.0
            .as_overlay_mut()
            .update(event, layout, cursor, renderer, clipboard, shell);
        // The list itself has no use for the right button. If this click went on to the
        // [`Dropdown`], it would close the list.
        if matches!(
            event,
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right))
        ) && cursor.is_over(layout.bounds())
        {
            shell.capture_event();
        }
    }

    // The rest is only handed on.

    fn layout(&mut self, renderer: &Renderer, bounds: Size) -> layout::Node {
        self.0.as_overlay_mut().layout(renderer, bounds)
    }

    fn draw(
        &self,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
    ) {
        self.0
            .as_overlay()
            .draw(renderer, theme, style, layout, cursor);
    }
}

#[cfg(test)]
mod tests {
    use crate::Message;
    use crate::keyboard::tests::App;
    use iced::Vector;
    use notepad_core as core;

    /// One click answers a question that appears while a list is open (#419).
    #[test]
    fn a_question_closes_an_open_dropdown() {
        for (label, right) in [("Find", 70.0), ("Language:", 80.0), ("LF", 50.0)] {
            let mut app = App::start();
            app.types("x");
            let list = app.place_of(label) + Vector::new(right, 0.0);
            app.clicks_at(list);
            app.send(Message::Core(core::Message::QuitRequested));
            app.pauses();
            let cancel = app.place_of("Cancel");
            app.clicks_at(cancel);
            assert_eq!(app.shell.asks_to_quit(), None, "the list beside {label}");
        }
    }
}
