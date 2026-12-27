//! Stats > Weak spots: the note patterns a player misses most, over their plays whose missed notes
//! are known (kept by FST as they're played, or worked out from the game's old replays).
//!
//! Fast notes are missed more whatever they are, so a pattern's misses are compared with the
//! same player's misses on single notes at the same speeds.

use crate::library::LocalChart;
use crate::library_fretwork::{Patterns, Tiers};
use crate::patterns::{self, COUNT, Pattern};
use crate::progress;
use crate::sections::{Play, Plays};
use crate::style;
use iced::widget::{button, column, container, progress_bar, row, scrollable, space, text, tooltip};
use iced::{Alignment, Element, Length, Theme};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex};

/// Only a player's latest plays count, so this follows how they play now.
const LATEST: usize = 100;
/// Notes a second, where each step of the speed table starts.
const SPEEDS: [f64; 6] = [0.0, 8.0, 10.0, 12.0, 14.0, 16.0];
/// A chart has a pattern with at least this many notes of it…
const IN_CHART: u32 = 8;
/// …and a pattern is judged from this many charts, notes and expected misses on.
const MIN_CHARTS: usize = 6;
const MIN_NOTES: u32 = 100;
const MIN_EXPECTED: f64 = 5.0;
/// Missed this much more than usual, a pattern stands out.
const WEAK: f64 = 1.25;
/// Charts listed for a pattern.
const LISTED: usize = 8;
/// Modifiers that leave every note as it's charted.
const SAME_NOTES: [&str; 5] = ["lightsOut", "precisionMode", "brutalMode", "noFretGhosting", "droplessSustains"];

/// A chart a pattern was missed in.
#[derive(Debug, Clone)]
struct Missed {
    chart: Arc<LocalChart>,
    missed: u32,
    notes: u32,
}

/// How a player does on one pattern.
#[derive(Debug)]
struct Spot {
    pattern: Pattern,
    notes: u32,
    missed: u32,
    /// How many they'd miss of as many single notes at the same speeds.
    expected: f64,
    /// Charts with some of it, missed most first.
    charts: Vec<Missed>,
}

impl Spot {
    /// Misses, as many times the usual.
    fn ratio(&self) -> f64 {
        f64::from(self.missed) / self.expected
    }
    fn enough(&self) -> bool {
        self.charts.len() >= MIN_CHARTS && self.notes >= MIN_NOTES && self.expected >= MIN_EXPECTED
    }
}

#[derive(Debug)]
struct Player {
    plays: usize,
    /// The days of the first and the last of them.
    days: (String, String),
    /// Single notes at each of `SPEEDS`: how many, and how many of those were missed.
    speeds: [(u32, u32); SPEEDS.len()],
    /// Weakest first.
    spots: Vec<Spot>,
}

#[derive(Debug, Default)]
pub struct Report {
    /// Every name with plays to go by and how many, whoever played last first.
    names: Vec<(String, usize)>,
    /// The picked names, taken as one player.
    player: Option<Player>,
}

/// The names that count as the player: those `picked`, or whoever played last. Plays hold nothing
/// but the name typed in the game to tell whose they are, so which names are one person is up to
/// them.
fn chosen(names: &[(String, usize)], picked: &[String]) -> Vec<String> {
    let known: Vec<String> = names.iter().map(|n| &n.0).filter(|n| picked.contains(n)).cloned().collect();
    if known.is_empty() { names.first().map(|n| n.0.clone()).into_iter().collect() } else { known }
}

/// A play's part, as charts name it, if it's on five frets.
pub(crate) fn part(p: &Play) -> Option<(&'static str, String)> {
    let plain: String = p.instrument.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
    let instrument = ["guitar", "guitarcoop", "rhythm", "bass", "keys"].into_iter().find(|i| *i == plain)?;
    Some((instrument, p.difficulty.to_lowercase()))
}

/// Whether a play says something about how its notes went: they were the chart's own, and it was
/// a real try.
fn counts(p: &Play) -> bool {
    p.missed_ticks.is_some() && p.missed() * 2 < p.notes() && same_notes(p)
}

/// Played with the notes as they're charted.
pub(crate) fn same_notes(p: &Play) -> bool {
    let detail = p.outcome.as_ref().and_then(|o| o.detail.as_ref());
    detail.is_none_or(|d| d.modifiers.iter().all(|m| SAME_NOTES.contains(&m.as_str())))
}

/// The step of `SPEEDS` a note belongs to, by the closer of the notes beside it.
fn step(notes: &[patterns::Noted], i: usize) -> usize {
    let before = if i > 0 { notes[i].ms - notes[i - 1].ms } else { f64::INFINITY };
    let after = notes.get(i + 1).map_or(f64::INFINITY, |n| n.ms - notes[i].ms);
    let speed = 1000.0 / before.min(after).max(1.0);
    SPEEDS.iter().rposition(|s| speed >= *s).unwrap_or(0)
}

/// A play's notes that were reached, each with whether it was missed. None when the chart isn't
/// the one that was played.
fn notes_of(p: &Play, tracks: &[crate::chart::Track]) -> Option<Vec<(patterns::Noted, bool)>> {
    let (instrument, difficulty) = part(p)?;
    let t = tracks.iter().find(|t| t.instrument == instrument && t.difficulty == difficulty)?;
    let missed: HashSet<i64> = p.missed_ticks.as_ref()?.iter().copied().collect();
    let mut notes = patterns::by_note(t);
    // As fast as they came by.
    for n in &mut notes {
        n.ms *= 100.0 / f64::from(p.speed.max(1));
    }
    let known = notes.iter().filter(|n| missed.contains(&n.tick)).count();
    if notes.len() != p.notes() as usize || known != missed.len() {
        return None;
    }
    // Failing a song leaves the rest of its notes neither hit nor missed.
    notes.truncate((p.notes() - p.missed()) as usize + missed.len());
    Some(notes.into_iter().map(|n| (missed.contains(&n.tick), n)).map(|(m, n)| (n, m)).collect())
}

/// Adds up a player's plays, each with its chart.
fn add_up(plays: &[(&Play, Arc<LocalChart>, Arc<Vec<crate::chart::Track>>)]) -> Option<Player> {
    let mut speeds = [(0u32, 0u32); SPEEDS.len()];
    // For each pattern: notes at each speed, misses, and both by chart.
    let mut at_speed = [[0u32; SPEEDS.len()]; COUNT];
    let mut charts: Vec<HashMap<&str, Missed>> = (0..COUNT).map(|_| HashMap::new()).collect();
    let mut times = Vec::new();
    for (p, chart, tracks) in plays {
        let Some(noted) = notes_of(p, tracks) else { continue };
        let (notes, missed): (Vec<_>, Vec<_>) = noted.into_iter().unzip();
        times.extend(p.time());
        for (i, n) in notes.iter().enumerate() {
            let s = step(&notes, i);
            if !n.chord {
                speeds[s].0 += 1;
                speeds[s].1 += u32::from(missed[i]);
            }
            for k in (0..COUNT).filter(|k| n.patterns[*k]) {
                at_speed[k][s] += 1;
                let c = charts[k].entry(p.chart.as_str()).or_insert_with(|| Missed { chart: chart.clone(), missed: 0, notes: 0 });
                c.notes += 1;
                c.missed += u32::from(missed[i]);
            }
        }
    }
    let day = |t: Option<&i64>| t.and_then(|t| chrono::DateTime::from_timestamp(*t, 0)).map(|t| t.with_timezone(&chrono::Local).format("%b %-d, %Y").to_string());
    let days = (day(times.iter().min())?, day(times.iter().max())?);
    let rate = |s: usize| f64::from(speeds[s].1) / f64::from(speeds[s].0.max(1));
    let mut spots: Vec<Spot> = Pattern::ALL
        .into_iter()
        .zip(at_speed)
        .zip(charts)
        .map(|((pattern, at), charts)| {
            let (notes, missed) = charts.values().fold((0, 0), |a, c| (a.0 + c.notes, a.1 + c.missed));
            let mut charts: Vec<Missed> = charts.into_values().filter(|c| c.notes >= IN_CHART).collect();
            charts.sort_by(|a, b| b.missed.cmp(&a.missed).then(a.notes.cmp(&b.notes)).then(a.chart.path.cmp(&b.chart.path)));
            Spot { pattern, notes, missed, expected: (0..SPEEDS.len()).map(|s| f64::from(at[s]) * rate(s)).sum(), charts }
        })
        .filter(Spot::enough)
        .collect();
    spots.sort_by(|a, b| b.ratio().total_cmp(&a.ratio()));
    Some(Player { plays: times.len(), days, speeds, spots })
}

/// The notes of the charts read so far, by the MD5 of their notes file.
type Read = HashMap<String, Option<Arc<Vec<crate::chart::Track>>>>;
static READ: LazyLock<Mutex<Read>> = LazyLock::new(Default::default);

fn tracks(md5: &str, c: &LocalChart) -> Option<Arc<Vec<crate::chart::Track>>> {
    let read = || READ.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(t) = read().get(md5) {
        return t.clone();
    }
    let parsed = crate::leaderboard::local_note_files(&c.path).and_then(|(files, ini)| crate::trackhash::parse_files(&files, ini.as_deref()));
    let t = parsed.ok().map(|p| Arc::new(p.tracks));
    read().insert(md5.to_string(), t.clone());
    t
}

fn work_out_now(catalog: &[Arc<LocalChart>], plays: &Plays, picked: &[String]) -> Report {
    let mut by_player: HashMap<&str, Vec<&Play>> = HashMap::new();
    for p in plays.values().flatten().filter(|p| counts(p) && part(p).is_some()) {
        by_player.entry(p.who.as_str()).or_default().push(p);
    }
    let needed: HashSet<&str> = by_player.values().flatten().map(|p| p.chart.as_str()).collect();
    if needed.is_empty() {
        return Report::default();
    }
    let mut charts: HashMap<String, &Arc<LocalChart>> = HashMap::new();
    // From the kept ones: reading a big library's files again takes minutes.
    let notes = crate::local_scores::library_notes(catalog);
    for c in catalog {
        if let Some(md5) = c.chart_hash.as_ref().and_then(|h| notes.get(h)).filter(|m| needed.contains(m.as_str())) {
            charts.entry(md5.clone()).or_insert(c);
        }
    }
    let mut names: Vec<(&str, usize, &str)> = Vec::new();
    for (who, plays) in &mut by_player {
        plays.retain(|p| charts.contains_key(&p.chart));
        if let Some(newest) = plays.iter().map(|p| p.at.as_str()).max() {
            names.push((who, plays.len(), newest));
        }
    }
    names.sort_by(|a, b| b.2.cmp(a.2).then(a.0.cmp(b.0)));
    let names: Vec<(String, usize)> = names.into_iter().map(|n| (n.0.to_string(), n.1)).collect();
    let mut plays: Vec<&Play> = chosen(&names, picked).iter().flat_map(|n| by_player.remove(n.as_str()).unwrap_or_default()).collect();
    plays.sort_by(|a, b| b.at.cmp(&a.at));
    let progress = progress::PLAYS.start(plays.len().min(LATEST));
    let with_charts = plays.into_iter().filter_map(|p| {
        let c = charts.get(&p.chart)?;
        progress.one();
        Some((p, Arc::clone(c), tracks(&p.chart, c)?))
    });
    Report { player: add_up(&with_charts.take(LATEST).collect::<Vec<_>>()), names }
}

/// Reads the played charts (kept in memory after the first time) and adds everything up.
async fn work_out(catalog: Vec<Arc<LocalChart>>, plays: Arc<Plays>, picked: Vec<String>) -> Arc<Report> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || {
        crate::library::lower_priority();
        tx.send(work_out_now(&catalog, &plays, &picked))
    });
    Arc::new(rx.await.unwrap_or_default())
}

/// Library charts to practice a pattern on: full of it, and about as hard as the charts it was
/// played in (that tier, or the one below).
fn practice(spot: &Spot, catalog: &[Arc<LocalChart>], tiers: &Tiers, shares: &Patterns) -> Vec<(usize, u32, f32)> {
    let k = spot.pattern as usize;
    let tier = |c: &LocalChart| tiers.get(c.chart_hash.as_ref()?).copied().flatten();
    let mut played: Vec<u32> = spot.charts.iter().filter_map(|c| tier(&c.chart)).collect();
    if played.is_empty() {
        return Vec::new();
    }
    played.sort_unstable();
    let usual = played[played.len() / 2];
    let mut seen = HashSet::new();
    let mut found: Vec<(usize, u32, f32)> = catalog
        .iter()
        .enumerate()
        .filter_map(|(i, c)| {
            let t = tier(c).filter(|t| *t == usual || t + 1 == usual)?;
            let s = shares.get(c.chart_hash.as_ref()?)?;
            (patterns::tagged(s, k) && seen.insert((c.name.to_lowercase(), c.artist.to_lowercase()))).then_some((i, t, s[k]))
        })
        .collect();
    found.sort_by(|a, b| b.2.total_cmp(&a.2).then(a.0.cmp(&b.0)));
    found.truncate(LISTED);
    found
}

#[derive(Debug, Clone)]
pub enum Msg {
    /// Weak spots, or the player stats.
    Show(bool),
    /// Draws how far the reading is again.
    Tick,
    Done(Arc<Report>),
    /// A name switched on or off.
    Name(String),
    Pick(Pattern),
    /// Open a chart in the Library, at the pattern.
    Open(PathBuf, Pattern),
}

#[derive(Default)]
pub struct Page {
    pub shown: bool,
    report: Option<Arc<Report>>,
    /// The plays are being added up…
    working: bool,
    /// …and something changed meanwhile: once more after that.
    again: bool,
    pick: Option<Pattern>,
}

/// What the page reads from the app.
pub struct Ctx<'a> {
    pub catalog: &'a [Arc<LocalChart>],
    pub plays: &'a Arc<Plays>,
    /// The names picked as the player's.
    pub names: &'a [String],
    pub tiers: Option<&'a Tiers>,
    pub patterns: Option<&'a Patterns>,
    /// Charts or replays are still being read.
    pub busy: bool,
    /// The window is too narrow for two columns.
    pub narrow: bool,
}

/// How a player's name is shown.
fn label(name: &str) -> &str {
    if name.is_empty() { "No name" } else { name }
}

impl Page {
    /// Adds the plays up again, if the page is showing.
    pub fn refresh(&mut self, cx: &Ctx) -> iced::Task<Msg> {
        if !self.shown || cx.catalog.is_empty() {
            return iced::Task::none();
        }
        if std::mem::replace(&mut self.working, true) {
            self.again = true;
            return iced::Task::none();
        }
        iced::Task::perform(work_out(cx.catalog.to_vec(), cx.plays.clone(), cx.names.to_vec()), Msg::Done)
    }

    /// The picked names, once `name` is switched on or off. (There's always one on.)
    pub fn switched(&self, picked: &[String], name: String) -> Vec<String> {
        let mut on = chosen(self.report.as_ref().map_or(&[], |r| &r.names), picked);
        match on.iter().position(|n| *n == name) {
            Some(i) if on.len() > 1 => drop(on.remove(i)),
            Some(_) => {}
            None => on.push(name),
        }
        on
    }

    /// Whether how far the reading is shows (and has to be drawn again as it goes).
    pub fn reading(&self, busy: bool) -> bool {
        self.shown && self.report.as_ref().is_none_or(|r| r.player.is_none() && busy)
    }

    /// (`Msg::Open` and `Msg::Name` are the app's.)
    pub fn update(&mut self, m: Msg, cx: &Ctx) -> iced::Task<Msg> {
        match m {
            Msg::Show(s) => {
                self.shown = s;
                return self.refresh(cx);
            }
            Msg::Done(r) => {
                self.report = Some(r);
                self.working = false;
                if std::mem::take(&mut self.again) {
                    return self.refresh(cx);
                }
            }
            Msg::Open(..) | Msg::Name(_) | Msg::Tick => {}
            Msg::Pick(p) => self.pick = Some(p),
        }
        iced::Task::none()
    }

    pub fn view<'a>(&'a self, cx: &Ctx<'a>) -> Element<'a, Msg> {
        let names = self.report.as_ref().map_or(&[][..], |r| &r.names);
        let body: Element<'a, Msg> = match (self.report.as_ref().and_then(|r| r.player.as_ref()), &self.report) {
            (None, Some(_)) if !cx.busy => muted("No plays with known missed notes yet", 13),
            (None, _) => reading(),
            (Some(p), _) => {
                let on = chosen(names, cx.names);
                let pills = names.iter().map(|(n, plays)| style::pill(Some(plays.to_string()), label(n), on.contains(n), Msg::Name(n.clone())));
                let pills = (names.len() > 1).then(|| row(pills).spacing(6).wrap());
                let days = if p.days.0 == p.days.1 { p.days.0.clone() } else { format!("{} – {}", p.days.0, p.days.1) };
                let top = row![].push(pills).push(muted(format!("{} play{}  ·  {days}", p.plays, if p.plays == 1 { "" } else { "s" }), 13)).spacing(12).align_y(Alignment::Center);
                let spot = self.pick.and_then(|k| p.spots.iter().find(|s| s.pattern == k)).or(p.spots.first());
                let left = column![patterns_table(p, spot.map(|s| s.pattern)), speed_table(p)].spacing(22);
                let right = spot.map(|s| charts_of(s, cx));
                let both: Element<'a, Msg> = if cx.narrow {
                    column![left].push(right).spacing(22).into()
                } else {
                    row![container(left).width(Length::FillPortion(3))].push(right.map(|r| container(r).width(Length::FillPortion(2)))).spacing(20).into()
                };
                column![top, both].spacing(16).into()
            }
        };
        scrollable(container(container(body).max_width(1200)).padding(20).center_x(Length::Fill)).height(Length::Fill).into()
    }
}

/// What's being read, and how far it is.
fn reading<'a>() -> Element<'a, Msg> {
    let steps = [(&progress::LIBRARY, "Reading your library"), (&progress::PLAYS, "Reading your plays"), (&progress::REPLAYS, "Reading your replays")];
    let now = steps.into_iter().find_map(|(p, label)| Some((label, p.now()?)));
    let Some((label, (done, total))) = now else { return muted("Reading your library…", 13) };
    let count = |n: usize| crate::leaderboard_ui::thousands(n as i64);
    let f = done as f32 / total as f32;
    column![
        row![text(label).size(14).width(Length::Fill), muted(format!("{} of {}", count(done), count(total)), 13)].align_y(Alignment::Center),
        progress_bar(0.0..=1.0, f).girth(8),
    ]
    .spacing(8)
    .max_width(420)
    .into()
}

fn muted<'a>(s: impl Into<String>, size: u32) -> Element<'a, Msg> {
    text(s.into()).size(size).style(style::muted_text).into()
}

fn heading<'a>(s: impl Into<String>) -> Element<'a, Msg> {
    text(s.into()).size(16).font(crate::BOLD).into()
}

fn panel<'a>(c: impl Into<Element<'a, Msg>>) -> Element<'a, Msg> {
    let raised = |t: &Theme| container::Style { background: Some(style::raised(t).into()), ..style::panel(t) };
    container(c).padding(12).width(Length::Fill).style(raised).into()
}

fn number<'a>(s: String, width: f32) -> text::Text<'a> {
    text(s).size(13).wrapping(text::Wrapping::None).width(width).align_x(Alignment::End)
}

fn tipped<'a>(e: impl Into<Element<'a, Msg>>, tip: &'static str) -> Element<'a, Msg> {
    let tip = container(text(tip).size(12)).padding([4, 8]).style(style::panel_solid);
    tooltip(e, tip, tooltip::Position::Top).into()
}

/// A bar filled to `share` (0 to 1); `strong`: in the accent colour.
fn bar<'a>(share: f64, strong: bool) -> Element<'a, Msg> {
    const PARTS: u16 = 1000;
    let full = (share.clamp(0.0, 1.0) * f64::from(PARTS)) as u16;
    let fill = move |t: &Theme| container::background(if strong { style::accent(t) } else { style::muted(t) });
    let mut r = row![];
    if full > 0 {
        r = r.push(container(space()).width(Length::FillPortion(full)).height(6).style(fill));
    }
    if full < PARTS {
        r = r.push(space().width(Length::FillPortion(PARTS - full)));
    }
    container(r).width(Length::Fill).height(6).style(|t: &Theme| container::background(style::hairline(t))).into()
}

fn percent(part: u32, of: u32) -> String {
    format!("{:.1}%", 100.0 * f64::from(part) / f64::from(of.max(1)))
}

const NAME: f32 = 150.0;

/// Every pattern with enough to go by, weakest first.
fn patterns_table<'a>(p: &'a Player, picked: Option<Pattern>) -> Element<'a, Msg> {
    if p.spots.is_empty() {
        return column![heading("Patterns"), muted("Not enough notes yet", 13)].spacing(8).into();
    }
    let most = p.spots.iter().map(Spot::ratio).fold(1.0, f64::max);
    let head = |s: &'static str, width: f32| text(s).size(12).style(style::muted_text).width(width).align_x(Alignment::End);
    let head = row![
        space().width(Length::Fill),
        tipped(head("Against usual", 100.0), "Next to your other single notes at the same speed"),
        head("Missed", 60.0),
        head("Notes", 60.0),
    ]
    .spacing(12)
    .padding([0, 8]);
    let mut rows = column![];
    for s in &p.spots {
        let (ratio, weak) = (s.ratio(), s.ratio() >= WEAK);
        let line = row![
            text(s.pattern.name()).size(14).wrapping(text::Wrapping::None).width(NAME),
            bar(ratio / most, weak),
            number(format!("{ratio:.1}×"), 100.0).font(crate::BOLD).style(move |t: &Theme| text::Style { color: weak.then(|| style::accent(t)) }),
            number(percent(s.missed, s.notes), 60.0),
            number(crate::leaderboard_ui::thousands(i64::from(s.notes)), 60.0).style(style::muted_text),
        ]
        .spacing(12)
        .align_y(Alignment::Center);
        let line = button(line).padding([7, 8]).width(Length::Fill).style(style::row_button(picked == Some(s.pattern), false)).on_press(Msg::Pick(s.pattern));
        rows = rows.push(tipped(line, s.pattern.example()));
    }
    column![heading("Patterns"), panel(column![head, rows].spacing(4))].spacing(8).into()
}

/// Misses on single notes at each speed.
fn speed_table<'a>(p: &'a Player) -> Element<'a, Msg> {
    let rate = |(notes, missed): (u32, u32)| f64::from(missed) / f64::from(notes.max(1));
    let most = p.speeds.iter().filter(|s| s.0 >= MIN_NOTES).map(|s| rate(*s)).fold(0.0, f64::max);
    let mut rows = column![].spacing(10);
    for (i, s) in p.speeds.iter().enumerate().filter(|(_, s)| s.0 >= MIN_NOTES) {
        let name = match (i, SPEEDS.get(i + 1)) {
            (0, Some(to)) => format!("Under {to:.0} a second"),
            (_, Some(to)) => format!("{:.0} to {to:.0} a second", SPEEDS[i]),
            (_, None) => format!("Over {:.0} a second", SPEEDS[i]),
        };
        rows = rows.push(
            row![
                text(name).size(14).wrapping(text::Wrapping::None).width(NAME),
                bar(if most > 0.0 { rate(*s) / most } else { 0.0 }, true),
                number(percent(s.1, s.0), 60.0),
                number(crate::leaderboard_ui::thousands(i64::from(s.0)), 60.0).style(style::muted_text),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        );
    }
    column![heading("Single notes by speed"), panel(container(rows).padding([4, 8]))].spacing(8).into()
}

/// A chart to click (for where `p` is in it), with a number beside it.
fn chart_row<'a>(c: &LocalChart, p: Pattern, note: String) -> Element<'a, Msg> {
    let line = |s: &str, size: u32| text(crate::api::strip_tags(s)).size(size).wrapping(text::Wrapping::None);
    let about = column![line(&c.name, 14), line(&c.artist, 11).style(style::muted_text)].spacing(1);
    let r = row![container(about).width(Length::Fill).clip(true), text(note).size(12).wrapping(text::Wrapping::None).style(style::muted_text)]
        .spacing(10)
        .align_y(Alignment::Center);
    button(r).padding([5, 8]).width(Length::Fill).style(style::row_button(false, false)).on_press(Msg::Open(c.path.clone(), p)).into()
}

/// Where the picked pattern was missed most, and charts to practice it on.
fn charts_of<'a>(s: &Spot, cx: &Ctx<'a>) -> Element<'a, Msg> {
    let name = s.pattern.name();
    let missed = s.charts.iter().filter(|c| c.missed > 0).take(LISTED).map(|c| chart_row(&c.chart, s.pattern, format!("{} of {}", c.missed, c.notes)));
    let missed = column![heading(format!("{name} missed in")), panel(column(missed))].spacing(8);
    let practice: Option<Element<'a, Msg>> = match cx.tiers.zip(cx.patterns) {
        Some((tiers, shares)) => {
            let found = practice(s, cx.catalog, tiers, shares);
            let rows = found.iter().map(|&(i, tier, share)| chart_row(&cx.catalog[i], s.pattern, format!("Tier {tier}  ·  {:.0}%", share * 100.0)));
            (!found.is_empty()).then(|| panel(column(rows)))
        }
        None => Some(muted("Rating your library…", 13)),
    };
    column![missed].push(practice.map(|p| column![heading(format!("Practice {}", name.to_lowercase())), p].spacing(8))).spacing(22).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart::{Note, Track, nf, nt};
    use crate::sections::Section;

    /// Notes `gap` ms (and as many ticks) apart, as fret letters.
    fn track(frets: &str, gap: i64) -> Track {
        let note = |(i, c): (usize, char)| {
            let tick = i as i64 * gap;
            vec![Note { tick, length: 0, ms: tick as f64, ms_length: 0.0, ty: nt::GREEN + "GRYBO".find(c).unwrap() as u8, flags: nf::HOPO }]
        };
        Track {
            instrument: "guitar",
            difficulty: "expert",
            star_power: vec![],
            solo: vec![],
            flex: vec![],
            freestyle: vec![],
            rejected_star_power: vec![],
            note_groups: frets.chars().enumerate().map(note).collect(),
        }
    }

    fn play(notes: u32, missed: &[i64]) -> Play {
        Play {
            chart: "AB".into(),
            at: "2026-12-24T10:00:00Z".into(),
            player: 0,
            who: "nick".into(),
            replay: false,
            instrument: "Guitar".into(),
            difficulty: "Expert".into(),
            speed: 100,
            sections: vec![Section { name: "All".into(), hit: notes - missed.len() as u32, notes }],
            outcome: None,
            missed_ticks: Some(missed.to_vec()),
            sp: None,
            squeezed: None,
            alone: false,
        }
    }

    #[test]
    fn misses_go_to_their_notes() {
        let t = [track("GRGRGRGRYYYY", 100)];
        let missed = |p: &Play| notes_of(p, &t).map(|n| n.iter().filter(|n| n.1).map(|n| n.0.tick).collect::<Vec<_>>());
        assert_eq!(missed(&play(12, &[200, 300])), Some(vec![200, 300]));
        // Another version of the chart: other notes, or none where one was missed.
        assert_eq!(missed(&play(11, &[200])), None);
        assert_eq!(missed(&play(12, &[250])), None);
        // Failed after 6 notes, 5 of them hit: the other 6 don't count either way.
        let mut failed = play(12, &[0]);
        failed.sections[0].hit = 5;
        assert_eq!(notes_of(&failed, &t).unwrap().len(), 6);
        // Played faster, the notes are closer together.
        let faster = Play { speed: 200, ..play(12, &[]) };
        assert_eq!(notes_of(&faster, &t).unwrap()[1].0.ms, 50.0);
        // Their patterns are still those at normal speed.
        let patterns = |p: &Play| notes_of(p, &t).unwrap().iter().map(|n| n.0.patterns).collect::<Vec<_>>();
        assert_eq!(patterns(&faster), patterns(&play(12, &[])));
    }

    #[test]
    fn only_real_tries_of_the_charts_own_notes_count() {
        use crate::sections::{Detail, Outcome};
        assert!(counts(&play(12, &[0])));
        assert!(!counts(&play(4, &[0, 100, 200])));
        assert!(!counts(&Play { missed_ticks: None, ..play(12, &[]) }));
        let with = |m: &str| {
            let detail = Some(Detail { modifiers: vec![m.into()], ..Default::default() });
            Play { outcome: Some(Outcome { score: 1, stars: 1, fc: false, pfc: false, detail }), ..play(12, &[0]) }
        };
        assert!(counts(&with("precisionMode")) && !counts(&with("mirrorMode")));
        assert!(part(&Play { instrument: "Drums".into(), ..play(1, &[]) }).is_none());
    }

    #[test]
    fn a_pattern_is_compared_with_single_notes_as_fast() {
        // Six charts, each 40 notes of trill (10 missed) and 160 other notes as fast (10 missed).
        let (trill, other) = ("GR".repeat(20), "GRYBOOBYRGGYRB".repeat(12));
        let tracks = Arc::new(vec![track(&(trill + &other[..160]), 80)]);
        let missed: Vec<i64> = (0..10).map(|i| i * 320).chain((0..10).map(|i| (60 + i * 10) * 80)).collect();
        let plays: Vec<Play> = (0..6).map(|i| Play { chart: format!("C{i}"), ..play(200, &missed) }).collect();
        let chart = Arc::new(crate::library::test_chart("Artist", "Song", 0));
        let with: Vec<_> = plays.iter().map(|p| (p, chart.clone(), tracks.clone())).collect();
        let p = add_up(&with).unwrap();
        assert_eq!((p.plays, p.speeds[3]), (6, (1200, 120)));
        let s = p.spots.iter().find(|s| s.pattern == Pattern::Trills).unwrap();
        assert_eq!((s.missed, s.charts.len()), (60, 6));
        // 25% of it missed, against 10% of everything.
        assert!((s.ratio() - 2.5).abs() < 0.3, "{}", s.ratio());
        // Five charts aren't enough to say.
        assert!(add_up(&with[..5]).unwrap().spots.is_empty());
    }

    #[test]
    fn names_are_put_together_by_hand() {
        let names = vec![("crab".to_string(), 43), ("nick".to_string(), 48), ("friend".to_string(), 2)];
        let page = Page { report: Some(Arc::new(Report { names: names.clone(), player: None })), ..Default::default() };
        let of = |n: &[&str]| n.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        // Whoever played last, until some are picked.
        assert_eq!(chosen(&names, &[]), of(&["crab"]));
        assert_eq!(chosen(&names, &of(&["gone"])), of(&["crab"]));
        let both = page.switched(&[], "nick".into());
        assert_eq!(both, of(&["crab", "nick"]));
        assert_eq!(chosen(&names, &both), both);
        assert_eq!(page.switched(&both, "crab".into()), of(&["nick"]));
        assert_eq!(page.switched(&of(&["nick"]), "nick".into()), of(&["nick"]), "the last one stays on");
    }

    #[test]
    fn a_change_while_working_doesnt_start_over() {
        let (catalog, plays) = ([Arc::new(crate::library::test_chart("Artist", "Song", 0))], Arc::new(Plays::new()));
        let cx = Ctx { catalog: &catalog, plays: &plays, names: &[], tiers: None, patterns: None, busy: false, narrow: false };
        let mut p = Page::default();
        let _ = p.update(Msg::Show(true), &cx);
        assert!(p.working && !p.again && p.reading(false));
        let _ = p.refresh(&cx);
        let _ = p.refresh(&cx);
        assert!(p.working && p.again);
        // The first answer shows, and the change is worked out after it: once.
        let _ = p.update(Msg::Done(Arc::default()), &cx);
        assert!(p.report.is_some() && p.working && !p.again);
        let _ = p.update(Msg::Done(Arc::default()), &cx);
        assert!(!p.working && !p.reading(false) && p.reading(true));
    }

    /// This computer's own replays, read only: RP_SONGS is the songs folder.
    #[test]
    #[ignore]
    fn my_weak_spots() {
        let lib = crate::library::scan_blocking(&[PathBuf::from(std::env::var("RP_SONGS").unwrap())]);
        let t = std::time::Instant::now();
        let plays = crate::replays::read_all(&lib.catalog);
        let known: Vec<&Play> = plays.iter().filter(|p| p.missed_ticks.is_some()).collect();
        eprintln!("WS {} plays, {} with their notes, in {:.1?}", plays.len(), known.len(), t.elapsed());
        let mut all = Plays::new();
        for p in &plays {
            all.entry(p.chart.clone()).or_default().push(p.clone());
        }
        let t = std::time::Instant::now();
        let r = work_out_now(&lib.catalog, &all, &["crab".into(), "nick".into()]);
        eprintln!("WS added up in {:.1?}", t.elapsed());
        for p in &r.player {
            eprintln!("WS == {:?} {} plays {:?} {:?}", r.names, p.plays, p.days, p.speeds);
            for s in &p.spots {
                eprintln!("WS {:18} {:.2}x  {:>4} of {:>5}  {} charts, expected {:.1}", s.pattern.name(), s.ratio(), s.missed, s.notes, s.charts.len(), s.expected);
            }
        }
    }
}
