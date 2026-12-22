//! A drop-down whose list can be any element: iced's `pick_list` only shows plain text, and the
//! chart preview's section list draws section names in their Clone Hero colours.
//!
//! `DropDown` lays out and behaves as its `anchor` (the button that opens it). While `menu` is
//! `Some`, the menu is shown as an overlay, like `pick_list`'s: under the anchor, or above it
//! when there's more room there, at least as wide as the anchor and kept inside the window.
//! A click outside both, or Escape, sends `on_dismiss`.

use iced::advanced::layout::{self, Layout};
use iced::advanced::overlay;
use iced::advanced::renderer;
use iced::advanced::widget::{self, Tree, Widget};
use iced::advanced::{Clipboard, Shell};
use iced::{Element, Event, Length, Point, Rectangle, Renderer, Size, Theme, Vector, keyboard, mouse};

/// Space between the anchor and the menu.
const GAP: f32 = 4.0;
/// Kept clear between a menu and the window's right edge.
const EDGE: f32 = 8.0;

pub struct DropDown<'a, Message> {
    anchor: Element<'a, Message>,
    /// The open menu; an empty stand-in while closed, so the widget tree keeps its shape.
    menu: Element<'a, Message>,
    open: bool,
    min_width: f32,
    max_height: f32,
    on_dismiss: Option<Message>,
}

impl<'a, Message: Clone + 'a> DropDown<'a, Message> {
    pub fn new(anchor: impl Into<Element<'a, Message>>, menu: Option<Element<'a, Message>>) -> Self {
        let open = menu.is_some();
        DropDown {
            anchor: anchor.into(),
            menu: menu.unwrap_or_else(|| iced::widget::space().width(0).height(0).into()),
            open,
            min_width: 0.0,
            max_height: 320.0,
            on_dismiss: None,
        }
    }

    /// The menu is at least this wide (it's never narrower than the anchor).
    pub fn min_width(mut self, w: f32) -> Self {
        self.min_width = w;
        self
    }

    /// The tallest the menu gets (less if the window has less room).
    pub fn max_height(mut self, h: f32) -> Self {
        self.max_height = h;
        self
    }

    /// Sent on a click outside the anchor and the menu, or Escape, while it's open.
    pub fn on_dismiss(mut self, m: Message) -> Self {
        self.on_dismiss = Some(m);
        self
    }
}

impl<'a, Message: Clone + 'a> Widget<Message, Theme, Renderer> for DropDown<'a, Message> {
    fn size(&self) -> Size<Length> {
        self.anchor.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.anchor.as_widget().size_hint()
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.anchor), Tree::new(&self.menu)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&[&self.anchor, &self.menu]);
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        self.anchor.as_widget_mut().layout(&mut tree.children[0], renderer, limits)
    }

    fn draw(&self, tree: &Tree, renderer: &mut Renderer, theme: &Theme, style: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle) {
        self.anchor.as_widget().draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport);
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn widget::Operation) {
        self.anchor.as_widget_mut().operate(&mut tree.children[0], layout, renderer, operation);
    }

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
        self.anchor.as_widget_mut().update(&mut tree.children[0], event, layout, cursor, renderer, clipboard, shell, viewport);
    }

    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle, renderer: &Renderer) -> mouse::Interaction {
        self.anchor.as_widget().mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        let (anchor_tree, rest) = tree.children.split_first_mut()?;
        let inner = self.anchor.as_widget_mut().overlay(anchor_tree, layout, renderer, viewport, translation);
        let menu = self.open.then(|| {
            let b = layout.bounds();
            overlay::Element::new(Box::new(Menu {
                anchor: Rectangle::new(b.position() + translation, b.size()),
                menu: &mut self.menu,
                tree: &mut rest[0],
                width: b.width.max(self.min_width),
                max_height: self.max_height,
                on_dismiss: self.on_dismiss.clone(),
            }))
        });
        match (inner, menu) {
            (None, None) => None,
            (Some(o), None) | (None, Some(o)) => Some(o),
            (Some(a), Some(m)) => Some(overlay::Group::with_children(vec![a, m]).overlay()),
        }
    }
}

impl<'a, Message: Clone + 'a> From<DropDown<'a, Message>> for Element<'a, Message> {
    fn from(d: DropDown<'a, Message>) -> Self {
        Element::new(d)
    }
}

struct Menu<'a, 'b, Message> {
    /// Where the anchor is in the window.
    anchor: Rectangle,
    menu: &'b mut Element<'a, Message>,
    tree: &'b mut Tree,
    width: f32,
    max_height: f32,
    on_dismiss: Option<Message>,
}

impl<Message: Clone> overlay::Overlay<Message, Theme, Renderer> for Menu<'_, '_, Message> {
    fn layout(&mut self, renderer: &Renderer, window: Size) -> layout::Node {
        let a = self.anchor;
        let below = (window.height - (a.y + a.height) - GAP * 2.0).max(0.0);
        let above = (a.y - GAP * 2.0).max(0.0);
        let width = self.width.min(window.width);
        let mut fit = |room: f32| {
            let limits = layout::Limits::new(Size::new(width, 0.0), Size::new(width, room.min(self.max_height)));
            self.menu.as_widget_mut().layout(self.tree, renderer, &limits)
        };
        // Under the anchor if it fits there (or there's at least as much room as above).
        let node = fit(below);
        let (node, down) = if node.size().height <= below || below >= above { (node, true) } else { (fit(above), false) };
        let h = node.size().height;
        let y = if down { a.y + a.height + GAP } else { a.y - GAP - h };
        let x = a.x.min(window.width - width - EDGE).max(0.0);
        node.move_to(Point::new(x, y))
    }

    fn draw(&self, renderer: &mut Renderer, theme: &Theme, style: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor) {
        let b = layout.bounds();
        self.menu.as_widget().draw(self.tree, renderer, theme, style, layout, cursor, &b);
    }

    fn operate(&mut self, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn widget::Operation) {
        self.menu.as_widget_mut().operate(self.tree, layout, renderer, operation);
    }

    fn update(&mut self, event: &Event, layout: Layout<'_>, cursor: mouse::Cursor, renderer: &Renderer, clipboard: &mut dyn Clipboard, shell: &mut Shell<'_, Message>) {
        let b = layout.bounds();
        // A click anywhere else closes it (the anchor's own click toggles it, so it's left out).
        let outside = matches!(event, Event::Mouse(mouse::Event::ButtonPressed(_))) && !cursor.is_over(b) && !cursor.is_over(self.anchor);
        let escape = matches!(event, Event::Keyboard(keyboard::Event::KeyPressed { key: keyboard::Key::Named(keyboard::key::Named::Escape), .. }));
        if (outside || escape)
            && let Some(m) = &self.on_dismiss
        {
            shell.publish(m.clone());
            return;
        }
        self.menu.as_widget_mut().update(self.tree, event, layout, cursor, renderer, clipboard, shell, &b);
    }

    fn mouse_interaction(&self, layout: Layout<'_>, cursor: mouse::Cursor, renderer: &Renderer) -> mouse::Interaction {
        let b = layout.bounds();
        self.menu.as_widget().mouse_interaction(self.tree, layout, cursor, &b, renderer)
    }
}
