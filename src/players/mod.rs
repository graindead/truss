//! Tools > Player Stats: any Clone Hero player's card and stats (your own to start with), and two
//! players side by side. The fetching, ratings and maths are ported from Truss Stats.

mod card_layouts;
pub(crate) mod card_png;
pub(crate) mod fetch;
mod places;
mod plays;
mod ratings;
pub(crate) mod score_card;
mod skill;
pub mod stats;
mod versus;
mod view;
pub mod watch;

/// Where a run is among those with its speed and modifiers, if it's still its player's best
/// there. One request.
pub async fn place_of(s: open_chl_api::Score) -> Option<u32> {
    fetch::fetcher().ok()?.place_of(&s).await
}

#[cfg(test)]
pub(crate) use fetch::Player;
#[cfg(test)]
pub(crate) use ratings::Ratings;
#[cfg(test)]
pub(crate) fn build_stats(p: &Player, r: &Ratings) -> Value {
    stats::build(p, r)
}

use futures::SinkExt;
use futures::channel::mpsc::Sender;
use iced::Task;
use iced::widget::image;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// Asking the server for the same player again sooner than this gives the kept copy.
const REFRESH_AFTER_SECS: i64 = 120;

/// A player, ready to show.
#[derive(Debug)]
pub struct Loaded {
    name: String,
    stats: Value,
    picture: Option<image::Handle>,
    /// The same picture's pixels (width, height, RGBA), for the saved card.
    picture_rgba: Option<(u32, u32, Vec<u8>)>,
    /// The picture blurred, to go behind the page: all across it, and fading out towards the
    /// right and the left (for the two players of a comparison).
    backdrop: Option<[image::Handle; 3]>,
    /// Their best run of each chart, to compare with another player's.
    runs: versus::Runs,
}

#[derive(Debug, Clone)]
pub enum Event {
    /// Pages of scores read, and how many there are (0: not known yet).
    Progress(u32, u32),
    Done(Result<Arc<Loaded>, String>),
}

/// The player shown, or the one they're compared with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Main,
    Other,
}

#[derive(Debug, Clone)]
pub enum Msg {
    Query(Side, String),
    Find(Side),
    /// (search number, what was found)
    Found(Side, u64, Result<Vec<(u64, String)>, String>),
    Pick(Side, u64),
    Event(Side, u64, Event),
    Refresh(Side),
    RefreshBoth,
    /// Back to your own card.
    Me,
    /// Compare the player shown with you.
    WithMe,
    StopCompare,
    Open(String),
    /// A run of the player shown was clicked (its score's number): show its card.
    Card(u64),
    /// Its score, for the app to show.
    CardFound(Box<open_chl_api::Score>),
    /// Show the card of the player shown (or the two compared) as pictures to choose from.
    SaveCard,
    /// One of them was drawn, for the preview opened that many-th.
    CardDrawn(u32, card_layouts::Layout, Option<Drawn>),
    CardLayout(card_layouts::Layout),
    WriteCard,
    CopyCard,
    CardCopied(Result<(), String>),
    CloseCard,
    CardSaved(Option<Result<std::path::PathBuf, String>>),
    ShowSaved,
    /// A player's hardest FC box: switch between the hardest sped-up FC and the hardest at 100%.
    SwitchFc(Side),
    /// Your card's hours played box: switch to how long the game has been open, or back.
    SwitchHours,
    /// The list of runs the Top runs section shows.
    Runs(view::RunList),
    /// First places kept from last time for a player just loaded (none if never looked for).
    PlacesKept(u64, Option<places::Shown>),
    /// Look up the player shown's first places, chart by chart: what can have changed since the
    /// last look.
    FindPlaces,
    PlacesEvent(u64, places::Event),
    StopPlaces,
    /// The player shown's runs as added up last time (none if they never were).
    PlayedKept(u64, Option<plays::Shown>),
    /// Read the player shown's runs that aren't counted yet.
    FindPlayed,
    PlayedEvent(u64, plays::Event),
    StopPlayed,
    /// How long the game has been open on this computer (shown with your own card).
    OpenTime(Option<crate::game_time::OpenTime>),
}

/// A player's first places.
#[derive(Debug, Clone, Default)]
pub enum Places {
    /// Not looked for yet.
    #[default]
    None,
    /// (charts looked up, of how many, first places so far)
    Finding(u32, u32, u32),
    Found(Arc<places::Shown>),
    Failed(String),
}

/// How much a player has played each song.
#[derive(Debug, Clone, Default)]
pub struct MostPlayed {
    /// Every run added up, once that's been done.
    found: Option<Arc<plays::Shown>>,
    /// Pages read, of how many, while reading.
    reading: Option<(u32, u32)>,
    error: Option<String>,
}

enum State {
    Loading(u32, u32),
    Ready(Arc<Loaded>),
    Failed(String),
}

struct Slot {
    id: u64,
    state: State,
    /// Stops the loading when the slot goes.
    _load: Option<iced::task::Handle>,
    /// The hardest FC box shows the other speed's hardest FC (the saved card follows it).
    other_fc: bool,
}

impl Slot {
    fn ready(&self) -> Option<&Arc<Loaded>> {
        match &self.state {
            State::Ready(l) => Some(l),
            _ => None,
        }
    }
}

/// A search box and what it found.
#[derive(Default)]
struct Search {
    text: String,
    /// The newest search (older answers are dropped), and whether it's running.
    number: u64,
    running: bool,
    /// Players to choose from.
    picks: Vec<(u64, String)>,
    note: Option<String>,
}

/// A card drawn in one layout: the picture itself, and to show, big and small.
#[derive(Clone)]
pub struct Drawn {
    picture: Arc<score_card::Picture>,
    shown: image::Handle,
    small: image::Handle,
}

impl std::fmt::Debug for Drawn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Drawn({}x{})", self.picture.0, self.picture.1)
    }
}

impl Drawn {
    fn new(picture: score_card::Picture) -> Option<Drawn> {
        let (w, h, px) = &picture;
        let shown = image::Handle::from_rgba(*w, *h, px.clone());
        let small = ::image::RgbaImage::from_raw(*w, *h, px.clone())?;
        let small = ::image::imageops::thumbnail(&small, *w / 8, *h / 8);
        let small = image::Handle::from_rgba(small.width(), small.height(), small.into_raw());
        Some(Drawn { picture: Arc::new(picture), shown, small })
    }
}

/// A card about to be saved, in every layout.
struct Preview {
    number: u32,
    layout: card_layouts::Layout,
    /// The ones drawn so far (None in it: it couldn't be).
    drawn: HashMap<card_layouts::Layout, Option<Drawn>>,
    /// What to call the file.
    name: String,
    /// What the last copy or save did, and where the last save went.
    note: Option<Result<String, String>>,
    saved: Option<std::path::PathBuf>,
}

#[derive(Default)]
pub struct PlayersTool {
    main: Option<Slot>,
    other: Option<Slot>,
    find: Search,
    find_other: Search,
    /// The card about to be saved, over the page. How many have been, and the layout last picked.
    preview: Option<Preview>,
    previews: u32,
    layout: card_layouts::Layout,
    /// The list of runs shown under Top runs.
    runs: view::RunList,
    /// First places by player, and the look-up under way (stopped when dropped).
    places: HashMap<u64, Places>,
    places_job: Option<iced::task::Handle>,
    /// Songs played by player, and the reading under way (stopped when dropped).
    played: HashMap<u64, MostPlayed>,
    played_job: Option<iced::task::Handle>,
    /// How long the game has been open on this computer, and whose card it goes with (yours).
    open_time: Option<(u64, crate::game_time::OpenTime)>,
    /// Your card's hours played box shows that instead (a saved card has both).
    show_open: bool,
}

async fn search(name: String) -> Result<Vec<(u64, String)>, String> {
    let users = fetch::fetcher()?.search(&name).await?;
    Ok(users.into_iter().map(|u| (u.account_id, ratings::strip_tags(&u.username))).collect())
}

/// The numbers and picture of a fetched player.
async fn prepare(p: fetch::Player) -> Result<Arc<Loaded>, String> {
    let picture = match (&p.profile.profile_picture_url, fetch::fetcher()) {
        (Some(url), Ok(f)) => f.avatar(url).await,
        _ => None,
    };
    tokio::task::spawn_blocking(move || {
        let picture_rgba = picture.and_then(|b| ::image::load_from_memory(&b).ok()).map(|i| {
            let i = i.thumbnail(256, 256).to_rgba8();
            (i.width(), i.height(), i.into_raw())
        });
        let picture = picture_rgba.as_ref().map(|(w, h, px)| image::Handle::from_rgba(*w, *h, px.clone()));
        let backdrop = picture_rgba.as_ref().and_then(card_png::backdrop);
        let stats = stats::build(&p, &ratings::Ratings::bundled().with_local(crate::library_fretwork::local_ratings()));
        let runs = versus::runs(&p.scores);
        let name = ratings::strip_tags(&p.profile.username);
        Arc::new(Loaded { name, stats, picture, picture_rgba, backdrop, runs })
    })
    .await
    .map_err(|e| e.to_string())
}

/// Whether anyone has full-comboed any of these tracks (a drum chart has two boards), through
/// the same one-at-a-time fetcher as everything else.
pub async fn full_comboed(tracks: Vec<crate::leaderboard::Track>) -> Result<bool, String> {
    let f = fetch::fetcher()?;
    for t in &tracks {
        if f.has_full_combo(t).await? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether a kept player was read recently enough not to ask the server again.
fn fresh(p: &fetch::Player) -> bool {
    recent(&p.fetched_at)
}

fn recent(at: &str) -> bool {
    chrono::DateTime::parse_from_rfc3339(at).is_ok_and(|t| chrono::Utc::now().timestamp() - t.timestamp() < REFRESH_AFTER_SECS)
}

/// Loads a player: the kept copy, unless there's none or `refresh`.
fn load(id: u64, refresh: bool) -> impl futures::Stream<Item = Event> {
    iced::stream::channel(16, async move |mut tx: Sender<Event>| {
        let r = async {
            let f = fetch::fetcher()?;
            let player = match f.cached(id).await.filter(|p| !refresh || fresh(p)) {
                Some(p) => p,
                None => {
                    let progress = Mutex::new(tx.clone());
                    f.player(id, |page, pages| {
                        if let Ok(mut tx) = progress.lock() {
                            let _ = tx.try_send(Event::Progress(page, pages));
                        }
                    })
                    .await?
                }
            };
            prepare(player).await
        }
        .await;
        let _ = tx.send(Event::Done(r)).await;
    })
}

impl Preview {
    /// The picture showing, to save or copy, and what to call it.
    fn take(&mut self) -> Option<(Arc<score_card::Picture>, String)> {
        let picture = self.drawn.get(&self.layout)?.as_ref()?.picture.clone();
        self.note = None;
        self.saved = None;
        Some((picture, self.name.clone()))
    }
}

impl PlayersTool {
    /// The card about to be saved, over the page.
    pub fn preview(&self, window: iced::Size) -> Option<iced::Element<'_, Msg>> {
        self.preview.as_ref().map(|p| view::preview(p, window))
    }

    /// Closes it.
    pub fn close_preview(&mut self) {
        self.preview = None;
    }

    /// The tab was opened: your own card, unless a player is showing already.
    pub fn opened(&mut self, me: Option<u64>) -> Task<Msg> {
        match me {
            Some(id) if self.main.is_none() => self.start(Side::Main, id, false),
            // First places may have been found meanwhile (on the Watched tab): read them again.
            _ => match self.main.as_ref().filter(|m| m.ready().is_some()).map(|m| m.id) {
                Some(id) => Task::batch([Task::perform(places::kept(id), move |p| Msg::PlacesKept(id, p)), self.read_open_time(me)]),
                None => Task::none(),
            },
        }
    }

    /// The Most played tab is showing: what was added up before comes first (see `PlayedKept`).
    fn show_played(&self) -> Task<Msg> {
        match self.main.as_ref().filter(|m| m.ready().is_some() && self.runs == view::RunList::Played).map(|m| m.id) {
            Some(id) => Task::perform(plays::kept(id), move |p| Msg::PlayedKept(id, p)),
            None => Task::none(),
        }
    }

    /// Adds up how long the game has been open, if one of the cards showing is yours.
    fn read_open_time(&self, me: Option<u64>) -> Task<Msg> {
        let mine = [&self.main, &self.other].into_iter().flatten().any(|s| me == Some(s.id));
        if mine { Task::perform(crate::game_time::read(), Msg::OpenTime) } else { Task::none() }
    }

    /// How long the game has been open, if this is your card.
    fn open_time_of(&self, id: u64) -> Option<&crate::game_time::OpenTime> {
        self.open_time.as_ref().filter(|(me, _)| *me == id).map(|(_, t)| t)
    }

    fn slot(&mut self, side: Side) -> &mut Option<Slot> {
        match side {
            Side::Main => &mut self.main,
            Side::Other => &mut self.other,
        }
    }

    fn search(&mut self, side: Side) -> &mut Search {
        match side {
            Side::Main => &mut self.find,
            Side::Other => &mut self.find_other,
        }
    }

    /// Loads a player into a side.
    fn start(&mut self, side: Side, id: u64, refresh: bool) -> Task<Msg> {
        let s = self.search(side);
        s.picks.clear();
        s.note = None;
        s.running = false;
        s.number += 1;
        let (task, handle) = Task::run(load(id, refresh), move |e| Msg::Event(side, id, e)).abortable();
        *self.slot(side) = Some(Slot { id, state: State::Loading(0, 0), _load: Some(handle.abort_on_drop()), other_fc: false });
        task
    }

    /// A player picked for a side: nobody is compared with themselves.
    fn pick(&mut self, side: Side, id: u64) -> Task<Msg> {
        if side == Side::Other && self.main.as_ref().is_some_and(|m| m.id == id) {
            let s = self.search(side);
            s.picks.clear();
            s.note = Some("That's the player already shown.".into());
            return Task::none();
        }
        if side == Side::Main {
            self.other = None;
        }
        self.search(side).text.clear();
        self.start(side, id, false)
    }

    /// Returns a web page to open, if one was asked for.
    /// `theme` is the one in use: a card saved as a picture is drawn in its colours.
    pub fn update(&mut self, m: Msg, me: Option<u64>, theme: &iced::Theme) -> (Task<Msg>, Option<String>) {
        let task = match m {
            Msg::Query(side, t) => {
                let s = self.search(side);
                s.text = t.chars().take(64).collect();
                s.note = None;
                Task::none()
            }
            Msg::Find(side) => {
                let s = self.search(side);
                let name = s.text.trim().to_string();
                if name.is_empty() {
                    return (Task::none(), None);
                }
                s.number += 1;
                s.running = true;
                s.picks.clear();
                s.note = None;
                let n = s.number;
                Task::perform(search(name), move |r| Msg::Found(side, n, r))
            }
            Msg::Found(side, n, r) => {
                let s = self.search(side);
                if n != s.number {
                    return (Task::none(), None);
                }
                s.running = false;
                match r {
                    Ok(users) => {
                        let want = s.text.trim().to_lowercase();
                        let exact: Vec<u64> = users.iter().filter(|u| u.1.to_lowercase() == want).map(|u| u.0).collect();
                        if let [id] = exact[..] {
                            return (self.pick(side, id), None);
                        }
                        if users.is_empty() {
                            s.note = Some("No player with that name on Clone Hero's leaderboards.".into());
                        }
                        s.picks = users;
                    }
                    Err(e) => s.note = Some(e),
                }
                Task::none()
            }
            Msg::Pick(side, id) => self.pick(side, id),
            Msg::Event(side, id, e) => {
                let mut task = Task::none();
                let loaded = matches!(e, Event::Done(Ok(_)));
                if let Some(s) = self.slot(side).as_mut().filter(|s| s.id == id) {
                    s.state = match e {
                        Event::Progress(a, b) => State::Loading(a, b),
                        Event::Done(Ok(l)) => {
                            // First places found before, if they were looked for.
                            task = Task::perform(places::kept(id), move |p| Msg::PlacesKept(id, p));
                            State::Ready(l)
                        }
                        Event::Done(Err(e)) => State::Failed(e),
                    };
                }
                match (loaded, side) {
                    (true, Side::Main) => Task::batch([task, self.show_played(), self.read_open_time(me)]),
                    (true, Side::Other) => Task::batch([task, self.read_open_time(me)]),
                    _ => task,
                }
            }
            Msg::Refresh(side) => match self.slot(side).as_ref().map(|s| s.id) {
                Some(id) => self.start(side, id, true),
                None => Task::none(),
            },
            Msg::RefreshBoth => {
                let ids: Vec<_> = [Side::Main, Side::Other].into_iter().filter_map(|s| Some((s, self.slot(s).as_ref()?.id))).collect();
                Task::batch(ids.into_iter().map(|(s, id)| self.start(s, id, true)).collect::<Vec<_>>())
            }
            Msg::Me => match me {
                Some(id) => self.pick(Side::Main, id),
                None => Task::none(),
            },
            // You on the left, them on the right.
            Msg::WithMe => match me {
                Some(id) => {
                    self.other = self.main.take();
                    // Their loading (if it still is) reports to the old side: start it over.
                    let them = match &self.other {
                        Some(s) if s.ready().is_none() => Some(s.id),
                        _ => None,
                    };
                    let again = them.map_or(Task::none(), |id| self.start(Side::Other, id, false));
                    Task::batch([again, self.start(Side::Main, id, false)])
                }
                None => Task::none(),
            },
            Msg::StopCompare => {
                self.other = None;
                self.find_other = Search { number: self.find_other.number + 1, ..Default::default() };
                Task::none()
            }
            Msg::Open(url) => return (Task::none(), Some(url)),
            // (The scores are kept on disk, not here.)
            Msg::Card(id) => match self.main.as_ref().map(|s| s.id) {
                Some(player) => Task::perform(
                    async move { fetch::fetcher().ok()?.cached(player).await?.scores.into_iter().find(|s| s.score_id == id) },
                    |s| s.map(|s| Msg::CardFound(Box::new(s))),
                )
                .and_then(Task::done),
                None => Task::none(),
            },
            Msg::CardFound(_) => Task::none(),
            Msg::Runs(l) => {
                self.runs = l;
                self.show_played()
            }
            Msg::PlacesKept(id, kept) => {
                // A look-up under way wins over what was kept.
                if !matches!(self.places.get(&id), Some(Places::Finding(..))) {
                    self.places.insert(id, kept.map_or(Places::None, |k| Places::Found(Arc::new(k))));
                }
                Task::none()
            }
            Msg::FindPlaces => {
                let Some(id) = self.main.as_ref().filter(|m| m.ready().is_some()).map(|m| m.id) else { return (Task::none(), None) };
                // One look-up at a time: another player's stops.
                self.places.retain(|_, p| !matches!(p, Places::Finding(..)));
                self.places.insert(id, Places::Finding(0, 0, 0));
                let (task, handle) = Task::run(places::find(id), move |e| Msg::PlacesEvent(id, e)).abortable();
                self.places_job = Some(handle.abort_on_drop());
                task
            }
            Msg::PlacesEvent(id, e) => {
                let mut task = Task::none();
                if matches!(self.places.get(&id), Some(Places::Finding(..))) {
                    let p = match e {
                        places::Event::Progress(a, b, c) => Places::Finding(a, b, c),
                        places::Event::Done(Ok(shown)) => Places::Found(Arc::new(shown)),
                        places::Event::Done(Err(e)) => Places::Failed(e),
                    };
                    if !matches!(p, Places::Finding(..)) {
                        self.places_job = None;
                    }
                    // It read the player's newest scores: the rest of the page shows them too.
                    if matches!(p, Places::Found(_)) && self.main.as_ref().is_some_and(|m| m.id == id) {
                        task = Task::run(load(id, false), move |e| Msg::Event(Side::Main, id, e));
                    }
                    self.places.insert(id, p);
                }
                task
            }
            Msg::StopPlaces => {
                self.places_job = None;
                self.places.retain(|_, p| !matches!(p, Places::Finding(..)));
                // What was kept from before shows again.
                let ids: Vec<u64> = self.main.iter().map(|m| m.id).collect();
                Task::batch(ids.into_iter().map(|id| Task::perform(places::kept(id), move |p| Msg::PlacesKept(id, p))).collect::<Vec<_>>())
            }
            Msg::PlayedKept(id, kept) => {
                let p = self.played.entry(id).or_default();
                let up_to_date = kept.as_ref().is_some_and(|k| recent(&k.checked_at));
                if let Some(k) = kept {
                    p.found = Some(Arc::new(k));
                }
                // Your own are kept up to date by themselves; another player's when asked.
                if me == Some(id) && !up_to_date && p.reading.is_none() {
                    return self.update(Msg::FindPlayed, me, theme);
                }
                Task::none()
            }
            Msg::FindPlayed => {
                let Some(id) = self.main.as_ref().filter(|m| m.ready().is_some()).map(|m| m.id) else { return (Task::none(), None) };
                // One player's at a time: another's stops.
                self.played.values_mut().for_each(|p| p.reading = None);
                let p = self.played.entry(id).or_default();
                (p.reading, p.error) = (Some((0, 0)), None);
                let (task, handle) = Task::run(plays::find(id), move |e| Msg::PlayedEvent(id, e)).abortable();
                self.played_job = Some(handle.abort_on_drop());
                task
            }
            Msg::PlayedEvent(id, e) => {
                if let Some(p) = self.played.get_mut(&id).filter(|p| p.reading.is_some()) {
                    match e {
                        plays::Event::Progress(a, b) => p.reading = Some((a, b)),
                        plays::Event::Done(r) => {
                            p.reading = None;
                            match r {
                                Ok(s) => p.found = Some(Arc::new(s)),
                                Err(e) => p.error = Some(e),
                            }
                        }
                    }
                }
                Task::none()
            }
            Msg::OpenTime(t) => {
                self.open_time = me.zip(t);
                Task::none()
            }
            Msg::StopPlayed => {
                self.played_job = None;
                self.played.values_mut().for_each(|p| p.reading = None);
                Task::none()
            }
            Msg::SwitchHours => {
                self.show_open = !self.show_open;
                Task::none()
            }
            Msg::SwitchFc(side) => {
                if let Some(slot) = self.slot(side) {
                    slot.other_fc = !slot.other_fc;
                }
                Task::none()
            }
            Msg::SaveCard => {
                // Each card as it shows: loaded, and which hardest FC its box is on.
                let shown = |s: &Option<Slot>| s.as_ref().and_then(|s| s.ready().cloned().map(|l| (l, s.other_fc)));
                let Some((l, fc)) = shown(&self.main) else { return (Task::none(), None) };
                let open = self.main.as_ref().and_then(|m| self.open_time_of(m.id)).cloned();
                // With another player loaded, the comparison; else this player's own card.
                let versus = shown(&self.other);
                let safe = |n: &str| {
                    let n: String = n.chars().map(|c| if c.is_alphanumeric() || " ._-".contains(c) { c } else { '_' }).collect();
                    if n.trim().is_empty() { "player".to_string() } else { n.trim().to_string() }
                };
                let name = match &versus {
                    Some((o, _)) => format!("{} vs {}.png", safe(&l.name), safe(&o.name)),
                    None => format!("{} - player card.png", safe(&l.name)),
                };
                self.previews += 1;
                let number = self.previews;
                self.preview = Some(Preview { number, layout: self.layout, drawn: HashMap::new(), name, note: None, saved: None });
                let colors = card_png::Colors::from_theme(theme);
                Task::batch(card_layouts::Layout::ALL.map(|layout| {
                    let (l, versus, open) = (l.clone(), versus.clone(), open.clone());
                    let draw = move || {
                        let picture = match versus {
                            Some((o, ofc)) => card_layouts::draw_versus(layout, &l, &o, [fc, ofc], colors),
                            None => card_layouts::draw(layout, &l, open.as_ref(), colors),
                        };
                        picture.and_then(Drawn::new)
                    };
                    Task::perform(async move { tokio::task::spawn_blocking(draw).await.ok().flatten() }, move |d| Msg::CardDrawn(number, layout, d))
                }))
            }
            Msg::CardDrawn(number, layout, d) => {
                if let Some(p) = self.preview.as_mut().filter(|p| p.number == number) {
                    p.drawn.insert(layout, d);
                }
                Task::none()
            }
            Msg::CardLayout(layout) => {
                self.layout = layout;
                if let Some(p) = &mut self.preview {
                    p.layout = layout;
                    p.note = None;
                    p.saved = None;
                }
                Task::none()
            }
            Msg::WriteCard => {
                let Some((picture, name)) = self.preview.as_mut().and_then(Preview::take) else { return (Task::none(), None) };
                Task::perform(
                    async move {
                        let file = rfd::AsyncFileDialog::new().set_title("Save card").set_file_name(name).add_filter("PNG image", &["png"]).save_file().await?;
                        let path = file.path().to_path_buf();
                        let p = path.clone();
                        let saved = tokio::task::spawn_blocking(move || score_card::save(Arc::unwrap_or_clone(picture), &p)).await;
                        Some(saved.map_err(|e| e.to_string()).and_then(|r| r).map(|()| path))
                    },
                    Msg::CardSaved,
                )
            }
            Msg::CardSaved(r) => {
                if let Some((p, r)) = self.preview.as_mut().zip(r) {
                    p.saved = r.as_ref().ok().cloned();
                    p.note = Some(r.map(|path| format!("Saved to {}", path.display())).map_err(|e| format!("Couldn't save it: {e}")));
                }
                Task::none()
            }
            Msg::CopyCard => {
                let Some((picture, _)) = self.preview.as_mut().and_then(Preview::take) else { return (Task::none(), None) };
                let copy = move || score_card::copy(&picture);
                Task::perform(async move { tokio::task::spawn_blocking(copy).await.map_err(|e| e.to_string()).and_then(|r| r) }, Msg::CardCopied)
            }
            Msg::CardCopied(r) => {
                if let Some(p) = &mut self.preview {
                    p.note = Some(r.map(|()| "Copied".to_string()).map_err(|e| format!("Couldn't copy it: {e}")));
                }
                Task::none()
            }
            Msg::CloseCard => {
                self.preview = None;
                Task::none()
            }
            Msg::ShowSaved => match self.preview.as_ref().and_then(|p| p.saved.as_ref()) {
                Some(p) => return (Task::none(), p.parent().map(|d| d.display().to_string())),
                None => Task::none(),
            },
        };
        (task, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(t: &mut PlayersTool, side: Side, name: &str, users: &[(u64, &str)]) {
        let _ = t.update(Msg::Query(side, name.into()), None, &crate::themes::kusha_theme());
        let _ = t.update(Msg::Find(side), None, &crate::themes::kusha_theme());
        let n = t.search(side).number;
        let users = users.iter().map(|(i, u)| (*i, u.to_string())).collect();
        let _ = t.update(Msg::Found(side, n, Ok(users)), None, &crate::themes::kusha_theme());
    }

    #[test]
    fn finding_players() {
        let mut t = PlayersTool::default();
        // One exact name goes straight to it, whatever its capitals.
        found(&mut t, Side::Main, "someone", &[(1, "SomeOne"), (2, "Someone Else")]);
        assert_eq!(t.main.as_ref().map(|s| s.id), Some(1));
        // Otherwise there's a choice.
        found(&mut t, Side::Other, "some", &[(1, "SomeOne"), (2, "Someone Else")]);
        assert!(t.other.is_none() && t.find_other.picks.len() == 2);
        // Never compared with themselves.
        let _ = t.update(Msg::Pick(Side::Other, 1), None, &crate::themes::kusha_theme());
        assert!(t.other.is_none() && t.find_other.note.is_some());
        let _ = t.update(Msg::Pick(Side::Other, 2), None, &crate::themes::kusha_theme());
        assert_eq!(t.other.as_ref().map(|s| s.id), Some(2));
        // An older search's answer is dropped.
        let _ = t.update(Msg::Found(Side::Main, 0, Ok(vec![(9, "x".into())])), None, &crate::themes::kusha_theme());
        assert!(t.find.picks.is_empty());
    }

    #[test]
    fn comparing_with_me() {
        let mut t = PlayersTool::default();
        let _ = t.update(Msg::Pick(Side::Main, 5), Some(1), &crate::themes::kusha_theme());
        let _ = t.update(Msg::WithMe, Some(1), &crate::themes::kusha_theme());
        assert_eq!((t.main.as_ref().map(|s| s.id), t.other.as_ref().map(|s| s.id)), (Some(1), Some(5)));
        let _ = t.update(Msg::StopCompare, Some(1), &crate::themes::kusha_theme());
        assert!(t.other.is_none());
    }

    #[test]
    fn a_card_to_save() {
        use card_layouts::Layout;
        let theme = crate::themes::kusha_theme();
        let l = Arc::new(Loaded { name: "A/B".into(), stats: serde_json::json!({}), picture: None, picture_rgba: None, backdrop: None, runs: Default::default() });
        let slot = Slot { id: 1, state: State::Ready(l), _load: None, other_fc: false };
        let mut t = PlayersTool { main: Some(slot), ..Default::default() };
        let small = || Drawn::new((8, 8, vec![0; 256]));
        let _ = t.update(Msg::SaveCard, None, &theme);
        // Nothing to save until it's drawn; an earlier preview's picture isn't this one's.
        let _ = t.update(Msg::CardDrawn(0, Layout::Wide, small()), None, &theme);
        assert!(t.preview.as_mut().unwrap().take().is_none());
        let _ = t.update(Msg::CardDrawn(1, Layout::Tall, small()), None, &theme);
        let _ = t.update(Msg::CardLayout(Layout::Tall), None, &theme);
        assert_eq!(t.preview.as_mut().unwrap().take().unwrap().1, "A_B - player card.png");
        // The layout picked is remembered.
        let _ = t.update(Msg::CloseCard, None, &theme);
        assert!(t.preview.is_none());
        let _ = t.update(Msg::SaveCard, None, &theme);
        assert_eq!(t.preview.as_ref().unwrap().layout, Layout::Tall);
    }

    #[test]
    fn each_card_switches_its_own_hardest_fc() {
        let slot = |id| Some(Slot { id, state: State::Loading(0, 0), _load: None, other_fc: false });
        let mut t = PlayersTool { main: slot(1), other: slot(5), ..Default::default() };
        let flags = |t: &PlayersTool| [&t.main, &t.other].map(|s| s.as_ref().is_some_and(|s| s.other_fc));
        let _ = t.update(Msg::SwitchFc(Side::Other), Some(1), &crate::themes::kusha_theme());
        assert_eq!(flags(&t), [false, true]);
        let _ = t.update(Msg::SwitchFc(Side::Main), Some(1), &crate::themes::kusha_theme());
        let _ = t.update(Msg::SwitchFc(Side::Other), Some(1), &crate::themes::kusha_theme());
        assert_eq!(flags(&t), [true, false]);
    }
}
