//! The Library page: every chart in your library folders, with filters for missing assets and
//! duplicates, search, multi-select and delete (to the Recycle Bin).

use crate::library::{ChartType, LocalChart};
use crate::vlist::VList;
use iced::widget::{button, column, container, pick_list, progress_bar, row, rule, scrollable, space, text, text_input};
use iced::{Alignment, Background, Element, Length, Theme};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    All,
    NoVideo,
    NoBackground,
    NoArt,
    NoLyrics,
    Duplicates,
    /// Charts you have a score on, and ones you've full-combo'd.
    Played,
    FullCombo,
    /// Played, not full-combo'd, but with few misses (fewest first).
    AlmostFc,
    /// Not played, at your level (from your Expert guitar runs) or a step up.
    YourLevel,
    /// The same chart file more than once.
    ExactCopies,
}

/// The tier a run shows you can play: a full combo or 95% counts as the chart's tier, 85% as a
/// tier below, anything less as two below.
fn run_level(tier: u32, fc: bool, accuracy: f32) -> u32 {
    if fc || accuracy >= 95.0 {
        tier
    } else if accuracy >= 85.0 {
        tier.saturating_sub(1)
    } else {
        tier.saturating_sub(2)
    }
}

/// Your level from what your Expert guitar runs show (see `run_level`): the tier three quarters
/// of them are at or below, so a handful of easy ones don't pull it down. Any one run is enough.
fn your_level(shown: &mut [u32]) -> Option<u32> {
    if shown.is_empty() {
        return None;
    }
    shown.sort_unstable();
    Some(shown[(shown.len() * 3) / 4])
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KindOpt(pub Option<ChartType>);
impl KindOpt {
    const ALL: [KindOpt; 4] =
        [KindOpt(None), KindOpt(Some(ChartType::Chart)), KindOpt(Some(ChartType::Mid)), KindOpt(Some(ChartType::Sng))];
}
impl std::fmt::Display for KindOpt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self.0 {
            None => "All types",
            Some(ChartType::Chart) => ".chart",
            Some(ChartType::Mid) => ".mid",
            Some(ChartType::Sng) => ".sng",
            Some(ChartType::None) => "No chart file",
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortBy {
    Artist,
    Song,
    Charter,
    Newest,
    Oldest,
    /// By Fretwork tier (guitar, Expert), hardest first; unrated charts last.
    Hardest,
    Easiest,
    /// By the guitar difficulty the charter gave it (song.ini), hardest first; none given last.
    ListedHardest,
    ListedEasiest,
    /// By times played on this computer, and by how long that comes to.
    MostPlayed,
    MostTime,
}

impl SortBy {
    const ALL: [SortBy; 11] = [
        SortBy::Artist,
        SortBy::Song,
        SortBy::Charter,
        SortBy::Newest,
        SortBy::Oldest,
        SortBy::Hardest,
        SortBy::Easiest,
        SortBy::ListedHardest,
        SortBy::ListedEasiest,
        SortBy::MostPlayed,
        SortBy::MostTime,
    ];

    /// How it's saved in the settings.
    fn key(self) -> &'static str {
        match self {
            SortBy::Artist => "artist",
            SortBy::Song => "song",
            SortBy::Charter => "charter",
            SortBy::Newest => "newest",
            SortBy::Oldest => "oldest",
            SortBy::Hardest => "hardest",
            SortBy::Easiest => "easiest",
            SortBy::ListedHardest => "listed-hardest",
            SortBy::ListedEasiest => "listed-easiest",
            SortBy::MostPlayed => "most-played",
            SortBy::MostTime => "most-time",
        }
    }
}

impl std::fmt::Display for SortBy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            SortBy::Artist => "Artist A–Z",
            SortBy::Song => "Song A–Z",
            SortBy::Charter => "Charter A–Z",
            SortBy::Newest => "Recently added",
            SortBy::Oldest => "Oldest added",
            SortBy::Hardest => "Hardest first (Fretwork)",
            SortBy::Easiest => "Easiest first (Fretwork)",
            SortBy::ListedHardest => "Hardest first (charter's difficulty)",
            SortBy::ListedEasiest => "Easiest first (charter's difficulty)",
            SortBy::MostPlayed => "Most played",
            SortBy::MostTime => "Most time played",
        })
    }
}

/// How long after Delete the warning's own button starts working, and how long it stays.
const CONFIRM_AFTER: std::time::Duration = std::time::Duration::from_secs(2);
const CONFIRM_FOR: std::time::Duration = std::time::Duration::from_secs(10);

/// A chart's date added, as shown in the list.
pub(crate) fn added_date(secs: u64) -> String {
    chrono::DateTime::from_timestamp(secs as i64, 0)
        .map(|d| d.with_timezone(&chrono::Local).format("%Y-%m-%d").to_string())
        .unwrap_or_default()
}

#[derive(Debug, Clone)]
pub enum Msg {
    Query(String),
    Filter(Filter),
    /// A pattern pill: any → must have → must not have.
    CyclePattern(usize),
    Kind(KindOpt),
    Sort(SortBy),
    /// Picked from the Sort menu (a header click toggles instead).
    SortPicked(SortBy),
    Toggle(usize),
    /// Opens (or closes) the details below a chart's row.
    Expand(usize),
    SelectAllShown,
    ClearSelection,
    /// Asks to delete the selected charts (shows the warning; deletes nothing).
    Delete,
    /// The warning's own button: the selected charts go to the Recycle Bin.
    ConfirmDelete,
    CancelDelete,
    /// Four times a second while the warning shows (enables its button, and times it out).
    Tick,
    Rescan,
    Open(PathBuf),
    Scrolled(scrollable::Viewport),
    /// Look for loose charts that are also in a pack.
    FindPackDuplicates,
    /// Remove every video background (asks again first).
    RemoveVideos,
    /// Remove the spare exact copies (asks again first).
    RemoveCopies,
    /// The Near FC limit was typed.
    NearFc(String),
    /// Ask Clone Hero (through FST) to rescan its songs.
    RescanCloneHero,
}

/// Requests for the app.
pub enum Out {
    None,
    /// The sort order changed (its settings key), to remember it.
    Sorted(String),
    /// The Near FC limit changed, to remember it.
    NearFc(u32),
    Rescan,
    Delete(Vec<PathBuf>),
    Open(PathBuf),
    /// The chart whose details are open below its row changed (`None`: closed).
    Expanded(Option<Arc<LocalChart>>),
    FindPackDuplicates,
    RemoveVideos,
    RescanCloneHero,
}

/// What the page reads from the app.
pub struct Ctx<'a> {
    pub catalog: &'a [Arc<LocalChart>],
    /// Goes up each time the catalog is replaced.
    pub catalog_rev: u64,
    /// Which charts have lyrics (filled in by a background check).
    pub lyrics: &'a HashMap<PathBuf, bool>,
    pub scanning: bool,
    pub lyrics_scanning: bool,
    pub has_folders: bool,
    pub error: Option<&'a str>,
    /// What the last clean-up did, or that one is running.
    pub notice: Option<&'a str>,
    /// A clean-up is running.
    pub busy: bool,
    /// Your Clone Hero scores, once known, and why they couldn't be fetched.
    pub scores: Option<&'a crate::scores::Scores>,
    /// The scores Clone Hero keeps on this computer, once read.
    pub local_scores: Option<&'a crate::local_scores::LocalScores>,
    pub scores_error: Option<&'a str>,
    /// Missed notes a play can have and still be a Near FC.
    pub near_fc_misses: u32,
    /// Fretwork tiers by chart file, and how far working them out is.
    pub tiers: Option<&'a crate::library_fretwork::Tiers>,
    /// Lead guitar's note patterns by chart file (worked out alongside the tiers).
    pub patterns: Option<&'a crate::library_fretwork::Patterns>,
    pub rating: Option<(usize, usize)>,
    /// The library folders (charts directly in one are loose; deeper ones are in packs).
    pub roots: Vec<PathBuf>,
    /// Clone Hero is running with FST (so "Rescan in Clone Hero" can be offered).
    pub fst: bool,
    /// The last rescan asked of Clone Hero: what to show, and whether it's still under way.
    pub fst_rescan: Option<(String, bool)>,
}



/// A search that's a hash (one word of 40 to 46 URL-safe base64 characters, as leaderboard
/// track hashes and chart hashes are), unpadded; None for anything else.
fn hash_query(q: &str) -> Option<String> {
    let h = q.trim_end_matches('=');
    ((40..=46).contains(&h.len()) && h.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')).then(|| h.to_string())
}

#[derive(Default)]
pub struct Page {
    query: String,
    /// A hash searched for, and the charts (by chart file hash) it matches: kept, so the rated
    /// tracks are only read again when the search changes.
    hash_hits: Option<(String, std::collections::HashSet<String>)>,
    filter: Option<Filter>,
    /// Note patterns a chart's lead guitar must (or mustn't) get the tag of, in `Pattern::ALL`
    /// order; on top of `filter`.
    patterns: [Option<bool>; crate::patterns::COUNT],
    kind: Option<ChartType>,
    sort: Option<SortBy>,
    selected: BTreeSet<PathBuf>,
    /// The chart whose details are open below its row.
    open: Option<PathBuf>,
    /// When Delete was pressed for the selected charts: the warning below the bar is showing,
    /// and its own button deletes them (not before `CONFIRM_AFTER`; it goes away after
    /// `CONFIRM_FOR`).
    confirm_delete: Option<std::time::Instant>,
    confirm_videos: bool,
    list: VList,
    /// Indices into the catalog that pass the filters, in display order.
    shown: Vec<usize>,
    dup_keys: HashSet<String>,
    /// Lowercased "artist name charter album" per catalog entry, for searching.
    hay: Vec<String>,
    /// Each catalog entry's key for matching scores (see `scores::key`).
    score_keys: Vec<String>,
    /// The catalog the above (and `dup_keys`) were worked out for (its `catalog_rev`, plus one:
    /// 0 is nothing yet).
    built_for: u64,
    /// Your best play of each catalog entry (worked out when the catalog or scores change),
    /// and how many you've played and full-combo'd.
    best: Vec<Option<crate::scores::Best>>,
    /// Times each catalog entry has been played on this computer.
    plays: Vec<u32>,
    played: usize,
    full_combos: usize,
    almost_fc: usize,
    /// Your level (see `your_level`), and how many unplayed charts are at it.
    level: Option<u32>,
    /// Each catalog entry's Fretwork tier (Expert guitar), if it has one.
    tiers: Vec<Option<u32>>,
    /// The Near FC box once it's been typed in (None: shows the setting).
    near_text: Option<String>,
    at_level: usize,
    /// Which catalog entries are exact copies of another, and the spare ones to remove.
    copies: Vec<bool>,
    spares: Vec<usize>,
    confirm_copies: bool,
}

impl Page {
    /// A page that starts in the sort order saved in the settings.
    pub fn with_sort(key: &str) -> Self {
        let sort = SortBy::ALL.into_iter().find(|s| s.key() == key).filter(|s| *s != SortBy::Artist);
        Page { sort, ..Default::default() }
    }

    fn sorted(&self) -> Out {
        Out::Sorted(self.sort.map(|s| s.key()).unwrap_or("").to_string())
    }

    /// Call when the catalog or lyrics data changed.
    pub fn refresh(&mut self, cx: &Ctx) {
        // What depends only on the charts is worked out once for each catalog (a refresh for new
        // scores or lyrics reuses it).
        let catalog_id = cx.catalog_rev + 1;
        if self.built_for != catalog_id || self.hay.len() != cx.catalog.len() {
            self.built_for = catalog_id;
            self.hay = cx
                .catalog
                .iter()
                .map(|c| format!("{} {} {} {}", c.artist, c.name, c.charter, c.album).to_lowercase())
                .collect();
            self.score_keys = cx.catalog.iter().map(|c| crate::scores::key(&c.artist, &c.name, &c.charter)).collect();
            let mut count: HashMap<&str, usize> = HashMap::new();
            for c in cx.catalog {
                if c.key != "||" {
                    *count.entry(c.key.as_str()).or_default() += 1;
                }
            }
            self.dup_keys = count.into_iter().filter(|(_, n)| *n > 1).map(|(k, _)| k.to_string()).collect();
        }
        let local = |c: &LocalChart| cx.local_scores.and_then(|l| l.get(c.chart_hash.as_ref()?));
        self.plays = cx.catalog.iter().map(|c| local(c).map_or(0, |l| l.plays)).collect();
        self.best = self
            .score_keys
            .iter()
            .zip(cx.catalog)
            .map(|(k, c)| {
                crate::scores::with_local(cx.scores.and_then(|s| s.best_for_key(k)), local(c).map_or(&[], |l| l.best.as_slice()))
            })
            .collect();
        self.played = self.best.iter().flatten().count();
        self.full_combos = self.best.iter().flatten().filter(|b| b.is_fc).count();
        self.almost_fc = self.best.iter().flatten().filter(|b| b.near_fc(cx.near_fc_misses)).count();
        self.tiers = cx.catalog.iter().map(|c| cx.tiers?.get(c.chart_hash.as_deref()?).copied().flatten()).collect();
        let mut shown: Vec<u32> = self
            .tiers
            .iter()
            .zip(&self.best)
            .filter_map(|(t, b)| {
                let b = b.as_ref().filter(|b| b.instrument == "guitar" && b.difficulty == "expert")?;
                Some(run_level((*t)?, b.is_fc, b.accuracy()))
            })
            .collect();
        self.level = your_level(&mut shown);
        (self.copies, self.spares) = crate::library_tools::exact_copies(cx.catalog, &cx.roots, cx.lyrics);
        self.at_level = (0..cx.catalog.len()).filter(|&i| self.at_your_level(i)).count();
        let existing: HashSet<&PathBuf> = cx.catalog.iter().map(|c| &c.path).collect();
        self.selected.retain(|p| existing.contains(p));
        if self.open.as_ref().is_some_and(|p| !existing.contains(p)) {
            self.open = None;
        }
        self.apply(cx);
    }

    fn plays_of(&self, i: usize) -> u32 {
        self.plays.get(i).copied().unwrap_or(0)
    }

    /// About how long a catalog entry's plays come to (ms): the song's length each time.
    fn time_played(&self, i: usize, cx: &Ctx) -> u64 {
        u64::from(self.plays_of(i)) * cx.catalog[i].song_length_ms
    }

    /// The chart whose details are open, if any.
    pub fn open_chart(&self) -> Option<&PathBuf> {
        self.open.as_ref()
    }

    /// Your level, once your scores and the library's tiers are known.
    pub fn level(&self) -> Option<u32> {
        self.level
    }

    /// An unplayed guitar chart at your level or a step up.
    fn at_your_level(&self, i: usize) -> bool {
        let Some(level) = self.level else { return false };
        self.best.get(i).is_some_and(Option::is_none) && self.tiers.get(i).copied().flatten().is_some_and(|t| t == level || t == level + 1)
    }

    fn passes(&self, i: usize, cx: &Ctx) -> bool {
        let c = &cx.catalog[i];
        if self.patterns.iter().any(Option::is_some) {
            let s = cx.patterns.zip(c.chart_hash.as_deref()).and_then(|(p, h)| p.get(h));
            let Some(s) = s else { return false };
            if !self.patterns.iter().enumerate().all(|(k, want)| want.is_none_or(|w| crate::patterns::tagged(s, k) == w)) {
                return false;
            }
        }
        let best = self.best.get(i).and_then(Option::as_ref);
        match self.filter.unwrap_or(Filter::All) {
            Filter::All => true,
            Filter::NoVideo => !c.has_video,
            Filter::NoBackground => !c.has_background,
            Filter::NoArt => !c.has_album_art,
            Filter::NoLyrics => cx.lyrics.get(&c.path) == Some(&false),
            Filter::Duplicates => self.dup_keys.contains(&c.key),
            Filter::Played => best.is_some(),
            Filter::FullCombo => best.is_some_and(|b| b.is_fc),
            Filter::AlmostFc => best.is_some_and(|b| b.near_fc(cx.near_fc_misses)),
            Filter::YourLevel => self.at_your_level(i),
            Filter::ExactCopies => self.copies.get(i).copied().unwrap_or(false),
        }
    }

    pub fn scroll_task<T: Send + 'static>(&mut self) -> iced::Task<T> {
        self.list.take_scroll_task()
    }

    fn apply(&mut self, cx: &Ctx) {
        self.list.set_id("library-list");
        let q = self.query.trim().to_lowercase();
        let words: Vec<&str> = q.split_whitespace().collect();
        // A pasted hash: a leaderboard track hash (Expert tracks Fretwork rates) or the chart's
        // own (Encore's chartHash). Not offered anywhere; it just works.
        let hash = hash_query(self.query.trim());
        if let Some(h) = &hash
            && self.hash_hits.as_ref().is_none_or(|(had, _)| had != h)
        {
            self.hash_hits = Some((h.clone(), crate::library_fretwork::charts_with_track(h)));
        }
        let hits = hash.as_ref().and_then(|_| self.hash_hits.as_ref()).map(|(h, set)| (h, set));
        let mut shown: Vec<usize> = (0..cx.catalog.len())
            .filter(|&i| {
                let c = &cx.catalog[i];
                let found = match hits {
                    Some((h, set)) => c.chart_hash.as_deref().map(|ch| ch.trim_end_matches('=')).is_some_and(|ch| ch == h || set.contains(ch)),
                    None => words.iter().all(|w| self.hay.get(i).is_some_and(|h| h.contains(w))),
                };
                self.kind.is_none_or(|k| c.chart_type == k) && self.passes(i, cx) && found
            })
            .collect();
        // Nothing has that hash: maybe it was just a long word after all.
        if hits.is_some() && shown.is_empty() {
            shown = (0..cx.catalog.len())
                .filter(|&i| {
                    let c = &cx.catalog[i];
                    self.kind.is_none_or(|k| c.chart_type == k) && self.passes(i, cx) && words.iter().all(|w| self.hay.get(i).is_some_and(|h| h.contains(w)))
                })
                .collect();
        }
        let cat = cx.catalog;
        match self.sort {
            // Newest first; the catalog is already artist-sorted, so ties stay in that order.
            Some(SortBy::Newest) => shown.sort_by_key(|&i| std::cmp::Reverse(cat[i].added)),
            Some(SortBy::Oldest) => shown.sort_by_key(|&i| cat[i].added),
            Some(SortBy::Song) => shown.sort_by_cached_key(|&i| (cat[i].name.to_lowercase(), cat[i].artist.to_lowercase())),
            Some(SortBy::Charter) => {
                shown.sort_by_cached_key(|&i| (cat[i].charter.to_lowercase(), cat[i].artist.to_lowercase()))
            }
            // By difficulty: Fretwork's tier, or the one the charter gave. Charts without one
            // (not rated yet, none given, no guitar part) last. The catalog is artist-sorted and
            // the sort is stable, so each level stays A–Z.
            Some(s @ (SortBy::Hardest | SortBy::Easiest | SortBy::ListedHardest | SortBy::ListedEasiest)) => {
                let level = |i: usize| match s {
                    SortBy::Hardest | SortBy::Easiest => self.tiers.get(i).copied().flatten(),
                    _ => cat[i].diff_guitar.map(u32::from),
                };
                let hardest = matches!(s, SortBy::Hardest | SortBy::ListedHardest);
                shown.sort_by_key(|&i| match level(i) {
                    Some(t) if hardest => (0, std::cmp::Reverse(t)),
                    Some(t) => (0, std::cmp::Reverse(u32::MAX - t)),
                    None => (1, std::cmp::Reverse(0)),
                });
            }
            Some(SortBy::MostPlayed) => shown.sort_by_key(|&i| std::cmp::Reverse(self.plays_of(i))),
            Some(SortBy::MostTime) => shown.sort_by_key(|&i| std::cmp::Reverse((self.time_played(i, cx), self.plays_of(i)))),
            // Duplicates sit next to each other.
            _ if self.filter == Some(Filter::Duplicates) => shown.sort_by_cached_key(|&i| cat[i].key.clone()),
            // Copies of a chart sit together.
            _ if self.filter == Some(Filter::ExactCopies) => shown.sort_by_cached_key(|&i| (cat[i].key.clone(), cat[i].chart_hash.clone())),
            // Fewest misses first.
            _ if self.filter == Some(Filter::AlmostFc) => shown.sort_by_key(|&i| {
                self.best.get(i).and_then(Option::as_ref).map_or(u32::MAX, |b| b.misses())
            }),
            _ => {}
        }
        self.shown = shown;
        self.list.reset();
    }

    /// Delete's warning is showing (the app ticks it four times a second).
    pub fn confirming(&self) -> bool {
        self.confirm_delete.is_some()
    }

    pub fn update(&mut self, msg: Msg, cx: &Ctx) -> Out {
        if !matches!(msg, Msg::Delete | Msg::ConfirmDelete | Msg::Tick | Msg::Scrolled(_)) {
            self.confirm_delete = None;
        }
        if !matches!(msg, Msg::RemoveVideos | Msg::Scrolled(_)) {
            self.confirm_videos = false;
        }
        if !matches!(msg, Msg::RemoveCopies | Msg::Scrolled(_)) {
            self.confirm_copies = false;
        }
        match msg {
            Msg::Query(q) => {
                self.query = q;
                self.apply(cx);
            }
            Msg::Filter(f) => {
                self.filter = if self.filter == Some(f) || f == Filter::All { None } else { Some(f) };
                self.apply(cx);
            }
            Msg::CyclePattern(k) => {
                self.patterns[k] = crate::advanced::cycle(self.patterns[k]);
                self.apply(cx);
            }
            Msg::Kind(k) => {
                self.kind = k.0;
                self.apply(cx);
            }
            Msg::Sort(s) => {
                self.sort = match (self.sort, s) {
                    // The Added heading flips between newest and oldest first.
                    (Some(SortBy::Newest), SortBy::Newest) => Some(SortBy::Oldest),
                    (Some(SortBy::Oldest), SortBy::Newest) => Some(SortBy::Newest),
                    (cur, s) if cur == Some(s) => None,
                    _ => Some(s),
                };
                self.apply(cx);
                return self.sorted();
            }
            Msg::SortPicked(s) => {
                self.sort = (s != SortBy::Artist).then_some(s);
                self.apply(cx);
                return self.sorted();
            }
            Msg::Toggle(i) => {
                if let Some(c) = cx.catalog.get(i)
                    && !self.selected.remove(&c.path)
                {
                    self.selected.insert(c.path.clone());
                }
            }
            Msg::SelectAllShown => {
                for &i in &self.shown {
                    self.selected.insert(cx.catalog[i].path.clone());
                }
            }
            Msg::Expand(i) => {
                let Some(c) = cx.catalog.get(i) else { return Out::None };
                if self.open.as_ref() == Some(&c.path) {
                    self.open = None;
                    return Out::Expanded(None);
                }
                self.open = Some(c.path.clone());
                return Out::Expanded(Some(c.clone()));
            }
            Msg::ClearSelection => self.selected.clear(),
            // Deleting what's selected takes two different buttons in two places, the second
            // only after a moment, so no run of quick clicks (after Select all, say) can do it.
            Msg::Delete => {
                if !self.selected.is_empty() {
                    self.confirm_delete = Some(std::time::Instant::now());
                }
            }
            Msg::ConfirmDelete => {
                if self.confirm_delete.is_some_and(|t| t.elapsed() >= CONFIRM_AFTER) && !self.selected.is_empty() {
                    self.confirm_delete = None;
                    let paths: Vec<PathBuf> = std::mem::take(&mut self.selected).into_iter().collect();
                    return Out::Delete(paths);
                }
            }
            Msg::CancelDelete => self.confirm_delete = None,
            Msg::Tick => {
                if self.confirm_delete.is_some_and(|t| t.elapsed() >= CONFIRM_FOR) {
                    self.confirm_delete = None;
                }
            }
            Msg::Rescan => return Out::Rescan,
            Msg::RescanCloneHero => return Out::RescanCloneHero,
            Msg::FindPackDuplicates => return Out::FindPackDuplicates,
            Msg::RemoveVideos => {
                if !self.confirm_videos {
                    self.confirm_videos = true;
                } else {
                    self.confirm_videos = false;
                    return Out::RemoveVideos;
                }
            }
            Msg::NearFc(t) => {
                let t: String = t.chars().filter(char::is_ascii_digit).take(4).collect();
                let n = t.parse().ok();
                // Empty while typing: the last limit stays until there's a number.
                self.near_text = Some(t);
                return n.map_or(Out::None, Out::NearFc);
            }
            Msg::RemoveCopies => {
                if !self.confirm_copies {
                    self.confirm_copies = true;
                } else {
                    self.confirm_copies = false;
                    return Out::Delete(self.spares.iter().map(|&i| cx.catalog[i].path.clone()).collect());
                }
            }
            Msg::Open(p) => return Out::Open(p),
            Msg::Scrolled(vp) => self.list.on_scroll(vp),
        }
        Out::None
    }

    /// The page; `details` (its height, and the widget) is drawn below the open chart's row.
    pub fn view<'a>(&'a self, cx: &Ctx<'a>, details: Option<(f32, Element<'a, crate::Message>)>) -> Element<'a, crate::Message> {
        self.view_inner(cx, details)
    }

    fn view_inner<'a>(&'a self, cx: &Ctx<'a>, details: Option<(f32, Element<'a, crate::Message>)>) -> Element<'a, crate::Message> {
        use crate::Message::LibraryPage as M;
        if !cx.has_folders {
            return container(
                column![
                    text("No library folders set").size(18),
                    text("Add your Clone Hero / YARG songs folders in Settings.").size(13),
                ]
                .spacing(8)
                .align_x(Alignment::Center),
            )
            .center(Length::Fill)
            .into();
        }
        let cat = cx.catalog;
        let open_row = self.open.as_ref().and_then(|p| self.shown.iter().position(|&i| &cat[i].path == p));
        let lyrics_known = !cx.lyrics.is_empty();
        let count = |f: fn(&LocalChart) -> bool| cat.iter().filter(|c| f(c)).count();
        let no_lyrics = cat.iter().filter(|c| cx.lyrics.get(&c.path) == Some(&false)).count();
        let dups = cat.iter().filter(|c| self.dup_keys.contains(&c.key)).count();
        // One-line pills, number then label, in three labelled groups that wrap as wholes.
        let thousands = crate::thousands;
        let pill = |label: &'static str, n: String, f: Filter| -> Element<'a, Msg> {
            crate::style::pill(Some(n), label, self.filter.unwrap_or(Filter::All) == f, Msg::Filter(f))
        };
        let group = |name: &'static str, pills: Vec<Element<'a, Msg>>| -> Element<'a, Msg> {
            column![
                text(name).size(11).font(crate::BOLD).style(|t: &Theme| text::Style { color: Some(crate::style::muted(t)) }),
                iced::widget::Row::with_children(pills).spacing(6).wrap().vertical_spacing(6),
            ]
            .spacing(5)
            .into()
        };
        let played = |n: usize| if cx.scores.is_some() { thousands(n) } else { "—".into() };
        let tiles = row![
            group(
                "LIBRARY",
                vec![
                    pill("charts", thousands(cat.len()), Filter::All),
                    pill("no video", thousands(count(|c| !c.has_video)), Filter::NoVideo),
                    pill("no background", thousands(count(|c| !c.has_background)), Filter::NoBackground),
                    pill("no album art", thousands(count(|c| !c.has_album_art)), Filter::NoArt),
                    pill(
                        "no lyrics",
                        if lyrics_known { thousands(no_lyrics) } else if cx.lyrics_scanning { "…".into() } else { "—".into() },
                        Filter::NoLyrics,
                    ),
                ],
            ),
            group(
                "CLEAN-UP",
                vec![
                    pill("duplicates", thousands(dups), Filter::Duplicates),
                    pill("exact copies", thousands(self.spares.len()), Filter::ExactCopies),
                ],
            ),
            group(
                "YOUR SCORES",
                vec![
                    pill("played", played(self.played), Filter::Played),
                    pill("full combos", played(self.full_combos), Filter::FullCombo),
                    pill("near FC", played(self.almost_fc), Filter::AlmostFc),
                    pill(
                        "at your level",
                        if cx.rating.is_some() { "…".into() } else if self.level.is_some() { thousands(self.at_level) } else { "—".into() },
                        Filter::YourLevel,
                    ),
                ],
            ),
        ]
        .spacing(28)
        .wrap()
        .vertical_spacing(12);
        // Note patterns (lead guitar), like Browse's: each pill cycles any → must → must not.
        let pattern_pills = crate::patterns::Pattern::ALL.iter().enumerate().fold(row![].spacing(6), |r, (k, p)| {
            let state = self.patterns[k];
            let label = if state == Some(true) { format!("✓ {}", p.name()) } else { p.name().to_string() };
            r.push(iced::widget::tooltip(
                crate::style::pill_state(None, label.to_lowercase(), state, Some(Msg::CyclePattern(k))),
                container(text(p.example()).size(12)).padding([4, 8]).style(crate::style::panel_solid),
                iced::widget::tooltip::Position::Top,
            ))
        });
        let mut patterns_group = column![pattern_pills.wrap().vertical_spacing(6)].spacing(8);
        // While charts are being read for their patterns (the pills only find charts read so far).
        if let Some((done, total)) = cx.rating.filter(|(_, total)| *total > 0) {
            let f = done as f32 / total as f32;
            patterns_group = patterns_group.push(
                row![
                    progress_bar(0.0..=1.0, f).length(260).girth(8),
                    text(format!("Reading note patterns {:.0}%", f * 100.0)).size(12),
                    text(format!("{} of {}", crate::thousands(done), crate::thousands(total)))
                        .size(12)
                        .style(|t: &Theme| text::Style { color: Some(crate::style::muted(t)) }),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            );
        }
        let tiles = column![tiles, group("PATTERNS", vec![patterns_group.into()])].spacing(12);

        let status = if cx.scanning {
            "Scanning your library…".to_string()
        } else if let Some(e) = cx.error {
            e.to_string()
        } else if let Some(e) = cx.scores_error.filter(|_| matches!(self.filter, Some(Filter::Played | Filter::FullCombo | Filter::AlmostFc | Filter::YourLevel))) {
            e.to_string()
        } else if self.filter == Some(Filter::ExactCopies) {
            format!("{} spare loose copies (packs are left alone)", self.spares.len())
        } else if self.filter == Some(Filter::AlmostFc) {
            format!("{} charts", self.shown.len())
        } else if let (true, Some((done, total))) = (self.patterns.iter().any(Option::is_some), cx.rating) {
            if total == 0 { "Reading note patterns…".to_string() } else { format!("Reading note patterns: {done} of {total} (once)") }
        } else if let (Some(Filter::YourLevel), Some((done, total))) = (self.filter, cx.rating) {
            if total == 0 { "Reading Fretwork tiers…".to_string() } else { format!("Rating your charts: {done} of {total} (once)") }
        } else if let (Some(Filter::YourLevel), Some(l)) = (self.filter, self.level) {
            format!("{} unplayed, Fretwork {l}–{}", self.shown.len(), l + 1)
        } else if self.filter == Some(Filter::YourLevel) {
            "Play an Expert guitar chart in your library to find your level".to_string()
        } else {
            format!("{} of {} charts", self.shown.len(), cat.len())
        };
        // Wraps onto more lines in a narrow window rather than running off the edge.
        let mut bar = row![
            text_input("Search artist, song, charter, album…", &self.query).on_input(Msg::Query).padding(8).width(320),
            pick_list(KindOpt::ALL, Some(KindOpt(self.kind)), Msg::Kind).padding(8),
            pick_list(SortBy::ALL, Some(self.sort.unwrap_or(SortBy::Artist)), Msg::SortPicked).padding(8),
            text(status).size(12).wrapping(text::Wrapping::None),
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        // Clear takes Select all's place; Delete is at the far end of the bar (below), never where
        // Select all was a click ago.
        if !self.selected.is_empty() {
            let n = self.selected.len();
            bar = bar
                .push(text(format!("{} selected", crate::thousands(n))).size(13).wrapping(text::Wrapping::None))
                .push(button(text("Clear").size(13).wrapping(text::Wrapping::None)).padding([6, 12]).style(crate::style::secondary).on_press(Msg::ClearSelection));
        } else {
            bar = bar.push(
                button(text("Select all shown").size(13).wrapping(text::Wrapping::None)).padding([6, 12]).style(crate::style::secondary).on_press(Msg::SelectAllShown),
            );
        }
        if self.filter == Some(Filter::AlmostFc) {
            let shown = self.near_text.clone().unwrap_or_else(|| cx.near_fc_misses.to_string());
            bar = bar
                .push(text("Misses, up to").size(13).wrapping(text::Wrapping::None))
                .push(text_input("", &shown).on_input(Msg::NearFc).padding(6).size(13).width(52));
        }
        if self.filter == Some(Filter::ExactCopies) {
            let n = self.spares.len();
            bar = bar.push(
                button(text(if self.confirm_copies { format!("Confirm: remove {n}") } else { format!("Remove {n} spare copies") }).size(13).wrapping(text::Wrapping::None))
                    .padding([6, 12])
                    .style(move |t: &Theme, s| if self.confirm_copies { button::danger(t, s) } else { button::secondary(t, s) })
                    .on_press_maybe((n > 0 && !cx.busy && !cx.scanning).then_some(Msg::RemoveCopies)),
            );
        }
        let videos = cat.iter().filter(|c| c.has_video && !c.is_sng()).count();
        let idle = !cx.busy && !cx.scanning;
        bar = bar
            .push(
                button(text("Merge pack duplicates").size(13).wrapping(text::Wrapping::None))
                    .padding([6, 12])
                    .style(crate::style::secondary)
                    .on_press_maybe(idle.then_some(Msg::FindPackDuplicates)),
            )
            .push(
                button(
                    text(if self.confirm_videos { format!("Confirm: remove {videos} videos") } else { "Remove videos".to_string() })
                        .size(13)
                        .wrapping(text::Wrapping::None),
                )
                .padding([6, 12])
                .style(move |t: &Theme, s| if self.confirm_videos { button::danger(t, s) } else { button::secondary(t, s) })
                .on_press_maybe((idle && videos > 0).then_some(Msg::RemoveVideos)),
            );
        bar = bar.push(button(text("Refresh").size(13).wrapping(text::Wrapping::None)).padding([6, 12]).on_press(Msg::Rescan));
        if cx.fst {
            let busy = cx.fst_rescan.as_ref().is_some_and(|(_, busy)| *busy);
            bar = bar.push(
                button(text("Rescan in Clone Hero").size(13).wrapping(text::Wrapping::None))
                    .padding([6, 12])
                    .style(crate::style::secondary)
                    .on_press_maybe((!busy).then_some(Msg::RescanCloneHero)),
            );
        }
        if let Some((label, _)) = &cx.fst_rescan {
            bar = bar.push(text(label.clone()).size(12).wrapping(text::Wrapping::None));
        }
        if !self.selected.is_empty() {
            let n = crate::thousands(self.selected.len());
            bar = bar.push(space().width(24)).push(
                button(text(format!("Delete {n}…")).size(13).wrapping(text::Wrapping::None))
                    .padding([6, 12])
                    .style(crate::style::secondary)
                    .on_press_maybe(self.confirm_delete.is_none().then_some(Msg::Delete)),
            );
        }
        let bar = bar.wrap().vertical_spacing(8);
        // Delete's warning, on its own line: its button works only after a moment.
        let warning: Option<Element<'_, Msg>> = self.confirm_delete.map(|t| {
            let n = self.selected.len();
            let ready = t.elapsed() >= CONFIRM_AFTER;
            let what = if n == 1 { "1 chart".to_string() } else { format!("{} charts", crate::thousands(n)) };
            container(
                row![
                    text(format!("Move {what} to the {}? They'll be gone from Clone Hero until you restore them.", crate::platform::BIN))
                        .size(13)
                        .width(Length::Fill),
                    button(text(if ready { format!("Delete {what}") } else { "Wait…".to_string() }).size(13).wrapping(text::Wrapping::None))
                        .padding([6, 12])
                        .style(button::danger)
                        .on_press_maybe(ready.then_some(Msg::ConfirmDelete)),
                    button(text("Cancel").size(13)).padding([6, 12]).style(crate::style::secondary).on_press(Msg::CancelDelete),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            )
            .padding([8, 12])
            .style(|t: &Theme| container::Style {
                background: Some(iced::Color { a: 0.12, ..t.extended_palette().danger.base.color }.into()),
                border: iced::Border { color: t.extended_palette().danger.base.color, width: 1.0, radius: 8.0.into() },
                ..Default::default()
            })
            .into()
        });
        // What the last clean-up did, on its own line.
        let top: Element<'_, Msg> = match cx.notice.filter(|_| !cx.scanning) {
            Some(n) => column![tiles, bar].push(warning).push(text(n.to_string()).size(12).style(|t: &Theme| text::Style { color: Some(crate::style::muted(t)) }))
                .spacing(10)
                .into(),
            None => column![tiles, bar].push(warning).spacing(10).into(),
        };

        // Header and rows share these widths, so every column lines up with its heading.
        const CHECK_W: f32 = 22.0;
        const TYPE_W: f32 = 56.0;
        const ADDED_W: f32 = 84.0;
        const ASSET_W: f32 = 48.0;
        const OPEN_W: f32 = 56.0;
        const SCORE_W: f32 = 92.0;
        const GAP: f32 = 10.0;
        // Right side leaves room for the scrollbar, which floats over the list.
        let row_pad = iced::Padding { top: 0.0, right: 26.0, bottom: 0.0, left: 12.0 };

        let sort_head = |label: &'static str, s: SortBy, width: Length| {
            let arrow = match (self.sort, s) {
                (Some(SortBy::Newest), SortBy::Newest) => " ▼",
                (Some(SortBy::Oldest), SortBy::Newest) => " ▲",
                (cur, s) if cur == Some(s) => " ▲",
                _ => "",
            };
            button(text(format!("{label}{arrow}")).size(12).font(crate::BOLD))
                .padding(0)
                .width(width)
                .style(|t: &Theme, st| button::Style {
                    text_color: if matches!(st, button::Status::Hovered) {
                        t.extended_palette().primary.strong.color
                    } else {
                        t.extended_palette().background.base.text
                    },
                    ..Default::default()
                })
                .on_press(Msg::Sort(s))
        };
        let fixed_head = |label: &'static str, w: f32| text(label).size(12).font(crate::BOLD).width(w).center();
        let head = container(
            row![
                space().width(CHECK_W),
                sort_head("Artist", SortBy::Artist, Length::FillPortion(3)),
                sort_head("Song", SortBy::Song, Length::FillPortion(4)),
                sort_head("Charter", SortBy::Charter, Length::FillPortion(2)),
                // Sorted by plays, the column shows them instead of the date (a click switches
                // between times played and the time they come to).
                match self.sort {
                    Some(SortBy::MostPlayed) => sort_head("Plays ▼", SortBy::MostTime, Length::Fixed(ADDED_W)),
                    Some(SortBy::MostTime) => sort_head("Time ▼", SortBy::MostPlayed, Length::Fixed(ADDED_W)),
                    _ => sort_head("Added", SortBy::Newest, Length::Fixed(ADDED_W)),
                },
                fixed_head("Type", TYPE_W),
                fixed_head("Art", ASSET_W),
                fixed_head("BG", ASSET_W),
                fixed_head("Video", ASSET_W),
                fixed_head("Lyrics", ASSET_W),
                fixed_head("Score", SCORE_W),
                space().width(OPEN_W),
            ]
            .spacing(GAP)
            .align_y(Alignment::Center),
        )
        .padding(iced::Padding { top: 8.0, bottom: 8.0, ..row_pad });

        let list = self.list.view(
            self.shown.len(),
            |r| {
                let i = self.shown[r];
                let c = &cat[i];
                let sel = self.selected.contains(&c.path);
                let is_open = open_row == Some(r);
                let mark = |b: Option<bool>| {
                    let (glyph, ok) = match b {
                        Some(true) => ("✓", Some(true)),
                        Some(false) => ("✗", Some(false)),
                        None => ("·", None),
                    };
                    text(glyph).size(13).width(ASSET_W).center().style(move |t: &Theme| {
                        let p = t.extended_palette();
                        text::Style {
                            color: Some(match ok {
                                Some(true) => p.success.base.color,
                                _ => p.background.base.text.scale_alpha(0.45),
                            }),
                        }
                    })
                };
                // `raw`: the song.ini text with its colour tags, when it has any.
                let cell = |s: &str, raw: Option<&str>, p: u16| {
                    let content: Element<'_, Msg> = match raw.filter(|r| crate::rich::is_styled(r)) {
                        Some(r) => crate::rich::view(r, 13, iced::Font::DEFAULT, None),
                        None => text(s.to_string()).size(13).wrapping(text::Wrapping::None).into(),
                    };
                    container(content).width(Length::FillPortion(p)).clip(true)
                };
                let tagged = c.tagged.as_deref();
                let dupes = matches!(self.filter, Some(Filter::Duplicates | Filter::ExactCopies));
                let open = if c.is_sng() { c.path.parent().map(|p| p.to_path_buf()).unwrap_or_default() } else { c.path.clone() };
                let song = if dupes {
                    // Show where each copy is, so you can tell them apart.
                    c.path
                        .parent()
                        .and_then(|p| p.file_name())
                        .map(|n| format!("{}   — in {}", c.name, n.to_string_lossy()))
                        .unwrap_or_else(|| c.name.clone())
                } else {
                    c.name.clone()
                };
                let row: Element<'a, Msg> = button(
                    row![
                        button(text(if sel { "☑" } else { "☐" }).size(14).width(CHECK_W).center())
                            .padding(0)
                            .style(button::text)
                            .on_press(Msg::Toggle(i)),
                        cell(&c.artist, tagged.map(|t| t.artist.as_str()), 3),
                        cell(&song, tagged.filter(|_| !dupes && !c.name.is_empty()).map(|t| t.name.as_str()), 4),
                        cell(&c.charter, tagged.map(|t| t.charter.as_str()), 2),
                        text(match self.sort {
                            Some(SortBy::MostPlayed | SortBy::MostTime) if self.plays_of(i) == 0 => "·".to_string(),
                            Some(SortBy::MostPlayed) => crate::thousands(self.plays_of(i) as usize),
                            Some(SortBy::MostTime) if c.song_length_ms == 0 => "–".to_string(),
                            Some(SortBy::MostTime) => crate::api::play_time(self.time_played(i, cx)),
                            _ => added_date(c.added),
                        })
                        .size(12)
                        .width(ADDED_W),
                        text(c.chart_type.label()).size(12).width(TYPE_W).center(),
                        mark(Some(c.has_album_art)),
                        mark(Some(c.has_background)),
                        mark(Some(c.has_video)),
                        mark(cx.lyrics.get(&c.path).copied()),
                        score_cell(self.best.get(i).and_then(Option::as_ref), self.filter == Some(Filter::AlmostFc), SCORE_W),
                        container(button(text("Open").size(11)).padding([2, 8]).style(button::text).on_press(Msg::Open(open)))
                            .width(OPEN_W)
                            .center_x(OPEN_W),
                    ]
                    .spacing(GAP)
                    .height(Length::Fill)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .height(Length::Fill)
                .padding(row_pad)
                .on_press(Msg::Expand(i))
                .style(move |t: &Theme, s| {
                    let p = t.extended_palette();
                    button::Style {
                        background: match (sel, s) {
                            (true, _) => Some(Background::Color(crate::style::selected(t).scale_alpha(0.5))),
                            _ if is_open => Some(Background::Color(crate::style::weak(t))),
                            (false, button::Status::Hovered) => Some(Background::Color(crate::style::weak(t))),
                            _ if r % 2 == 1 => Some(Background::Color(crate::style::weakest(t))),
                            _ => None,
                        },
                        text_color: p.background.base.text,
                        ..Default::default()
                    }
                })
                .into();
                row.map(M)
            },
            open_row.zip(details).map(|(r, (h, d))| {
                let d = container(d)
                    .padding(iced::Padding { top: 10.0, right: 26.0, bottom: 14.0, left: 12.0 + CHECK_W + GAP })
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .style(|t: &Theme| container::Style { background: Some(crate::style::weakest(t).into()), ..Default::default() });
                (r, h, Element::from(d))
            }),
            |vp| M(Msg::Scrolled(vp)),
        );

        column![
            Element::from(container(top).padding([12, 14])).map(M),
            Element::from(head).map(M),
            rule::horizontal(1).style(crate::style::rule),
            list,
        ]
        .height(Length::Fill)
        .into()
    }
}

/// Your best play of a chart, in its row: a full-combo badge or the accuracy, the stars, and
/// the instrument when it isn't guitar.
fn score_cell<'a>(best: Option<&crate::scores::Best>, misses: bool, width: f32) -> Element<'a, Msg> {
    let Some(b) = best else {
        return text("·").size(13).width(width).center().style(|t: &Theme| text::Style { color: Some(t.extended_palette().background.base.text.scale_alpha(0.45)) }).into();
    };
    let lead = if b.is_pfc {
        "PFC".to_string()
    } else if b.is_fc {
        "FC".to_string()
    } else if misses {
        format!("{} missed", b.misses())
    } else {
        format!("{}%", b.accuracy)
    };
    let inst = match b.instrument.as_str() {
        "guitar" | "" => String::new(),
        "drums" => "Drums ".into(),
        other => format!("{} ", crate::leaderboard::instrument_label(other)),
    };
    let fc = b.is_fc;
    text(format!("{inst}{lead} ★{}", b.stars))
        .size(12)
        .width(width)
        .center()
        .wrapping(text::Wrapping::None)
        .style(move |t: &Theme| text::Style { color: fc.then(|| t.extended_palette().success.base.color) })
        .into()
}

#[cfg(test)]
mod tests {
    #[test]
    fn hash_searches_are_told_apart() {
        assert_eq!(super::hash_query("dklyRIL10pbiHvyQZ7Mi9PJyZ4WknHwNT6q_7oIZuDU").as_deref(), Some("dklyRIL10pbiHvyQZ7Mi9PJyZ4WknHwNT6q_7oIZuDU"));
        assert_eq!(super::hash_query("w_3Ip9ukEXiKKCngdHvyZgqnddYeA5plXzikWTtu3Kw=").as_deref(), Some("w_3Ip9ukEXiKKCngdHvyZgqnddYeA5plXzikWTtu3Kw"));
        assert_eq!(super::hash_query("dragonforce"), None);
        assert_eq!(super::hash_query("through the fire and flames"), None);
    }

    use super::*;

    #[test]
    fn level_without_full_combos() {
        // FC or 95% shows the chart's tier; 85% a tier below; less, two below (never under 0).
        assert_eq!((run_level(5, true, 80.0), run_level(5, false, 96.0), run_level(5, false, 90.0), run_level(5, false, 70.0)), (5, 5, 4, 3));
        assert_eq!(run_level(1, false, 50.0), 0);
        // One run is enough; with more, three quarters are at or below the level.
        assert_eq!(your_level(&mut []), None);
        assert_eq!(your_level(&mut [4]), Some(4));
        assert_eq!(your_level(&mut [6, 2, 3, 3, 4, 5, 3, 2]), Some(5));
    }

    /// A page's surroundings: just these charts.
    fn test_cx<'a>(cat: &'a [Arc<LocalChart>], lyrics: &'a HashMap<PathBuf, bool>) -> Ctx<'a> {
        Ctx {
            catalog: cat,
            catalog_rev: 0,
            lyrics,
            scanning: false,
            lyrics_scanning: false,
            has_folders: true,
            error: None,
            notice: None,
            busy: false,
            scores: None,
            local_scores: None,
            scores_error: None,
            near_fc_misses: 5,
            tiers: None,
            patterns: None,
            rating: None,
            roots: Vec::new(),
            fst: false,
            fst_rescan: None,
        }
    }

    #[test]
    fn sorts_by_plays_and_by_the_time_they_come_to() {
        // (name, minutes long, times played; none: not in the game's file)
        let songs = [("Never", 3, None), ("Short", 1, Some(10)), ("Long", 20, Some(2)), ("Once", 5, Some(1))];
        let mut local = crate::local_scores::LocalScores::new();
        let cat: Vec<Arc<LocalChart>> = songs
            .into_iter()
            .map(|(n, min, plays)| {
                let mut c = crate::library::test_chart("Band", n, 1);
                c.song_length_ms = min * 60_000;
                c.chart_hash = Some(n.into());
                if let Some(plays) = plays {
                    local.insert(n.into(), crate::local_scores::Chart { plays, ..Default::default() });
                }
                Arc::new(c)
            })
            .collect();
        let lyrics = HashMap::new();
        let cx = Ctx { local_scores: Some(&local), ..test_cx(&cat, &lyrics) };
        let names = |p: &Page| p.shown.iter().map(|&i| cat[i].name.clone()).collect::<Vec<_>>();
        let mut p = Page::with_sort("most-played");
        p.refresh(&cx);
        assert_eq!(names(&p), ["Short", "Long", "Once", "Never"]);
        // The heading switches to time: 40 minutes, 10, 5.
        assert!(matches!(p.update(Msg::Sort(SortBy::MostTime), &cx), Out::Sorted(k) if k == "most-time"));
        assert_eq!(names(&p), ["Long", "Short", "Once", "Never"]);
    }

    #[test]
    fn sorts_by_date_added_and_remembers_it() {
        let cat: Vec<Arc<LocalChart>> = [("A", "One", 30), ("B", "Two", 10), ("C", "Three", 20)]
            .into_iter()
            .map(|(a, n, t)| Arc::new(crate::library::test_chart(a, n, t)))
            .collect();
        let lyrics = HashMap::new();
        let cx = test_cx(&cat, &lyrics);
        let names = |p: &Page| p.shown.iter().map(|&i| cat[i].name.clone()).collect::<Vec<_>>();

        let mut p = Page::with_sort("newest");
        p.refresh(&cx);
        assert_eq!(names(&p), ["One", "Three", "Two"]);

        // The Added heading flips to oldest first, and the change is reported for saving.
        assert!(matches!(p.update(Msg::Sort(SortBy::Newest), &cx), Out::Sorted(k) if k == "oldest"));
        assert_eq!(names(&p), ["Two", "Three", "One"]);

        assert!(matches!(p.update(Msg::SortPicked(SortBy::Artist), &cx), Out::Sorted(k) if k.is_empty()));
        assert_eq!(names(&p), ["One", "Two", "Three"]);

        // Select all, then quick clicks on Delete and even on the warning's button: nothing is
        // deleted. Only the warning's button, after its wait, deletes; Cancel and other clicks don't.
        let deletes = |o: Out| matches!(o, Out::Delete(_));
        assert!(!deletes(p.update(Msg::SelectAllShown, &cx)));
        assert!(!deletes(p.update(Msg::Delete, &cx)));
        assert!(!deletes(p.update(Msg::Delete, &cx)));
        assert!(!deletes(p.update(Msg::ConfirmDelete, &cx)), "too soon after Delete");
        assert!(p.confirming());
        assert!(!deletes(p.update(Msg::CancelDelete, &cx)));
        assert!(!p.confirming() && p.selected.len() == 3, "Cancel deletes nothing and keeps the selection");
        p.update(Msg::Delete, &cx);
        p.confirm_delete = Some(std::time::Instant::now() - CONFIRM_AFTER);
        assert!(matches!(p.update(Msg::ConfirmDelete, &cx), Out::Delete(v) if v.len() == 3));
        assert!(p.selected.is_empty() && !p.confirming());
        // The warning goes away by itself.
        p.update(Msg::SelectAllShown, &cx);
        p.update(Msg::Delete, &cx);
        p.confirm_delete = Some(std::time::Instant::now() - CONFIRM_FOR);
        p.update(Msg::Tick, &cx);
        assert!(!p.confirming());
    }
}
