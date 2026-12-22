//! What the Player Stats tab looks like.

use super::versus::{self, Shared};
use crate::game_time::OpenTime;
use super::{Loaded, Msg, PlayersTool, Search, Side, Slot, State};
use crate::style;
use iced::widget::canvas::{self, Canvas, Frame, Path, Stroke, Text};
use iced::widget::{button, column, container, image, progress_bar, row, scrollable, space, text, text_input};
use iced::{Alignment, Border, Color, Element, Length, Point, Rectangle, Renderer, Theme, mouse};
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

fn panel<'a>(c: impl Into<El<'a>>) -> El<'a> {
    container(c).padding(14).width(Length::Fill).style(raised).into()
}

fn raised(t: &Theme) -> container::Style {
    container::Style { background: Some(style::raised(t).into()), ..style::panel(t) }
}

fn section<'a>(title: &'a str, about: impl Into<String>, body: impl Into<El<'a>>) -> El<'a> {
    let about: String = about.into();
    let mut c = column![text(title).size(16).font(crate::BOLD)].spacing(8);
    if !about.is_empty() {
        c = c.push(note(about));
    }
    c.push(body).into()
}

fn tile<'a>(value: String, label: String) -> El<'a> {
    container(column![line(value, 22).font(crate::BOLD), line(label, 12).style(muted)].spacing(2))
        .padding([10, 12])
        .width(Length::Fill)
        .clip(true)
        .style(raised)
        .into()
}

/// A tile that shows something else when clicked (`hint` says what).
fn switch_tile<'a>(value: String, label: String, hint: &'static str, msg: Msg) -> El<'a> {
    let top = row![line(value, 22).font(crate::BOLD).width(Length::Fill), line(hint, 11).style(muted)].spacing(6);
    let t = container(column![top, line(label, 12).style(muted)].spacing(2)).padding([10, 12]).width(Length::Fill).clip(true).style(raised);
    iced::widget::mouse_area(t).on_press(msg).interaction(mouse::Interaction::Pointer).into()
}

/// Tiles in rows of `across`.
fn tiles<'a>(across: usize, all: Vec<El<'a>>) -> El<'a> {
    let mut out = column![].spacing(8);
    let mut all = all.into_iter().peekable();
    while all.peek().is_some() {
        let mut r = row![].spacing(8);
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
    button(text(label.into()).size(13)).padding([6, 12]).style(style::secondary).on_press_maybe(msg).into()
}

// ---------- The card ----------

/// The player card. `across`: tiles in a row (fewer when two cards are side by side).
/// `side`: which player it is, and `other_fc`: its hardest FC box shows the other speed's. `open`: on
/// your card, how long the game has been open, and whether the hours box shows that.
fn card<'a>(l: &'a Loaded, across: usize, side: Side, other_fc: bool, open: Option<(&'a OpenTime, bool)>) -> El<'a> {
    let s = &l.stats;
    let picture: El = match &l.picture {
        Some(h) => image(h.clone()).width(84).height(84).content_fit(iced::ContentFit::Cover).border_radius(12).into(),
        None => {
            let first = l.name.chars().next().map_or("?".to_string(), |c| c.to_uppercase().to_string());
            container(text(first).size(44).font(crate::BOLD).style(accent)).center(84).style(style::panel).into()
        }
    };
    let since = word(s, "/player/since");
    let since = chrono::NaiveDate::parse_from_str(since, "%Y-%m-%d").map(|d| d.format("member since %B %Y").to_string()).unwrap_or_default();
    let main = list(s, "/player/instruments").first().map(|i| format!("{} player", instrument(word(i, "/instrument")))).unwrap_or_default();
    // On two lines, as next to the Truss Rating and the rank there's no room for one (comparing).
    // Comparing, each card links to its player's page (one player's has a button above it).
    let page = (across < 4).then(|| {
        button(line("Leaderboard page ↗", 13)).padding(0).style(style::nav_button(false)).on_press(Msg::Open(word(s, "/player/page").to_string()))
    });
    let about = column![line(main, 13).style(muted), line(since, 13).style(muted)].push(page).spacing(1);
    let mut head = row![
        picture,
        cell(column![line(l.name.clone(), 28).font(crate::BOLD), about].spacing(4), Length::Fill),
    ]
    .spacing(16)
    .align_y(Alignment::Center);
    if let Some(p) = num(s, "/skill/best") {
        let label = format!("TRUSS RATING  ·  {}", instrument(word(s, "/skill/bestInstrument")).to_uppercase());
        head = head.push(column![line(label, 11).style(muted), line(truss_rating(p), 28).font(crate::BOLD).style(accent)].align_x(Alignment::End));
    }
    if let Some(r) = num(s, "/player/ranks/totalScore") {
        head = head.push(
            column![line("SCORE RANK", 11).style(muted), line(format!("#{}", thousands(r)), 28).font(crate::BOLD).style(accent)].align_x(Alignment::End),
        );
    }
    let head = container(head).padding(16).width(Length::Fill).style(|t: &Theme| container::Style {
        background: Some(style::accent_tint(t, 0.10).into()),
        border: Border { radius: 8.0.into(), ..Default::default() },
        ..Default::default()
    });
    let numbers = card_numbers(s, open.filter(|(_, shown)| *shown).map(|(t, _)| t));
    let grid = tiles(
        across,
        numbers
            .into_iter()
            .enumerate()
            .map(|(i, (n, label))| match open {
                Some((_, shown)) if i == HOURS => switch_tile(n, label, if shown { "Click for hours played" } else { "Click for hours open" }, Msg::SwitchHours),
                _ => tile(n, label),
            })
            .collect(),
    );
    let (fc, title) = hardest_fc(s, other_fc);
    let hardest: El = match fc {
        Some(f) => row![
            chip(num(f, "/tier"), 46.0),
            cell(column![line(song(f), 16).font(crate::BOLD), line(song_about(f), 12).style(muted)].spacing(3), Length::Fill),
        ]
        .spacing(12)
        .align_y(Alignment::Center)
        .into(),
        None => note("No FC on a rated chart yet"),
    };
    let artists = list(s, "/player/topArtists");
    let mut top = column![].spacing(4);
    for a in artists.iter().take(3) {
        top = top.push(
            row![cell(line(word(a, "/artist"), 14), Length::Fill), line(plural(num(a, "/plays").unwrap_or(0.0), "play"), 12).style(muted)]
                .spacing(8)
                .align_y(Alignment::Center),
        );
    }
    if artists.is_empty() {
        top = top.push(note("None yet"));
    }
    let label = |s: &'static str| line(s, 11).style(muted);
    // With FCs at both speeds, a click shows the other one.
    let both = s.pointer("/hardestFcNormal").is_some_and(|v| !v.is_null()) && s.pointer("/hardestFcFaster").is_some_and(|v| !v.is_null());
    let mut fc_head = row![label(title)].spacing(6).align_y(Alignment::Center);
    if both {
        fc_head = fc_head.push(space().width(Length::Fill)).push(line(if title.contains("SPED") { "Click for 100%" } else { "Click for sped up" }, 11).style(muted));
    }
    // Side by side, the FC's box and the top artists' are the same height: room for three artists.
    let wide = across >= 4;
    let height = if wide { Length::Fixed(114.0) } else { Length::Shrink };
    let boxed = |e: El<'a>| -> El<'a> { container(e).padding(14).width(Length::Fill).height(height).style(raised).into() };
    // The FC sits in the middle of what its heading leaves.
    let body = container(hardest).height(if wide { Length::Fill } else { Length::Shrink }).align_y(Alignment::Center);
    let hardest = boxed(column![fc_head, body].spacing(8).into());
    let hardest: El = if both {
        iced::widget::mouse_area(hardest).on_press(Msg::SwitchFc(side)).interaction(mouse::Interaction::Pointer).into()
    } else {
        hardest
    };
    let top = boxed(column![label("TOP ARTISTS"), top].spacing(8).into());
    let foot: El = if wide { row![hardest, top].spacing(8).into() } else { column![hardest, top].spacing(8).into() };
    column![head, grid, foot].spacing(8).width(Length::Fill).into()
}

/// A Truss Rating as shown: whole points.
pub(super) fn truss_rating(p: f64) -> String {
    format!("{} TR", thousands(p.round()))
}

/// Each instrument's Truss Rating, and the best instrument's top runs.
fn skill(s: &Value) -> El<'_> {
    let all = list(s, "/skill/instruments");
    if all.is_empty() {
        return note("No rated runs to count yet.");
    }
    let mut totals = Vec::new();
    for i in all.iter().take(4) {
        let label = format!("{}, {}", instrument(word(i, "/instrument")), plural(num(i, "/runs").unwrap_or(0.0), "run"));
        totals.push(tile(num(i, "/total").map_or(String::new(), truss_rating), label));
    }
    tiles(4, totals)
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
    let (about, table): (String, El) = match shown {
        RunList::Skill => (
            match best {
                Some(b) => format!(
                    "The runs worth the most TR on {}. Like osu!'s pp: harder charts and cleaner runs earn more, and the best runs count most. Formula {}.",
                    instrument(word(b, "/instrument")).to_lowercase(),
                    word(s, "/skill/version"),
                ),
                None => "No rated runs to count yet.".into(),
            },
            run_table(best.map_or(&[][..], |b| list(b, "/top")), &[("Accuracy", acc), ("", fc), ("TR", pts)]),
        ),
        RunList::Hardest => {
            let unrated = match num(s, "/fcsUnrated").filter(|n| *n > 0.0) {
                Some(n) => format!(" {} on unrated charts aren't ranked.", plural(n, "FC")),
                None => String::new(),
            };
            (
                format!("Rated charts, normal speed or faster; sped-up runs count as harder. \u{201c}Harder than\u{201d}: the share of rated charts that are easier.{unrated}"),
                run_table(list(s, "/hardestFcs"), &[("Harder than", harder), ("Notes", notes), ("Date", date)]),
            )
        }
        RunList::Passes => (
            "The hardest rated charts finished with at least 80% accuracy.".into(),
            run_table(list(s, "/bestPasses"), &[("Harder than", harder), ("Accuracy", acc), ("Date", date)]),
        ),
        RunList::Near => (
            format!(
                "Never full-comboed, {} or fewer misses and {over_word} ({} in all). Closest first.",
                count(num(s, "/nearFcLimit")),
                count(num(s, "/nearFcCount"))
            ),
            run_table(near, &[("Missed", missed), (over_head, over), ("Accuracy", acc)]),
        ),
        RunList::Longest => ("By number of notes, rated or not.".into(), run_table(list(s, "/longestFcs"), &[("Notes", notes), ("Duration", time), ("Date", date)])),
        RunList::Played => most_played(s, played, open),
        RunList::Firsts => first_places(s, places),
    };
    let tab = |label: &'static str, l: RunList| crate::style::tab(label, shown == l, 14, Msg::Runs(l));
    let tabs = row![
        tab("Truss Rating", RunList::Skill),
        tab("Hardest FCs", RunList::Hardest),
        tab("Best passes", RunList::Passes),
        tab("Near-FCs", RunList::Near),
        tab("Longest FCs", RunList::Longest),
        tab("Most played", RunList::Played),
        tab("First places", RunList::Firsts),
    ]
    .spacing(6);
    column![tabs].push((!about.is_empty()).then(|| note(about))).push(table).spacing(8).into()
}

/// The Most played tab: what every run adds up to, or the server's own list until they've been
/// read, with a button to read them (or the new ones). `open`: how long the game has been open,
/// for your own.
fn most_played<'a>(s: &'a Value, played: &'a super::MostPlayed, open: Option<&'a OpenTime>) -> (String, El<'a>) {
    let plays = |r: &Value| count(num(r, "/plays"));
    let time = |r: &Value| show(num(r, "/time"), |ms| crate::api::play_time(ms as u64));
    let mut totals = Vec::new();
    let (about, rows) = match &played.found {
        Some(f) => {
            totals.push(tile(crate::api::play_time(f.ms), "in submitted runs".into()));
            totals.push(tile(count(Some(f.runs as f64)), "submitted runs".into()));
            totals.push(tile(count(Some(f.songs as f64)), "songs".into()));
            (String::new(), f.rows.as_slice())
        }
        None => (format!("The {} with the most runs.", plural(list(s, "/mostPlayed").len() as f64, "song")), list(s, "/mostPlayed")),
    };
    if let Some(o) = open {
        totals.push(tile(crate::api::play_time(o.ms), format!("with the game open since {}", o.since)));
    }
    let totals = (!totals.is_empty()).then(|| tiles(4, totals));
    let control: El = match played.reading {
        Some((_, 0)) => row![note("Reading runs…"), small_button("Stop", Some(Msg::StopPlayed))].spacing(10).align_y(Alignment::Center).into(),
        Some((done, total)) => row![progress_bar(0.0..=1.0, done as f32 / total as f32).girth(6), small_button("Stop", Some(Msg::StopPlayed))]
            .spacing(10)
            .align_y(Alignment::Center)
            .into(),
        None => small_button(if played.found.is_some() { "Update" } else { "Read every run" }, Some(Msg::FindPlayed)),
    };
    let failed = played.error.as_ref().map(|e| text(e.clone()).size(12).style(text::danger));
    (about, column![].push(totals).push(control).push(failed).push(scrolling_table(rows, &[("Runs", plays), ("Time", time)])).spacing(8).into())
}

/// The First places tab: a button to look them up (each chart's leaderboard, one at a time),
/// progress while that runs, then the charts the player is #1 on.
fn first_places<'a>(s: &'a Value, places: &'a super::Places) -> (String, El<'a>) {
    use super::Places;
    let charts = num(s, "/overall/charts").unwrap_or(0.0);
    // The server allows about 50 requests a minute (its rate-limit headers), and Truss keeps to it.
    let minutes = (charts / 50.0).ceil().max(1.0);
    let ask = format!(
        "Charts this player is #1 on, on the leaderboard the game shows (at the speed of their best run on each). Clone Hero can't list them, so Truss checks each of the {} charts, one at a time, as fast as Clone Hero's servers allow (about 50 a minute): about {} minutes. You can keep using Truss meanwhile.",
        count(Some(charts)),
        count(Some(minutes)),
    );
    let acc = |r: &Value| pct1(num(r, "/accuracy"));
    let fc = |r: &Value| if r.pointer("/fc").and_then(Value::as_bool) == Some(true) { "FC".to_string() } else { String::new() };
    let date = |r: &Value| word(r, "/date").to_string();
    match places {
        Places::None => (ask, small_button("Find first places", Some(Msg::FindPlaces))),
        // Carries on from what was kept, if anything was.
        Places::Failed(e) => (ask, column![text(e.clone()).size(12).style(text::danger), small_button("Try again", Some(Msg::FindPlaces))].spacing(8).into()),
        Places::Finding(_, 0, _) => ("Reading their newest scores…".into(), small_button("Stop", Some(Msg::StopPlaces))),
        Places::Finding(done, total, firsts) => {
            let share = *done as f32 / *total as f32;
            let left = (f64::from(total.saturating_sub(*done)) / 50.0).ceil();
            (
                format!(
                    "Checked {} of {} charts, {} so far. About {} left.",
                    count(Some(f64::from(*done))),
                    count(Some(f64::from(*total))),
                    plural(f64::from(*firsts), "first place"),
                    plural(left.max(1.0), "minute"),
                ),
                row![progress_bar(0.0..=1.0, share).girth(6), small_button("Stop", Some(Msg::StopPlaces))].spacing(10).align_y(Alignment::Center).into(),
            )
        }
        Places::Found(found) => {
            let when = found.places.checked_at.get(..10).unwrap_or("");
            (
                format!(
                    "#1 on {} of the {} charts checked (last on {when}).",
                    count(Some(found.places.firsts() as f64)),
                    count(Some(f64::from(found.places.checked))),
                ),
                column![
                    small_button("Update", Some(Msg::FindPlaces)),
                    scrolling_table(&found.rows, &[("Accuracy", acc), ("", fc), ("Date", date)]),
                ]
                .spacing(8)
                .into(),
            )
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
    panel(column![table_head(cols), table_rows(rows, cols)].spacing(8))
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
    panel(column![container(table_head(cols)).padding(BAR), container(list).max_height(HEIGHT)].spacing(8))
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
        for (_, f) in cols {
            l = l.push(line(f(r), 13).width(90).align_x(Alignment::End));
        }
        out = match run {
            Some(id) => out.push(button(l.padding([4, 0])).padding(0).width(Length::Fill).style(style::row_button(false, false)).on_press(Msg::Card(id))),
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
    let mut out = column![text(instrument(word(t, "/instrument"))).size(14).font(crate::BOLD)].spacing(6);
    for x in tiers {
        let acc = num(x, "/accuracy").unwrap_or(0.0);
        out = out.push(
            row![
                chip(num(x, "/tier"), 22.0),
                container(progress_bar(lo as f32..=100.0, acc as f32).girth(8)).width(Length::Fill),
                line(pct1(Some(acc)), 13).width(52).align_x(Alignment::End),
                line(format!("{}, {}", plural(num(x, "/count").unwrap_or(0.0), "chart"), plural(num(x, "/fcs").unwrap_or(0.0), "FC")), 12)
                    .style(muted)
                    .width(140),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        );
    }
    let mut n = format!("Bars start at {lo:.0}%. ");
    if let Some(c) = num(t, "/comfort") {
        n += &format!("Comfortable up to tier {c:.0} (95% or better). ");
    }
    if let Some(c) = num(t, "/fcZone") {
        n += &format!("FCs at least a quarter of charts up to tier {c:.0}. ");
    }
    if let Some(c) = num(t, "/wall") {
        n += &format!("Drops under 90% from tier {c:.0}. ");
    }
    panel(out.push(note(n + "These need 5 charts in a tier.")))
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
        panel(Canvas::new(Trend(recent)).width(Length::Fill).height(200))
    };
    let n = match num(s, "/form/recent/change") {
        Some(c) => format!(
            "Allowing for difficulty, the newest {} best runs average {} points against the {} before them{}",
            count(num(s, "/form/recent/recent")),
            signed(c),
            count(num(s, "/form/recent/before")),
            if s.pointer("/form/recent/clear") == Some(&Value::Bool(true)) { "." } else { ", which is too close to call." }
        ),
        None => "Not enough rated runs to compare recent form.".into(),
    };
    column![chart, note(n)].spacing(8).into()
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
    let mut out = column![line_of(head.map(String::from).to_vec(), true)].spacing(6);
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
    panel(out)
}

fn details<'a>(l: &'a Loaded, runs: RunList, places: &'a super::Places, played: &'a super::MostPlayed, open: Option<&'a OpenTime>) -> El<'a> {
    let s = &l.stats;
    let mut averages = vec![
        tile(pct(num(s, "/overall/simple")), "average (each chart counts once)".into()),
        tile(pct(num(s, "/overall/weighted")), "by notes (long charts count more)".into()),
        tile(
            pct1(num(s, "/overall/fcRate")),
            format!("FC rate: {} of {}", count(num(s, "/overall/fcs")), count(num(s, "/overall/charts"))),
        ),
    ];
    if let Some(n) = num(s, "/overall/expert/charts").filter(|n| *n > 0.0) {
        averages.push(tile(pct(num(s, "/overall/expert/simple")), format!("Expert only, {}", plural(n, "chart"))));
    }
    let (matched, ratable) = (num(s, "/match/matched"), num(s, "/match/ratable"));
    let share = matched.zip(ratable).filter(|(_, r)| *r > 0.0).map(|(m, r)| 100.0 * m / r);
    let own = match num(s, "/match/local").filter(|n| *n > 0.0) {
        Some(n) => format!(", {} rated from the copy in your library", count(Some(n))),
        None => String::new(),
    };
    let rated = format!(
        "{} of {} Expert charts ({}) have a Fretwork rating ({} by their notes, {} by name{own}); the rest are left out of the rated stats.",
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
        _ => tiles(2, tiers),
    };
    // The best instrument's Truss Rating is in the card's header; the rest only matter for
    // someone with points on more than one (an empty stand-in otherwise keeps the layout's shape).
    let per_instrument: El = if list(s, "/skill/instruments").len() > 1 {
        section("Truss Rating by instrument", "", skill(s))
    } else {
        space().width(0).height(0).into()
    };
    column![
        section("Averages", "Best run per chart, all instruments, difficulties and speeds.", column![tiles(4, averages), boards(s), note(rated)].spacing(8)),
        per_instrument,
        section("Top runs", "", top_runs(s, runs, places, played, open)),
        section("Accuracy by tier", "Normal speed, no modifiers, Expert, rated charts.", by_tier),
        section("Form", "When the standing best runs were set.", form(s)),
    ]
    .spacing(22)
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
    panel(out)
}

/// Both players' numbers, the better one of each lit.
fn table<'a>(a: &Loaded, b: &Loaded) -> El<'a> {
    let (x, y) = (&a.stats, &b.stats);
    // (what, where it is, how it's shown, 1 if higher is better, -1 if lower is, 0 if neither)
    type Row = (&'static str, &'static str, fn(Option<f64>) -> String, i8);
    let bigs: fn(Option<f64>) -> String = |n| show(n, big);
    let rank: fn(Option<f64>) -> String = |n| show(n, |n| format!("#{}", thousands(n)));
    let tier: fn(Option<f64>) -> String = |n| show(n, |n| format!("tier {n:.0}"));
    let tr: fn(Option<f64>) -> String = |n| show(n, truss_rating);
    let rows: [Row; 14] = [
        ("Truss Rating", "/skill/best", tr, 1),
        ("Score rank", "/player/ranks/totalScore", rank, -1),
        ("Total score", "/player/stats/totalScore", bigs, 1),
        ("Average accuracy", "/overall/simple", pct, 1),
        ("Expert accuracy", "/overall/expert/simple", pct, 1),
        ("Accuracy by notes", "/overall/weighted", pct, 1),
        ("Full combos", "/player/stats/totalFcs", count, 1),
        ("FC rate", "/overall/fcRate", pct1, 1),
        ("Hardest FC at 100%", "/hardestFcNormal/tier", tier, 1),
        ("Stars", "/player/stats/totalStarsEarned", count, 1),
        ("Notes hit", "/player/stats/notesHit", bigs, 1),
        ("Highest combo", "/player/stats/highestCombo", count, 1),
        ("Songs played", "/player/stats/songsPlayed", count, 0),
        ("Hours played", "/player/stats/totalTimePlayedMs", hours, 0),
    ];
    let mut out = column![row![
        cell(line(a.name.clone(), 14).font(crate::BOLD), Length::FillPortion(3)),
        space().width(Length::FillPortion(2)),
        container(line(b.name.clone(), 14).font(crate::BOLD)).width(Length::FillPortion(3)).align_right(Length::FillPortion(3)).clip(true),
    ]]
    .spacing(9);
    for (label, path, f, good) in rows {
        let (p, q) = (num(x, path), num(y, path));
        let (sp, sq) = (f(p), f(q));
        // Equal as shown counts as equal.
        let lead = match (p, q) {
            (Some(p), Some(q)) if sp != sq => (p - q).signum() * f64::from(good),
            _ => 0.0,
        };
        let side = |s: String, best: bool| {
            let t = line(s, 15);
            if best { t.font(crate::BOLD).style(accent) } else { t }
        };
        out = out.push(
            row![
                side(sp, lead > 0.0).width(Length::FillPortion(3)),
                line(label, 12).style(muted).width(Length::FillPortion(2)).align_x(Alignment::Center),
                side(sq, lead < 0.0).width(Length::FillPortion(3)).align_x(Alignment::End),
            ]
            .align_y(Alignment::Center),
        );
    }
    panel(out)
}

/// `other_fc`: each one's hardest FC box shows the other speed's. `open`: as `card` takes it.
fn comparison<'a>(a: &'a Loaded, b: &'a Loaded, other_fc: [bool; 2], open: [Option<(&'a OpenTime, bool)>; 2]) -> El<'a> {
    let v = versus::compare(&a.runs, &b.runs, LEADS);
    let mut about = format!(
        "{} played by both: {} ahead on {}, {} ahead on {}, {} tied. Each one's best run, at the same speed and with the same modifiers.",
        plural(v.shared as f64, "chart"),
        a.name,
        thousands(v.a_wins as f64),
        b.name,
        thousands(v.b_wins as f64),
        thousands(v.ties as f64),
    );
    if v.unlike > 0 {
        about += &format!(" {} more were played at other speeds or with other modifiers, so they aren't counted.", thousands(v.unlike as f64));
    }
    let lists: El = if v.shared == 0 {
        space().into()
    } else {
        row![
            shared_list(format!("{} is furthest ahead", a.name), v.a_leads, false),
            shared_list(format!("{} is furthest ahead", b.name), v.b_leads, true),
        ]
        .spacing(8)
        .into()
    };
    column![
        row![card(a, 2, Side::Main, other_fc[0], open[0]), card(b, 2, Side::Other, other_fc[1], open[1])].spacing(16),
        section("Side by side", "", table(a, b)),
        section("Head to head", about, lists),
    ]
    .spacing(26)
    .into()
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
                .style(style::search_input),
            button(text(if s.running { "Looking…" } else { label }).size(13))
                .padding([7, 14])
                .style(button::primary)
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
        let is_me = |s: &Slot| Some(s.id) == me;
        let mut top = row![search_box(&self.find, Side::Main, "Clone Hero username", "Find player")].spacing(24);
        if self.main.is_some() {
            top = top.push(search_box(&self.find_other, Side::Other, "Compare with…", "Compare"));
        }
        let mut actions = row![].spacing(8).align_y(Alignment::Center);
        if let Some(m) = &self.main {
            let ready = m.ready();
            if me.is_some() && !is_me(m) {
                if self.other.is_none() {
                    actions = actions.push(small_button("Compare with me", Some(Msg::WithMe)));
                }
                actions = actions.push(small_button("My card", Some(Msg::Me)));
            }
            let save = |label: &'a str| {
                button(text(if self.saving { "Saving…" } else { label }).size(13))
                    .padding([6, 12])
                    .style(button::primary)
                    .on_press_maybe((!self.saving).then_some(Msg::SaveCard))
            };
            if self.other.is_some() {
                actions = actions.push(small_button("Stop comparing", Some(Msg::StopCompare)));
                if self.other.as_ref().is_some_and(|o| o.ready().is_some()) {
                    actions = actions.push(small_button("Refresh both", ready.map(|_| Msg::RefreshBoth)));
                    if ready.is_some() {
                        actions = actions.push(save("Save comparison as PNG"));
                    }
                }
            } else {
                actions = actions.push(small_button("Refresh", ready.map(|_| Msg::Refresh(Side::Main))));
            }
            if let Some(l) = ready.filter(|_| self.other.is_none()) {
                actions = actions.push(save("Save card as PNG"));
                actions = actions.push(small_button("Leaderboard page ↗", Some(Msg::Open(word(&l.stats, "/player/page").to_string()))));
                actions = actions.push(note(fetched(l)));
            }
        }
        let body: El = match (&self.main, &self.other) {
            (None, _) => note(
                "Type a Clone Hero username for a player card, averages, hardest FCs and Truss Rating. Load a leaderboard in Clone Hero while signed in, and your own card shows here by itself.",
            ),
            (Some(m), None) => match m.ready() {
                Some(l) => column![card(l, 4, Side::Main, m.other_fc, self.open_time_of(m.id).map(|t| (t, self.show_open))), details(l, self.runs, self.places.get(&m.id).unwrap_or(&NO_PLACES), self.played.get(&m.id).unwrap_or(&NO_PLAYED), self.open_time_of(m.id))].spacing(22).into(),
                None => waiting(m, Side::Main),
            },
            (Some(m), Some(o)) => match (m.ready(), o.ready()) {
                (Some(a), Some(b)) => comparison(a, b, [m.other_fc, o.other_fc], [m.id, o.id].map(|id| self.open_time_of(id).map(|t| (t, self.show_open)))),
                _ => column![waiting(m, Side::Main), waiting(o, Side::Other)].spacing(12).into(),
            },
        };
        let credit = note(
            "Scores come from Clone Hero's leaderboards, read by open-chl-api, an unofficial client not affiliated with Clone Hero. Difficulty is worked out with Fretwork by Staycation, for charts on Chorus Encore and RhythmVerse.",
        );
        let saved: Option<El> = self.saved.as_ref().map(|r| match r {
            Ok(p) => row![
                note(format!("Card saved: {}", p.display())),
                small_button("Show in folder", Some(Msg::ShowSaved)),
            ]
            .spacing(10)
            .align_y(Alignment::Center)
            .into(),
            Err(e) => text(format!("Couldn't save the card: {e}")).size(12).style(text::danger).into(),
        });
        let page = column![top, actions].push(saved).push(body).push(credit).spacing(16).max_width(1200);
        scrollable(container(page).padding(20).center_x(Length::Fill)).height(Length::Fill).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
