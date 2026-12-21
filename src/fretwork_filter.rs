//! The filters in Advanced search that Encore's search can't answer, so its results are checked
//! here as they load and only the ones that pass are shown, in Encore's order:
//! - Fretwork tiers: each chart's notes are read from its .sng by byte range (see
//!   leaderboard::compute) and rated. Ratings are kept on disk so a chart is only read once.
//! - No FC yet: each chart's leaderboard is looked up (its notes give the leaderboard's hash),
//!   one at a time, pausing after a screenful or two of matches until you scroll. Answers are
//!   kept too: a full combo for good, none for a day.

use crate::advanced::FwFilter;
use crate::api::Chart;
use crate::leaderboard;
use crate::{App, Message};
use iced::Task;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

/// Charts read at once.
const PARALLEL: usize = 4;
/// Result pages fetched per scroll while looking for matches (25 charts each).
const PAGES_PER_SCROLL: u32 = 20;
/// With a note pattern picked (few charts are full of one): pages looked through per scroll,
/// stopping early at `FC_MATCHES` matches.
const PATTERN_PAGES: u32 = 80;
/// The same for "More like this" (most of what Encore sends for it is shown).
const LIKE_PAGES: u32 = 4;

/// The no FC filter's: pages looked through per scroll, and matches found before it waits for
/// the next one.
const FC_PAGES: u32 = 6;
const FC_MATCHES: usize = 30;
/// How long "nobody has full-comboed it" is believed (seconds).
const FC_RECHECK: i64 = 24 * 60 * 60;
/// New answers between saves.
const FC_SAVE_EVERY: usize = 20;
/// Charts read between saves of their ratings and patterns, so a search stopped partway (or
/// Truss closing) loses little.
const FW_SAVE_EVERY: usize = 25;

/// Whether a chart had a full combo, and when that was looked up (seconds since the epoch).
type Answers = HashMap<String, (bool, i64)>;

/// What's known of a chart: None until it's been looked up (or again, once it's old news).
fn answer(known: &Answers, key: &str, now: i64) -> Option<bool> {
    known.get(key).filter(|(fc, at)| *fc || now - at < FC_RECHECK).map(|(fc, _)| *fc)
}

/// The leaderboards that decide whether a chart has a full combo: the instrument and difficulty
/// picked in Browse, where "any" is lead guitar (else the chart's first part) and its hardest
/// difficulty. Drums have two. None of them when the chart has no such part.
fn boards(all: Vec<leaderboard::Track>, instrument: Option<&str>, difficulty: Option<&str>) -> Vec<leaderboard::Track> {
    let part = |i: &str| if i == "prodrums" { "drums".to_string() } else { i.to_string() };
    let has = |i: &str| all.iter().any(|t| part(&t.instrument) == i);
    let Some(inst) = instrument.map(part).or_else(|| if has("guitar") { Some("guitar".into()) } else { all.first().map(|t| part(&t.instrument)) }) else {
        return Vec::new();
    };
    let listed = |d: &&str| all.iter().any(|t| part(&t.instrument) == inst && t.difficulty == **d);
    let Some(diff) = difficulty.or_else(|| crate::api::DIFFICULTIES.iter().map(|(k, _)| *k).find(listed)).map(str::to_string) else { return Vec::new() };
    all.into_iter()
        .filter(|t| part(&t.instrument) == inst && t.difficulty == diff)
        .map(|mut t| {
            // Only the hash the game uses: the one worked out from the notes comes first.
            t.hashes.truncate(1);
            t
        })
        .collect()
}

fn fc_file() -> Option<std::path::PathBuf> {
    crate::settings::cache_dir().map(|d| d.join("full-combos.json"))
}

/// Expert ratings by instrument for a chart, as stored in the cache.
type Tiers = Vec<(String, crate::fretwork::Rating)>;
/// Pattern shares by instrument for a chart, as stored in the cache.
type Patterns = Vec<(String, crate::patterns::Shares)>;

#[derive(Default)]
pub struct FwSearch {
    pub filter: Option<FwFilter>,
    /// "More like this": matches are also scored by how alike they are, and sorted by it.
    pub like: Option<crate::similar::Like>,
    /// Results waiting for their rating, in Encore's order.
    queue: VecDeque<Arc<Chart>>,
    started: HashSet<String>,
    inflight: usize,
    /// Charts rated (or found unreadable) in this search.
    pub checked: u64,
    /// Pages still allowed before waiting for the next scroll.
    budget: u32,
    /// md5 -> tiers; `None` when the chart couldn't be read.
    ratings: HashMap<String, Option<Tiers>>,
    /// md5 -> pattern shares of each 5-fret instrument; `None` when the chart couldn't be read.
    /// Kept apart from `ratings`, which were saved before patterns were.
    patterns: HashMap<String, Option<Patterns>>,
    loaded: bool,
    unsaved: usize,
    /// Only charts nobody has full-comboed.
    pub no_fc: bool,
    answers: Answers,
    answers_unsaved: usize,
    /// A leaderboard is being looked up, and why the last look-up failed (they wait for the
    /// next scroll then).
    looking: bool,
    look_error: Option<String>,
    /// Charts whose notes couldn't be read for their leaderboard hash (Encore's is used).
    unreadable: HashSet<String>,
    /// Matches shown since the last scroll.
    matched: usize,
}

fn cache_file() -> Option<std::path::PathBuf> {
    // v2: full ratings (v1 kept only the tier).
    crate::settings::cache_dir().map(|d| d.join("fretwork-ratings-v2.json"))
}

fn patterns_file() -> Option<std::path::PathBuf> {
    crate::settings::cache_dir().map(|d| d.join("note-patterns.json"))
}

impl App {
    /// One of these filters is on for the current (Advanced) search.
    pub fn fw_active(&self) -> bool {
        (self.fw.filter.is_some() || self.fw.no_fc) && self.active_advanced.is_some()
    }

    /// The "More like this" search showing, if one is.
    pub fn fw_like(&self) -> Option<&crate::similar::Like> {
        self.fw.like.as_ref().filter(|_| self.fw_active())
    }

    /// Searches for charts like `c`, whose ratings are known.
    pub fn fw_start_like(&mut self, c: &Chart, ratings: &[(String, crate::fretwork::Rating)]) -> Task<Message> {
        let has = |i: &str| ratings.iter().find(|(k, _)| k == i).map(|(_, r)| *r);
        let keys = crate::advanced::FW_INSTRUMENTS.iter().map(|(k, _)| *k);
        // The instrument picked in Browse, else the first one the chart has (guitar first).
        let picked = keys.clone().filter(|k| self.instrument.key == Some(*k));
        let Some((instrument, r)) = picked.chain(keys).find_map(|k| Some((k, has(k)?))) else {
            self.error = Some("this chart has no Expert track to compare".into());
            return Task::none();
        };
        let like = crate::similar::Like::new(c, instrument, r);
        let (min, max) = like.tiers();
        self.fw.filter = Some(FwFilter::tier_only(instrument, Some(min), Some(max)));
        self.fw.no_fc = false;
        self.active_advanced = Some(Arc::new(like.filters(c)));
        self.fw.like = Some(like);
        self.query.clear();
        self.search(false)
    }

    /// Puts the charts found in order, most alike first.
    fn fw_sort_like(&mut self) {
        let Some(scores) = self.fw_like().map(|l| &l.scores) else { return };
        let score = |c: &Chart| scores.get(&c.md5).copied().unwrap_or(0.0);
        let mut order: Vec<usize> = (0..self.results.len()).collect();
        order.sort_by(|&a, &b| score(&self.results[b]).total_cmp(&score(&self.results[a])));
        if order.is_sorted() {
            return;
        }
        // What's selected and ticked stays with its chart.
        let now = |i: usize| order.iter().position(|&o| o == i);
        self.selected = self.selected.and_then(now);
        self.anchor = self.anchor.and_then(now);
        self.checked = self.checked.iter().filter_map(|&i| now(i)).collect();
        self.results = order.iter().map(|&i| self.results[i].clone()).collect();
        self.list_rev += 1;
    }

    /// Results still waiting to be rated.
    pub fn fw_pending(&self) -> bool {
        self.fw_active() && !self.fw.queue.is_empty()
    }

    /// Starts a new search: forgets queued results and allows a fresh run of pages.
    pub fn fw_reset(&mut self) {
        self.fw.queue.clear();
        self.fw.started.clear();
        self.fw.checked = 0;
        self.fw_more();
        if let Some(l) = &mut self.fw.like {
            l.scores.clear();
        }
        self.fw_load();
    }

    /// Loads what earlier sessions read (once).
    fn fw_load(&mut self) {
        if !self.fw.loaded {
            self.fw.loaded = true;
            self.fw.ratings = cache_file()
                .and_then(|p| std::fs::read(p).ok())
                .and_then(|b| serde_json::from_slice::<HashMap<String, Option<Tiers>>>(&b).ok())
                .unwrap_or_default();
            self.fw.patterns = patterns_file().and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
            self.fw.answers = fc_file().and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        }
    }

    /// The user scrolled to the end: allow another run of pages.
    pub fn fw_more(&mut self) {
        self.fw.budget = if self.fw_like().is_some() {
            LIKE_PAGES
        } else if self.fw.no_fc {
            FC_PAGES
        } else if self.fw_pattern() {
            PATTERN_PAGES
        } else {
            PAGES_PER_SCROLL
        };
        self.fw.matched = 0;
        self.fw.look_error = None;
    }

    /// A page of Encore results arrived: queue it for rating.
    pub fn fw_take_page(&mut self, data: Vec<Arc<Chart>>) -> Task<Message> {
        if data.is_empty() {
            self.encore_seen = self.found;
        }
        self.encore_seen += data.len() as u64;
        self.fw.queue.extend(data);
        self.fw_pump()
    }

    pub fn fw_rated(&mut self, md5: String, result: Result<crate::trackhash::Computed, String>) -> Task<Message> {
        self.fw.inflight = self.fw.inflight.saturating_sub(1);
        match result {
            // The leaderboard can use the same reading.
            Ok(cp) => {
                self.fw_keep(&md5, &cp);
                self.hashes.insert(md5, leaderboard::Hashes::Done(Ok(cp)));
            }
            // Not kept on disk: it may only have been the connection.
            Err(_) => {
                self.fw.ratings.insert(md5.clone(), None);
                self.fw.patterns.insert(md5.clone(), None);
                self.fw.unreadable.insert(md5);
            }
        }
        // (Also when it was an earlier search's: this one may be waiting for its turn.)
        self.fw_pump()
    }

    /// A chart's leaderboard was looked up.
    pub fn fc_checked(&mut self, key: String, result: Result<bool, String>) -> Task<Message> {
        self.fw.looking = false;
        match result {
            Ok(fc) => {
                self.fw.answers.insert(key, (fc, chrono::Utc::now().timestamp()));
                self.fw.answers_unsaved += 1;
                if self.fw.answers_unsaved >= FC_SAVE_EVERY {
                    self.fc_save();
                }
            }
            Err(e) => self.fw.look_error = Some(e),
        }
        self.fw_pump()
    }

    /// Whether a rating is complete enough for this search (ratings kept by earlier versions
    /// don't say how a chart plays, which "More like this" needs).
    fn fw_known(&self, c: &Chart) -> bool {
        let like = self.fw_like().is_some();
        self.fw.ratings.get(&c.md5).is_some_and(|r| !like || r.as_ref().is_none_or(|t| t.iter().all(|(_, r)| r.nps.is_some())))
    }

    /// Whether a chart passes the Fretwork filter; None until it's rated.
    fn fw_tier_passes(&self, c: &Chart) -> Option<bool> {
        let Some(f) = &self.fw.filter else { return Some(true) };
        let tracks = if f.has_patterns() { Some(self.fw.patterns.get(&c.md5)?.as_ref()) } else { None };
        let shares = tracks.flatten().and_then(|p| p.iter().find(|(i, _)| i == f.instrument)).map(|(_, s)| s);
        if f.patterns_only() {
            return Some(f.accepts_patterns(shares));
        }
        if !self.fw_known(c) {
            return None;
        }
        Some(self.fw_rating(c).is_some_and(|r| f.accepts(&r, c.diff_for(f.instrument))) && f.accepts_patterns(shares))
    }

    fn fw_rating(&self, c: &Chart) -> Option<crate::fretwork::Rating> {
        let f = self.fw.filter.as_ref()?;
        self.fw.ratings.get(&c.md5)?.as_ref()?.iter().find(|(i, _)| i == f.instrument).map(|(_, r)| *r)
    }

    /// What an answer about a chart is kept as: for the instrument and difficulty picked.
    fn fc_key(&self, c: &Chart) -> String {
        format!("{}|{}|{}", c.md5, self.instrument.key.unwrap_or("any"), self.difficulty.key.unwrap_or("any"))
    }

    /// The leaderboards to look a chart up on; None until its notes have been read.
    fn fc_boards(&self, c: &Chart) -> Option<Vec<leaderboard::Track>> {
        let computed = match self.hashes.get(&c.md5) {
            Some(leaderboard::Hashes::Done(Ok(cp))) => Some(cp),
            _ if self.fw.unreadable.contains(&c.md5) || self.chart_source(c).is_none() => None,
            _ => return None,
        };
        Some(boards(leaderboard::tracks(c, computed), self.instrument.key, self.difficulty.key))
    }

    /// Whether a chart passes the no FC filter; None until that's known.
    fn fc_passes(&self, c: &Chart) -> Option<bool> {
        if !self.fw.no_fc {
            return Some(true);
        }
        if let Some(fc) = answer(&self.fw.answers, &self.fc_key(c), chrono::Utc::now().timestamp()) {
            return Some(!fc);
        }
        // No such part: not a match, and nothing to look up.
        self.fc_boards(c).filter(Vec::is_empty).map(|_| false)
    }

    /// Whether a chart passes both filters; None until it's known.
    fn fw_passes(&self, c: &Chart) -> Option<bool> {
        if self.fw_tier_passes(c)? { self.fc_passes(c) } else { Some(false) }
    }

    /// The no FC filter has found enough for now (or can't look anything up): it waits for a
    /// scroll.
    fn fc_waiting(&self) -> bool {
        (self.fw.no_fc && (self.fw.matched >= FC_MATCHES || self.fw.look_error.is_some()))
            || (self.fw_pattern() && self.fw.matched >= FC_MATCHES)
    }

    /// A note pattern is picked.
    fn fw_pattern(&self) -> bool {
        self.fw.filter.as_ref().is_some_and(FwFilter::has_patterns)
    }

    /// Shows checked results in order, starts checking the next ones, and fetches more pages
    /// while there are too few matches.
    pub fn fw_pump(&mut self) -> Task<Message> {
        if !self.fw_active() {
            return Task::none();
        }
        // Checked charts at the front of the queue are shown (if they match) or dropped.
        let mut shown = Vec::new();
        while let Some(c) = self.fw.queue.front().cloned() {
            let Some(passes) = self.fw_passes(&c) else { break };
            self.fw.queue.pop_front();
            self.fw.checked += 1;
            let rating = self.fw_rating(&c);
            let alike = self.fw_like().is_none() || rating.is_some_and(|r| self.fw.like.as_mut().is_some_and(|l| l.takes(&c, &r)));
            if passes && alike {
                shown.push(c);
            }
        }
        if !shown.is_empty() {
            self.fw.matched += shown.len();
            self.ingest(shown);
            self.list_rev += 1;
        }
        let mut tasks = Vec::new();
        let waiting: Vec<Arc<Chart>> = self.fw.queue.iter().cloned().collect();
        // Read the next charts' notes: to rate them, or for their leaderboard hashes.
        for c in &waiting {
            if self.fw.inflight >= PARALLEL {
                break;
            }
            let rate = self.fw_tier_passes(c).is_none();
            let hash = || self.fw_passes(c).is_none() && self.fc_boards(c).is_none();
            if !(rate || hash()) || !self.fw.started.insert(c.md5.clone()) {
                continue;
            }
            let Some(src) = self.chart_source(c) else {
                self.fw.ratings.insert(c.md5.clone(), None);
                self.fw.patterns.insert(c.md5.clone(), None);
                continue;
            };
            self.fw.inflight += 1;
            let md5 = c.md5.clone();
            tasks.push(Task::perform(leaderboard::compute(src), move |r| Message::FwRated(md5.clone(), r)));
        }
        // Look up the next chart's leaderboard (only one that passes everything else).
        if self.fw.no_fc && !self.fw.looking && !self.fc_waiting() {
            let next = waiting.iter().find_map(|c| {
                let boards = self.fw_passes(c).is_none().then(|| self.fc_boards(c)).flatten()?;
                (self.fw_tier_passes(c) == Some(true)).then(|| (self.fc_key(c), boards))
            });
            if let Some((key, boards)) = next {
                self.fw.looking = true;
                tasks.push(Task::perform(crate::players::full_comboed(boards), move |r| Message::FcChecked(key.clone(), r)));
            }
        }
        // Charts marked unreadable just now: show progress past them.
        if tasks.is_empty() && self.fw.queue.front().cloned().is_some_and(|c| self.fw_passes(&c).is_some()) {
            return self.fw_pump();
        }
        if self.fw.queue.is_empty() {
            self.fw_sort_like();
            if self.fw.unsaved > 0 {
                self.fw_save();
            }
            if self.fw.answers_unsaved > 0 {
                self.fc_save();
            }
            if self.fw.budget > 0 && !self.loading && !self.fc_waiting() && self.encore_seen < self.found {
                self.fw.budget -= 1;
                tasks.push(self.search(true));
            }
        }
        Task::batch(tasks)
    }

    fn fc_save(&mut self) {
        self.fw.answers_unsaved = 0;
        let now = chrono::Utc::now().timestamp();
        self.fw.answers.retain(|_, (fc, at)| *fc || now - *at < FC_RECHECK);
        let Some(path) = fc_file() else { return };
        let Ok(json) = serde_json::to_vec(&self.fw.answers) else { return };
        let _ = path.parent().map(std::fs::create_dir_all);
        let _ = std::fs::write(path, json);
    }

    /// Keeps a chart's ratings and patterns from any reading of its notes (a search's, or the
    /// details' for its tiers and leaderboard), so it's never read again for them.
    pub fn fw_keep(&mut self, md5: &str, cp: &crate::trackhash::Computed) {
        self.fw_load();
        self.fw.ratings.insert(md5.to_string(), Some(cp.ratings.clone()));
        self.fw.patterns.insert(md5.to_string(), Some(cp.patterns.clone()));
        self.fw.unsaved += 1;
        if self.fw.unsaved >= FW_SAVE_EVERY {
            self.fw_save();
        }
    }

    /// Saves what's been read since the last save (when Truss closes).
    pub fn fw_flush(&mut self) {
        if self.fw.unsaved > 0 {
            self.fw_save();
        }
    }

    fn fw_save(&mut self) {
        self.fw.unsaved = 0;
        // Charts that couldn't be read aren't kept: they're tried again another time.
        fn read<T>(m: &HashMap<String, Option<T>>) -> HashMap<&String, &T> {
            m.iter().filter_map(|(k, v)| Some((k, v.as_ref()?))).collect()
        }
        let Some(path) = cache_file() else { return };
        let Ok(json) = serde_json::to_vec(&read(&self.fw.ratings)) else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, json);
        if let (Some(path), Ok(json)) = (patterns_file(), serde_json::to_vec(&read(&self.fw.patterns))) {
            let _ = std::fs::write(path, json);
        }
    }

    /// Progress line for the results footer.
    pub fn fw_status(&self) -> Option<String> {
        if !self.fw_active() {
            return None;
        }
        if self.fw.no_fc {
            let n = self.results.len();
            let part = self.instrument.key.map(leaderboard::instrument_label).into_iter().chain(self.difficulty.key.map(leaderboard::difficulty_label)).collect::<Vec<_>>().join(" ");
            let part = if part.is_empty() { part } else { format!(" on {part}") };
            let tier = if self.fw.filter.is_some() { " that match the Fretwork filter" } else { "" };
            let more = if let Some(e) = &self.fw.look_error {
                format!(". {e} Scroll to try again.")
            } else if self.fw.looking || self.fw.inflight > 0 || self.loading {
                " — checking more…".into()
            } else if self.encore_seen < self.found || !self.fw.queue.is_empty() {
                ". Scroll for more.".into()
            } else {
                String::new()
            };
            return Some(format!("{n} chart{} with no FC yet{part}{tier}, from {} checked{more}", if n == 1 { "" } else { "s" }, self.fw.checked));
        }
        let f = self.fw.filter.as_ref()?;
        let label = crate::advanced::FW_INSTRUMENTS.iter().find(|(k, _)| *k == f.instrument).map(|(_, l)| *l).unwrap_or("");
        let n = self.results.len();
        let working = !self.fw.queue.is_empty() || self.loading;
        if let Some(l) = self.fw_like() {
            return Some(format!(
                "{n} chart{} like {} ({label}), from {} checked{}",
                if n == 1 { "" } else { "s" },
                l.name,
                self.fw.checked,
                if working { " — checking more…" } else if self.encore_seen < self.found { ". Scroll for more." } else { "" }
            ));
        }
        Some(format!(
            "{n} chart{} match the Fretwork filter ({label}), from {} checked{}",
            if n == 1 { "" } else { "s" },
            self.fw.checked,
            if working { " — rating more…" } else if self.encore_seen < self.found { ". Scroll for more." } else { "" }
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(i: &str, d: &str) -> leaderboard::Track {
        leaderboard::Track { instrument: i.into(), difficulty: d.into(), hashes: vec!["worked-out".into(), "encores".into()], speed: 100 }
    }

    #[test]
    fn looks_up_the_part_you_picked() {
        let all = || vec![track("guitar", "expert"), track("guitar", "hard"), track("bass", "hard"), track("prodrums", "expert"), track("drums", "expert")];
        let pick = |i, d| boards(all(), i, d).into_iter().map(|t| (t.instrument, t.difficulty)).collect::<Vec<_>>();
        let s = |i: &str, d: &str| (i.to_string(), d.to_string());
        // Any: lead guitar on Expert. Otherwise what's picked, on its hardest difficulty.
        assert_eq!(pick(None, None), [s("guitar", "expert")]);
        assert_eq!(pick(Some("bass"), None), [s("bass", "hard")]);
        assert_eq!(pick(None, Some("hard")), [s("guitar", "hard")]);
        // Both drum boards count.
        assert_eq!(pick(Some("drums"), Some("expert")), [s("prodrums", "expert"), s("drums", "expert")]);
        // A part the chart doesn't have: nothing.
        assert!(pick(Some("keys"), None).is_empty() && pick(Some("bass"), Some("expert")).is_empty());
        assert!(boards(Vec::new(), None, None).is_empty());
        // No guitar: its first part. One hash each: one request.
        let b = boards(vec![track("keys", "medium")], None, None);
        assert_eq!((b[0].instrument.as_str(), b[0].hashes.len()), ("keys", 1));
    }

    #[test]
    fn a_full_combo_is_final_and_none_is_asked_again_after_a_day() {
        let known = Answers::from([("fc".to_string(), (true, 0)), ("none".to_string(), (false, 1000))]);
        let later = 1000 + FC_RECHECK;
        assert_eq!((answer(&known, "fc", later * 10), answer(&known, "none", later - 1)), (Some(true), Some(false)));
        assert_eq!((answer(&known, "none", later), answer(&known, "new", 0)), (None, None));
    }

    /// Not a check: three real boards, one request each.
    #[test]
    #[ignore]
    fn real_boards() {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let rt = tokio::runtime::Runtime::new().unwrap();
        for hash in std::env::var("TRUSS_FC_HASHES").unwrap().split(',') {
            let t = leaderboard::Track { hashes: vec![hash.into()], ..track("guitar", "expert") };
            println!("FC {hash} {:?}", rt.block_on(crate::players::full_comboed(vec![t])));
        }
    }
}
