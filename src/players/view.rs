//! What the Player Stats tab looks like.

use super::versus::{self, Shared};
use crate::game_time::OpenTime;
use super::{Loaded, Msg, PlayersTool, Search, Side, Slot, State};
use crate::style;
use iced::widget::canvas::{self, Canvas, Frame, Path, Stroke, Text};
use iced::widget::{button, column, container, image, progress_bar, row, scrollable, space, text, text_input};
use iced::{Alignment, Border, Color, Element, Length, Point, Rectangle, Renderer, Size, Theme, mouse};
use serde_json::Value;

type El<'a> = Element<'a, Msg>;

/// Charts listed for each player in a comparison.
const LEADS: usize = 10;
/// Colours of Fretwork tiers 0 to 6 and up, and of the number on them (as in Truss Stats).
const TIERS: [Color; 7] = [
    Color::from_rgb8(0x85, 0x8b, 0x96),
    Color::from_rgb8(0x5c, 0xc8, 0x9c),
    Color::from_rgb8(0xa6, 0xc9, 0x5e),
    Color::from_rgb8(0xf2, 0xc1, 0x4e),
    Color::from_rgb8(0xf0, 0x90, 0x4e),
    Color::from_rgb8(0xeb, 0x5a, 0x6b),
    Color::from_rgb8(0xb6, 0x7c, 0xf2),
];
const CHIP_TEXT: Color = Color::from_rgb8(0x13, 0x19, 0x24);
/// Full combos, as on a score's card.
const GOLD: Color = Color::from_rgb8(0xe0, 0xb0, 0x40);

// ---------- Numbers and words ----------

pub(super) fn thousands(n: f64) -> String {
    crate::leaderboard_ui::thousands(n.round() as i64)
}

/// 1.23B, 4.5M, or in full.
pub(super) fn big(n: f64) -> String {
    if n >= 1e9 {
        format!("{:.2}B", n / 1e9)
    } else if n >= 1e6 {
        format!("{:.1}M", n / 1e6)
    } else {
        thousands(n)
    }
}

pub(super) fn num(v: &Value, path: &str) -> Option<f64> {
    v.pointer(path).and_then(Value::as_f64)
}

pub(super) fn word<'a>(v: &'a Value, path: &str) -> &'a str {
    v.pointer(path).and_then(Value::as_str).unwrap_or("")
}

fn list<'a>(v: &'a Value, path: &str) -> &'a [Value] {
    v.pointer(path).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

const DASH: &str = "–";

fn show(n: Option<f64>, f: impl Fn(f64) -> String) -> String {
    n.map_or_else(|| DASH.to_string(), f)
}

pub(super) fn pct(n: Option<f64>) -> String {
    show(n, |n| format!("{n:.2}%"))
}

pub(super) fn pct1(n: Option<f64>) -> String {
    show(n, |n| format!("{n:.1}%"))
}

fn count(n: Option<f64>) -> String {
    show(n, thousands)
}

pub(super) fn hours(ms: Option<f64>) -> String {
    show(ms, |m| thousands((m / 3.6e6).round()))
}

fn plural(n: f64, one: &str) -> String {
    format!("{} {one}{}", thousands(n), if n == 1.0 { "" } else { "s" })
}

fn signed(n: f64) -> String {
    format!("{}{:.1}", if n >= 0.0 { "+" } else { "−" }, n.abs())
}

pub(super) fn instrument(i: &str) -> &str {
    match i {
        "guitar" => "Guitar",
        "guitarcoop" => "Co-op guitar",
        "rhythm" => "Rhythm",
        "bass" => "Bass",
        "drums" => "Drums",
        "prodrums" => "Pro drums",
        "keys" => "Keys",
        "guitarghl" => "6-fret guitar",
        "guitarcoopghl" => "6-fret co-op",
        "rhythmghl" => "6-fret rhythm",
        "bassghl" => "6-fret bass",
        "keysghl" => "6-fret keys",
        other => other,
    }
}

fn difficulty(d: &str) -> &str {
    match d {
        "expert" => "Expert",
        "hard" => "Hard",
        "medium" => "Medium",
        "easy" => "Easy",
        other => other,
    }
}

// ---------- Pieces ----------

/// Gold words: darker on a light theme, to read on it.
fn gold(t: &Theme) -> text::Style {
    text::Style { color: Some(if t.extended_palette().is_dark { GOLD } else { Color::from_rgb8(0x9a, 0x6c, 0x08) }) }
}

fn muted(t: &Theme) -> text::Style {
    text::Style { color: Some(style::muted(t)) }
}

fn accent(t: &Theme) -> text::Style {
    text::Style { color: Some(style::accent(t)) }
}

/// One line of text, cut off at its box's edge.
fn line<'a>(s: impl Into<String>, size: u32) -> text::Text<'a> {
    text(s.into()).size(size).wrapping(text::Wrapping::None)
}

fn cell<'a>(c: impl Into<El<'a>>, width: impl Into<Length>) -> El<'a> {
    container(c).width(width).clip(true).into()
}

fn note<'a>(s: impl Into<String>) -> El<'a> {
    text(s.into()).size(12).style(muted).into()
}

/// The text colour, mostly see-through: what boxes, bars and lines are drawn in on a card.
fn wash(t: &Theme, alpha: f32) -> Color {
    style::fg(t).scale_alpha(alpha)
}

/// A thin line between the page's parts.
fn hairline<'a>() -> El<'a> {
    container(space())
        .width(Length::Fill)
        .height(1)
        .style(|t: &Theme| container::Style { background: Some(wash(t, 0.14).into()), ..Default::default() })
        .into()
}

/// What something is, shown when it's pointed at.
fn hint<'a>(c: impl Into<El<'a>>, tip: impl Into<String>) -> El<'a> {
    let tip = container(text(tip.into()).size(12)).padding([6, 10]).max_width(380).style(style::panel_solid);
    iced::widget::tooltip(c, tip, iced::widget::tooltip::Position::Bottom).into()
}

/// A part of the page: its name (with what it counts, when pointed at), then what's in it.
fn section<'a>(title: &'a str, about: impl Into<String>, body: impl Into<El<'a>>) -> El<'a> {
    let about: String = about.into();
    let title = text(title).size(18).font(crate::BOLD);
    let head: El = if about.is_empty() {
        title.into()
    } else {
        hint(row![title, text("ⓘ").size(12).style(muted)].spacing(6).align_y(Alignment::Center), about)
    };
    column![hairline(), head, body.into()].spacing(16).into()
}

/// "full combos" -> "Full combos".
pub(super) fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

/// A number over what it is, with no box round it. A rank after the label ("stars  ·  #12")
/// goes beside the number.
fn tile<'a>(value: String, label: String) -> El<'a> {
    let (label, rank) = label.split_once("  ·  #").map_or((label.as_str(), None), |(l, r)| (l, Some(format!("#{r}"))));
    figure(value, rank, line(capital(label), 12).style(muted))
}

fn figure<'a>(value: String, rank: Option<String>, label: impl Into<El<'a>>) -> El<'a> {
    let top = row![line(value, 24).line_height(1.2).font(crate::BOLD)].push(rank.map(|r| container(line(r, 14).style(muted)).padding(iced::Padding::ZERO.bottom(2)))).spacing(6).align_y(Alignment::End);
    container(column![top, container(label).center_y(18)].spacing(2)).width(Length::Fill).clip(true).into()
}

/// How full something is.
fn bar<'a>(part: f32, girth: f32, colour: impl Fn(&Theme) -> Color + 'a) -> El<'a> {
    progress_bar(0.0..=1.0, part.clamp(0.0, 1.0))
        .girth(girth)
        .style(move |t: &Theme| progress_bar::Style {
            background: wash(t, 0.13).into(),
            bar: colour(t).into(),
            border: Border::default().rounded(girth / 2.0),
        })
        .into()
}

/// A name and its number over a thin bar, as a score's card shows where its points came from.
fn part<'a>(name: impl Into<String>, number: String, share: f32) -> El<'a> {
    let top = row![cell(line(name, 14), Length::Fill), line(number, 14).font(crate::BOLD)].spacing(8);
    column![top, bar(share, 4.0, style::accent)].spacing(5).width(Length::Fill).into()
}

/// A word in a shaded box.
fn tag<'a>(s: impl Into<String>) -> El<'a> {
    container(line(s, 12))
        .padding([4, 9])
        .style(|t: &Theme| container::Style {
            background: Some(wash(t, 0.1).into()),
            border: Border::default().rounded(6),
            ..Default::default()
        })
        .into()
}

/// Two things to switch between, the one shown in a shaded box.
fn switch<'a>(names: [El<'a>; 2], second: bool, msg: Msg) -> El<'a> {
    let mut out = row![].spacing(2);
    for (i, name) in names.into_iter().enumerate() {
        let on = (i == 1) == second;
        out = out.push(
            button(name)
                .padding([1, 7])
                .style(move |t: &Theme, s| button::Style {
                    background: on.then(|| wash(t, 0.12).into()),
                    text_color: if on || s == button::Status::Hovered { style::fg(t) } else { style::muted(t) },
                    border: Border::default().rounded(5),
                    ..Default::default()
                })
                .on_press_maybe((!on).then(|| msg.clone())),
        );
    }
    out.into()
}

/// Things of the same width in rows of `across`.
fn tiles<'a>(across: usize, all: Vec<El<'a>>) -> El<'a> {
    let mut out = column![].spacing(18);
    let mut all = all.into_iter().peekable();
    while all.peek().is_some() {
        let mut r = row![].spacing(18);
        for _ in 0..across {
            r = r.push(all.next().unwrap_or_else(|| space().width(Length::Fill).into()));
        }
        out = out.push(r);
    }
    out.into()
}

fn chip<'a>(tier: Option<f64>, size: f32) -> El<'a> {
    let label = tier.map_or(DASH.to_string(), |t| format!("{t:.0}"));
    container(line(label, (size * 0.6) as u32).font(crate::BOLD).color(CHIP_TEXT))
        .width(size)
        .height(size)
        .center(size)
        .style(move |t: &Theme| container::Style {
            background: Some(tier.map_or(style::muted(t), |n| TIERS[(n as usize).min(6)]).into()),
            border: Border::default().rounded(5),
            ..Default::default()
        })
        .into()
}

fn small_button<'a>(label: impl Into<String>, msg: Option<Msg>) -> El<'a> {
    button(text(label.into()).size(13)).padding([6, 12]).style(shaded).on_press_maybe(msg).into()
}

/// A button as a shaded box, like the words on a score's card, so the picture shows through.
fn shaded(t: &Theme, s: button::Status) -> button::Style {
    let (alpha, text) = match s {
        button::Status::Hovered | button::Status::Pressed => (0.2, style::fg(t)),
        button::Status::Disabled => (0.05, style::muted(t)),
        button::Status::Active => (0.1, style::fg(t)),
    };
    button::Style { background: Some(wash(t, alpha).into()), text_color: text, border: Border::default().rounded(6), ..Default::default() }
}

/// A row of a list: only shaded when it's pointed at.
fn row_style(t: &Theme, s: button::Status) -> button::Style {
    let on = matches!(s, button::Status::Hovered | button::Status::Pressed);
    button::Style { background: on.then(|| wash(t, 0.08).into()), text_color: style::fg(t), border: Border::default().rounded(6), ..Default::default() }
}

fn input(t: &Theme, s: text_input::Status) -> text_input::Style {
    let mut st = style::search_input(t, s);
    st.background = wash(t, 0.08).into();
    if !matches!(s, text_input::Status::Focused { .. }) {
        st.border.color = Color::TRANSPARENT;
    }
    st
}

// ---------- The player ----------

/// A player's picture, or the first letter of their name.
fn face<'a>(l: &'a Loaded, size: f32) -> El<'a> {
    match &l.picture {
        Some(h) => image(h.clone()).width(size).height(size).content_fit(iced::ContentFit::Cover).border_radius(10).into(),
        None => {
            let first = l.name.chars().next().map_or("?".to_string(), |c| c.to_uppercase().to_string());
            container(text(first).size(size * 0.5).font(crate::BOLD).style(accent))
                .center(size)
                .style(|t: &Theme| container::Style {
                    background: Some(wash(t, 0.08).into()),
                    border: Border::default().rounded(10),
                    ..Default::default()
                })
                .into()
        }
    }
}

fn since(s: &Value) -> El<'_> {
    let since = chrono::NaiveDate::parse_from_str(word(s, "/player/since"), "%Y-%m-%d").map(|d| d.format("Member since %B %Y").to_string());
    line(since.unwrap_or_default(), 13).style(muted).into()
}

/// Their name, and their rank by total score beside it. (A long name is written smaller, as on a
/// score's card.)
fn name_and_rank(l: &Loaded, size: u32, room: usize) -> El<'_> {
    let size = if l.name.chars().count() > room { size * 2 / 3 } else { size };
    let rank = num(&l.stats, "/player/ranks/totalScore")
        .map(|r| hint(line(format!("#{}", thousands(r)), size * 2 / 3).font(crate::BOLD).style(accent), "Rank by total score"));
    cell(row![line(l.name.clone(), size).font(crate::BOLD)].push(rank).spacing(9).align_y(Alignment::Center), Length::Fill)
}

/// The big number, and what it is.
fn rating(s: &Value, size: u32) -> Option<El<'_>> {
    let p = num(s, "/skill/best")?;
    let label = format!("Truss Rating on {}", instrument(word(s, "/skill/bestInstrument")).to_lowercase());
    Some(column![line(thousands(p), size).line_height(1.1).font(crate::BOLD), line(label, 15).style(muted)].into())
}

/// How many full combos of each tier (at the speed played), easiest first, on rated charts.
pub(super) fn fc_tiers(s: &Value) -> Vec<(f64, f64)> {
    list(s, "/fcTiers").iter().filter_map(|t| Some((num(t, "/0")?, num(t, "/1")?))).collect()
}

/// Full combos by tier: a bar in the tiers' colours, then how many of each.
fn combos(s: &Value) -> Option<El<'_>> {
    let tiers = fc_tiers(s);
    let all: f64 = tiers.iter().map(|t| t.1).sum();
    if all == 0.0 {
        return None;
    }
    let part = |(tier, n): &(f64, f64)| -> El<'_> {
        let colour = TIERS[(*tier as usize).min(6)];
        // (Every tier shows, however few there are of it.)
        let share = (n / all * 1000.0).max(8.0) as u16;
        let piece = container(space()).height(10).width(Length::Fill).style(move |_: &Theme| container::Style {
            background: Some(colour.into()),
            border: Border::default().rounded(5),
            ..Default::default()
        });
        container(piece).width(Length::FillPortion(share)).into()
    };
    let each = |(tier, n): &(f64, f64)| -> El<'_> { row![chip(Some(*tier), 20.0), line(thousands(*n), 14).font(crate::BOLD)].spacing(6).align_y(Alignment::Center).into() };
    let counts = row(tiers.iter().map(each)).spacing(14).wrap().vertical_spacing(6);
    let whole = column![row(tiers.iter().map(part)).spacing(2), counts].spacing(10);
    Some(hint(whole, format!("{} on rated charts by tier, at normal speed or faster", plural(all, "full combo"))))
}

/// An FC on one line of the page. (A sped-up one's speed goes on the right, where a long artist
/// can't push it out.)
fn fc_row(f: &Value) -> El<'_> {
    let about = super::card_png::with_instrument(f, super::card_png::fc_credit(f));
    let speed = num(f, "/speed").filter(|v| *v != 100.0).map(|v| tag(format!("{v:.0}%")));
    row![
        chip(num(f, "/tier"), 42.0),
        cell(column![line(song(f), 16).font(crate::BOLD), line(about, 12).style(muted)].spacing(2), Length::Fill),
    ]
    .push(speed)
    .spacing(12)
    .align_y(Alignment::Center)
    .into()
}

fn no_fc<'a>() -> El<'a> {
    note("No FC on a rated chart yet")
}

/// The hardest FCs: at 100% and sped up, or the one there is.
fn hardest_fcs(s: &Value) -> El<'_> {
    let label = |t: &'static str| line(t, 12).style(muted);
    match both_fcs(s) {
        Some([normal, faster]) => column![label("Hardest FCs"), fc_row(normal), fc_row(faster)].spacing(10).into(),
        None => column![label("Hardest FC"), hardest_fc(s, false).0.map_or_else(no_fc, fc_row)].spacing(10).into(),
    }
}

fn top_artists(s: &Value, most_shown: usize) -> El<'_> {
    let artists = list(s, "/player/topArtists");
    let most = artists.first().and_then(|a| num(a, "/plays")).unwrap_or(1.0).max(1.0);
    let mut top = column![line("Top artists", 12).style(muted)].spacing(10).width(Length::Fill);
    for a in artists.iter().take(most_shown) {
        let plays = num(a, "/plays").unwrap_or(0.0);
        top = top.push(part(word(a, "/artist"), plural(plays, "play"), (plays / most) as f32));
    }
    if artists.is_empty() {
        top = top.push(note("None yet"));
    }
    top.into()
}

/// The eight numbers. `open`: for your own, how long the game has been open, and whether the
/// hours are those.
fn numbers<'a>(s: &'a Value, open: Option<(&'a OpenTime, bool)>) -> El<'a> {
    let shown = open.filter(|(_, shown)| *shown).map(|(t, _)| t);
    let all = card_numbers(s, shown).into_iter().enumerate().map(|(i, (n, label))| match open {
        Some((o, second)) if i == HOURS => {
            let rank = label.split_once("  ·  #").map(|(_, r)| format!("#{r}"));
            let names = [line("played", 12).into(), hint(line("open", 12), format!("With the game open since {}", o.since))];
            figure(n, rank, row![line("Hours", 12).style(muted), switch(names, second, Msg::SwitchHours)].spacing(3).align_y(Alignment::Center))
        }
        _ => tile(n, label),
    });
    tiles(4, all.collect())
}

/// The left of the page, as the song is on a score's card: who it is, their artists, and what
/// can be done. It never scrolls: the picture takes the height the rest leaves it, up to the
/// column's width. In a low window it's a small one beside the name, with as many artists as fit.
/// `size`: the column's width, and the height there is for it.
fn side_column<'a>(l: &'a Loaded, size: Size, actions: Vec<El<'a>>) -> El<'a> {
    let s = &l.stats;
    let Size { width, height } = size;
    // Heights of what's under the picture: the buttons (two on a line, or one in a slim column),
    // an artist, and everything else.
    let lines = if width > 250.0 { actions.len().div_ceil(2) } else { actions.len() };
    let buttons = 35.0 * lines as f32;
    const ARTIST: f32 = 38.0;
    let played: Vec<&str> = list(s, "/player/instruments").iter().take(3).map(|i| instrument(word(i, "/instrument"))).collect();
    let tags = if played.iter().map(|i| i.len() as f32 * 7.0 + 24.0).sum::<f32>() > width { 60.0 } else { 30.0 };
    // What that leaves for the picture.
    let room = height - buttons - tags - 3.0 * ARTIST - 183.0;
    let small = room < 110.0;
    let actions = row(actions).spacing(6).wrap().vertical_spacing(6);
    let all = if small {
        let fit = ((height - buttons - 195.0) / ARTIST).clamp(0.0, 3.0) as usize;
        column![row![face(l, 72.0), name_and_rank(l, 24, 6)].spacing(12).align_y(Alignment::Center), since(s)]
            .push((fit > 0).then(|| top_artists(s, fit)))
            .push(actions)
            .push(note(fetched(l)))
            .spacing(12)
    } else {
        // (Short of the full width, it's measured, so it fits to the pixel.)
        let picture: El = if room >= width {
            face(l, width)
        } else {
            iced::widget::responsive(move |room| face(l, room.width.min(room.height))).into()
        };
        column![
            picture,
            column![name_and_rank(l, 30, if width > 250.0 { 11 } else { 7 }), since(s)].spacing(2),
            row(played.into_iter().map(tag)).spacing(6).wrap().vertical_spacing(6),
            top_artists(s, 3),
            actions,
            note(fetched(l)),
        ]
        .spacing(18)
    };
    container(all.width(width)).padding(iced::Padding::ZERO.bottom(14)).height(Length::Fill).clip(true).into()
}

/// A Truss Rating as shown: whole points.
pub(super) fn truss_rating(p: f64) -> String {
    format!("{} TR", thousands(p.round()))
}

/// Each instrument's Truss Rating.
fn skill(s: &Value) -> El<'_> {
    let all = list(s, "/skill/instruments");
    let most = all.first().and_then(|i| num(i, "/total")).unwrap_or(1.0).max(1.0);
    let parts = all.iter().take(4).map(|i| {
        let total = num(i, "/total").unwrap_or(0.0);
        let name = format!("{}, {}", instrument(word(i, "/instrument")), plural(num(i, "/runs").unwrap_or(0.0), "run"));
        part(name, truss_rating(total), (total / most) as f32)
    });
    tiles(2, parts.collect())
}

/// Which list of runs the Top runs section shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RunList {
    #[default]
    Skill,
    Hardest,
    Passes,
    Near,
    Longest,
    Played,
    Firsts,
}

/// First places' state when nobody has looked for them.
static NO_PLACES: super::Places = super::Places::None;
/// Most played's when nothing's been added up.
static NO_PLAYED: super::MostPlayed = super::MostPlayed { found: None, reading: None, error: None };

/// One list of runs at a time, picked with tabs above it: Truss Rating, hardest FCs, best passes,
/// near-FCs, longest FCs, and the songs played most.
fn top_runs<'a>(s: &'a Value, shown: RunList, places: &'a super::Places, played: &'a super::MostPlayed, open: Option<&'a OpenTime>) -> El<'a> {
    let notes = |r: &Value| count(num(r, "/notes"));
    let date = |r: &Value| word(r, "/date").to_string();
    let time = |r: &Value| show(num(r, "/time"), |ms| crate::api::clock(ms as i64));
    let acc = |r: &Value| pct1(num(r, "/accuracy"));
    let harder = |r: &Value| pct1(num(r, "/harderThan"));
    let missed = |r: &Value| count(num(r, "/missed"));
    let over = |r: &Value| count(num(r, "/excess"));
    let pts = |r: &Value| show(num(r, "/points"), |p| format!("{p:.1}"));
    let fc = |r: &Value| if r.pointer("/fc").and_then(Value::as_bool) == Some(true) { "FC".to_string() } else { String::new() };
    // Extra notes played: overstrums on frets, overhits on drums (Clone Hero's own words).
    let drums = |r: &Value| word(r, "/instrument").contains("drums");
    let near = list(s, "/nearFcs");
    let (over_head, over_word) = if !near.is_empty() && near.iter().all(drums) {
        ("Overhits", "overhits")
    } else if near.iter().any(drums) {
        ("Overs", "overstrums or overhits")
    } else {
        ("Overstrums", "overstrums")
    };
    let best = list(s, "/skill/instruments").first();
    let table: El = match shown {
        RunList::Skill => run_table(best.map_or(&[][..], |b| list(b, "/top")), &[("Accuracy", acc), ("", fc), ("TR", pts)]),
        RunList::Hardest => run_table(list(s, "/hardestFcs"), &[("Harder than", harder), ("Notes", notes), ("Date", date)]),
        RunList::Passes => run_table(list(s, "/bestPasses"), &[("Harder than", harder), ("Accuracy", acc), ("Date", date)]),
        RunList::Near => run_table(near, &[("Missed", missed), (over_head, over), ("Accuracy", acc)]),
        RunList::Longest => run_table(list(s, "/longestFcs"), &[("Notes", notes), ("Duration", time), ("Date", date)]),
        RunList::Played => most_played(s, played, open),
        RunList::Firsts => first_places(s, places),
    };
    let unrated = match num(s, "/fcsUnrated").filter(|n| *n > 0.0) {
        Some(n) => format!(" {} on unrated charts aren't ranked.", plural(n, "FC")),
        None => String::new(),
    };
    let tab = |label: &'static str, l: RunList, about: String| hint(crate::style::tab(label, shown == l, 14, Msg::Runs(l)), about);
    let tabs = row![
        tab("Truss Rating", RunList::Skill, match best {
            Some(b) => format!(
                "The runs worth the most TR on {}. Like osu!'s pp: harder charts and cleaner runs earn more, and the best runs count most. Formula {}.",
                instrument(word(b, "/instrument")).to_lowercase(),
                word(s, "/skill/version"),
            ),
            None => "The runs worth the most TR.".into(),
        }),
        tab(
            "Hardest FCs",
            RunList::Hardest,
            format!("Rated charts, normal speed or faster; sped-up runs count as harder. \u{201c}Harder than\u{201d}: the share of rated charts that are easier.{unrated}"),
        ),
        tab("Best passes", RunList::Passes, "The hardest rated charts finished with at least 80% accuracy.".into()),
        tab(
            "Near-FCs",
            RunList::Near,
            format!(
                "Never full-comboed, {} or fewer misses and {over_word} ({} in all). Closest first.",
                count(num(s, "/nearFcLimit")),
                count(num(s, "/nearFcCount"))
            ),
        ),
        tab("Longest FCs", RunList::Longest, "By number of notes, rated or not.".into()),
        tab("Most played", RunList::Played, "The songs with the most runs.".into()),
        tab(
            "First places",
            RunList::Firsts,
            "Charts this player is #1 on, on the leaderboard the game shows (at the speed of their best run on each). Clone Hero can't list them, so Truss checks each chart, one at a time, as fast as Clone Hero's servers allow. You can keep using Truss meanwhile.".into(),
        ),
    ]
    .spacing(6)
    .wrap();
    column![tabs, table].spacing(14).into()
}

/// The Most played tab: what every run adds up to, or the server's own list until they've been
/// read, with a button to read them (or the new ones). `open`: how long the game has been open,
/// for your own.
fn most_played<'a>(s: &'a Value, played: &'a super::MostPlayed, open: Option<&'a OpenTime>) -> El<'a> {
    let plays = |r: &Value| count(num(r, "/plays"));
    let time = |r: &Value| show(num(r, "/time"), |ms| crate::api::play_time(ms as u64));
    let mut totals = Vec::new();
    let rows = match &played.found {
        Some(f) => {
            totals.push(tile(crate::api::play_time(f.ms), "in submitted runs".into()));
            totals.push(tile(count(Some(f.runs as f64)), "submitted runs".into()));
            totals.push(tile(count(Some(f.songs as f64)), "songs".into()));
            f.rows.as_slice()
        }
        None => list(s, "/mostPlayed"),
    };
    if let Some(o) = open {
        totals.push(tile(crate::api::play_time(o.ms), format!("with the game open since {}", o.since)));
    }
    let totals = (!totals.is_empty()).then(|| tiles(4, totals));
    let control: El = match played.reading {
        Some((_, 0)) => row![note("Reading runs…"), small_button("Stop", Some(Msg::StopPlayed))].spacing(10).align_y(Alignment::Center).into(),
        Some((done, total)) => row![bar(done as f32 / total as f32, 6.0, style::accent), small_button("Stop", Some(Msg::StopPlayed))]
            .spacing(10)
            .align_y(Alignment::Center)
            .into(),
        None => small_button(if played.found.is_some() { "Update" } else { "Read every run" }, Some(Msg::FindPlayed)),
    };
    let failed = played.error.as_ref().map(|e| text(e.clone()).size(12).style(text::danger));
    column![].push(totals).push(control).push(failed).push(scrolling_table(rows, &[("Runs", plays), ("Time", time)])).spacing(14).into()
}

/// The First places tab: a button to look them up (each chart's leaderboard, one at a time),
/// progress while that runs, then the charts the player is #1 on.
fn first_places<'a>(s: &'a Value, places: &'a super::Places) -> El<'a> {
    use super::Places;
    let charts = num(s, "/overall/charts").unwrap_or(0.0);
    // The server allows about 50 requests a minute (its rate-limit headers), and Truss keeps to it.
    let minutes = (charts / 50.0).ceil().max(1.0);
    let ask = || note(format!("{}, about {}", plural(charts, "chart"), plural(minutes, "minute")));
    let acc = |r: &Value| pct1(num(r, "/accuracy"));
    let fc = |r: &Value| if r.pointer("/fc").and_then(Value::as_bool) == Some(true) { "FC".to_string() } else { String::new() };
    let date = |r: &Value| word(r, "/date").to_string();
    match places {
        Places::None => row![small_button("Find first places", Some(Msg::FindPlaces)), ask()].spacing(10).align_y(Alignment::Center).into(),
        // Carries on from what was kept, if anything was.
        Places::Failed(e) => column![
            text(e.clone()).size(12).style(text::danger),
            row![small_button("Try again", Some(Msg::FindPlaces)), ask()].spacing(10).align_y(Alignment::Center),
        ]
        .spacing(8)
        .into(),
        Places::Finding(_, 0, _) => row![note("Reading their newest scores…"), small_button("Stop", Some(Msg::StopPlaces))].spacing(10).align_y(Alignment::Center).into(),
        Places::Finding(done, total, firsts) => {
            let left = (f64::from(total.saturating_sub(*done)) / 50.0).ceil();
            let so_far = format!(
                "Checked {} of {} charts, {} so far. About {} left.",
                count(Some(f64::from(*done))),
                count(Some(f64::from(*total))),
                plural(f64::from(*firsts), "first place"),
                plural(left.max(1.0), "minute"),
            );
            let stop = small_button("Stop", Some(Msg::StopPlaces));
            column![note(so_far), row![bar(*done as f32 / *total as f32, 6.0, style::accent), stop].spacing(10).align_y(Alignment::Center)].spacing(8).into()
        }
        Places::Found(found) => {
            let when = found.places.checked_at.get(..10).unwrap_or("");
            let totals = vec![
                tile(count(Some(found.places.firsts() as f64)), "first places".into()),
                tile(count(Some(f64::from(found.places.checked))), format!("charts checked, last on {when}")),
            ];
            column![
                tiles(4, totals),
                small_button("Update", Some(Msg::FindPlaces)),
                scrolling_table(&found.rows, &[("Accuracy", acc), ("", fc), ("Date", date)]),
            ]
            .spacing(14)
            .into()
        }
    }
}

/// Which of the card's numbers is the hours played.
pub(super) const HOURS: usize = 6;

/// Your hours played, and how long the game has been open: they share the saved card's hours box
/// (so there's no room for the rank).
pub(super) fn both_hours(s: &Value, open: &OpenTime) -> [(String, String); 2] {
    [
        (hours(num(s, "/player/stats/totalTimePlayedMs")), "hours played".into()),
        (hours(Some(open.ms as f64)), "hours open".into()),
    ]
}

/// The card's eight numbers, (number, what it is), as on screen and in the saved card. `open`:
/// how long the game has been open, to show instead of the hours played.
pub(super) fn card_numbers(s: &Value, open: Option<&OpenTime>) -> [(String, String); 8] {
    let st = |k: &str| num(s, &format!("/player/stats/{k}"));
    let rank = |k: &str| num(s, &format!("/player/ranks/{k}")).map_or(String::new(), |r| format!("  ·  #{}", thousands(r)));
    [
        (pct(num(s, "/overall/simple")), "average accuracy".into()),
        (count(st("totalFcs")), format!("full combos{}", rank("totalFcs"))),
        (count(st("songsPlayed")), "songs played".into()),
        (show(st("totalScore"), big), "total score".into()),
        (count(st("totalStarsEarned")), format!("stars{}", rank("starsEarned"))),
        (show(st("notesHit"), big), format!("notes hit{}", rank("notesHit"))),
        match open {
            Some(o) => (hours(Some(o.ms as f64)), format!("hours open since {}", o.since)),
            None => (hours(st("totalTimePlayedMs")), format!("hours played{}", rank("hoursPlayed"))),
        },
        (count(st("highestCombo")), "highest combo".into()),
    ]
}

/// The hardest FC at 100% and the hardest sped up, for someone with both.
pub(super) fn both_fcs(s: &Value) -> Option<[&Value; 2]> {
    let get = |p: &str| s.pointer(p).filter(|v| !v.is_null());
    Some([get("/hardestFcNormal")?, get("/hardestFcFaster")?])
}

/// The FC for the hardest FC box, and its heading: the hardest at 100% (whether or not a sped-up
/// one is harder), or (`other`) the hardest sped up. A player with FCs at one speed only gets
/// that one either way.
pub(super) fn hardest_fc(s: &Value, other: bool) -> (Option<&Value>, &'static str) {
    let get = |p: &str| s.pointer(p).filter(|v| !v.is_null());
    match (get("/hardestFcNormal"), get("/hardestFcFaster")) {
        (Some(normal), Some(faster)) => {
            if other { (Some(faster), "HARDEST SPED-UP FC") } else { (Some(normal), "HARDEST FC AT 100%") }
        }
        // FCs at one speed only: nothing to switch to.
        _ => (get("/hardestFcs/0"), "HARDEST FC"),
    }
}

fn song(r: &Value) -> String {
    match word(r, "/name") {
        "" => "Hidden song".into(),
        n => n.into(),
    }
}

/// Artist, instrument, speed and modifiers of a run.
fn song_about(r: &Value) -> String {
    let mut v = vec![word(r, "/artist").to_string(), instrument(word(r, "/instrument")).to_string()];
    if word(r, "/difficulty") != "expert" {
        v.push(difficulty(word(r, "/difficulty")).into());
    }
    if let Some(sp) = num(r, "/speed").filter(|s| *s != 100.0) {
        v.push(speed_note(sp, num(r, "/chartTier")));
    }
    v.extend(list(r, "/modifiers").iter().filter_map(Value::as_str).map(String::from));
    v.retain(|t| !t.is_empty());
    v.join("  ·  ")
}

/// A run's speed, with its chart's tier at normal speed (the tier shown is at the speed played).
pub(super) fn speed_note(speed: f64, chart_tier: Option<f64>) -> String {
    match chart_tier {
        Some(t) => format!("{speed:.0}% speed (tier {t:.0} at 100%)"),
        None => format!("{speed:.0}% speed"),
    }
}

// ---------- The stats ----------

/// A table's columns after the song: the heading, and what each row shows.
type Cols<'c> = &'c [(&'static str, fn(&Value) -> String)];

fn run_table<'a>(rows: &'a [Value], cols: Cols) -> El<'a> {
    if rows.is_empty() {
        return note("None yet.");
    }
    column![table_head(cols), table_rows(rows, cols)].spacing(8).into()
}

/// The same for a long list: the rows scroll in a box of their own, under the headings.
fn scrolling_table<'a>(rows: &'a [Value], cols: Cols) -> El<'a> {
    const HEIGHT: f32 = 420.0;
    /// Room for the scroll bar, beside the last column.
    const BAR: iced::Padding = iced::Padding { top: 0.0, right: 18.0, bottom: 0.0, left: 0.0 };
    if rows.is_empty() {
        return note("None yet.");
    }
    let list = scrollable(container(table_rows(rows, cols)).padding(BAR)).width(Length::Fill);
    column![container(table_head(cols)).padding(BAR), container(list).max_height(HEIGHT)].spacing(8).into()
}

fn table_head<'a>(cols: Cols) -> El<'a> {
    let mut head = row![space().width(26), line("Song", 12).style(muted).width(Length::Fill)].spacing(12);
    for (name, _) in cols {
        head = head.push(line(*name, 12).style(muted).width(90).align_x(Alignment::End));
    }
    head.into()
}

fn table_rows<'a>(rows: &'a [Value], cols: Cols) -> El<'a> {
    let mut out = column![];
    for (i, r) in rows.iter().enumerate() {
        // A run's tier; a song (all its runs together) has its place in the list.
        let lead: El = match r.get("tier") {
            Some(_) => chip(num(r, "/tier"), 26.0),
            None => line((i + 1).to_string(), 12).style(muted).width(26).align_x(Alignment::Center).into(),
        };
        // A run opens its card; a song (all its runs together) its page.
        let run = r.pointer("/id").and_then(Value::as_u64).filter(|id| *id > 0);
        let name: El = match r.pointer("/url").and_then(Value::as_str).filter(|_| run.is_none()) {
            Some(u) => button(line(song(r), 14)).padding(0).style(style::nav_button(true)).on_press(Msg::Open(u.to_string())).into(),
            None => line(song(r), 14).into(),
        };
        let mut l = row![lead, cell(column![name, line(song_about(r), 11).style(muted)].spacing(1), Length::Fill)]
            .spacing(12)
            .align_y(Alignment::Center);
        for (name, f) in cols {
            let shown = f(r);
            let full = shown == "FC";
            let mut t = line(shown, 13).width(90).align_x(Alignment::End);
            // What a list goes by, and full combos, stand out.
            if full || *name == "TR" {
                t = t.font(crate::BOLD);
            }
            l = l.push(if full { t.style(gold) } else { t });
        }
        out = match run {
            Some(id) => out.push(button(l.padding([4, 0])).padding(0).width(Length::Fill).style(row_style).on_press(Msg::Card(id))),
            None => out.push(l),
        };
    }
    // (A run's row has space of its own, to be lit up when it's pointed at.)
    let runs = rows.first().is_some_and(|r| r.pointer("/id").and_then(Value::as_u64).is_some_and(|id| id > 0));
    out.spacing(if runs { 0 } else { 8 }).into()
}

fn tier_panel(t: &Value) -> El<'_> {
    let tiers = list(t, "/tiers");
    let lowest = tiers.iter().filter_map(|x| num(x, "/accuracy")).fold(100.0, f64::min);
    let lo = ((lowest / 10.0).floor() * 10.0).min(90.0);
    // The instrument, and where its bars start and end.
    let head = row![text(instrument(word(t, "/instrument"))).size(15).font(crate::BOLD).width(Length::Fill), line(format!("{lo:.0}–100%"), 12).style(muted)];
    let mut out = column![head.align_y(Alignment::Center)].spacing(9);
    for x in tiers {
        let acc = num(x, "/accuracy").unwrap_or(0.0);
        let colour = TIERS[(num(x, "/tier").unwrap_or(0.0) as usize).min(6)];
        out = out.push(
            row![
                chip(num(x, "/tier"), 22.0),
                container(bar(((acc - lo) / (100.0 - lo)) as f32, 6.0, move |_| colour)).width(Length::Fill),
                line(pct1(Some(acc)), 13).font(crate::BOLD).width(52).align_x(Alignment::End),
                line(format!("{}, {}", plural(num(x, "/count").unwrap_or(0.0), "chart"), plural(num(x, "/fcs").unwrap_or(0.0), "FC")), 12)
                    .style(muted)
                    .width(120),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        );
    }
    let mut marks = Vec::new();
    for (at, label) in [("/comfort", "comfortable up to"), ("/fcZone", "FCs up to"), ("/wall", "under 90% from")] {
        if let Some(c) = num(t, at) {
            marks.push(tile(format!("Tier {c:.0}"), label.into()));
        }
    }
    if !marks.is_empty() {
        out = out.push(container(tiles(3, marks)).padding(iced::Padding::ZERO.top(8)));
    }
    out.into()
}

/// Average accuracy by month.
struct Trend(Vec<(String, f64)>);

impl canvas::Program<Msg> for Trend {
    type State = ();

    fn draw(&self, _: &(), renderer: &Renderer, theme: &Theme, bounds: Rectangle, _: mouse::Cursor) -> Vec<canvas::Geometry> {
        let mut f = Frame::new(renderer, bounds.size());
        let (w, h) = (bounds.width, bounds.height);
        let (left, right, top, bottom) = (44.0, 30.0, 10.0, 24.0);
        let lo = self.0.iter().map(|m| m.1).fold(100.0, f64::min) - 0.5;
        let hi = (self.0.iter().map(|m| m.1).fold(0.0, f64::max) + 0.5).min(100.0);
        let (lo, hi) = (lo.floor().max(0.0), hi.ceil().max(lo.floor() + 1.0));
        let x = |i: usize| left + (w - left - right) * i as f32 / (self.0.len() - 1) as f32;
        let y = |a: f64| top + (h - top - bottom) * ((hi - a) / (hi - lo)) as f32;
        let label = |f: &mut Frame, s: String, p: Point, align: iced::widget::text::Alignment| {
            f.fill_text(Text { content: s, position: p, color: style::muted(theme), size: 11.0.into(), align_x: align, ..Default::default() });
        };
        for a in [lo, (lo + hi) / 2.0, hi] {
            let yy = y(a);
            f.stroke(&Path::line(Point::new(left, yy), Point::new(w - right, yy)), Stroke::default().with_color(style::hairline(theme)));
            label(&mut f, format!("{a}%"), Point::new(left - 6.0, yy - 7.0), iced::widget::text::Alignment::Right);
        }
        let path = Path::new(|b| {
            for (i, m) in self.0.iter().enumerate() {
                let p = Point::new(x(i), y(m.1));
                if i == 0 { b.move_to(p) } else { b.line_to(p) }
            }
        });
        // Shaded underneath, fading out towards the bottom.
        let under = Path::new(|b| {
            b.move_to(Point::new(x(0), y(lo)));
            for (i, m) in self.0.iter().enumerate() {
                b.line_to(Point::new(x(i), y(m.1)));
            }
            b.line_to(Point::new(x(self.0.len() - 1), y(lo)));
            b.close();
        });
        let fade = canvas::gradient::Linear::new(Point::new(0.0, top), Point::new(0.0, h - bottom))
            .add_stop(0.0, style::accent(theme).scale_alpha(0.28))
            .add_stop(1.0, style::accent(theme).scale_alpha(0.0));
        f.fill(&under, fade);
        f.stroke(&path, Stroke::default().with_color(style::accent(theme)).with_width(2.0));
        let step = self.0.len().div_ceil(8);
        for (i, m) in self.0.iter().enumerate() {
            f.fill(&Path::circle(Point::new(x(i), y(m.1)), 3.5), style::accent(theme));
            if i % step == 0 {
                let align = if i == 0 { iced::widget::text::Alignment::Left } else { iced::widget::text::Alignment::Center };
                label(&mut f, m.0.clone(), Point::new(x(i), h - 16.0), align);
            }
        }
        vec![f.into_geometry()]
    }
}

fn form(s: &Value) -> El<'_> {
    let months = list(s, "/form/months");
    let recent: Vec<(String, f64)> = months
        .iter()
        .skip(months.len().saturating_sub(24))
        .filter_map(|m| Some((word(m, "/month").to_string(), num(m, "/accuracy")?)))
        .collect();
    let chart: El = if recent.len() < 2 {
        note("Not enough data: scores from at least two months are needed.")
    } else {
        Canvas::new(Trend(recent)).width(Length::Fill).height(200).into()
    };
    let change = num(s, "/form/recent/change").map(|c| {
        let clear = s.pointer("/form/recent/clear") == Some(&Value::Bool(true));
        let label = format!(
            "newest {} best runs against the {} before{}",
            count(num(s, "/form/recent/recent")),
            count(num(s, "/form/recent/before")),
            if clear { "" } else { " (too close to call)" }
        );
        tile(format!("{} points", signed(c)), label)
    });
    column![chart].push(change).spacing(14).into()
}

fn boards(s: &Value) -> El<'_> {
    let head = ["Instrument", "Difficulty", "Charts", "Accuracy", "By notes", "FCs", "FC rate"];
    let widths = |i: usize| if i < 2 { Length::FillPortion(3) } else { Length::FillPortion(2) };
    let line_of = |cells: Vec<String>, dim: bool| {
        let mut r = row![].spacing(12);
        for (i, c) in cells.into_iter().enumerate() {
            let t = line(c, if dim { 12 } else { 13 }).width(widths(i)).align_x(if i < 2 { Alignment::Start } else { Alignment::End });
            r = r.push(if dim { t.style(muted) } else { t });
        }
        r
    };
    let mut out = column![line_of(head.map(String::from).to_vec(), true)].spacing(8);
    for b in list(s, "/boards") {
        out = out.push(line_of(
            vec![
                instrument(word(b, "/instrument")).into(),
                difficulty(word(b, "/difficulty")).into(),
                count(num(b, "/charts")),
                pct(num(b, "/simple")),
                pct(num(b, "/weighted")),
                count(num(b, "/fcs")),
                pct1(num(b, "/fcRate")),
            ],
            false,
        ));
    }
    out.into()
}

/// Everything about one player, down the right of the page. `narrow`: too little room for two
/// instruments' tiers side by side.
fn details<'a>(l: &'a Loaded, narrow: bool, hours: Option<(&'a OpenTime, bool)>, runs: RunList, places: &'a super::Places, played: &'a super::MostPlayed, open: Option<&'a OpenTime>) -> El<'a> {
    let s = &l.stats;
    let mut averages = vec![
        tile(pct(num(s, "/overall/simple")), "average accuracy".into()),
        tile(pct(num(s, "/overall/weighted")), "accuracy by notes".into()),
    ];
    if let Some(n) = num(s, "/overall/expert/charts").filter(|n| *n > 0.0) {
        averages.push(tile(pct(num(s, "/overall/expert/simple")), format!("Expert only, {}", plural(n, "chart"))));
    }
    // (With one instrument and difficulty, the table would only say the same again.)
    let table = (list(s, "/boards").len() > 1).then(|| boards(s));
    let averages = column![tiles(3, averages)].push(table).spacing(18);
    let (matched, ratable) = (num(s, "/match/matched"), num(s, "/match/ratable"));
    let share = matched.zip(ratable).filter(|(_, r)| *r > 0.0).map(|(m, r)| 100.0 * m / r);
    let own = match num(s, "/match/local").filter(|n| *n > 0.0) {
        Some(n) => format!(", {} rated from the copy in your library", count(Some(n))),
        None => String::new(),
    };
    let rated = format!(
        "Expert, normal speed, no modifiers, on rated charts, for tiers with at least 5. Comfortable: 95% accuracy or better. FCs: at least a quarter of the charts. {} of {} Expert charts ({}) have a Fretwork rating ({} by their notes, {} by name{own}); the rest are left out of the rated stats.",
        count(matched),
        count(ratable),
        show(share, |s| format!("{s:.0}%")),
        count(num(s, "/match/byHash")),
        count(num(s, "/match/byName")),
    );
    let tiers: Vec<El> = list(s, "/tiers").iter().map(tier_panel).collect();
    // Two instruments or more side by side; one alone across the page.
    let by_tier = match tiers.len() {
        0 => note("Not enough data."),
        1 => tiers.into_iter().next().unwrap(),
        _ => tiles(if narrow { 1 } else { 2 }, tiers),
    };
    // The best instrument's Truss Rating is in the card's header; the rest only matter for
    // someone with points on more than one (an empty stand-in otherwise keeps the layout's shape).
    let per_instrument: El = if list(s, "/skill/instruments").len() > 1 {
        section("Truss Rating by instrument", "", skill(s))
    } else {
        space().width(0).height(0).into()
    };
    let top = row![container(rating(s, 72).unwrap_or_else(|| space().into())).width(Length::FillPortion(5)), container(hardest_fcs(s)).width(Length::FillPortion(6))]
        .spacing(24)
        .align_y(Alignment::End);
    let hero = column![top].push(combos(s)).spacing(22);
    column![
        hero,
        column![hairline(), numbers(s, hours)].spacing(20),
        section(
            "Averages",
            "The best run on each chart, on every instrument, difficulty and speed. By notes, long charts count for more.",
            averages,
        ),
        per_instrument,
        section("Top runs", "", top_runs(s, runs, places, played, open)),
        section("Accuracy by tier", rated, by_tier),
        section("Form", "Average accuracy by the month the standing best runs were set. The change allows for how hard the charts are.", form(s)),
    ]
    .spacing(26)
    .into()
}

// ---------- Comparing ----------

fn shared_list<'a>(title: String, rows: Vec<Shared>, flip: bool) -> El<'a> {
    let mut out = column![text(title).size(14).font(crate::BOLD)].spacing(8);
    if rows.is_empty() {
        out = out.push(note("None."));
    }
    for r in rows {
        let (me, them) = if flip { (r.b, r.a) } else { (r.a, r.b) };
        let acc = |(a, fc): (f64, bool)| if fc { "FC".to_string() } else { format!("{a:.1}%") };
        let mut about = vec![r.artist, instrument(&r.instrument).to_string()];
        if r.difficulty != "expert" {
            about.push(difficulty(&r.difficulty).into());
        }
        about.retain(|t| !t.is_empty());
        let name = if r.name.is_empty() { "Hidden song".to_string() } else { r.name };
        out = out.push(
            row![
                cell(column![line(name, 13), line(about.join("  ·  "), 11).style(muted)].spacing(1), Length::Fill),
                line(acc(me), 13).font(crate::BOLD).style(accent).width(52).align_x(Alignment::End),
                line(acc(them), 13).style(muted).width(52).align_x(Alignment::End),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
    }
    out.width(Length::Fill).into()
}

/// One number of both players', for the bar they share.
#[derive(Debug, Clone)]
pub(super) struct Duel {
    pub label: &'static str,
    pub shown: [String; 2],
    /// Who's better: 1 the first, -1 the second, 0 neither (or it isn't a contest).
    pub lead: i8,
    /// The first's part of the bar, 0 to 1.
    pub share: f32,
}

/// Both players' numbers. (Their Truss Ratings and ranks are up with their names.)
pub(super) fn duels(x: &Value, y: &Value) -> Vec<Duel> {
    /// What a bar is shared by: the numbers themselves, or for accuracy, what each one missed
    /// (99% against 98% is half as many misses, and nearly the same number).
    #[derive(PartialEq)]
    enum By {
        Number,
        Misses,
    }
    // (what, where it is, how it's shown, whether more is better or it's no contest, the bar)
    type Row = (&'static str, &'static str, fn(Option<f64>) -> String, bool, By);
    let bigs: fn(Option<f64>) -> String = |n| show(n, big);
    let tier: fn(Option<f64>) -> String = |n| show(n, |n| format!("Tier {n:.0}"));
    let rows: [Row; 12] = [
        ("Average accuracy", "/overall/simple", pct, true, By::Misses),
        ("Full combos", "/player/stats/totalFcs", count, true, By::Number),
        ("Expert accuracy", "/overall/expert/simple", pct, true, By::Misses),
        ("FC rate", "/overall/fcRate", pct1, true, By::Number),
        ("Accuracy by notes", "/overall/weighted", pct, true, By::Misses),
        ("Hardest FC at 100%", "/hardestFcNormal/tier", tier, true, By::Number),
        ("Total score", "/player/stats/totalScore", bigs, true, By::Number),
        ("Stars", "/player/stats/totalStarsEarned", count, true, By::Number),
        ("Notes hit", "/player/stats/notesHit", bigs, true, By::Number),
        ("Highest combo", "/player/stats/highestCombo", count, true, By::Number),
        ("Songs played", "/player/stats/songsPlayed", count, false, By::Number),
        ("Hours played", "/player/stats/totalTimePlayedMs", hours, false, By::Number),
    ];
    let one = |(label, path, f, contest, by): Row| {
        let (p, q) = (num(x, path), num(y, path));
        let shown = [f(p), f(q)];
        // Equal as shown counts as equal.
        let lead = match (p, q) {
            (Some(p), Some(q)) if contest && shown[0] != shown[1] => if p > q { 1 } else { -1 },
            _ => 0,
        };
        let (p, q) = (p.unwrap_or(0.0), q.unwrap_or(0.0));
        let (a, b) = if by == By::Misses { ((100.0 - q).max(0.0), (100.0 - p).max(0.0)) } else { (p, q) };
        let share = if a + b > 0.0 { (a / (a + b)) as f32 } else { 0.5 };
        Duel { label, shown, lead, share: share.clamp(0.02, 0.98) }
    };
    rows.map(one).into()
}

/// The better number in the accent colour, the other fainter; both plain when they're level.
fn ahead(t: iced::widget::Text<'_>, o: std::cmp::Ordering) -> iced::widget::Text<'_> {
    match o {
        std::cmp::Ordering::Greater => t.style(accent),
        std::cmp::Ordering::Equal => t,
        std::cmp::Ordering::Less => t.style(muted),
    }
}

/// A duel's numbers either side of what they are, over the bar.
fn duel<'a>(d: Duel) -> El<'a> {
    let side = |s: &str, o| ahead(line(s.to_string(), 17).font(crate::BOLD), o);
    let words = row![
        side(&d.shown[0], d.lead.cmp(&0)).width(Length::FillPortion(2)),
        line(d.label, 12).style(muted).width(Length::FillPortion(3)).align_x(Alignment::Center),
        side(&d.shown[1], 0.cmp(&d.lead)).width(Length::FillPortion(2)).align_x(Alignment::End),
    ]
    .align_y(Alignment::Center);
    let cut = (d.share * 1000.0) as u16;
    let bar = row![piece(cut, 5.0, d.lead > 0, 0.22), piece(1000 - cut, 5.0, d.lead < 0, 0.22)].spacing(3);
    column![words, bar].spacing(6).width(Length::Fill).into()
}

/// A part of a bar: in the accent colour, or plain.
fn piece<'a>(share: u16, high: f32, lit: bool, alpha: f32) -> El<'a> {
    container(space())
        .height(high)
        .width(Length::FillPortion(share.max(1)))
        .style(move |t: &Theme| container::Style {
            background: Some(if lit { style::accent(t) } else { wash(t, alpha) }.into()),
            border: Border::default().rounded(high / 2.0),
            ..Default::default()
        })
        .into()
}

/// Who a player is, at their end of the page: the second one's is the other way round, so they
/// face each other.
fn contender<'a>(l: &'a Loaded, second: bool, narrow: bool) -> El<'a> {
    let s = &l.stats;
    let page = button(line("Leaderboard page ↗", 13)).padding(0).style(style::nav_button(false)).on_press(Msg::Open(word(s, "/player/page").to_string()));
    let size = match l.name.chars().count() * if narrow { 8 } else { 5 } {
        0..=90 => 30,
        91..=136 => 20,
        _ => 15,
    };
    let name = line(l.name.clone(), size).font(crate::BOLD);
    let rank = num(s, "/player/ranks/totalScore")
        .map(|r| hint(line(format!("#{}", thousands(r)), size * 2 / 3).font(crate::BOLD).style(accent), "Rank by total score"));
    let side = if second { Alignment::End } else { Alignment::Start };
    let name = match rank {
        Some(r) if second => row![r, name],
        Some(r) => row![name, r],
        None => row![name],
    };
    let words = column![name.spacing(9).align_y(Alignment::Center), since(s), page].spacing(3).align_x(side);
    let words = container(words).width(Length::Fill).align_x(side).clip(true);
    let face = face(l, if narrow { 96.0 } else { 124.0 });
    if second { row![words, face] } else { row![face, words] }.spacing(18).align_y(Alignment::Center).width(Length::Fill).into()
}

/// Their Truss Rating, at their end too.
fn contender_rating(l: &Loaded, second: bool, narrow: bool) -> El<'_> {
    let s = &l.stats;
    let side = if second { Alignment::End } else { Alignment::Start };
    let words = num(s, "/skill/best").map(|p| {
        let label = format!("Truss Rating on {}", instrument(word(s, "/skill/bestInstrument")).to_lowercase());
        column![line(thousands(p), if narrow { 48 } else { 68 }).line_height(1.1).font(crate::BOLD), line(label, 14).style(muted)].align_x(side)
    });
    container(column![].push(words)).width(Length::FillPortion(3)).align_x(side).into()
}

/// One player's hardest FC, full combos by tier and artists. `other_fc`: their hardest FC is the
/// other speed's (the saved comparison's too).
fn half<'a>(l: &'a Loaded, side: Side, other_fc: bool) -> El<'a> {
    let s = &l.stats;
    let speeds = both_fcs(s).map(|_| switch([line("100%", 12).into(), line("Sped up", 12).into()], other_fc, Msg::SwitchFc(side)));
    let head = row![line("Hardest FC", 12).style(muted)].push(speeds).spacing(8).height(20).align_y(Alignment::Center);
    let hardest = column![head, hardest_fc(s, other_fc).0.map_or_else(no_fc, fc_row)].spacing(8);
    let combos = column![line("Full combos by tier", 12).style(muted)].push(combos(s)).spacing(10);
    column![hardest, combos, top_artists(s, 3)].spacing(22).width(Length::Fill).into()
}

/// Two players: facing each other at the top with the score between them, then every number as a
/// bar they share, then each one's own.
fn comparison<'a>(a: &'a Loaded, b: &'a Loaded, other_fc: [bool; 2], narrow: bool) -> El<'a> {
    let v = versus::compare(&a.runs, &b.runs, LEADS);
    let mut about = "Charts each one is ahead on, of those both have played at the same speed and with the same modifiers.".to_string();
    if v.unlike > 0 {
        about += &format!(" {} more were played at other speeds or with other modifiers, so they aren't counted.", thousands(v.unlike as f64));
    }
    let gap = if narrow { 32 } else { 56 };
    let size = if narrow { 40 } else { 56 };
    let wins = |n: usize, other: usize| ahead(line(thousands(n as f64), size).line_height(1.1).font(crate::BOLD), n.cmp(&other));
    let shared = match (v.shared, v.ties) {
        (0, _) => "No charts in common".to_string(),
        (n, 0) => format!("{} in common", plural(n as f64, "chart")),
        (n, t) => format!("{} in common  ·  {} tied", plural(n as f64, "chart"), thousands(t as f64)),
    };
    let score = column![
        row![
            wins(v.a_wins, v.b_wins).width(Length::Fill).align_x(Alignment::End),
            line("–", size).line_height(1.1).style(muted),
            wins(v.b_wins, v.a_wins).width(Length::Fill),
        ]
        .spacing(14),
        line(shared, 14).style(muted),
    ]
    .align_x(Alignment::Center);
    let score = container(hint(score, about)).center_x(Length::FillPortion(4));
    let of = |n: usize| (n.min(60_000)) as u16;
    let mut bar = row![].spacing(3);
    for (n, lit, alpha) in [(v.a_wins, v.a_wins > v.b_wins, 0.45), (v.ties, false, 0.13), (v.b_wins, v.b_wins > v.a_wins, 0.45)] {
        bar = bar.push((n > 0).then(|| piece(of(n), 10.0, lit, alpha)));
    }
    let top = column![
        row![contender(a, false, narrow), contender(b, true, narrow)].spacing(gap),
        row![contender_rating(a, false, narrow), score, contender_rating(b, true, narrow)].align_y(Alignment::Center),
        bar,
    ]
    .spacing(22);
    let all = duels(&a.stats, &b.stats).into_iter().map(duel).collect();
    let mut out = column![
        top,
        hairline(),
        pairs(all, gap),
        hairline(),
        row![half(a, Side::Main, other_fc[0]), half(b, Side::Other, other_fc[1])].spacing(gap),
    ]
    .spacing(26);
    if v.shared > 0 {
        let leads = row![
            shared_list(format!("{} is furthest ahead", a.name), v.a_leads, false),
            shared_list(format!("{} is furthest ahead", b.name), v.b_leads, true),
        ];
        out = out.push(hairline()).push(leads.spacing(gap));
    }
    out.into()
}

/// Two on a line, in line with the two players' halves.
fn pairs<'a>(all: Vec<El<'a>>, gap: u32) -> El<'a> {
    let mut out = column![].spacing(20);
    let mut all = all.into_iter();
    while let Some(one) = all.next() {
        out = out.push(row![one, all.next().unwrap_or_else(|| space().width(Length::Fill).into())].spacing(gap));
    }
    out.into()
}

// ---------- Saving a card ----------

/// The card to be saved, over the dimmed page: every layout to choose from, and the chosen one
/// big. Clicking beside it closes it, as Esc does.
pub(super) fn preview(p: &super::Preview, window: Size) -> El<'_> {
    use super::card_layouts::Layout;
    const THUMB: f32 = 74.0;
    let room = Size::new((window.width - 80.0).clamp(320.0, 1100.0), (window.height - THUMB - 190.0).max(120.0));
    let fit = |l: Layout, room: Size| {
        let (w, h) = l.size();
        let k = (room.width / w).min(room.height / h);
        Size::new(w * k, h * k)
    };
    // As big as the widest layout needs, so nothing moves when another's picked.
    let most = Layout::ALL.map(|l| fit(l, room));
    let area = Size::new(room.width, most.iter().fold(0.0f32, |h, s| h.max(s.height)));
    let size = fit(p.layout, area);
    let ready = matches!(p.drawn.get(&p.layout), Some(Some(_)));
    let shown: El = match p.drawn.get(&p.layout) {
        Some(Some(d)) => {
            let img = image(d.shown.clone()).width(size.width).height(size.height).filter_method(image::FilterMethod::Linear).border_radius(8);
            // A picture this big takes a moment to get to the graphics card: the small one, under
            // it, shows until then.
            let under = image(d.small.clone()).width(size.width).height(size.height).filter_method(image::FilterMethod::Linear).border_radius(8);
            iced::widget::mouse_area(iced::widget::stack![under, img]).on_right_press(Msg::CopyCard).into()
        }
        Some(None) => note("Couldn't draw this card."),
        None => note("Drawing…"),
    };
    let shown = container(shown).center_x(area.width).center_y(area.height);
    let choice = |l: Layout| -> El {
        let on = p.layout == l;
        let s = fit(l, Size::new(150.0, THUMB));
        let small: El = match p.drawn.get(&l) {
            Some(Some(d)) => image(d.small.clone()).width(s.width).height(s.height).border_radius(4).into(),
            _ => space().width(s.width).height(s.height).into(),
        };
        let words = line(l.label(), 12);
        button(column![container(small).center_y(THUMB), words].spacing(5).align_x(Alignment::Center))
            .padding([8, 12])
            .style(move |t: &Theme, s| button::Style {
                background: (on || s == button::Status::Hovered).then(|| wash(t, 0.08).into()),
                text_color: if on || s == button::Status::Hovered { style::fg(t) } else { style::muted(t) },
                border: Border { color: if on { style::accent(t) } else { Color::TRANSPARENT }, width: 1.5, radius: 8.0.into() },
                ..Default::default()
            })
            .on_press(Msg::CardLayout(l))
            .into()
    };
    let choices = container(row(Layout::ALL.map(choice)).spacing(8)).center_x(area.width);
    let word = match &p.note {
        Some(Ok(n)) => text(n.clone()).style(text::success),
        Some(Err(e)) => text(e.clone()).style(text::danger),
        None => text(""),
    };
    let buttons = row![word.size(12).width(Length::Fill)]
        .push(p.saved.is_some().then(|| small_button("Show in folder", Some(Msg::ShowSaved))))
        .push(small_button("Copy", ready.then_some(Msg::CopyCard)))
        .push(button(text("Save as PNG").size(13)).padding([6, 14]).on_press_maybe(ready.then_some(Msg::WriteCard)))
        .push(small_button("Close", Some(Msg::CloseCard)))
        .spacing(8)
        .align_y(Alignment::Center)
        .width(area.width);
    let panel = container(column![shown, choices, buttons].spacing(12)).padding(14).style(|t: &Theme| container::Style {
        border: Border { radius: 12.0.into(), ..style::panel_solid(t).border },
        ..style::panel_solid(t)
    });
    iced::widget::opaque(
        iced::widget::mouse_area(
            container(iced::widget::opaque(panel))
                .center(Length::Fill)
                .style(|_: &Theme| container::Style { background: Some(Color::from_rgba8(0, 0, 0, 0.6).into()), ..Default::default() }),
        )
        .on_press(Msg::CloseCard),
    )
}

// ---------- The page ----------

fn search_box<'a>(s: &'a Search, side: Side, hint: &'a str, label: &'a str) -> El<'a> {
    let ready = !s.running && !s.text.trim().is_empty();
    let mut c = column![
        row![
            text_input(hint, &s.text)
                .on_input(move |t| Msg::Query(side, t))
                .on_submit(Msg::Find(side))
                .size(14)
                .padding([7, 12])
                .width(260)
                .style(input),
            button(text(if s.running { "Looking…" } else { label }).size(13))
                .padding([7, 14])
                .style(shaded)
                .on_press_maybe(ready.then_some(Msg::Find(side))),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
    ]
    .spacing(8);
    if let Some(n) = &s.note {
        c = c.push(note(n.clone()));
    }
    if !s.picks.is_empty() {
        let picks = s.picks.iter().map(|(id, n)| small_button(n.clone(), Some(Msg::Pick(side, *id))));
        c = c.push(note("Which player?")).push(row(picks).spacing(6).wrap().vertical_spacing(6));
    }
    c.into()
}

/// A player that isn't ready to show: how far it's got, or what went wrong.
fn waiting<'a>(s: &Slot, side: Side) -> El<'a> {
    match &s.state {
        State::Failed(e) => column![text(e.clone()).size(13).style(text::danger), small_button("Try again", Some(Msg::Refresh(side)))].spacing(8).into(),
        State::Loading(_, 0) => note("Loading…"),
        State::Loading(page, pages) => {
            let mut c = column![
                note(format!("Fetching scores: page {page} of {pages}")),
                container(progress_bar(0.0..=*pages as f32, *page as f32).girth(6)).max_width(420)
            ]
            .spacing(6);
            if *pages > 60 {
                c = c.push(note("That's a lot of scores. They're fetched slowly to go easy on Clone Hero's server, then kept on this computer."));
            }
            c.into()
        }
        State::Ready(_) => space().into(),
    }
}

fn fetched(l: &Loaded) -> String {
    let at = word(&l.stats, "/fetchedAt");
    let at = chrono::DateTime::parse_from_rfc3339(at).map(|t| t.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string());
    let more = if l.stats["truncated"] == true { " (only the newest scores: there are too many to read them all)" } else { "" };
    format!("Fetched {}{more}", at.unwrap_or_default())
}

impl PlayersTool {
    pub fn view<'a>(&'a self, me: Option<u64>) -> El<'a> {
        iced::widget::responsive(move |size| self.page(me, size)).into()
    }

    /// The whole page is one card, laid out like a score's: this puts the player's picture,
    /// blurred, behind all of it (and the tabs above).
    pub fn on_backdrop<'a, M: 'a>(&'a self, page: Element<'a, M>) -> Element<'a, M> {
        let of = |s: &'a Option<Slot>, i: usize| s.as_ref().and_then(Slot::ready).and_then(|l| l.backdrop.as_ref()).map(|b| &b[i]);
        // Two players' pictures fade into each other.
        let behind = if self.other.is_none() { [of(&self.main, 0), None] } else { [of(&self.main, 1), of(&self.other, 2)] };
        let mut all = iced::widget::Stack::new().push(container(page).width(Length::Fill).height(Length::Fill));
        for b in behind.into_iter().flatten() {
            all = all.push_under(image(b.clone()).width(Length::Fill).height(Length::Fill).content_fit(iced::ContentFit::Fill));
        }
        all.into()
    }

    fn page<'a>(&'a self, me: Option<u64>, size: Size) -> El<'a> {
        let narrow = size.width < 1050.0;
        let is_me = |s: &Slot| Some(s.id) == me;
        let mut top = row![search_box(&self.find, Side::Main, "Clone Hero username", "Find player")].spacing(24);
        if self.main.is_some() {
            top = top.push(search_box(&self.find_other, Side::Other, "Compare with…", "Compare"));
        }
        let mut actions: Vec<El> = Vec::new();
        let mut under = None;
        if let Some(m) = &self.main {
            let ready = m.ready();
            let save = |label: &'static str| small_button(label, Some(Msg::SaveCard));
            if self.other.is_some() {
                actions.push(small_button("Stop comparing", Some(Msg::StopCompare)));
                if self.other.as_ref().is_some_and(|o| o.ready().is_some()) {
                    actions.push(small_button("Refresh both", ready.map(|_| Msg::RefreshBoth)));
                    if ready.is_some() {
                        actions.push(save("Save as PNG"));
                    }
                }
            } else {
                actions.push(small_button("Refresh", ready.map(|_| Msg::Refresh(Side::Main))));
            }
            if let Some(l) = ready.filter(|_| self.other.is_none()) {
                actions.push(save("Save as PNG"));
                actions.push(small_button("Leaderboard page ↗", Some(Msg::Open(word(&l.stats, "/player/page").to_string()))));
            }
            if me.is_some() && !is_me(m) {
                if self.other.is_none() {
                    // Beside the search boxes, or under them where there's no room.
                    let go = |label: &'static str, msg| button(text(label).size(13)).padding([7, 14]).style(shaded).on_press(msg);
                    let go = row![go("Compare with me", Msg::WithMe), go("My card", Msg::Me)].spacing(8);
                    if size.width < 1010.0 {
                        under = Some(go);
                    } else {
                        top = top.push(go);
                    }
                } else {
                    actions.push(small_button("My card", Some(Msg::Me)));
                }
            }
        }
        // (The search boxes and the space around them take 71.)
        let above = if under.is_some() { 114.0 } else { 71.0 };
        let top = column![top].push(under).spacing(12);
        let credit = || {
            note(
                "Scores come from Clone Hero's leaderboards, read by open-chl-api, an unofficial client not affiliated with Clone Hero. Difficulty is worked out with Fretwork by Staycation, for charts on Chorus Encore and RhythmVerse.",
            )
        };
        // Room for the scroll bar, beside what scrolls.
        let bar = iced::Padding { top: 0.0, right: 24.0, bottom: 20.0, left: 0.0 };
        let scrolls = |c: El<'a>| scrollable(container(column![c, credit()].spacing(26)).padding(bar)).width(Length::Fill).height(Length::Fill);
        let buttons = |actions: Vec<El<'a>>| row(actions).spacing(8).wrap().vertical_spacing(8);
        let body: El = match (&self.main, &self.other) {
            (None, _) => scrolls(note(
                "Type a Clone Hero username for a player card, averages, hardest FCs and Truss Rating. Load a leaderboard in Clone Hero while signed in, and your own card shows here by itself.",
            ))
            .into(),
            (Some(m), None) => match m.ready() {
                Some(l) => {
                    let open = self.open_time_of(m.id);
                    let side = Size::new(if narrow { 190.0 } else { 270.0 }, size.height - above);
                    let places = self.places.get(&m.id).unwrap_or(&NO_PLACES);
                    let played = self.played.get(&m.id).unwrap_or(&NO_PLAYED);
                    let right = details(l, narrow, open.map(|t| (t, self.show_open)), self.runs, places, played, open);
                    row![side_column(l, side, actions), scrolls(right)].spacing(if narrow { 28 } else { 44 }).into()
                }
                None => column![buttons(actions), waiting(m, Side::Main)].spacing(16).into(),
            },
            (Some(m), Some(o)) => {
                let both: El = match (m.ready(), o.ready()) {
                    (Some(a), Some(b)) => scrolls(comparison(a, b, [m.other_fc, o.other_fc], narrow)).into(),
                    _ => column![waiting(m, Side::Main), waiting(o, Side::Other)].spacing(12).into(),
                };
                column![buttons(actions), both].spacing(20).into()
            }
        };
        let page = column![top, body].spacing(20).max_width(1400);
        container(page).padding(iced::Padding { top: 20.0, right: 8.0, bottom: 0.0, left: 28.0 }).center_x(Length::Fill).height(Length::Fill).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_shared_by_two_players() {
        let of = |acc: f64, fcs: u32| serde_json::json!({ "overall": { "simple": acc }, "player": { "stats": { "totalFcs": fcs, "songsPlayed": fcs } } });
        let all = duels(&of(99.0, 30), &of(98.0, 10));
        let get = |l: &str| all.iter().find(|d| d.label == l).map(|d| (d.lead, (d.share * 100.0).round())).unwrap();
        // Half the misses is two thirds of the bar.
        assert_eq!((get("Average accuracy"), get("Full combos")), ((1, 67.0), (1, 75.0)));
        // More songs isn't better, and nothing known is even.
        assert_eq!((get("Songs played"), get("Stars")), ((0, 75.0), (0, 50.0)));
    }

    #[test]
    fn the_hours_box_can_show_how_long_the_game_was_open() {
        let s = serde_json::json!({ "player": { "stats": { "totalTimePlayedMs": 3.6e8 }, "ranks": { "hoursPlayed": 371 } } });
        let open = OpenTime { ms: 1_614_780_000, since: "2026-06-22".into() };
        assert_eq!(card_numbers(&s, None)[HOURS], ("100".into(), "hours played  ·  #371".into()));
        assert_eq!(card_numbers(&s, Some(&open))[HOURS], ("449".into(), "hours open since 2026-06-22".into()));
        // The saved card has both.
        assert_eq!(both_hours(&s, &open), [("100".into(), "hours played".into()), ("449".into(), "hours open".into())]);
    }

    #[test]
    fn numbers() {
        assert_eq!(thousands(1234567.0), "1,234,567");
        assert_eq!(thousands(999.0), "999");
        assert_eq!(big(1.5e9), "1.50B");
        assert_eq!(big(2_340_000.0), "2.3M");
        assert_eq!(pct(None), DASH);
        assert_eq!(hours(Some(7.2e6)), "2");
        assert_eq!(plural(1.0, "chart"), "1 chart");
    }
}
