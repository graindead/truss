//! Per-chart details shown with the selected chart: "Already in your library", detected issues,
//! version picker and where the chart lives on Google Drive.

use crate::api::{Chart, strip_tags};
use crate::{App, Message};
use iced::widget::{button, column, container, row, text};
use iced::{Alignment, Border, Element, Length, Theme};

/// Small green check shown on results you already have.
pub fn library_mark<'a>() -> Element<'a, Message> {
    text("✓").size(13).style(|t: &Theme| text::Style { color: Some(crate::style::detail(t, crate::style::Detail::InLibrary)) }).into()
}

/// Marks a result when the library has a different version of the chart (an update, or a
/// pack's copy).
pub fn other_version_mark<'a>() -> Element<'a, Message> {
    let mark = text("✓").size(13).style(|t: &Theme| text::Style { color: Some(crate::style::detail(t, crate::style::Detail::OtherVersion)) });
    iced::widget::tooltip(
        mark,
        container(text("You have another version of this chart").size(12)).padding([4, 8]).style(container::rounded_box),
        iced::widget::tooltip::Position::Top,
    )
    .into()
}

/// Small "RV" tag shown on RhythmVerse results.
pub fn rv_tag<'a>() -> Element<'a, Message> {
    // A small blue tag (its own colour, so it doesn't read as an accent or a warning).
    let tag = container(text("RV").size(10).font(crate::BOLD)).padding([1, 5]).style(|t: &Theme| {
        let blue = crate::style::detail(t, crate::style::Detail::Rhythmverse);
        let bg = crate::style::bg(t);
        let mix = |a: f32| iced::Color { r: bg.r + (blue.r - bg.r) * a, g: bg.g + (blue.g - bg.g) * a, b: bg.b + (blue.b - bg.b) * a, a: 1.0 };
        container::Style {
            background: Some(mix(0.22).into()),
            text_color: Some(mix(0.9)),
            border: Border::default().rounded(3),
            ..Default::default()
        }
    });
    iced::widget::tooltip(
        tag,
        container(text("From RhythmVerse").size(12)).padding([4, 8]).style(crate::style::panel_solid),
        iced::widget::tooltip::Position::Top,
    )
    .into()
}

fn expander<'a>(label: String, open: bool, msg: Message) -> Element<'a, Message> {
    button(text(format!("{} {label}", if open { "▾" } else { "▸" })).size(13))
        .padding([4, 0])
        .style(button::text)
        .on_press(msg)
        .into()
}

fn date(c: &Chart) -> String {
    c.modified_time.as_deref().map(|t| t.get(..10).unwrap_or(t).replace('-', "/")).unwrap_or_default()
}

/// A quiet text link (brightens on hover, like the tabs) for the chart details' less-used actions (More like this, Copy link…).
pub fn text_link<'a>(label: impl Into<String>, msg: Option<Message>) -> Element<'a, Message> {
    // A fixed line height: "↗" comes from a fallback font whose taller line would sit its
    // link lower than the rest.
    button(text(label.into()).size(12).line_height(text::LineHeight::Absolute(16.0.into())).wrapping(text::Wrapping::None)).padding([2, 0]).style(crate::style::nav_button(false)).on_press_maybe(msg).into()
}

/// Text links in a row with a dot between them, wrapping in a narrow pane.
pub fn link_row<'a>(links: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    // Every link and dot in a box of one height, centred, so they share a line whatever
    // each one measures (a tooltip-wrapped link, a bare dot).
    let cell = |e: Element<'a, Message>| container(e).height(20).align_y(Alignment::Center);
    let mut r = row![].spacing(6);
    for (n, l) in links.into_iter().enumerate() {
        if n > 0 {
            r = r.push(cell(text("·").size(12).line_height(text::LineHeight::Absolute(16.0.into())).style(|t: &Theme| text::Style { color: Some(crate::style::muted(t)) }).into()));
        }
        r = r.push(cell(l));
    }
    r.wrap().vertical_spacing(2).into()
}

impl App {
    /// Half "Redownload" (replaces the library copy once the new one has downloaded), half
    /// "Delete" (sends it to the Recycle Bin; needs a second click to confirm).
    pub fn library_buttons(&self, i: usize, c: &Chart, size: u32, pad: u16) -> Element<'_, Message> {
        let armed = self.confirm_delete.as_deref() == Some(c.md5.as_str());
        let can_delete = !self.library_paths(c).is_empty();
        let redownload = button(text("Redownload").size(size).width(Length::Fill).center())
            .width(Length::Fill)
            .padding(pad)
            .style(button::primary)
            .on_press(Message::Redownload(i));
        let delete = button(text(if armed { "Confirm" } else { "Delete" }).size(size).width(Length::Fill).center())
            .width(Length::Fill)
            .padding(pad)
            .style(move |t: &Theme, s| if armed { button::danger(t, s) } else { button::secondary(t, s) })
            .on_press_maybe(can_delete.then_some(Message::DeleteChart(i)));
        let mut col = column![row![redownload, delete].spacing(6)].spacing(4);
        if armed {
            col = col.push(text(format!("Click again to move it to the {}.", crate::platform::BIN)).size(11));
        }
        if let Some(e) = &self.delete_error {
            col = col.push(text(e.clone()).size(11).style(text::danger));
        }
        col.into()
    }

    /// The chart's tags, with its detected issues as one more (warning-coloured) tag that opens
    /// the list below.
    pub fn tag_row(&self, c: &Chart) -> Element<'_, Message> {
        let mut tags = row![].spacing(6);
        for t in crate::chart_tag_names(c) {
            tags = tags.push(container(text(t).size(11).wrapping(text::Wrapping::None)).padding([2, 8]).style(crate::style::outline_tag));
        }
        let issues = c.issue_groups();
        let n: usize = issues.iter().map(|(_, l)| l.len()).sum();
        if n > 0 {
            let open = self.show_issues;
            let label = format!("⚠ {n} issue{} {}", if n == 1 { "" } else { "s" }, if open { "▾" } else { "▸" });
            tags = tags.push(
                button(text(label).size(11).wrapping(text::Wrapping::None))
                    .padding([2, 8])
                    .style(move |t: &Theme, s| {
                        let warn = t.extended_palette().warning.strong.color;
                        let hover = open || matches!(s, button::Status::Hovered | button::Status::Pressed);
                        button::Style {
                            background: hover.then(|| warn.scale_alpha(0.12).into()),
                            text_color: warn,
                            border: Border { color: warn.scale_alpha(0.6), width: 1.0, radius: 4.0.into() },
                            ..Default::default()
                        }
                    })
                    .on_press(Message::ToggleIssues),
            );
        }
        // Onto another line in a narrow pane, rather than squeezing a tag in two.
        let mut col = column![tags.wrap().vertical_spacing(6)].spacing(4);
        if n > 0 && self.show_issues {
            for (heading, lines) in issues {
                col = col.push(text(heading).size(12).font(crate::BOLD));
                for l in lines {
                    col = col.push(row![text("•").size(12), text(l).size(12)].spacing(6));
                }
            }
        }
        col.into()
    }

    pub fn chart_extras(&self, i: usize, c: &Chart) -> Element<'_, Message> {
        let mut col = column![].spacing(6);

        if self.in_library(c) {
            let paths = self.library_paths(c);
            let folder = paths.first().map(|p| if p.is_file() { p.parent().unwrap_or(p).to_path_buf() } else { p.clone() });
            let copies = if paths.len() > 1 { format!(" ({} copies)", paths.len()) } else { String::new() };
            let mut banner = row![text(format!("✓  Already in your library{copies}")).size(13).width(Length::Fill)]
                .align_y(Alignment::Center);
            if let Some(f) = folder {
                banner = banner.push(
                    button(text("Show in folder").size(12))
                        .padding([2, 8])
                        .style(button::text)
                        .on_press(Message::OpenPath(f)),
                );
            }
            col = col.push(
                container(banner)
                    .padding([6, 10])
                    .width(Length::Fill)
                    .style(|t: &Theme| {
                        let p = t.extended_palette();
                        container::Style {
                            background: Some(p.success.weak.color.scale_alpha(0.35).into()),
                            text_color: Some(p.success.strong.color),
                            border: Border::default().rounded(6),
                            ..Default::default()
                        }
                    }),
            );
        }

        let versions = self.versions_of(c);
        if versions.len() > 1 {
            col = col.push(expander(format!("{} versions", versions.len()), self.show_versions, Message::ToggleVersions));
            if self.show_versions {
                for (vi, v) in versions.iter().enumerate() {
                    let current = std::sync::Arc::ptr_eq(v, &self.results[i]);
                    let label = format!(
                        "{}  ·  {}  ·  {}",
                        date(v),
                        &v.md5[..v.md5.len().min(7)],
                        strip_tags(v.charter.as_deref().unwrap_or("?"))
                    );
                    col = col.push(
                        button(text(label).size(12))
                            .width(Length::Fill)
                            .padding([4, 8])
                            .style(move |t: &Theme, s| {
                                if current { button::primary(t, s) } else { button::secondary(t, s) }
                            })
                            .on_press(Message::PickVersion(i, vi)),
                    );
                }
            }
        }

        // Less-used actions: one quiet row of text links.
        let mut links: Vec<Element<'_, Message>> = Vec::new();
        if let Some(like) = self.results.get(i).and_then(|r| self.like_link(r)) {
            links.push(like);
        }
        #[cfg(feature = "rhythmverse")]
        if let Some(rv) = self.rv_links(c) {
            links.extend(rv);
            return col.push(crate::extras::link_row(links)).into();
        }
        if let Some((label, url)) = c.drive_location() {
            // Which Drive folder it is ("Someone's Charts") shows on hover.
            links.push(
                iced::widget::tooltip(
                    text_link("Drive ↗", Some(Message::OpenUrl(url))),
                    container(text(format!("Google Drive: {label}")).size(12)).padding([4, 8]).style(crate::style::panel_solid),
                    iced::widget::tooltip::Position::Top,
                )
                .into(),
            );
        }
        links.push(text_link("Copy link", Some(Message::CopyText(format!("https://enchor.us/chart/{}", c.md5)))));
        col.push(link_row(links)).into()
    }
}
