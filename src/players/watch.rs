//! Watched scores: your place on a few charts' leaderboards that you pick, checked in the
//! background when Truss opens (and on Refresh), so you can see when you lose a #1 or drop out
//! of the top 9 (all the game's leaderboard shows). One look-up per watched chart, through the
//! same gentle fetcher as everything else, so the list is kept short.

use super::fetch;
use crate::style;
use futures::SinkExt;
use futures::channel::mpsc::Sender;
use iced::widget::{button, column, container, progress_bar, row, scrollable, space, text, text_input};
use iced::{Alignment, Border, Color, Element, Length, Task, Theme};
use open_chl_api::Score;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Watches at most (each is a look-up every time Truss opens, about 50 a minute).
pub const MAX_WATCHES: usize = 200;
/// Leaderboard look-ups a minute the server allows (for "about how long").
const LOOKUPS_PER_MINUTE: usize = 50;
/// The places the game's leaderboard shows.
pub const SHOWN_IN_GAME: u32 = 9;
/// Opening Truss again sooner than this doesn't check again (Refresh always does).
const AUTO_CHECK_AFTER_SECS: i64 = 5 * 60;
/// Your newest runs listed to pick from (with nothing searched).
const RECENT_SHOWN: usize = 25;
/// Search matches listed at once.
const PICKS_SHOWN: usize = 40;

/// One watched chart.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Watch {
    /// Your run there (the newest seen), which also says which board it is.
    pub score: Score,
    /// Your place when last checked (None: not checked yet, or not on the board any more).
    pub place: Option<u32>,
    /// Your place when you last looked at the Watched tab.
    pub seen: Option<u32>,
    /// The board's #1 when last checked, if it isn't you: (name, score).
    pub leader: Option<(String, i64)>,
    /// The last check of this chart failed.
    #[serde(default)]
    pub error: Option<String>,
}

/// Everything watched, kept per account.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Watched {
    /// When the last full check finished (RFC 3339).
    pub checked_at: String,
    pub watches: Vec<Watch>,
}

/// The speed of a run's board, percent (100 when the server doesn't say).
pub fn speed(s: &Score) -> u32 {
    if s.speed == 0 { 100 } else { s.speed }
}

/// " · 150%" for a sped-up run, nothing at normal speed.
pub fn speed_note(s: &Score) -> String {
    match speed(s) {
        100 => String::new(),
        sp => format!(" · {sp}%"),
    }
}

/// A board, as `Watch` and `places` key it.
pub fn key(s: &Score) -> String {
    super::places::key(s)
}

/// How a watched place moved since you last looked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// Nothing worth marking (or nothing to compare with yet).
    None,
    /// You were #1 and aren't now.
    LostFirst,
    /// You were in the top 9 (what the game shows) and aren't now.
    OutOfTop,
    /// #1 again.
    BackToFirst,
    /// Back in the top 9.
    BackInTop,
    /// Up or down this many places, without crossing either line.
    Up(u32),
    Down(u32),
    /// Your score isn't on the board any more.
    Gone,
}

/// What changed between the place you last saw (`seen`) and the place now (`now`). None for
/// either means "not on the board" (or, for `seen`, not checked before).
pub fn change(seen: Option<u32>, now: Option<u32>) -> Change {
    let top = |p: u32| p <= SHOWN_IN_GAME;
    match (seen, now) {
        // A new watch: nothing to compare with.
        (None, _) => Change::None,
        (Some(_), None) => Change::Gone,
        (Some(was), Some(is)) if was == is => Change::None,
        // Losing #1 says the most, even when it's also out of the top 9.
        (Some(1), Some(_)) => Change::LostFirst,
        (Some(was), Some(is)) if top(was) && !top(is) => Change::OutOfTop,
        (Some(_), Some(1)) => Change::BackToFirst,
        (Some(was), Some(is)) if !top(was) && top(is) => Change::BackInTop,
        (Some(was), Some(is)) if is < was => Change::Up(was - is),
        (Some(was), Some(is)) => Change::Down(is - was),
    }
}

impl Change {
    /// A loss (drawn in the warning colour).
    fn is_loss(self) -> bool {
        matches!(self, Change::LostFirst | Change::OutOfTop | Change::Gone)
    }

    fn label(self, leader: Option<&(String, i64)>) -> Option<String> {
        Some(match self {
            Change::None => return None,
            Change::LostFirst => match leader {
                Some((name, _)) => format!("Lost #1 to {name}"),
                None => "Lost #1".into(),
            },
            Change::OutOfTop => format!("Out of the top {SHOWN_IN_GAME}"),
            Change::BackToFirst => "#1 again".into(),
            Change::BackInTop => format!("Back in the top {SHOWN_IN_GAME}"),
            Change::Up(n) => format!("▲ {n}"),
            Change::Down(n) => format!("▼ {n}"),
            Change::Gone => "Not on the board".into(),
        })
    }
}

#[derive(Debug, Clone)]
pub enum CheckEvent {
    /// One board looked up.
    One(String, Result<fetch::Standing, String>),
    Done,
}

/// Looks up each board in turn (one request at a time, as the fetcher always does).
fn check(id: u64, boards: Vec<Score>) -> impl futures::Stream<Item = CheckEvent> {
    iced::stream::channel(16, async move |mut tx: Sender<CheckEvent>| {
        match fetch::fetcher() {
            Ok(f) => {
                for s in boards {
                    let r = f.standing(id, &s).await;
                    let failed = r.is_err();
                    let _ = tx.send(CheckEvent::One(key(&s), r)).await;
                    // The server's unhappy (or unreachable): the rest would fail too.
                    if failed {
                        break;
                    }
                }
            }
            Err(e) => {
                if let Some(s) = boards.first() {
                    let _ = tx.send(CheckEvent::One(key(s), Err(e))).await;
                }
            }
        }
        let _ = tx.send(CheckEvent::Done).await;
    })
}

/// Your best run of each board (each speed is a board of its own), newest first.
fn pickable(scores: &[Score]) -> Vec<Score> {
    let mut best: std::collections::HashMap<String, Score> = std::collections::HashMap::new();
    for s in scores.iter().filter(|s| !s.track_hash.is_empty()) {
        let k = key(s);
        if best.get(&k).is_none_or(|b| s.total_score > b.total_score) {
            best.insert(k, s.clone());
        }
    }
    let mut out: Vec<Score> = best.into_values().collect();
    out.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    out
}

/// Your scores to pick from.
#[derive(Debug, Clone, Default)]
enum Mine {
    #[default]
    Unknown,
    /// (pages read, of how many)
    Loading(u32, u32),
    Ready(Arc<Vec<Score>>),
    Failed(String),
}

#[derive(Debug, Clone)]
pub enum MineEvent {
    Progress(u32, u32),
    Done(Result<Vec<Score>, String>),
}

#[derive(Debug, Clone)]
pub enum Msg {
    /// What was kept for the account: the watch list, and your scores if they were read before.
    Kept(u64, Option<Watched>, Option<Vec<Score>>, Places),
    Refresh,
    Check(CheckEvent),
    Saved,
    Query(String),
    Add(String),
    Remove(String),
    /// Look up your place on your runs that have none known yet.
    FindPlaces,
    /// One looked up (its key, your place; 0: no score there), or the end.
    PlaceFound(String, Result<u32, String>),
    PlacesDone,
    /// "Find #1s" pressed: work out how much there is to look up, then ask.
    AskScan,
    Plan(Option<(usize, usize)>),
    CancelScan,
    /// Add the first places already known, and look up the rest (`true`), or just add them.
    StartScan(bool),
    Scan(super::places::Event),
    StopScan,
    /// The first places kept on disk, read again (after a look-up stopped).
    PlacesRead(Places),
    /// Watching or Add scores.
    Tab(Tab),
    /// A score clicked (watched, or one of your runs): its details and leaderboard show beside
    /// the list.
    Select(String),
    /// Read your scores from the server (to pick from).
    LoadMine,
    Mine(u64, MineEvent),
}

#[derive(Default)]
pub struct WatchPage {
    /// The account being watched for, once known and its list read.
    account: Option<u64>,
    loaded: bool,
    watched: Watched,
    /// (looked up, of how many) while a check runs; it stops when the handle goes.
    checking: Option<(u32, u32)>,
    job: Option<iced::task::Handle>,
    /// Something was added while a check ran: check again after it.
    again: bool,
    error: Option<String>,
    mine: Mine,
    mine_job: Option<iced::task::Handle>,
    query: String,
    /// The watched board whose details show (its `key`).
    selected: Option<String>,
    tab: Tab,
    /// Your places found by First places (Stats), shown on your runs to pick from.
    places: Places,
    /// (looked up, of how many) while missing places are found; it stops when the handle goes.
    finding: Option<(u32, u32)>,
    find_job: Option<iced::task::Handle>,
    /// The "this takes a while" question, with what would be looked up once known.
    asking: Option<Option<(usize, usize)>>,
    /// (looked up, of how many, first places so far) while your #1s are looked for.
    scanning: Option<(u32, u32, u32)>,
    scan_job: Option<iced::task::Handle>,
    /// What the last "Find #1s" added.
    scan_note: Option<String>,
}

async fn read_places(id: u64) -> Places {
    let Ok(f) = fetch::fetcher() else { return Places::default() };
    let mine = f.cached(id).await.map(|p| p.scores).unwrap_or_default();
    Arc::new(f.cached_places(id).await.map(|p| p.current(&mine)).unwrap_or_default())
}

/// The page's two lists.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Watching,
    Add,
}

/// Your place on each board (by `key`) as First places last found it (0: no score there),
/// leaving out boards where you've set a better score since.
pub type Places = Arc<std::collections::HashMap<String, u32>>;

async fn kept(id: u64) -> (Option<Watched>, Option<Vec<Score>>, Places) {
    let Ok(f) = fetch::fetcher() else { return (None, None, Places::default()) };
    let watched = f.cached_watched(id).await;
    let mine = f.cached(id).await.map(|p| p.scores);
    let places = f.cached_places(id).await.map(|p| p.current(mine.as_deref().unwrap_or_default())).unwrap_or_default();
    (watched, mine, Arc::new(places))
}

impl WatchPage {
    /// Truss opened (or the account became known): read the list, then check it in the
    /// background if it's been a while.
    pub fn start(&mut self, account: Option<u64>) -> Task<Msg> {
        let Some(id) = account else { return Task::none() };
        if self.account == Some(id) && self.loaded {
            return Task::none();
        }
        *self = WatchPage { account: Some(id), ..Default::default() };
        Task::perform(kept(id), move |(w, m, p)| Msg::Kept(id, w, m, p))
    }

    /// The score whose details show: a watched one, or one of your runs from the list to pick
    /// from.
    pub fn selected(&self) -> Option<&Score> {
        let k = self.selected.as_ref()?;
        if let Some(w) = self.watched.watches.iter().find(|w| &key(&w.score) == k) {
            return Some(&w.score);
        }
        match &self.mine {
            Mine::Ready(mine) => mine.iter().find(|s| &key(s) == k),
            _ => None,
        }
    }

    /// The account the list is for.
    pub fn account(&self) -> Option<u64> {
        self.account
    }

    /// The runs listed to pick from: your newest, or what the search matches.
    fn shown_picks(&self) -> Vec<&Score> {
        let Mine::Ready(mine) = &self.mine else { return Vec::new() };
        let q = self.query.trim().to_lowercase();
        if q.is_empty() {
            return mine.iter().take(RECENT_SHOWN).collect();
        }
        mine.iter()
            .filter(|s| super::ratings::strip_tags(&s.name).to_lowercase().contains(&q) || super::ratings::strip_tags(&s.artist).to_lowercase().contains(&q))
            .take(PICKS_SHOWN)
            .collect()
    }

    /// Watches every board you're #1 on (as far as is known) that isn't watched yet; how many
    /// were added, and how many didn't fit.
    fn watch_firsts(&mut self) -> (usize, usize) {
        let Mine::Ready(mine) = &self.mine else { return (0, 0) };
        let (mut added, mut left) = (0, 0);
        for s in mine.iter() {
            let k = key(s);
            if self.places.get(&k) != Some(&1) || self.watched.watches.iter().any(|w| key(&w.score) == k) {
                continue;
            }
            if self.watched.watches.len() >= MAX_WATCHES {
                left += 1;
                continue;
            }
            // Known to be #1 just now: nothing to mark until it changes.
            self.watched.watches.push(Watch { score: s.clone(), place: Some(1), seen: Some(1), leader: None, error: None });
            added += 1;
        }
        (added, left)
    }

    fn note_firsts(&mut self, (added, left): (usize, usize)) {
        let mut note = match added {
            0 => "No #1s to add (they're all watched already).".to_string(),
            1 => "Watching 1 more #1.".to_string(),
            n => format!("Watching {n} more #1s."),
        };
        if left > 0 {
            note.push_str(&format!(" {left} more didn't fit: {MAX_WATCHES} is the most Truss watches."));
        }
        self.scan_note = Some(note);
    }

    /// Your place on a board, as last found: a watch's check, else First places (None if
    /// neither has looked, or you had no score there then).
    fn known_place(&self, k: &str) -> Option<u32> {
        self.watched.watches.iter().find(|w| key(&w.score) == k).and_then(|w| w.place).or_else(|| self.places.get(k).copied()).filter(|p| *p > 0)
    }

    /// The tab was left: what's showing now counts as seen.
    pub fn left(&mut self) -> Task<Msg> {
        let mut changed = false;
        for w in &mut self.watched.watches {
            // (A failed check leaves the place unknown: that isn't news, so it isn't seen.)
            if w.seen != w.place && w.error.is_none() {
                w.seen = w.place;
                changed = true;
            }
        }
        if changed { self.save() } else { Task::none() }
    }

    fn save(&self) -> Task<Msg> {
        let Some(id) = self.account else { return Task::none() };
        let w = self.watched.clone();
        Task::perform(
            async move {
                if let Ok(f) = fetch::fetcher() {
                    let _ = f.save_watched(id, &w).await;
                }
            },
            |_| Msg::Saved,
        )
    }

    fn check_all(&mut self) -> Task<Msg> {
        let Some(id) = self.account else { return Task::none() };
        if self.checking.is_some() {
            self.again = true;
            return Task::none();
        }
        let boards: Vec<Score> = self.watched.watches.iter().map(|w| w.score.clone()).collect();
        if boards.is_empty() {
            return Task::none();
        }
        self.error = None;
        self.checking = Some((0, boards.len() as u32));
        let (task, handle) = Task::run(check(id, boards), Msg::Check).abortable();
        self.job = Some(handle.abort_on_drop());
        task
    }

    fn apply(&mut self, k: &str, r: Result<fetch::Standing, String>) {
        let Some(w) = self.watched.watches.iter_mut().find(|w| key(&w.score) == k) else { return };
        match r {
            Ok(st) => {
                w.error = None;
                w.place = st.mine.as_ref().and_then(|m| m.placement);
                if let Some(mut m) = st.mine {
                    // A board row may leave out the chart's details: keep the ones known.
                    for (new, old) in [(&mut m.name, &w.score.name), (&mut m.artist, &w.score.artist), (&mut m.charter, &w.score.charter)] {
                        if new.is_empty() {
                            *new = old.clone();
                        }
                    }
                    if m.total_score >= w.score.total_score {
                        w.score = m;
                    }
                }
                let me = self.account;
                w.leader = st.leader.filter(|l| Some(l.account_id) != me).map(|l| (super::ratings::strip_tags(&l.username), l.total_score));
            }
            Err(e) => {
                w.error = Some(e.clone());
                self.error = Some(e);
            }
        }
    }

    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::Kept(id, watched, mine, places) => {
                if self.account != Some(id) {
                    return Task::none();
                }
                self.places = places;
                self.loaded = true;
                self.watched = watched.unwrap_or_default();
                if let Some(m) = mine {
                    self.mine = Mine::Ready(Arc::new(pickable(&m)));
                }
                let recent = chrono::DateTime::parse_from_rfc3339(&self.watched.checked_at)
                    .is_ok_and(|t| chrono::Utc::now().timestamp() - t.timestamp() < AUTO_CHECK_AFTER_SECS);
                if recent { Task::none() } else { self.check_all() }
            }
            Msg::Refresh => self.check_all(),
            Msg::Check(CheckEvent::One(k, r)) => {
                self.apply(&k, r);
                if let Some((done, _)) = &mut self.checking {
                    *done += 1;
                }
                Task::none()
            }
            Msg::Check(CheckEvent::Done) => {
                let all = self.checking.is_some_and(|(done, total)| done == total);
                self.checking = None;
                self.job = None;
                if all {
                    self.watched.checked_at = chrono::Utc::now().to_rfc3339();
                }
                let save = self.save();
                if std::mem::take(&mut self.again) { Task::batch([save, self.check_all()]) } else { save }
            }
            Msg::Saved => Task::none(),
            Msg::Query(q) => {
                self.query = q;
                // Cleared: ready to type again.
                if self.query.is_empty() { iced::widget::operation::focus("watch-search") } else { Task::none() }
            }
            Msg::Add(k) => {
                let Mine::Ready(mine) = &self.mine else { return Task::none() };
                if self.watched.watches.len() >= MAX_WATCHES || self.watched.watches.iter().any(|w| key(&w.score) == k) {
                    return Task::none();
                }
                let Some(s) = mine.iter().find(|s| key(s) == k) else { return Task::none() };
                self.watched.watches.push(Watch { score: s.clone(), place: None, seen: None, leader: None, error: None });
                Task::batch([self.save(), self.check_all()])
            }
            Msg::FindPlaces => {
                let (Some(id), Mine::Ready(_)) = (self.account, &self.mine) else { return Task::none() };
                if self.finding.is_some() {
                    return Task::none();
                }
                // Only the runs on screen.
                let todo: Vec<Score> = self.shown_picks().into_iter().filter(|s| self.known_place(&key(s)).is_none()).cloned().collect();
                if todo.is_empty() {
                    return Task::none();
                }
                self.finding = Some((0, todo.len() as u32));
                let stream = iced::stream::channel(16, async move |mut tx: Sender<Msg>| {
                    if let Ok(f) = fetch::fetcher() {
                        let mut found = Vec::new();
                        for s in &todo {
                            let r = f.placement(id, s).await.map(|p| p.unwrap_or(0));
                            let failed = r.is_err();
                            if let Ok(p) = &r {
                                found.push((s, *p));
                            }
                            let _ = tx.send(Msg::PlaceFound(key(s), r)).await;
                            if failed {
                                break;
                            }
                        }
                        // Kept with First places' list (Stats uses the same places).
                        if !found.is_empty() {
                            let mut kept = f.cached_places(id).await.unwrap_or_default();
                            for (s, p) in found {
                                kept.insert(s, p);
                            }
                            kept.checked = kept.places.len() as u32;
                            let _ = f.save_places(id, &kept).await;
                        }
                    }
                    let _ = tx.send(Msg::PlacesDone).await;
                });
                let (task, handle) = Task::run(stream, |m| m).abortable();
                self.find_job = Some(handle.abort_on_drop());
                task
            }
            Msg::PlaceFound(k, r) => {
                match r {
                    Ok(p) => {
                        Arc::make_mut(&mut self.places).insert(k, p);
                    }
                    Err(e) => self.error = Some(e),
                }
                if let Some((done, _)) = &mut self.finding {
                    *done += 1;
                }
                Task::none()
            }
            Msg::PlacesDone => {
                self.finding = None;
                self.find_job = None;
                Task::none()
            }
            Msg::AskScan => {
                let Some(id) = self.account else { return Task::none() };
                self.asking = Some(None);
                Task::perform(super::places::plan(id), Msg::Plan)
            }
            Msg::Plan(plan) => {
                if self.asking.is_some() {
                    self.asking = Some(plan);
                }
                Task::none()
            }
            Msg::CancelScan => {
                self.asking = None;
                Task::none()
            }
            Msg::StartScan(look) => {
                self.asking = None;
                let added = self.watch_firsts();
                self.note_firsts(added);
                let save = self.save();
                let Some(id) = self.account.filter(|_| look) else { return save };
                self.scanning = Some((0, 0, 0));
                let (task, handle) = Task::run(super::places::find(id), Msg::Scan).abortable();
                self.scan_job = Some(handle.abort_on_drop());
                Task::batch([save, task])
            }
            Msg::Scan(super::places::Event::Progress(a, b, c)) => {
                self.scanning = Some((a, b, c));
                Task::none()
            }
            Msg::Scan(super::places::Event::Done(r)) => {
                self.scanning = None;
                self.scan_job = None;
                match r {
                    Ok(shown) => {
                        self.places = Arc::new(shown.places.current(&shown.scores));
                        // It read your newest scores first: a #1 set just now is among them.
                        self.mine = Mine::Ready(Arc::new(pickable(&shown.scores)));
                        let added = self.watch_firsts();
                        self.note_firsts(added);
                        self.save()
                    }
                    Err(e) => {
                        self.scan_note = Some(e);
                        // What was saved before it stopped still counts.
                        let Some(id) = self.account else { return Task::none() };
                        Task::perform(read_places(id), Msg::PlacesRead)
                    }
                }
            }
            Msg::StopScan => {
                self.scanning = None;
                self.scan_job = None;
                let Some(id) = self.account else { return Task::none() };
                Task::perform(read_places(id), Msg::PlacesRead)
            }
            Msg::PlacesRead(p) => {
                self.places = p;
                let added = self.watch_firsts();
                let mut before = self.scan_note.take();
                self.note_firsts(added);
                if let (Some(b), Some(n)) = (before.take(), self.scan_note.as_mut()) {
                    *n = format!("{b} {n}");
                }
                self.save()
            }
            Msg::Tab(t) => {
                self.tab = t;
                Task::none()
            }
            Msg::Select(k) => {
                self.selected = Some(k);
                Task::none()
            }
            Msg::Remove(k) => {
                self.watched.watches.retain(|w| key(&w.score) != k);
                self.save()
            }
            Msg::LoadMine => {
                let Some(id) = self.account else { return Task::none() };
                self.mine = Mine::Loading(0, 0);
                let stream = iced::stream::channel(16, async move |mut tx: Sender<MineEvent>| {
                    let r = async {
                        let f = fetch::fetcher()?;
                        let progress = std::sync::Mutex::new(tx.clone());
                        let p = f
                            .player(id, |page, pages| {
                                if let Ok(mut tx) = progress.lock() {
                                    let _ = tx.try_send(MineEvent::Progress(page, pages));
                                }
                            })
                            .await?;
                        Ok(p.scores)
                    }
                    .await;
                    let _ = tx.send(MineEvent::Done(r)).await;
                });
                let (task, handle) = Task::run(stream, move |e| Msg::Mine(id, e)).abortable();
                self.mine_job = Some(handle.abort_on_drop());
                task
            }
            Msg::Mine(id, e) if self.account == Some(id) => {
                match e {
                    MineEvent::Progress(a, b) => self.mine = Mine::Loading(a, b),
                    MineEvent::Done(Ok(s)) => {
                        self.mine = Mine::Ready(Arc::new(pickable(&s)));
                        self.mine_job = None;
                    }
                    MineEvent::Done(Err(e)) => {
                        self.mine = Mine::Failed(e);
                        self.mine_job = None;
                    }
                }
                Task::none()
            }
            Msg::Mine(..) => Task::none(),
        }
    }

    pub fn view(&self) -> Element<'_, Msg> {
        let muted = |t: &Theme| text::Style { color: Some(style::muted(t)) };
        let Some(_) = self.account else {
            return container(
                column![
                    text("Watched scores").size(18).font(crate::BOLD),
                    text("Truss doesn't know your Clone Hero account yet. Load a leaderboard in Clone Hero while signed in, then come back (Settings shows the account it found).")
                        .size(13)
                        .style(muted),
                ]
                .spacing(8)
                .max_width(640),
            )
            .padding(24)
            .into();
        };

        // Heading, with the check's state and Refresh.
        let status: String = match (self.checking, &self.error) {
            (Some((done, total)), _) => format!("Checking {done} of {total}…"),
            (None, Some(e)) => format!("The last check stopped: {e}"),
            (None, None) => match chrono::DateTime::parse_from_rfc3339(&self.watched.checked_at) {
                Ok(t) => format!("Checked {}", t.with_timezone(&chrono::Local).format("%b %-d, %H:%M")),
                Err(_) => String::new(),
            },
        };
        let can_refresh = self.checking.is_none() && !self.watched.watches.is_empty();
        let head = row![
            text("Watched scores").size(18).font(crate::BOLD),
            space().width(Length::Fill),
            text(status).size(12).style(muted),
            button(text("Refresh").size(13)).padding([6, 12]).style(style::quiet_button(false)).on_press_maybe(can_refresh.then_some(Msg::Refresh)),
        ]
        .spacing(12)
        .align_y(Alignment::Center);
        let tabs = row![
            style::tab(format!("Watching · {}", self.watched.watches.len()), self.tab == Tab::Watching, 13, Msg::Tab(Tab::Watching)),
            style::tab("Add scores".to_string(), self.tab == Tab::Add, 13, Msg::Tab(Tab::Add)),
        ]
        .spacing(16);
        let body = match self.tab {
            Tab::Watching => self.watching(),
            Tab::Add => self.picker(),
        };
        let page = column![head, tabs, body].spacing(12).padding(iced::Padding { right: 14.0, ..Default::default() });
        // Full width, so the line beside the details pane runs right along the entries.
        let page: Element<'_, Msg> = container(scrollable(page).spacing(6)).padding([20, 24]).width(Length::Fill).height(Length::Fill).into();
        match &self.asking {
            Some(plan) => iced::widget::stack![page, self.scan_dialog(*plan)].into(),
            None => page,
        }
    }

    /// "This takes a while": how many charts would be looked up, about how long, and that it
    /// can stop and carry on later.
    fn scan_dialog(&self, plan: Option<(usize, usize)>) -> Element<'_, Msg> {
        let muted = |t: &Theme| text::Style { color: Some(style::muted(t)) };
        let body: Element<'_, Msg> = match plan {
            None => text("Working out what there is to look up…").size(13).style(muted).into(),
            Some((todo, known)) => {
                let minutes = todo.div_ceil(LOOKUPS_PER_MINUTE).max(1);
                let known_line = match known {
                    0 => "No #1s are known yet.".to_string(),
                    1 => "1 #1 is already known (from Stats' First places) and is added now.".to_string(),
                    n => format!("{n} #1s are already known (from Stats' First places) and are added now."),
                };
                column![
                    text(known_line).size(13),
                    text(if todo == 0 {
                        "Every chart you've played has been checked; nothing new to look up.".to_string()
                    } else {
                        format!(
                            "Finding the rest means checking {todo} chart{} one at a time. The leaderboard allows about {LOOKUPS_PER_MINUTE} look-ups a minute, so this will take around {minutes} minute{}.",
                            if todo == 1 { "" } else { "s" },
                            if minutes == 1 { "" } else { "s" }
                        )
                    })
                    .size(13),
                    text("What's found is saved as it goes (and shared with Stats), so you can stop any time and carry on later from where it got to.").size(12).style(muted),
                ]
                .spacing(8)
                .into()
            }
        };
        let todo = plan.map_or(0, |p| p.0);
        let buttons = row![
            space().width(Length::Fill),
            button(text("Cancel").size(13)).padding([6, 14]).style(style::quiet_button(false)).on_press(Msg::CancelScan),
            button(text("Only add the known ones").size(13)).padding([6, 14]).style(style::quiet_button(false)).on_press_maybe(plan.map(|_| Msg::StartScan(false))),
            button(text(if todo == 0 { "Add them" } else { "Start" }).size(13)).padding([6, 14]).style(button::primary).on_press_maybe(plan.map(|_| Msg::StartScan(todo > 0))),
        ]
        .spacing(8);
        let card = container(column![text("Find all your #1s").size(16).font(crate::BOLD), body, buttons].spacing(14))
            .padding(20)
            .max_width(460)
            .style(style::panel_solid);
        // The page dims behind it, and takes no clicks while it's up.
        iced::widget::opaque(
            container(card)
                .center(Length::Fill)
                .style(|_: &Theme| container::Style { background: Some(Color::from_rgba8(0, 0, 0, 0.5).into()), ..Default::default() }),
        )
    }

    /// The watched scores, grouped by where you stand: holding #1, in the top 9, below it.
    fn watching(&self) -> Element<'_, Msg> {
        let muted = |t: &Theme| text::Style { color: Some(style::muted(t)) };
        let mut list = column![].spacing(0);
        if self.watched.watches.is_empty() {
            return row![
                text("Not watching any scores yet.").size(13).style(muted),
                button(text("Add some").size(13)).padding([0, 4]).style(style::nav_button(false)).on_press(Msg::Tab(Tab::Add)),
            ]
            .align_y(Alignment::Center)
            .into();
        }
        if let Some((d, t)) = self.checking.filter(|(d, t)| *t > 0 && d < t) {
            list = list.push(progress_bar(0.0..=t as f32, d as f32).girth(3));
        }
        // The instrument and difficulty most watches share go without saying.
        let usual = {
            let mut n: std::collections::HashMap<(&str, &str), usize> = std::collections::HashMap::new();
            for w in &self.watched.watches {
                *n.entry((w.score.instrument.as_str(), w.score.difficulty.as_str())).or_default() += 1;
            }
            n.into_iter().max_by_key(|(_, c)| *c).map(|(k, _)| k)
        };
        let groups: [(&str, fn(Option<u32>) -> bool); 4] = [
            ("Holding #1", |p| p == Some(1)),
            ("In the top 9", |p| p.is_some_and(|p| (2..=SHOWN_IN_GAME).contains(&p))),
            ("Below the top 9", |p| p.is_some_and(|p| p > SHOWN_IN_GAME)),
            ("Not on the board", |p| p.is_none()),
        ];
        for (title, member) in groups {
            let mut rows: Vec<&Watch> = self.watched.watches.iter().filter(|w| member(w.place)).collect();
            if rows.is_empty() {
                continue;
            }
            // Marked changes first (losses before gains), then by place.
            rows.sort_by_key(|w| {
                let c = change(w.seen, w.place);
                (if c.is_loss() { 0 } else if c != Change::None { 1 } else { 2 }, w.place.unwrap_or(u32::MAX))
            });
            list = list.push(container(text(format!("{title} · {}", rows.len())).size(11).style(muted)).padding(iced::Padding { top: 12.0, bottom: 4.0, ..Default::default() }));
            for (i, w) in rows.into_iter().enumerate() {
                if i > 0 {
                    list = list.push(rule());
                }
                list = list.push(self.watch_row(w, usual));
            }
        }
        list.into()
    }

    fn watch_row<'a>(&'a self, w: &'a Watch, usual: Option<(&str, &str)>) -> Element<'a, Msg> {
        let muted = |t: &Theme| text::Style { color: Some(style::muted(t)) };
        let s = &w.score;
        let c = change(w.seen, w.place);
        let place: Element<'_, Msg> = match (w.place, &w.error) {
            (Some(p), _) => text(format!("#{p}")).size(13).font(crate::BOLD).into(),
            (None, Some(_)) => text("?").size(13).style(muted).into(),
            (None, None) if w.seen.is_none() => text("…").size(13).style(muted).into(),
            (None, None) => text("–").size(13).style(muted).into(),
        };
        let badge = c.label(w.leader.as_ref()).map(|label| {
            let loss = c.is_loss();
            let quiet = matches!(c, Change::Up(_) | Change::Down(_));
            container(text(label).size(11).wrapping(text::Wrapping::None)).padding([1, 7]).style(move |t: &Theme| {
                let p = t.extended_palette();
                let col = if loss { p.warning.strong.color } else if quiet { style::muted(t) } else { p.success.strong.color };
                container::Style {
                    text_color: Some(col),
                    background: (!quiet).then(|| col.scale_alpha(0.12).into()),
                    border: Border { color: if quiet { Color::TRANSPARENT } else { col.scale_alpha(0.5) }, width: 1.0, radius: 4.0.into() },
                    ..Default::default()
                }
            })
        });
        // Only when it isn't what most watches are.
        let tag = (usual != Some((s.instrument.as_str(), s.difficulty.as_str()))).then(|| {
            container(
                text(format!("{} · {}", crate::leaderboard::instrument_label(&s.instrument), crate::leaderboard::difficulty_label(&s.difficulty)))
                    .size(11)
                    .wrapping(text::Wrapping::None),
            )
            .padding([1, 6])
            .style(style::outline_tag)
        });
        // A sped-up run's board is that speed's.
        let sped = (speed(s) != 100).then(|| container(text(format!("{}%", speed(s))).size(11).wrapping(text::Wrapping::None)).padding([1, 6]).style(style::outline_tag));
        // Who's ahead, when you aren't #1.
        let ahead = match (&w.leader, w.place) {
            (Some((name, _)), Some(p)) if p > 1 => format!("#1 {name}"),
            _ => String::new(),
        };
        let what = container(
            row![
                crate::rich::view(&s.name, 13, iced::Font::DEFAULT, None),
                text(format!("· {}", super::ratings::strip_tags(&s.artist))).size(12).style(muted).wrapping(text::Wrapping::None),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .clip(true);
        let remove = button(text("×").size(14).line_height(1.0)).padding([1, 6]).style(style::subtle).on_press(Msg::Remove(key(s)));
        let selected = self.selected.as_ref() == Some(&key(s));
        // The whole row opens its details; the × inside it still only removes.
        let line = row![container(place).width(40), what].push(badge).push(sped).push(tag).push(text(ahead).size(12).style(muted).wrapping(text::Wrapping::None)).push(remove).spacing(10).align_y(Alignment::Center);
        button(line)
            .padding([6, 8])
            .width(Length::Fill)
            .style(move |t: &Theme, st| pick_style(t, st, selected, 0.0))
            .on_press(Msg::Select(key(s)))
            .into()
    }

    /// "Add a score": your runs to pick from, filtered by the search box.
    fn picker(&self) -> Element<'_, Msg> {
        let muted = |t: &Theme| text::Style { color: Some(style::muted(t)) };
        // Reading your newest runs again sits by the heading, once they've been read.
        let reload = matches!(self.mine, Mine::Ready(_)).then(|| {
            button(text("Read newest").size(12).wrapping(text::Wrapping::None)).padding([4, 10]).style(style::quiet_button(false)).on_press(Msg::LoadMine)
        });
        // Your place on runs not looked up yet (one request each).
        let missing = self.shown_picks().into_iter().filter(|s| self.known_place(&key(s)).is_none()).count();
        let find: Option<Element<'_, Msg>> = match self.finding {
            Some((done, total)) => Some(text(format!("Finding places… {done} of {total}")).size(12).style(muted).into()),
            None if missing > 0 => Some(
                button(text(format!("Find missing places ({missing})")).size(12).wrapping(text::Wrapping::None)).padding([4, 10]).style(style::quiet_button(false)).on_press(Msg::FindPlaces).into(),
            ),
            None => None,
        };
        // Watch every #1: the ones known, and (on asking) a look through every chart for the rest.
        let firsts: Element<'_, Msg> = match self.scanning {
            Some((done, total, found)) => row![
                text(if total > 0 { format!("Finding your #1s… {done} of {total} · {found} found") } else { "Finding your #1s…".into() }).size(12).style(muted).wrapping(text::Wrapping::None),
                button(text("Stop").size(12).wrapping(text::Wrapping::None)).padding([4, 10]).style(style::quiet_button(false)).on_press(Msg::StopScan),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into(),
            None => button(text("Find #1s").size(12).wrapping(text::Wrapping::None))
                .padding([4, 10])
                .style(style::quiet_button(false))
                .on_press_maybe(matches!(self.mine, Mine::Ready(_)).then_some(Msg::AskScan))
                .into(),
        };
        let heading = row![space().width(Length::Fill)]
            .push(find)
            .push(firsts)
            .push(reload)
            .spacing(8)
            .align_y(Alignment::Center);
        let heading = column![heading].push(self.scan_note.as_ref().map(|n| text(n.clone()).size(12).style(muted))).spacing(6);
        let full = self.watched.watches.len() >= MAX_WATCHES;
        let body: Element<'_, Msg> = match &self.mine {
            Mine::Unknown => column![
                text("Truss needs your scores to pick from (read once, then kept).").size(12).style(muted),
                button(text("Load your scores").size(13)).padding([6, 12]).style(style::quiet_button(false)).on_press(Msg::LoadMine),
            ]
            .spacing(8)
            .into(),
            Mine::Loading(page, pages) => {
                let note = if *pages > 0 { format!("Reading your scores… page {page} of {pages}") } else { "Reading your scores…".into() };
                text(note).size(12).style(muted).into()
            }
            Mine::Failed(e) => column![
                text(format!("Couldn't read your scores: {e}")).size(12).style(text::danger),
                button(text("Try again").size(13)).padding([6, 12]).style(style::quiet_button(false)).on_press(Msg::LoadMine),
            ]
            .spacing(8)
            .into(),
            Mine::Ready(mine) => {
                let searching = !self.query.trim().is_empty();
                let mut picks = column![].spacing(2);
                let mut shown = 0;
                for s in self.shown_picks() {
                    shown += 1;
                    let k = key(s);
                    let selected = self.selected.as_ref() == Some(&k);
                    let pick_key = k.clone();
                    // Your place, as last found: a watch's check, else First places.
                    let place = self.known_place(&k);
                    let place: Element<'_, Msg> = match place {
                        Some(p) => text(format!("#{p}")).size(13).font(crate::BOLD).into(),
                        None => space().width(0).into(),
                    };
                    let watching = self.watched.watches.iter().any(|w| key(&w.score) == k);
                    let action = if watching {
                        Element::from(text("Watching").size(12).style(muted))
                    } else {
                        button(text("Watch").size(12)).padding([3, 10]).style(style::quiet_button(false)).on_press_maybe((!full).then(|| Msg::Add(k))).into()
                    };
                    picks = picks.push(
                        button(row![
                            container(place).width(40),
                            column![
                                crate::rich::view(&s.name, 13, iced::Font::DEFAULT, None),
                                text(format!(
                                    "{} · {} {}{} · {}",
                                    super::ratings::strip_tags(&s.artist),
                                    crate::leaderboard::instrument_label(&s.instrument),
                                    crate::leaderboard::difficulty_label(&s.difficulty),
                                    speed_note(s),
                                    crate::leaderboard_ui::thousands(s.total_score)
                                ))
                                .size(11)
                                .style(muted),
                            ]
                            .spacing(1)
                            .width(Length::Fill),
                            action,
                        ]
                        .spacing(10)
                        .align_y(Alignment::Center))
                        // Clicking the run shows its details; Watch inside still only adds it.
                        .padding([5, 12])
                        .width(Length::Fill)
                        .style(move |t: &Theme, st| pick_style(t, st, selected, 6.0))
                        .on_press(Msg::Select(pick_key)),
                    );
                }
                let note = if full {
                    format!("Watching {MAX_WATCHES}, the most Truss checks. Remove one to add another.")
                } else if shown == 0 {
                    "None of your scores match.".into()
                } else if searching {
                    format!("{shown} matching, newest first.")
                } else {
                    format!("Your last {shown} runs. Search all {} to find others.", mine.len())
                };
                column![
                    style::clearable(
                        text_input("Search your scores by song or artist", &self.query)
                            .id("watch-search")
                            .on_input(Msg::Query)
                            .padding(iced::Padding { top: 7.0, bottom: 7.0, left: 12.0, right: style::SEARCH_X })
                            .size(13)
                            .style(style::search_input),
                        &self.query,
                        Msg::Query(String::new()),
                    ),
                    text(note).size(11).style(muted),
                    picks,
                ]
                .spacing(8)
                .into()
            }
        };
        column![heading, body].spacing(10).into()
    }
}

/// A run's row: plain, raised on hover, tinted while its details show. `radius`: 0 between
/// dividing lines, so it meets them.
fn pick_style(t: &Theme, st: button::Status, selected: bool, radius: f32) -> button::Style {
    let hover = matches!(st, button::Status::Hovered | button::Status::Pressed);
    let tint = if selected { Some(style::accent(t).scale_alpha(0.2)) } else { hover.then(|| style::raised(t)) };
    button::Style { background: tint.map(Into::into), text_color: style::fg(t), border: Border::default().rounded(radius), ..Default::default() }
}

fn rule<'a>() -> Element<'a, Msg> {
    iced::widget::rule::horizontal(1).style(style::rule).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn score(t: &str, speed: u32, total: i64, at: &str) -> Score {
        Score { track_hash: t.into(), instrument: "guitar".into(), difficulty: "expert".into(), speed, total_score: total, created_at: at.into(), ..Default::default() }
    }

    #[test]
    fn marks_the_moves_that_matter() {
        assert_eq!(change(None, Some(4)), Change::None);
        assert_eq!(change(Some(3), Some(3)), Change::None);
        assert_eq!(change(Some(1), Some(2)), Change::LostFirst);
        assert_eq!(change(Some(1), Some(14)), Change::LostFirst);
        assert_eq!(change(Some(9), Some(10)), Change::OutOfTop);
        assert_eq!(change(Some(4), Some(1)), Change::BackToFirst);
        assert_eq!(change(Some(12), Some(9)), Change::BackInTop);
        assert_eq!(change(Some(5), Some(6)), Change::Down(1));
        assert_eq!(change(Some(20), Some(15)), Change::Up(5));
        assert_eq!(change(Some(3), None), Change::Gone);
    }

    #[test]
    fn picks_the_best_run_of_each_board_and_speed() {
        let s = [
            score("a", 100, 10, "2026-12-01"),
            score("a", 100, 30, "2026-12-02"),
            score("a", 150, 99, "2026-12-03"),
            score("b", 100, 5, "2026-12-05"),
        ];
        let p = pickable(&s);
        // The 150% run is a board of its own.
        assert_eq!(p.iter().map(|s| (s.track_hash.as_str(), s.speed, s.total_score)).collect::<Vec<_>>(), [("b", 100, 5), ("a", 150, 99), ("a", 100, 30)]);
        assert_eq!(key(&p[2]), "a|guitar|expert");
        assert_eq!(key(&p[1]), "a|guitar|expert@150");
    }
}
