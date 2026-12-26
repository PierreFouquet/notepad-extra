//! The dropdowns of the app. Every `pick_list` goes through [`dropdown`].

use crate::theme;
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer};
use iced::widget::PickList;
use iced::{Element, Event, Font, Length, Rectangle, Renderer, Size, Theme, Vector};
use std::borrow::Borrow;

/// Give a dropdown the look of the app, and keep the mouse wheel from it while it is
/// closed.
pub fn dropdown<'a, Message: Clone + 'a>(
    list: PickList<'a, String, &'a [String], impl Borrow<String> + 'a, Message>,
    font: Font,
    t: theme::Tokens,
) -> Element<'a, Message> {
    let list = list
        .style(theme::picker(t))
        .menu_style(theme::picker_menu(t))
        .font(font)
        .text_size(14);
    Element::new(WithoutWheel(list))
}

/// Hands on every event except the mouse wheel.
///
/// With Ctrl held, a `pick_list` picks its next entry when the wheel is turned over it
/// (#219). Its open list is an overlay, which does not get its events from here, so it
/// still scrolls.
struct WithoutWheel<W>(W);

impl<Message, W: Widget<Message, Theme, Renderer>> Widget<Message, Theme, Renderer>
    for WithoutWheel<W>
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
        if !matches!(event, Event::Mouse(mouse::Event::WheelScrolled { .. })) {
            self.0.update(
                tree, event, layout, cursor, renderer, clipboard, shell, viewport,
            );
        }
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

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.0
            .overlay(tree, layout, renderer, viewport, translation)
    }
}
