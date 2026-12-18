//! First places: on which charts a player is #1. Clone Hero's server can't list them, so each
//! chart the player has a score on is looked up on its own leaderboard (the speed of their run, the
//! controller the score was set on, sorted by score: the board the game shows), one request at
//! a time through the same gentle fetcher as everything else. Only when asked (a button), and
//! the answers are kept so the list shows straight away next time. An update after that only
//! looks up what can have changed: charts not checked before, plays set or bettered since, the
//! first places held (someone may have taken them), and the second places (the score above may
//! have been removed).

use super::fetch;
use futures::SinkExt;
use futures::channel::mpsc::Sender;
use open_chl_api::Score;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

/// Look-ups between saves of what's been found so far.
const SAVE_EVERY: usize = 50;

/// A look-up is running (from Stats or from Watched): both write the same file, so only one
/// at a time.
static RUNNING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Holds `RUNNING` while a look-up runs, and lets go however it ends (stopped included).
struct Running;

impl Running {
    fn claim() -> Option<Running> {
        RUNNING.compare_exchange(false, true, std::sync::atomic::Ordering::SeqCst, std::sync::atomic::Ordering::SeqCst).ok().map(|_| Running)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        RUNNING.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}

/// How an update of player `id`'s first places would go: charts to look up, and the first
/// places already known. None until the player's scores are kept.
pub async fn plan(id: u64) -> Option<(usize, usize)> {
    let f = fetch::fetcher().ok()?;
    let player = f.cached(id).await?;
    let before = f.cached_places(id).await;
    let todo = to_check(&player.scores, before.as_ref()).len();
    Some((todo, before.map_or(0, |b| b.firsts())))
}

/// What a look through a player's charts found.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Places {
    /// When it was done (RFC 3339).
    pub checked_at: String,
    /// The player's place on each chart's board, by `key`; 0 for a chart checked with no score
    /// of theirs there.
    pub places: HashMap<String, u32>,
    /// How many charts were looked up.
    pub checked: u32,
    /// The score each place was found for, by `key` (older files have none).
    #[serde(default)]
    pub found_for: HashMap<String, i64>,
}

impl Places {
    pub fn firsts(&self) -> usize {
        self.places.values().filter(|p| **p == 1).count()
    }

    /// Keeps the place found on `s`'s board.
    pub fn insert(&mut self, s: &Score, place: u32) {
        self.places.insert(key(s), place);
        self.found_for.insert(key(s), s.total_score);
    }

    /// The places still true as far as is known: one found before the player set or bettered
    /// their score there is left out, to be looked up again.
    pub fn current(&self, scores: &[Score]) -> HashMap<String, u32> {
        let since = chrono::DateTime::parse_from_rfc3339(&self.checked_at).ok();
        let mut best: HashMap<String, &Score> = HashMap::new();
        for s in scores {
            let b = best.entry(key(s)).or_insert(s);
            if s.total_score > b.total_score {
                *b = s;
            }
        }
        let stale = |k: &str| {
            let Some(s) = best.get(k) else { return false };
            match self.found_for.get(k) {
                Some(score) => s.total_score > *score,
                None => since.is_some_and(|at| chrono::DateTime::parse_from_rfc3339(&s.created_at).is_ok_and(|t| t > at)),
            }
        };
        self.places.iter().filter(|(k, _)| !stale(k)).map(|(k, p)| (k.clone(), *p)).collect()
    }
}

/// A chart's board, as `Places::places` keys it.
/// Each speed has a board of its own, so a sped-up run's key says its speed (a normal-speed
/// run's has none, as before speeds were told apart).
pub fn key(s: &Score) -> String {
    match super::watch::speed(s) {
        100 => format!("{}|{}|{}", s.track_hash, s.instrument, s.difficulty),
        sp => format!("{}|{}|{}@{sp}", s.track_hash, s.instrument, s.difficulty),
    }
}

/// Found places, ready to show: the rows for the first places, best first.
#[derive(Debug, Clone)]
pub struct Shown {
    pub places: Places,
    /// The player's scores they were found for.
    pub scores: std::sync::Arc<Vec<Score>>,
    pub rows: Vec<Value>,
}

/// The rows for a player's first places (the player kept on disk, with the bundled ratings).
pub fn shown(player: &fetch::Player, places: Places) -> Shown {
    let ratings = super::ratings::Ratings::bundled().with_local(crate::library_fretwork::local_ratings());
    let rows = super::stats::rows_for(player, &ratings, |s| places.places.get(&key(s)) == Some(&1));
    Shown { places, rows, scores: std::sync::Arc::new(player.scores.clone()) }
}

#[derive(Debug, Clone)]
pub enum Event {
    /// Charts looked up, of how many, and first places so far.
    Progress(u32, u32, u32),
    Done(Result<Shown, String>),
}

/// The charts to look up: every board the player has a score on once, or, after a look before
/// (`before`), only the boards not checked then, those with a play set since, and those the
/// player was #1 or #2 on. The ones never checked come first, so a look that's stopped early
/// each time still gets through them.
fn to_check<'a>(scores: &'a [Score], before: Option<&Places>) -> Vec<&'a Score> {
    let time = |t: &str| chrono::DateTime::parse_from_rfc3339(t).ok();
    let since = before.and_then(|b| time(&b.checked_at));
    let mut seen = std::collections::HashSet::new();
    let mut todo: Vec<&Score> = scores
        .iter()
        .filter(|s| seen.insert(key(s)))
        .filter(|s| match (before, since) {
            (Some(b), Some(at)) => match b.places.get(&key(s)) {
                None | Some(1 | 2) => true,
                Some(_) => time(&s.created_at).is_none_or(|t| t > at),
            },
            _ => true,
        })
        .collect();
    todo.sort_by_key(|s| before.is_some_and(|b| b.places.contains_key(&key(s))));
    todo
}

/// The time to keep with answers saved part-way through a look started at `started`: the last
/// finished look's, so the plays since then that weren't reached are still looked at next time.
/// (The first time there are none: whatever isn't kept hasn't been reached.)
fn part_way(before: Option<&Places>, started: &str) -> String {
    before.map(|b| b.checked_at.as_str()).filter(|t| !t.is_empty()).unwrap_or(started).to_string()
}

/// Looks up the charts of player `id` (with their newest scores) that can have changed since
/// the last look, or all of them the first time. Reports as it goes, and keeps the answers.
pub fn find(id: u64) -> impl futures::Stream<Item = Event> {
    iced::stream::channel(16, async move |mut tx: Sender<Event>| {
        let r = async {
            let _running = Running::claim().ok_or("First places are already being looked up (on Stats or Watched).")?;
            let f = fetch::fetcher()?;
            let player = match f.cached(id).await.filter(super::fresh) {
                Some(p) => p,
                None => f.player(id, |_, _| {}).await?,
            };
            let before = f.cached_places(id).await;
            let todo = to_check(&player.scores, before.as_ref());
            let total = todo.len() as u32;
            // Plays set after this started may not be counted: the next update looks at them.
            let started = chrono::Utc::now().to_rfc3339();
            let part_way = part_way(before.as_ref(), &started);
            let mut places = before.unwrap_or_default();
            for (i, s) in todo.iter().enumerate() {
                let place = f.placement(id, s).await?.unwrap_or(0);
                places.insert(s, place);
                let _ = tx.send(Event::Progress(i as u32 + 1, total, places.firsts() as u32)).await;
                // Kept as it goes, so a look that stops part-way (an error, Truss closed) carries on
                // from there next time.
                if (i + 1) % SAVE_EVERY == 0 {
                    places.checked = places.places.len() as u32;
                    places.checked_at = part_way.clone();
                    let _ = f.save_places(id, &places).await;
                }
            }
            places.checked = places.places.len() as u32;
            places.checked_at = started;
            let _ = f.save_places(id, &places).await;
            tokio::task::spawn_blocking(move || shown(&player, places)).await.map_err(|e| e.to_string())
        }
        .await;
        let _ = tx.send(Event::Done(r)).await;
    })
}

/// What was found last time for player `id`, ready to show, if it was looked for.
pub async fn kept(id: u64) -> Option<Shown> {
    let f = fetch::fetcher().ok()?;
    let places = f.cached_places(id).await?;
    let player = f.cached(id).await?;
    tokio::task::spawn_blocking(move || shown(&player, places)).await.ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_and_counts() {
        let s = Score { track_hash: "t".into(), instrument: "guitar".into(), difficulty: "expert".into(), ..Default::default() };
        assert_eq!(key(&s), "t|guitar|expert");
        let mut p = Places::default();
        p.places.insert("a".into(), 1);
        p.places.insert("b".into(), 4);
        p.places.insert("c".into(), 1);
        assert_eq!(p.firsts(), 2);
    }

    #[test]
    fn updates_check_only_what_can_have_changed() {
        let s = |t: &str, at: &str| Score { track_hash: t.into(), instrument: "guitar".into(), difficulty: "expert".into(), created_at: at.into(), ..Default::default() };
        let old = "2026-12-01T00:00:00.000Z";
        let scores = vec![s("first", old), s("third", old), s("none", old), s("new", old), s("bettered", "2026-12-12T10:00:00.000Z"), s("first", old)];
        // The first time: every board once.
        assert_eq!(to_check(&scores, None).len(), 5);
        let mut before = Places { checked_at: "2026-12-10T00:00:00+00:00".into(), ..Default::default() };
        for (k, p) in [("first", 1), ("third", 3), ("none", 0), ("bettered", 5)] {
            before.places.insert(key(&s(k, old)), p);
        }
        let names: Vec<&str> = to_check(&scores, Some(&before)).iter().map(|s| s.track_hash.as_str()).collect();
        // Never checked (first), held first places, and played since; not the unchanged third or
        // the none.
        assert_eq!(names, ["new", "first", "bettered"]);
        // Second: looked at again, as the score above may be gone.
        before.places.insert(key(&s("third", old)), 2);
        assert!(to_check(&scores, Some(&before)).iter().any(|s| s.track_hash == "third"));
    }

    #[test]
    fn places_from_before_a_better_score_are_dropped() {
        let s = |t: &str, score: i64, at: &str| Score { track_hash: t.into(), instrument: "guitar".into(), difficulty: "expert".into(), total_score: score, created_at: at.into(), ..Default::default() };
        let (old, new) = ("2026-12-01T00:00:00.000Z", "2026-12-12T00:00:00.000Z");
        let mut p = Places { checked_at: "2026-12-10T00:00:00+00:00".into(), ..Default::default() };
        // Older files: no scores kept, so the dates tell.
        p.places.insert(key(&s("dated", 0, old)), 3);
        p.places.insert(key(&s("same", 0, old)), 4);
        // Newer: the score the place was found for.
        p.insert(&s("kept", 500, old), 2);
        p.insert(&s("beaten", 500, old), 3);
        let scores = [s("dated", 900, new), s("same", 100, old), s("kept", 500, new), s("beaten", 400, old), s("beaten", 600, new)];
        let now = p.current(&scores);
        let mut left: Vec<&str> = now.keys().map(|k| k.split('|').next().unwrap()).collect();
        left.sort();
        assert_eq!(left, ["kept", "same"]);
    }

    #[test]
    fn a_stopped_update_does_not_skip_what_it_missed() {
        let s = |t: &str, at: &str| Score { track_hash: t.into(), instrument: "guitar".into(), difficulty: "expert".into(), created_at: at.into(), ..Default::default() };
        let scores = [s("bettered", "2026-12-12T10:00:00.000Z")];
        let mut kept = Places { checked_at: "2026-12-10T00:00:00+00:00".into(), ..Default::default() };
        kept.places.insert(key(&scores[0]), 5);
        // An update started on the 13th and stopped before reaching it: still to check.
        kept.checked_at = part_way(Some(&kept), "2026-12-13T00:00:00+00:00");
        assert_eq!(to_check(&scores, Some(&kept)).len(), 1);
        // The first look has no earlier time to keep.
        assert_eq!(part_way(None, "now"), "now");
        assert_eq!(part_way(Some(&Places::default()), "now"), "now");
    }
}

#[cfg(test)]
mod live {
    /// Not a check: looks up a kept player's first 15 charts on the real leaderboards.
    /// TRUSS_CACHE_DIR=<cache with players\<id>.json> TRUSS_PLACES_ID=<id>
    #[test]
    #[ignore]
    fn first_charts() {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let id: u64 = std::env::var("TRUSS_PLACES_ID").unwrap().parse().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            let f = super::fetch::fetcher().unwrap();
            let p = f.cached(id).await.expect("kept player");
            for s in p.scores.iter().take(15) {
                println!("PLACE {:?}\t{}\t{}\t{}", f.placement(id, s).await, s.speed, s.instrument, s.name);
            }
        });
    }
}
