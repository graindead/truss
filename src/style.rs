//! Truss's look: quiet styling with hairline dividers, muted secondary text and the accent
//! colour kept for what you act on. Colours come from the current theme, so it works with every
//! theme.

use iced::widget::{button, column, container, pick_list, row, text, text_input};
use iced::{Background, Border, Color, Theme};

fn mix(a: Color, b: Color, t: f32) -> Color {
    Color { r: a.r + (b.r - a.r) * t, g: a.g + (b.g - a.g) * t, b: a.b + (b.b - a.b) * t, a: 1.0 }
}

pub fn bg(t: &Theme) -> Color {
    t.extended_palette().background.base.color
}

pub fn fg(t: &Theme) -> Color {
    t.extended_palette().background.base.text
}

/// Parts of the look a custom theme can recolour on its own (Tools > Themes > Details). Left on
/// Auto, each follows the theme's six main colours, as every built-in theme does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Detail {
    InLibrary,
    OtherVersion,
    Rhythmverse,
    Selection,
    Panel,
    Muted,
}

impl Detail {
    pub const ALL: [Detail; 6] = [Detail::InLibrary, Detail::OtherVersion, Detail::Rhythmverse, Detail::Selection, Detail::Panel, Detail::Muted];

    /// Its name in theme files.
    pub fn key(self) -> &'static str {
        match self {
            Detail::InLibrary => "in_library",
            Detail::OtherVersion => "other_version",
            Detail::Rhythmverse => "rhythmverse",
            Detail::Selection => "selection",
            Detail::Panel => "panel",
            Detail::Muted => "secondary_text",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Detail::InLibrary => "In your library ✓",
            Detail::OtherVersion => "Other version ✓",
            Detail::Rhythmverse => "RhythmVerse badge",
            Detail::Selection => "Selection",
            Detail::Panel => "Panels",
            Detail::Muted => "Secondary text",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Detail::InLibrary => "The ✓ on charts you have",
            Detail::OtherVersion => "The ✓ when you have another version",
            Detail::Rhythmverse => "The RV tag on RhythmVerse results",
            Detail::Selection => "Selected and ticked rows",
            Detail::Panel => "Inputs, cards and the details panel",
            Detail::Muted => "Labels, artists, charters and hints",
        }
    }

    /// Its colour on Auto, from a theme's six colours.
    pub fn auto(self, p: &iced::theme::Palette) -> Color {
        match self {
            Detail::InLibrary => p.success,
            Detail::OtherVersion => p.warning,
            Detail::Rhythmverse => RV_BLUE,
            Detail::Selection => p.primary,
            Detail::Panel => mix(p.background, p.text, 0.035),
            Detail::Muted => mix(p.background, p.text, 0.55),
        }
    }
}

/// The RhythmVerse badge's own blue, so it doesn't read as an accent or a warning.
const RV_BLUE: Color = Color { r: 0x5a as f32 / 255.0, g: 0xa9 as f32 / 255.0, b: 0xe6 as f32 / 255.0, a: 1.0 };

/// The detail colours the theme in use sets: (its name, the ones not on Auto).
static DETAILS: std::sync::RwLock<(String, Vec<(Detail, Color)>)> = std::sync::RwLock::new((String::new(), Vec::new()));

/// Records the detail colours of the theme in use (none for a built-in theme). Cheap to call
/// every frame: it only writes when something changed.
pub fn set_details(theme: &str, set: Vec<(Detail, Color)>) {
    let same = DETAILS.read().is_ok_and(|d| d.0 == theme && d.1 == set);
    if !same && let Ok(mut d) = DETAILS.write() {
        *d = (theme.to_string(), set);
    }
}

/// The colour theme `t` gives a detail itself, if it isn't on Auto.
pub fn own_detail(t: &Theme, d: Detail) -> Option<Color> {
    let g = DETAILS.read().ok()?;
    let (_, c) = g.1.iter().find(|(k, _)| *k == d)?;
    (g.0 == t.to_string()).then_some(*c)
}

/// A detail's colour in theme `t`: the theme's own if it sets one, else Auto.
pub fn detail(t: &Theme, d: Detail) -> Color {
    if let Some(c) = own_detail(t, d) {
        return c;
    }
    match d {
        // Mixed from the theme's worked-out background and text, as before.
        Detail::Panel => mix(bg(t), fg(t), 0.035),
        Detail::Muted => mix(bg(t), fg(t), 0.55),
        d => d.auto(&t.palette()),
    }
}

/// Secondary text: album, charter, labels.
pub fn muted(t: &Theme) -> Color {
    detail(t, Detail::Muted)
}

/// Dividers and outlines.
pub fn hairline(t: &Theme) -> Color {
    mix(bg(t), fg(t), 0.11)
}

/// A slightly raised surface (inputs, the details panel).
pub fn raised(t: &Theme) -> Color {
    detail(t, Detail::Panel)
}

/// The page background with the selection colour mixed in (selected and ticked rows).
pub fn selection_tint(t: &Theme, amount: f32) -> Color {
    mix(bg(t), detail(t, Detail::Selection), amount)
}

pub fn accent(t: &Theme) -> Color {
    t.extended_palette().primary.base.color
}

/// The page background with the accent mixed in (selected rows).
pub fn accent_tint(t: &Theme, amount: f32) -> Color {
    mix(bg(t), accent(t), amount)
}

/// A one-pixel divider.
pub fn divider<'a, M: 'a>(vertical: bool) -> iced::Element<'a, M> {
    let c = container(iced::widget::space()).style(|t: &Theme| container::Style {
        background: Some(hairline(t).into()),
        ..Default::default()
    });
    if vertical { c.width(1).height(iced::Length::Fill).into() } else { c.height(1).width(iced::Length::Fill).into() }
}

/// Muted text.
pub fn muted_text(t: &Theme) -> text::Style {
    text::Style { color: Some(muted(t)) }
}

/// A tool page: a list on the left, the open item on the right, and under both the last
/// action's result (green if it worked, red if not).
pub fn list_and_editor<'a, M: 'a>(left: iced::Element<'a, M>, right: iced::Element<'a, M>, status: &Option<(bool, String)>) -> iced::Element<'a, M> {
    let mut body = column![row![left, divider(true), right].spacing(16).height(iced::Length::Fill)].spacing(10);
    if let Some((ok, s)) = status {
        let ok = *ok;
        body = body.push(text(s.clone()).size(12).style(move |t: &Theme| text::Style {
            color: Some(if ok { t.palette().success } else { t.palette().danger }),
        }));
    }
    container(body).padding(16).width(iced::Length::Fill).height(iced::Length::Fill).into()
}

/// Top navigation: muted text, the current page in full colour.
pub fn nav_button(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |t, s| button::Style {
        background: None,
        text_color: if active || matches!(s, button::Status::Hovered) { fg(t) } else { muted(t) },
        ..Default::default()
    }
}

/// Plain outlined button for secondary actions.
pub fn quiet_button(highlighted: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |t, s| {
        let hover = matches!(s, button::Status::Hovered | button::Status::Pressed);
        // A button that can't be pressed (already done, or busy) reads as greyed out.
        let lit = highlighted && s != button::Status::Disabled;
        button::Style {
            background: Some(Background::Color(if hover { raised(t) } else { bg(t) })),
            text_color: if s == button::Status::Disabled { muted(t) } else if lit { accent(t) } else { fg(t) },
            border: Border { color: if lit { accent(t) } else { hairline(t) }, width: 1.0, radius: 6.0.into() },
            ..Default::default()
        }
    }
}

pub fn search_input(t: &Theme, s: text_input::Status) -> text_input::Style {
    let mut st = text_input::default(t, s);
    st.background = Background::Color(raised(t));
    st.border = Border {
        color: if matches!(s, text_input::Status::Focused { .. }) { accent(t) } else { hairline(t) },
        width: 1.0,
        radius: 6.0.into(),
    };
    st.placeholder = muted(t);
    st
}

/// A search box with an × over its right end while there's something to clear. The box needs
/// room on its right for it (`SEARCH_X`).
pub fn clearable<'a, M: Clone + 'a>(input: impl Into<iced::Element<'a, M>>, query: &str, clear: M) -> iced::Element<'a, M> {
    let x = (!query.is_empty()).then(|| {
        container(button(iced::widget::text("×").size(18).line_height(1.0)).padding([0, 6]).style(subtle).on_press(clear))
            .padding([0, 6])
            .align_right(iced::Length::Fill)
            .center_y(iced::Length::Fill)
    });
    iced::widget::stack![input.into()].push(x.map(iced::Element::from)).into()
}

/// The padding right of a `clearable` box's text.
pub const SEARCH_X: f32 = 34.0;

pub fn quiet_pick_list(t: &Theme, s: pick_list::Status) -> pick_list::Style {
    let mut st = pick_list::default(t, s);
    st.background = Background::Color(bg(t));
    st.border = Border {
        color: if matches!(s, pick_list::Status::Hovered | pick_list::Status::Opened { .. }) { muted(t) } else { hairline(t) },
        width: 1.0,
        radius: 6.0.into(),
    };
    st.handle_color = muted(t);
    st
}

/// A results row: a faint accent tint when selected (with an accent bar drawn beside it).
pub fn row_button(selected: bool, checked: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |t, s| {
        let bgc = if selected {
            Some(selection_tint(t, 0.16))
        } else if checked {
            Some(selection_tint(t, 0.08))
        } else if matches!(s, button::Status::Hovered) {
            Some(raised(t))
        } else {
            None
        };
        button::Style {
            background: bgc.map(Background::Color),
            text_color: fg(t),
            border: Border::default().rounded(4),
            ..Default::default()
        }
    }
}

/// Small outlined tag ("RV", "Lyrics").
pub fn outline_tag(t: &Theme) -> container::Style {
    container::Style {
        background: None,
        text_color: Some(muted(t)),
        border: Border { color: hairline(t), width: 1.0, radius: 3.0.into() },
        ..Default::default()
    }
}

/// A quiet outlined button.
pub fn secondary(t: &Theme, s: button::Status) -> button::Style {
    quiet_button(false)(t, s)
}

/// A hairline-outlined panel on the page background.
pub fn panel(t: &Theme) -> container::Style {
    container::Style {
        background: None,
        border: Border { color: hairline(t), width: 1.0, radius: 6.0.into() },
        ..Default::default()
    }
}

/// Plain muted text that brightens on hover.
pub fn subtle(t: &Theme, s: button::Status) -> button::Style {
    let hover = matches!(s, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: hover.then(|| Background::Color(raised(t))),
        text_color: if hover { fg(t) } else { muted(t) },
        border: Border::default().rounded(4),
        ..Default::default()
    }
}

/// A drop-down menu's item: plain text, shaded on hover, faded when it can't be used.
pub fn subtle_item(t: &Theme, s: button::Status) -> button::Style {
    let hover = matches!(s, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: hover.then(|| Background::Color(raised(t))),
        text_color: if matches!(s, button::Status::Disabled) { muted(t).scale_alpha(0.5) } else { fg(t) },
        border: Border::default().rounded(4),
        ..Default::default()
    }
}

/// Divider lines in the theme's hairline colour.
pub fn rule(t: &Theme) -> iced::widget::rule::Style {
    let mut st = iced::widget::rule::default(t);
    st.color = hairline(t);
    st
}

/// Shaded panel backgrounds: the flat page background.
pub fn weakest(t: &Theme) -> Color {
    bg(t)
}

/// Hover and raised surfaces.
pub fn weak(t: &Theme) -> Color {
    raised(t)
}

/// Placeholders and "off" fills.
pub fn strong(t: &Theme) -> Color {
    hairline(t)
}

/// Selected list rows.
pub fn selected(t: &Theme) -> Color {
    selection_tint(t, 0.16)
}

pub fn selected_text(t: &Theme) -> Color {
    fg(t)
}

/// A page's tab: text with an accent underline when active.
pub fn tab<'a, M: Clone + 'a>(label: impl iced::widget::text::IntoFragment<'a>, active: bool, size: u32, msg: M) -> iced::Element<'a, M> {
    iced::widget::column![
        button(iced::widget::text(label).size(size)).padding([6, 4]).style(nav_button(active)).on_press(msg),
        container(iced::widget::space()).height(2).width(iced::Length::Fill).style(move |t: &Theme| container::Style {
            background: active.then(|| accent(t).into()),
            ..Default::default()
        }),
    ]
    .width(iced::Length::Shrink)
    .into()
}

/// Tooltips and popups: a raised surface with a hairline outline.
pub fn panel_solid(t: &Theme) -> container::Style {
    container::Style {
        background: Some(raised(t).into()),
        text_color: Some(fg(t)),
        border: Border { color: hairline(t), width: 1.0, radius: 4.0.into() },
        ..Default::default()
    }
}

/// A checkbox with an outline you can see on any theme (iced's default nearly vanishes on dark
/// backgrounds, especially while disabled).
pub fn visible_checkbox(t: &Theme, s: iced::widget::checkbox::Status) -> iced::widget::checkbox::Style {
    use iced::widget::checkbox::Status;
    let p = t.extended_palette();
    let (checked, hovered, disabled) = match s {
        Status::Active { is_checked } => (is_checked, false, false),
        Status::Hovered { is_checked } => (is_checked, true, false),
        Status::Disabled { is_checked } => (is_checked, false, true),
    };
    let accent = p.primary.base.color;
    let outline = if hovered { accent } else { muted(t) };
    let fade = |c: Color| if disabled { c.scale_alpha(0.45) } else { c };
    iced::widget::checkbox::Style {
        background: if checked { fade(accent).into() } else { Color::TRANSPARENT.into() },
        icon_color: p.primary.base.text,
        border: Border { color: fade(if checked { accent } else { outline }), width: 1.5, radius: 3.0.into() },
        text_color: Some(fade(fg(t))),
    }
}

/// A filter pill, as on the Library and Packs pages: an optional bold count, then a label, on
/// one line in a fully rounded outline. The chosen one gets an accent outline and a light tint.
pub fn pill<'a, M: Clone + 'a>(count: Option<String>, label: impl Into<String>, active: bool, on_press: M) -> iced::Element<'a, M> {
    pill_state(count, label, active.then_some(true), Some(on_press))
}

/// A pill with three states: off (`None`), on (`Some(true)`, accent) or excluded (`Some(false)`,
/// red with a ✕), as the advanced search's "must have / must not have" features use. With no
/// message it's shown greyed out.
pub fn pill_state<'a, M: Clone + 'a>(count: Option<String>, label: impl Into<String>, state: Option<bool>, on_press: Option<M>) -> iced::Element<'a, M> {
    let enabled = on_press.is_some();
    let tone = move |t: &Theme| match state {
        Some(true) => accent(t),
        Some(false) => t.extended_palette().danger.base.color,
        None => muted(t),
    };
    let mut content = row![].spacing(6).align_y(iced::Alignment::Center);
    if let Some(n) = count {
        content = content.push(text(n).size(14).font(crate::BOLD).wrapping(text::Wrapping::None).style(move |t: &Theme| text::Style {
            color: state.is_some().then(|| tone(t)),
        }));
    }
    let label: String = label.into();
    let label = if state == Some(false) { format!("✕ {label}") } else { label };
    content = content.push(text(label).size(12).wrapping(text::Wrapping::None).style(move |t: &Theme| text::Style {
        color: Some(match state {
            _ if !enabled => Color { a: 0.4, ..muted(t) },
            Some(true) => fg(t),
            Some(false) => tone(t),
            None => muted(t),
        }),
    }));
    button(content)
        .padding([5, 11])
        .style(move |t: &Theme, s| {
            let mut st = quiet_button(false)(t, s);
            st.border.radius = 999.0.into();
            if state.is_some() {
                let c = tone(t);
                st.border.color = c;
                st.background = Some(Color { a: 0.12, ..c }.into());
            }
            st
        })
        .on_press_maybe(on_press)
        .into()
}
