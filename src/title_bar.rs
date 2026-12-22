//! Truss's own title bar. Windows' title bar is hidden so this one can be drawn in the theme's
//! colours, and see-through like the rest of the window when frosted glass is on (Windows only
//! paints its own title bar solid). Drag it to move the window, double-click it to maximize.

use iced::widget::{button, column, container, image, mouse_area, row, space, stack};
#[cfg(windows)]
use iced::{Font, widget::text};
use iced::{Background, Color, Element, Length, Task, Theme, window};

/// Height of the bar, in logical pixels (room for the page tabs, which sit in it).
const HEIGHT: f32 = 40.0;
/// Windows' own icon font (Windows 10 and 11), for the caption button glyphs.
#[cfg(windows)]
const GLYPHS: Font = Font::with_name("Segoe MDL2 Assets");

#[derive(Debug, Clone)]
pub enum Msg {
    Drag,
    Minimize,
    ToggleMaximize,
    Close,
    /// Resizing from an edge or corner (Windows' own resize borders go with its title bar).
    Resize(window::Direction),
    /// The window's maximized state, read back after a resize.
    Maximized(bool),
}

/// Rounds the window's corners, or squares them (for a maximized window). Windows does this itself.
pub fn round_corners(_on: bool) {
    #[cfg(target_os = "linux")]
    iced_wgpu::window::corners::set_radius(if _on && crate::platform::rounds_corners() { 8 } else { 0 });
}

pub struct TitleBar {
    maximized: bool,
    /// The app icon in the theme's colours.
    icon: Option<image::Handle>,
}

impl TitleBar {
    pub fn new(icon_rgba: Option<(Vec<u8>, u32, u32)>) -> Self {
        let mut t = TitleBar { maximized: false, icon: None };
        t.set_icon(icon_rgba);
        t
    }

    pub fn set_icon(&mut self, icon_rgba: Option<(Vec<u8>, u32, u32)>) {
        self.icon = icon_rgba.map(|(px, w, h)| image::Handle::from_rgba(w, h, px));
    }

    pub fn update<T: Send + 'static>(&mut self, msg: Msg) -> Task<T> {
        let on_window = |f: fn(window::Id) -> Task<T>| window::oldest().and_then(f);
        match msg {
            Msg::Drag => on_window(window::drag),
            Msg::Minimize => on_window(|id| window::minimize(id, true)),
            Msg::ToggleMaximize => on_window(window::toggle_maximize),
            Msg::Close => on_window(window::close),
            Msg::Resize(d) => window::oldest().and_then(move |id| window::drag_resize(id, d)),
            Msg::Maximized(m) => {
                self.maximized = m;
                round_corners(!m);
                Task::none()
            }
        }
    }

    /// Reads whether the window is maximized (after it's resized), for the restore glyph.
    pub fn check_maximized() -> Task<Msg> {
        window::oldest().and_then(window::is_maximized).map(Msg::Maximized)
    }

    /// The bar, with the app's page tabs (`tabs`) after the icon, as in Bridge.
    pub fn view<'a, M: 'a>(&'a self, tabs: Element<'a, M>, wrap: fn(Msg) -> M) -> Element<'a, M> {
        // The icon and the empty part of the bar are what move the window.
        let drag = |e: Element<'a, Msg>| -> Element<'a, M> {
            Element::from(mouse_area(e).on_press(Msg::Drag).on_double_click(Msg::ToggleMaximize)).map(wrap)
        };
        let icon: Element<'a, Msg> = match &self.icon {
            Some(icon) => container(image(icon.clone()).width(16).height(16)).padding([0, 14]).center_y(Length::Fill).into(),
            None => space().width(14).into(),
        };
        let gap: Element<'a, Msg> = container(space()).width(Length::Fill).height(Length::Fill).into();

        // Segoe MDL2 glyphs: ChromeMinimize, ChromeMaximize / ChromeRestore, ChromeClose.
        let max_glyph = if self.maximized { '\u{E923}' } else { '\u{E922}' };
        let captions: Element<'a, Msg> = row![
            caption('\u{E921}', Msg::Minimize, false),
            caption(max_glyph, Msg::ToggleMaximize, false),
            caption('\u{E8BB}', Msg::Close, true),
        ]
        .into();
        row![drag(icon), tabs, drag(gap), captions.map(wrap)].height(HEIGHT).into()
    }
}

impl TitleBar {
    /// `content` with thin invisible strips along the window's edges and corners that resize
    /// it (none while maximized).
    pub fn frame<'a, M: 'a>(&self, content: Element<'a, M>, wrap: fn(Msg) -> M) -> Element<'a, M> {
        // Always a stack, so maximizing doesn't change the layout's shape (which would reset
        // the page's scroll positions; see App::view_page).
        if self.maximized {
            return stack![content, space().width(0).height(0)].into();
        }
        use iced::mouse::Interaction as I;
        use window::Direction as D;
        const EDGE: f32 = 5.0;
        const CORNER: f32 = 10.0;
        let grip = |d: D, cursor: I, w: Length, h: Length| -> Element<'a, Msg> {
            mouse_area(container(space()).width(w).height(h)).on_press(Msg::Resize(d)).interaction(cursor).into()
        };
        let (fill, edge, corner) = (Length::Fill, Length::Fixed(EDGE), Length::Fixed(CORNER));
        let strip = |a: (D, I), mid: (D, I), b: (D, I)| {
            row![grip(a.0, a.1, corner, edge), grip(mid.0, mid.1, fill, edge), grip(b.0, b.1, corner, edge)]
        };
        let edges: Element<'a, Msg> = column![
            strip((D::NorthWest, I::ResizingDiagonallyDown), (D::North, I::ResizingVertically), (D::NorthEast, I::ResizingDiagonallyUp)),
            row![
                grip(D::West, I::ResizingHorizontally, edge, fill),
                space().width(fill),
                grip(D::East, I::ResizingHorizontally, edge, fill)
            ]
            .height(fill),
            strip((D::SouthWest, I::ResizingDiagonallyUp), (D::South, I::ResizingVertically), (D::SouthEast, I::ResizingDiagonallyDown)),
        ]
        .into();
        stack![content, edges.map(wrap)].into()
    }
}

fn muted(t: &Theme) -> Color {
    let c = t.palette().text;
    Color { a: 0.7, ..c }
}

/// One of the minimize / maximize / close buttons: 46 wide like Windows' own, red when the
/// pointer is on close.
fn caption(glyph: char, msg: Msg, close: bool) -> Element<'static, Msg> {
    #[cfg(windows)]
    let sign: Element<'static, Msg> = text(glyph.to_string()).font(GLYPHS).size(10).into();
    #[cfg(not(windows))]
    let sign: Element<'static, Msg> = iced::widget::canvas(Sign(glyph)).width(10).height(10).into();
    button(container(sign).center(Length::Fill))
        .width(46)
        .height(HEIGHT)
        .padding(0)
        .on_press(msg)
        .style(move |t: &Theme, status| {
            let p = t.palette();
            let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
            let (bg, fg) = match (hovered, close) {
                (true, true) => (Some(Color::from_rgb8(0xc4, 0x2b, 0x1c)), Color::WHITE),
                (true, false) => (Some(Color { a: 0.08, ..p.text }), p.text),
                (false, _) => (None, muted(t)),
            };
            button::Style { background: bg.map(Background::Color), text_color: fg, ..button::Style::default() }
        })
        .into()
}

/// A caption button's sign, drawn: only Windows has the font with them in. Named by the font's
/// own characters.
#[cfg(not(windows))]
struct Sign(char);

#[cfg(not(windows))]
impl iced::widget::canvas::Program<Msg> for Sign {
    type State = ();

    fn draw(&self, _: &(), r: &iced::Renderer, t: &Theme, b: iced::Rectangle, _: iced::mouse::Cursor) -> Vec<iced::widget::canvas::Geometry> {
        use iced::widget::canvas::{Frame, Path, Stroke};
        use iced::{Point, Size};
        let mut f = Frame::new(r, b.size());
        let pen = Stroke::default().with_color(muted(t)).with_width(1.0);
        let mut line = |a: (f32, f32), z: (f32, f32)| f.stroke(&Path::line(Point::new(a.0, a.1), Point::new(z.0, z.1)), pen);
        match self.0 {
            '\u{E921}' => line((0.0, 5.5), (10.0, 5.5)),
            '\u{E8BB}' => {
                line((0.5, 0.5), (9.5, 9.5));
                line((9.5, 0.5), (0.5, 9.5));
            }
            '\u{E923}' => {
                line((2.5, 0.5), (9.5, 0.5));
                line((9.5, 0.5), (9.5, 7.5));
                f.stroke(&Path::rectangle(Point::new(0.5, 2.5), Size::new(7.0, 7.0)), pen);
            }
            _ => f.stroke(&Path::rectangle(Point::new(0.5, 0.5), Size::new(9.0, 9.0)), pen),
        }
        vec![f.into_geometry()]
    }
}
