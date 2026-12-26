//! The dropdowns of the app. Every `pick_list` goes through [`dropdown`].

use crate::theme;
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Overlay, Shell, Widget};
use iced::advanced::{layout, mouse, overlay, renderer};
use iced::widget::PickList;
use iced::{Element, Event, Font, Length, Rectangle, Renderer, Size, Theme, Vector};
use std::borrow::Borrow;

/// Give a dropdown the look of the app. While it is closed, the mouse wheel does nothing
/// (#219). While its list is open, nothing beside the list reacts to the pointer, and a click
/// there only closes the list (#292).
pub fn dropdown<'a, Message: Clone + 'static>(
    list: PickList<'a, String, &'a [String], impl Borrow<String> + 'a, Message>,
    font: Font,
    t: theme::Tokens,
) -> Element<'a, Message> {
    let list = list
        .style(theme::picker(t))
        .menu_style(theme::picker_menu(t))
        .font(font)
        .text_size(14);
    Element::new(Dropdown(list))
}

/// A `pick_list` that gets some of its events differently, and whose list is an [`OpenList`].
struct Dropdown<W>(W);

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
        self.0.update(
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
        let list = self
            .0
            .overlay(tree, layout, renderer, viewport, translation)?;
        Some(overlay::Element::new(Box::new(OpenList(list))))
    }

    // The rest is only handed on.

    fn tag(&self) -> tree::Tag {
        self.0.tag()
    }

    fn state(&self) -> tree::State {
        self.0.state()
    }

    fn children(&self) -> Vec<Tree> {
        self.0.children()
    }

    fn diff(&self, tree: &mut Tree) {
        self.0.diff(tree);
    }

    fn size(&self) -> Size<Length> {
        self.0.size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.0.layout(tree, renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.0.operate(tree, layout, renderer, operation);
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.0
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
        self.0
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
