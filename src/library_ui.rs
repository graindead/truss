//! The Library page: every chart in your library folders, with filters for missing assets and
//! duplicates, search, multi-select and delete (to the Recycle Bin).

use crate::library::{ChartType, LocalChart};
use crate::vlist::VList;
use iced::widget::{button, column, container, pick_list, progress_bar, row, scrollable, space, text, text_input};
use iced::{Alignment, Background, Element, Length, Theme};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

pub const SEARCH_ID: &str = "library-search";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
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

impl Filter {
    fn label(self) -> &'static str {
        match self {
            Filter::NoVideo => "video",
            Filter::NoBackground => "background",
            Filter::NoArt => "album art",
            Filter::NoLyrics => "lyrics",
            Filter::Duplicates => "duplicates",
            Filter::Played => "played",
            Filter::FullCombo => "full combos",
            Filter::AlmostFc => "near FC",
            Filter::YourLevel => "at your level",
            Filter::ExactCopies => "exact copies",
        }
    }
    /// As a chip, away from its group's heading.
    fn chip(self) -> &'static str {
        match self {
            Filter::NoVideo => "no video",
            Filter::NoBackground => "no background",
            Filter::NoArt => "no album art",
            Filter::NoLyrics => "no lyrics",
            f => f.label(),
        }
    }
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
    /// The last played first.
    LastPlayed,
    /// By times played on this computer, and by how long that comes to.
    MostPlayed,
    MostTime,
}

impl SortBy {
    const ALL: [SortBy; 12] = [
        SortBy::Artist,
        SortBy::Song,
        SortBy::Charter,
        SortBy::Newest,
        SortBy::Oldest,
        SortBy::Hardest,
        SortBy::Easiest,
        SortBy::ListedHardest,
        SortBy::ListedEasiest,
        SortBy::LastPlayed,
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
            SortBy::LastPlayed => "last-played",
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
            SortBy::LastPlayed => "Recently played",
            SortBy::MostPlayed => "Most played",
            SortBy::MostTime => "Most time played",
        })
    }
}

/// A row: the song over its artist and charter.
const ROW_H: f32 = 46.0;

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
    PatternDensity(crate::patterns::Density),
    Kind(KindOpt),
    SortPicked(SortBy),
    Toggle(usize),
    /// Opens a chart's details; closes them.
    Expand(usize),
    Close,
    ToggleFilters,
    ToggleCleanup,
    /// From the clean-up menu: shows just these.
    Show(Filter),
    ClearPattern(usize),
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
    /// The chart whose details are open changed (`None`: closed).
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
    /// The plays Truss has kept, with their dates.
    pub section_plays: &'a crate::sections::Plays,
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
    /// Note patterns a chart's lead guitar must (or mustn't) have, in `Pattern::ALL` order, and
    /// how much of them; on top of `filter`.
    patterns: [Option<bool>; crate::patterns::COUNT],
    density: crate::patterns::Density,
    kind: Option<ChartType>,
    sort: Option<SortBy>,
    selected: BTreeSet<PathBuf>,
    filters_open: bool,
    /// The clean-up menu is open.
    cleanup_open: bool,
    /// The chart whose details are open.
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
    /// When each was last played, if that's known (seconds since 1970).
    last: Vec<Option<i64>>,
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
        self.last = self
            .score_keys
            .iter()
            .zip(cx.catalog)
            .map(|(k, c)| {
                // (Kept plays are newest first.)
                let here = local(c).and_then(|l| cx.section_plays.get(&l.notes)?.first()?.time());
                here.max(cx.scores.and_then(|s| s.last_played(k)))
            })
            .collect();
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
            if !self.density.passes(s, &self.patterns) {
                return false;
            }
        }
        let best = self.best.get(i).and_then(Option::as_ref);
        let Some(filter) = self.filter else { return true };
        match filter {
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
        self.list.set_up("library-list", ROW_H);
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
            // Those played at some unknown time come after the ones with a date.
            Some(SortBy::LastPlayed) => shown.sort_by_key(|&i| std::cmp::Reverse((self.last.get(i).copied().flatten(), self.plays_of(i) > 0))),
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
                self.filter = if self.filter == Some(f) { None } else { Some(f) };
                self.apply(cx);
            }
            Msg::CyclePattern(k) => {
                self.patterns[k] = crate::advanced::cycle(self.patterns[k]);
                self.apply(cx);
            }
            Msg::PatternDensity(d) => {
                self.density = d;
                self.apply(cx);
            }
            Msg::Kind(k) => {
                self.kind = k.0;
                self.apply(cx);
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
                    return Out::None;
                }
                self.open = Some(c.path.clone());
                return Out::Expanded(Some(c.clone()));
            }
            Msg::Close => {
                self.open = None;
                return Out::Expanded(None);
            }
            Msg::ToggleFilters => self.filters_open = !self.filters_open,
            Msg::ToggleCleanup => self.cleanup_open = !self.cleanup_open,
            Msg::Show(f) => {
                self.cleanup_open = false;
                self.filter = Some(f);
                self.apply(cx);
            }
            Msg::ClearPattern(k) => {
                self.patterns[k] = None;
                self.apply(cx);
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
            Msg::FindPackDuplicates => {
                self.cleanup_open = false;
                return Out::FindPackDuplicates;
            }
            Msg::RemoveVideos => {
                if !self.confirm_videos {
                    self.confirm_videos = true;
                } else {
                    self.confirm_videos = false;
                    self.cleanup_open = false;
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
            Msg::Scrolled(vp) => self.list.on_scroll(vp),
        }
        Out::None
    }

    /// The page: the toolbar, then the charts with the open one's `details` beside them (over
    /// them in a narrow window). `update` is the app's own update button, when there is one.
    pub fn view<'a>(
        &'a self,
        cx: &Ctx<'a>,
        width: f32,
        update: Option<Element<'a, crate::Message>>,
        details: Option<Element<'a, crate::Message>>,
    ) -> Element<'a, crate::Message> {
        use crate::Message::LibraryPage as M;
        if !cx.has_folders {
            return container(
                column![
                    text("No library folders set").size(18),
                    text("Add your Clone Hero / YARG songs folders in Settings.").size(13),
                ]
                .push(update)
                .spacing(8)
                .align_x(Alignment::Center),
            )
            .center(Length::Fill)
            .into();
        }
        let search = text_input("Search your library", &self.query)
            .id(SEARCH_ID)
            .on_input(Msg::Query)
            .padding(iced::Padding { top: 7.0, bottom: 7.0, left: 12.0, right: crate::style::SEARCH_X })
            .size(14)
            .style(crate::style::search_input);
        let tools = row![self.toolbar(cx).map(M)].push(update).spacing(8).align_y(Alignment::Center);
        let search = crate::style::clearable(search, &self.query, Msg::Query(String::new())).map(M);
        let bar: Element<'a, crate::Message> =
            if width < 940.0 { column![search, tools].spacing(8).into() } else { row![search, tools].spacing(10).align_y(Alignment::Center).into() };

        let nothing = || -> Element<'a, crate::Message> { space().width(0).height(0).into() };
        // The list keeps its place in the layout whatever shows beside or over it, so it keeps
        // its scroll position.
        let head = container(self.list_head(cx).map(M)).padding(iced::Padding { top: 6.0, right: 8.0, bottom: 4.0, left: 14.0 });
        let list = container(column![head, self.chart_list(cx)]).height(Length::Fill);
        let (list, beside, over) = if split(width) {
            let empty = || iced::widget::center(text("Select a chart").size(14).style(crate::style::muted_text)).into();
            let pane: Element<'a, crate::Message> = row![crate::style::divider(true), details.unwrap_or_else(empty)].into();
            (list.width(list_width(width)), pane, nothing())
        } else {
            let over = details.map(|d| {
                iced::widget::opaque(
                    container(d).width(Length::Fill).height(Length::Fill).style(|t: &Theme| container::background(crate::style::bg(t))),
                )
            });
            (list.width(Length::Fill), nothing(), over.unwrap_or_else(nothing))
        };
        column![
            container(bar).padding([8, 14]),
            crate::style::divider(false),
            if self.filters_open { container(self.filter_panel(cx).map(M)).padding([12, 14]).into() } else { nothing() },
            if self.filters_open { crate::style::divider(false) } else { nothing() },
            self.notices(cx).map_or_else(nothing, |n| container(n.map(M)).padding([8, 14]).into()),
            iced::widget::stack![row![list, beside].height(Length::Fill), over],
        ]
        .height(Length::Fill)
        .into()
    }

    /// How many filters are on.
    fn filters_on(&self) -> usize {
        usize::from(self.filter.is_some()) + usize::from(self.kind.is_some()) + self.patterns.iter().flatten().count()
    }

    /// Everything beside the search box.
    fn toolbar<'a>(&'a self, cx: &Ctx<'a>) -> Element<'a, Msg> {
        let one_line = |s: String| text(s).size(13).wrapping(text::Wrapping::None);
        let on = self.filters_on();
        let label = if on > 0 { format!("Filters · {on}") } else { "Filters".to_string() };
        let filters = button(one_line(label)).padding([6, 12]).style(crate::style::quiet_button(self.filters_open || on > 0)).on_press(Msg::ToggleFilters);
        let sort = pick_list(SortBy::ALL, Some(self.sort.unwrap_or(SortBy::Artist)), Msg::SortPicked)
            .padding([6, 10])
            .text_size(13)
            .style(crate::style::quiet_pick_list);

        let idle = !cx.busy && !cx.scanning;
        let menu = self.cleanup_open.then(|| {
            let item = |label: String, danger: bool, m: Option<Msg>| -> Element<'a, Msg> {
                button(one_line(label))
                    .width(Length::Fill)
                    .padding([7, 12])
                    .style(move |t: &Theme, s| if danger { button::danger(t, s) } else { crate::style::subtle_item(t, s) })
                    .on_press_maybe(m)
                    .into()
            };
            let videos = cx.catalog.iter().filter(|c| c.has_video && !c.is_sng()).count();
            let dups = cx.catalog.iter().filter(|c| self.dup_keys.contains(&c.key)).count();
            let n = |n: usize| crate::thousands(n);
            container(column![
                item(format!("Show duplicates ({})", n(dups)), false, (dups > 0).then_some(Msg::Show(Filter::Duplicates))),
                item(format!("Show exact copies ({})", n(self.spares.len())), false, (!self.spares.is_empty()).then_some(Msg::Show(Filter::ExactCopies))),
                item("Merge pack duplicates".into(), false, idle.then_some(Msg::FindPackDuplicates)),
                crate::style::divider(false),
                item(
                    if self.confirm_videos { format!("Confirm: remove {} videos", n(videos)) } else { format!("Remove videos ({})", n(videos)) },
                    self.confirm_videos,
                    (idle && videos > 0).then_some(Msg::RemoveVideos),
                ),
            ])
            .width(Length::Fill)
            .padding(4)
            .style(crate::style::panel_solid)
            .into()
        });
        let cleanup = button(one_line(format!("Clean up {}", if self.cleanup_open { "▴" } else { "▾" })))
            .padding([6, 12])
            .style(crate::style::quiet_button(self.cleanup_open))
            .on_press(Msg::ToggleCleanup);
        let cleanup = crate::drop_down::DropDown::new(cleanup, menu).min_width(230.0).max_height(320.0).on_dismiss(Msg::ToggleCleanup);
        let mut bar = row![filters, sort, cleanup]
            .push(button(one_line("Refresh".into())).padding([6, 12]).style(crate::style::secondary).on_press(Msg::Rescan))
            .spacing(8)
            .align_y(Alignment::Center);
        if cx.fst {
            let busy = cx.fst_rescan.as_ref().is_some_and(|(_, busy)| *busy);
            bar = bar.push(
                button(one_line("Rescan in Clone Hero".into()))
                    .padding([6, 12])
                    .style(crate::style::secondary)
                    .on_press_maybe((!busy).then_some(Msg::RescanCloneHero)),
            );
        }
        bar.into()
    }

    /// Every filter, in groups.
    fn filter_panel<'a>(&'a self, cx: &Ctx<'a>) -> Element<'a, Msg> {
        let cat = cx.catalog;
        let thousands = crate::thousands;
        let count = |f: fn(&LocalChart) -> bool| thousands(cat.iter().filter(|c| f(c)).count());
        let lyrics = if !cx.lyrics.is_empty() {
            thousands(cat.iter().filter(|c| cx.lyrics.get(&c.path) == Some(&false)).count())
        } else if cx.lyrics_scanning {
            "…".into()
        } else {
            "—".into()
        };
        let pill = |f: Filter, n: String| crate::style::pill(Some(n), f.label(), self.filter == Some(f), Msg::Filter(f));
        let group = |name: &'static str, pills: Vec<Element<'a, Msg>>| -> Element<'a, Msg> {
            column![
                text(name).size(12).style(crate::style::muted_text),
                iced::widget::Row::with_children(pills).spacing(6).wrap().vertical_spacing(6),
            ]
            .spacing(5)
            .into()
        };
        let played = |n: usize| if cx.scores.is_some() || cx.local_scores.is_some() { thousands(n) } else { "—".into() };
        let level = if cx.rating.is_some() { "…".into() } else if self.level.is_some() { thousands(self.at_level) } else { "—".into() };
        let kinds = KindOpt::ALL
            .into_iter()
            .filter(|k| k.0.is_some())
            .map(|k| {
                let on = self.kind == k.0;
                crate::style::pill(None, k.to_string(), on, Msg::Kind(if on { KindOpt(None) } else { k }))
            })
            .collect();
        let top = row![
            group(
                "Your scores",
                vec![
                    pill(Filter::Played, played(self.played)),
                    pill(Filter::FullCombo, played(self.full_combos)),
                    pill(Filter::AlmostFc, played(self.almost_fc)),
                    pill(Filter::YourLevel, level),
                ],
            ),
            group(
                "Missing",
                vec![
                    pill(Filter::NoArt, count(|c| !c.has_album_art)),
                    pill(Filter::NoBackground, count(|c| !c.has_background)),
                    pill(Filter::NoVideo, count(|c| !c.has_video)),
                    pill(Filter::NoLyrics, lyrics),
                ],
            ),
            group("File", kinds),
        ]
        .spacing(28)
        .wrap()
        .vertical_spacing(12);
        // Note patterns (lead guitar), like Browse's: each pill cycles any → must → must not.
        let mut patterns: Vec<Element<'a, Msg>> = crate::patterns::Pattern::ALL
            .iter()
            .enumerate()
            .map(|(k, p)| {
                iced::widget::tooltip(
                    crate::style::pill_state(None, p.name().to_lowercase(), self.patterns[k], Some(Msg::CyclePattern(k))),
                    container(text(p.example()).size(12)).padding([4, 8]).style(crate::style::panel_solid),
                    iced::widget::tooltip::Position::Top,
                )
                .into()
            })
            .collect();
        if self.patterns.iter().any(Option::is_some) {
            patterns.push(
                pick_list(crate::patterns::Density::ALL, Some(self.density), Msg::PatternDensity)
                    .padding([3, 10])
                    .text_size(12)
                    .style(crate::style::quiet_pick_list)
                    .into(),
            );
        }
        // While charts are being read for their patterns (the pills only find charts read so far).
        let reading = cx.rating.filter(|(_, total)| *total > 0).map(|(done, total)| {
            let f = done as f32 / total as f32;
            row![
                progress_bar(0.0..=1.0, f).length(260).girth(8),
                text(format!("Reading note patterns {:.0}%", f * 100.0)).size(12),
                text(format!("{} of {}", thousands(done), thousands(total))).size(12).style(crate::style::muted_text),
            ]
            .spacing(10)
            .align_y(Alignment::Center)
        });
        column![top, group("Patterns", patterns)].push(reading).spacing(12).into()
    }

    /// Above the list: the filters that are on (a click takes one off), then how many charts are
    /// shown or selected.
    fn list_head<'a>(&'a self, cx: &Ctx<'a>) -> Element<'a, Msg> {
        let filter = self.filter;
        let chip = |label: String, state: bool, m: Msg| crate::style::pill_state(None, format!("{label}  ×"), Some(state), Some(m));
        let mut chips: Vec<Element<'a, Msg>> = Vec::new();
        if let Some(f) = filter {
            chips.push(chip(f.chip().into(), true, Msg::Filter(f)));
        }
        if let Some(k) = self.kind {
            chips.push(chip(KindOpt(Some(k)).to_string(), true, Msg::Kind(KindOpt(None))));
        }
        for (k, want) in self.patterns.iter().enumerate() {
            if let Some(w) = want {
                let amount = if self.density.0 > 0 { format!(" {}%+", self.density.0) } else { String::new() };
                chips.push(chip(crate::patterns::Pattern::ALL[k].name().to_lowercase() + &amount, *w, Msg::ClearPattern(k)));
            }
        }
        if filter == Some(Filter::AlmostFc) {
            let shown = self.near_text.clone().unwrap_or_else(|| cx.near_fc_misses.to_string());
            chips.push(
                row![text("Misses, up to").size(12), text_input("", &shown).on_input(Msg::NearFc).padding([3, 6]).size(12).width(48)]
                    .spacing(6)
                    .align_y(Alignment::Center)
                    .into(),
            );
        }
        if filter == Some(Filter::ExactCopies) {
            let n = self.spares.len();
            let armed = self.confirm_copies;
            chips.push(
                button(text(if armed { format!("Confirm: remove {n}") } else { format!("Remove {n} spare copies") }).size(12))
                    .padding([5, 11])
                    .style(move |t: &Theme, s| if armed { button::danger(t, s) } else { crate::style::secondary(t, s) })
                    .on_press_maybe((n > 0 && !cx.busy && !cx.scanning).then_some(Msg::RemoveCopies))
                    .into(),
            );
        }

        let shown = self.shown.len();
        let charts = format!("{} {}", crate::thousands(shown), if shown == 1 { "chart" } else { "charts" });
        let by_score = matches!(filter, Some(Filter::Played | Filter::FullCombo | Filter::AlmostFc | Filter::YourLevel));
        let status = if cx.scanning {
            "Scanning your library…".to_string()
        } else if let Some(e) = cx.error {
            e.to_string()
        } else if let Some(e) = cx.scores_error.filter(|_| by_score) {
            format!("{charts} · {e}")
        } else if let (true, Some((done, total))) = (filter == Some(Filter::YourLevel) || self.patterns.iter().any(Option::is_some), cx.rating) {
            if total == 0 { "Reading your charts…".to_string() } else { format!("{charts} · read {} of {}", crate::thousands(done), crate::thousands(total)) }
        } else if let (Some(Filter::YourLevel), Some(l)) = (filter, self.level) {
            format!("{charts} · Fretwork {l}–{}", l + 1)
        } else if filter == Some(Filter::YourLevel) {
            "Play an Expert guitar chart in your library to find your level".to_string()
        } else {
            charts
        };
        let status = match &cx.fst_rescan {
            Some((label, _)) => format!("{status} · {label}"),
            None => status,
        };
        let line = |s: String| text(s).size(12).wrapping(text::Wrapping::None);
        let quiet = |label: &'static str, m: Msg| button(line(label.into())).padding([4, 10]).style(crate::style::subtle).on_press(m);
        // Clear takes Select all's place at the right edge; Delete is well to its left, never
        // where Select all was a click ago.
        let count = if self.selected.is_empty() {
            row![text(status).size(12).style(crate::style::muted_text).width(Length::Fill), quiet("Select all", Msg::SelectAllShown)]
        } else {
            let n = crate::thousands(self.selected.len());
            row![
                text(format!("{n} selected")).size(12).width(Length::Fill),
                button(line(format!("Delete {n}…")))
                    .padding([4, 10])
                    .style(crate::style::secondary)
                    .on_press_maybe(self.confirm_delete.is_none().then_some(Msg::Delete)),
                space().width(50),
                quiet("Clear", Msg::ClearSelection),
            ]
        };
        let chips = (!chips.is_empty()).then(|| iced::widget::Row::with_children(chips).spacing(6).align_y(Alignment::Center).wrap().vertical_spacing(6));
        column![].push(chips).push(count.align_y(Alignment::Center)).spacing(4).into()
    }

    /// Delete's warning, and what the last clean-up did, while there's either.
    fn notices<'a>(&'a self, cx: &Ctx<'a>) -> Option<Element<'a, Msg>> {
        // Delete's warning, on its own line: its button works only after a moment.
        let warning = self.confirm_delete.map(|t| {
            let n = self.selected.len();
            let ready = t.elapsed() >= CONFIRM_AFTER;
            let what = if n == 1 { "1 chart".to_string() } else { format!("{} charts", crate::thousands(n)) };
            container(
                row![
                    text(format!("Move {what} to the Recycle Bin? They'll be gone from Clone Hero until you restore them."))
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
        });
        let notice = cx.notice.filter(|_| !cx.scanning).map(|n| text(n.to_string()).size(12).style(crate::style::muted_text));
        (warning.is_some() || notice.is_some()).then(|| column![].push(warning).push(notice).spacing(8).into())
    }

    /// The charts: song over artist and charter, what they're sorted by, and your best play.
    fn chart_list<'a>(&'a self, cx: &Ctx<'a>) -> Element<'a, crate::Message> {
        use crate::Message::LibraryPage as M;
        let cat = cx.catalog;
        // Room on the right for the scrollbar, which floats over the list.
        let row_pad = iced::Padding { top: 0.0, right: 18.0, bottom: 0.0, left: 10.0 };
        self.list.view(
            self.shown.len(),
            |r| {
                let i = self.shown[r];
                let c = &cat[i];
                let sel = self.selected.contains(&c.path);
                let is_open = self.open.as_ref() == Some(&c.path);
                let tagged = c.tagged.as_deref();
                // `raw`: the song.ini text with its colour tags, when it has any.
                let cell = |s: &str, raw: Option<&str>, size: u32, quiet: bool| -> Element<'a, Msg> {
                    match raw.filter(|r| crate::rich::is_styled(r)) {
                        Some(r) => crate::rich::view(r, size, iced::Font::DEFAULT, None),
                        None => text(s.to_string())
                            .size(size)
                            .wrapping(text::Wrapping::None)
                            .style(move |t: &Theme| if quiet { crate::style::muted_text(t) } else { text::Style::default() })
                            .into(),
                    }
                };
                let dot = || text("·").size(12).style(crate::style::muted_text);
                let mut under = row![cell(&c.artist, tagged.map(|t| t.artist.as_str()), 12, true)].spacing(6);
                if !c.charter.is_empty() {
                    under = under.push(dot()).push(cell(&c.charter, tagged.map(|t| t.charter.as_str()), 12, true));
                }
                // Where each copy is, so you can tell them apart.
                if matches!(self.filter, Some(Filter::Duplicates | Filter::ExactCopies))
                    && let Some(n) = c.path.parent().and_then(|p| p.file_name())
                {
                    under = under.push(dot()).push(text(format!("in {}", n.to_string_lossy())).size(12).wrapping(text::Wrapping::None));
                }
                let title = cell(&c.name, tagged.filter(|_| !c.name.is_empty()).map(|t| t.name.as_str()), 14, false);
                let names = column![container(title).width(Length::Fill).clip(true), container(under).width(Length::Fill).clip(true)].spacing(1);
                let row: Element<'a, Msg> = button(
                    row![
                        button(text(if sel { "☑" } else { "☐" }).size(14).width(26).height(Length::Fill).center())
                            .padding(0)
                            .style(button::text)
                            .on_press(Msg::Toggle(i)),
                        names.width(Length::Fill),
                    ]
                    .push(
                        column![]
                            .push(self.best.get(i).and_then(Option::as_ref).map(|b| score(b, self.filter == Some(Filter::AlmostFc))))
                            .push(self.sorted_by(i, cx).map(|s| text(s).size(12).wrapping(text::Wrapping::None).style(crate::style::muted_text)))
                            .spacing(2)
                            .align_x(Alignment::End),
                    )
                    .spacing(8)
                    .height(Length::Fill)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .height(Length::Fill)
                .padding(row_pad)
                .on_press(Msg::Expand(i))
                .style(move |t: &Theme, s| button::Style {
                    background: if is_open {
                        Some(Background::Color(crate::style::accent_tint(t, 0.16)))
                    } else if sel {
                        Some(Background::Color(crate::style::selected(t).scale_alpha(0.5)))
                    } else {
                        matches!(s, button::Status::Hovered).then(|| Background::Color(crate::style::weak(t)))
                    },
                    text_color: crate::style::fg(t),
                    ..Default::default()
                })
                .into();
                row.map(M)
            },
            |vp| M(Msg::Scrolled(vp)),
        )
    }

    /// What the list is sorted by, for one chart (nothing when the row already shows it).
    fn sorted_by(&self, i: usize, cx: &Ctx) -> Option<String> {
        let c = &cx.catalog[i];
        match self.sort? {
            SortBy::Artist | SortBy::Song | SortBy::Charter => None,
            SortBy::Newest | SortBy::Oldest => Some(added_date(c.added)),
            SortBy::Hardest | SortBy::Easiest => self.tiers.get(i).copied().flatten().map(|t| format!("Fretwork {t}")),
            SortBy::ListedHardest | SortBy::ListedEasiest => c.diff_guitar.map(|d| format!("Guitar {d}")),
            SortBy::LastPlayed => self.last.get(i).copied().flatten().map(|t| added_date(t as u64)),
            SortBy::MostPlayed | SortBy::MostTime if self.plays_of(i) == 0 => None,
            SortBy::MostPlayed => Some(match self.plays_of(i) {
                1 => "1 play".to_string(),
                n => format!("{} plays", crate::thousands(n as usize)),
            }),
            SortBy::MostTime => (c.song_length_ms > 0).then(|| crate::api::play_time(self.time_played(i, cx))),
        }
    }
}

/// Whether the window has room for the open chart beside the list.
pub fn split(width: f32) -> bool {
    width >= 940.0
}

/// How wide the list is when the open chart is beside it.
pub fn list_width(width: f32) -> f32 {
    (width * 0.36).clamp(340.0, 600.0)
}

/// Your best play of a chart, in its row: a full-combo badge or the accuracy, the stars, and
/// the instrument when it isn't guitar.
fn score<'a>(b: &crate::scores::Best, misses: bool) -> Element<'a, Msg> {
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
    static NO_PLAYS: std::sync::LazyLock<crate::sections::Plays> = std::sync::LazyLock::new(Default::default);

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
            section_plays: &NO_PLAYS,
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
        // By time: 40 minutes, 10, 5.
        assert!(matches!(p.update(Msg::SortPicked(SortBy::MostTime), &cx), Out::Sorted(k) if k == "most-time"));
        assert_eq!(names(&p), ["Long", "Short", "Once", "Never"]);
    }

    #[test]
    fn sorts_by_when_they_were_last_played() {
        // (name, times played, a day in December Truss kept a play from)
        let songs = [("Never", 0, None), ("Undated", 4, None), ("Older", 1, Some(3)), ("Newer", 1, Some(20))];
        let (mut local, mut kept) = (crate::local_scores::LocalScores::new(), crate::sections::Plays::new());
        let cat: Vec<Arc<LocalChart>> = songs
            .into_iter()
            .map(|(n, plays, day)| {
                let mut c = crate::library::test_chart("Band", n, 1);
                c.chart_hash = Some(n.into());
                local.insert(n.into(), crate::local_scores::Chart { plays, notes: n.to_uppercase(), ..Default::default() });
                if let Some(day) = day {
                    let play = serde_json::json!({"chart": "", "at": format!("2026-12-{day:02}T12:00:00.5Z"), "instrument": "", "difficulty": "", "speed": 100, "sections": []});
                    kept.insert(n.to_uppercase(), vec![serde_json::from_value(play).unwrap()]);
                }
                Arc::new(c)
            })
            .collect();
        let lyrics = HashMap::new();
        let cx = Ctx { local_scores: Some(&local), section_plays: &kept, ..test_cx(&cat, &lyrics) };
        let mut p = Page::with_sort("last-played");
        p.refresh(&cx);
        assert_eq!(p.shown.iter().map(|&i| cat[i].name.as_str()).collect::<Vec<_>>(), ["Newer", "Older", "Undated", "Never"]);
        assert_eq!((p.sorted_by(3, &cx).as_deref(), p.sorted_by(1, &cx)), (Some("2026-12-20"), None));
    }

    #[test]
    fn opens_charts_and_shows_whats_filtered() {
        let mut cat = vec![crate::library::test_chart("A", "One", 1), crate::library::test_chart("B", "Two", 2)];
        cat[1].has_video = !cat[0].has_video;
        let cat: Vec<Arc<LocalChart>> = cat.into_iter().map(Arc::new).collect();
        let lyrics = HashMap::new();
        let cx = test_cx(&cat, &lyrics);
        let mut p = Page::default();
        p.refresh(&cx);
        assert!(matches!(p.update(Msg::Expand(1), &cx), Out::Expanded(Some(c)) if c.name == "Two"));
        assert!(matches!(p.update(Msg::Expand(1), &cx), Out::None), "a second click leaves it open");
        // It stays open when a filter leaves it out of the list, until it's closed.
        p.update(Msg::Show(Filter::Duplicates), &cx);
        assert_eq!((p.shown.len(), p.filters_on()), (0, 1));
        assert!(p.open_chart().is_some());
        p.update(Msg::Filter(Filter::Duplicates), &cx);
        assert_eq!((p.shown.len(), p.filters_on()), (2, 0));
        p.update(Msg::Filter(Filter::NoVideo), &cx);
        assert_eq!(p.shown.len(), 1);
        assert!(matches!(p.update(Msg::Close, &cx), Out::Expanded(None)));
        assert!(p.open_chart().is_none());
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

        // A change of order is reported for saving.
        assert!(matches!(p.update(Msg::SortPicked(SortBy::Oldest), &cx), Out::Sorted(k) if k == "oldest"));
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
