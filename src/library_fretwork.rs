//! Fretwork ratings of the library's charts: every Expert track Fretwork rates, with its
//! leaderboard track hash. The Library page uses the lead guitar tier ("Your level"); player
//! stats use the rest for charts the bundled ratings don't have (`local_ratings`). Worked out
//! from the notes in the background, at low priority, and kept by chart file, so each is only
//! read once. Charts are only read.

use crate::library::{LocalChart, lower_priority};
use futures::SinkExt;
use futures::channel::mpsc::Sender;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

/// Chart file hash -> its Expert guitar tier, or none (no such track, or it can't be read).
pub type Tiers = HashMap<String, Option<u32>>;

/// One Expert track's rating, as kept.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct TrackRating {
    pub instrument: String,
    /// Its leaderboard track hash (current layout, without padding).
    pub hash: String,
    pub d: f64,
    pub tier: u32,
    pub movement: f64,
    pub spread: f64,
    /// Up to the last note.
    pub length_ms: u32,
    /// 5-fret tracks: their note patterns (`patterns::Shares`). Missing from charts kept before
    /// patterns were, which are read again for them.
    #[serde(default)]
    pub patterns: Option<Vec<f32>>,
    /// The `patterns::VERSION` they were found with; charts kept with another are read again.
    #[serde(default)]
    pub patterns_version: u32,
}

/// Chart file hash -> its rated Expert tracks, or none if it can't be read.
type Rated = HashMap<String, Option<Vec<TrackRating>>>;

/// The lead guitar tiers the Library page shows.
fn tiers(r: &Rated) -> Tiers {
    r.iter()
        .map(|(h, t)| (h.clone(), t.as_ref().and_then(|t| t.iter().find(|x| x.instrument == "guitar")).map(|x| x.tier)))
        .collect()
}

/// Lead guitar's note patterns by chart file hash, for the Library's pattern filters.
pub type Patterns = HashMap<String, crate::patterns::Shares>;

fn patterns(r: &Rated) -> Patterns {
    r.iter()
        .filter_map(|(h, t)| {
            let p = t.as_ref()?.iter().find(|x| x.instrument == "guitar")?.patterns.as_ref()?;
            Some((h.clone(), p.as_slice().try_into().ok()?))
        })
        .collect()
}

/// Whether a chart's kept reading is complete: unreadable, or every 5-fret track has its patterns.
fn complete(t: &Option<Vec<TrackRating>>) -> bool {
    t.as_ref().is_none_or(|v| v.iter().all(|x| x.instrument == "drums" || (x.patterns_version == crate::patterns::VERSION && x.patterns.as_ref().is_some_and(|p| p.len() == crate::patterns::COUNT + 1))))
}

/// Charts rated between progress updates…
const BATCH: usize = 250;
/// …and batches between saves (each rewrites the whole file, so not after every batch).
const SAVE_EVERY: usize = 8;
const THREADS: usize = 4;

#[derive(Debug, Clone)]
pub enum Event {
    /// (rated so far, to rate).
    Progress(usize, usize),
    /// As kept from the last time, to go by meanwhile.
    Kept(Arc<Tiers>, Arc<Patterns>),
    Done(Arc<Tiers>, Arc<Patterns>),
}

/// Every rated track (it was the guitar tier alone in library-fretwork.msgpack, so charts are all
/// read once more into this one).
fn cache_file() -> Option<PathBuf> {
    crate::settings::cache_dir().map(|d| d.join("library-ratings.msgpack"))
}

/// The charts being read right now. Still there at the next run: Truss closed (or a chart
/// crashed it) part-way.
fn marker_file() -> Option<PathBuf> {
    crate::settings::cache_dir().map(|d| d.join("library-fretwork.reading"))
}

fn load() -> Rated {
    cache_file().and_then(|p| std::fs::read(p).ok()).and_then(|b| rmp_serde::from_slice(&b).ok()).unwrap_or_default()
}

fn save(t: &Rated) {
    let Some(p) = cache_file() else { return };
    let _ = p.parent().map(std::fs::create_dir_all);
    let tmp = p.with_extension("msgpack.tmp");
    if let Ok(b) = rmp_serde::to_vec(t)
        && std::fs::write(&tmp, b).is_ok()
    {
        let _ = std::fs::rename(&tmp, &p);
    }
}

/// What a run starts with: the charts left half-read last time, to be read one at a time (so the
/// one that crashed Truss, if one did, is found), and one caught that way, not to be read again.
fn interrupted(marker: &str) -> (HashSet<String>, Option<String>) {
    let mut left: Vec<String> = marker.lines().map(str::to_string).filter(|l| !l.is_empty()).collect();
    if left.len() == 1 { (HashSet::new(), left.pop()) } else { (left.into_iter().collect(), None) }
}

/// One chart's rated Expert tracks.
fn rated(c: &LocalChart) -> Option<Vec<TrackRating>> {
    let (files, ini) = crate::leaderboard::local_note_files(&c.path).ok()?;
    let all = crate::trackhash::expert_ratings(&files, ini.as_deref())?;
    Some(
        all.into_iter()
            .map(|(instrument, hash, r, last, patterns)| TrackRating {
                instrument,
                hash: hash.trim_end_matches('=').to_string(),
                d: r.d,
                tier: r.tier,
                movement: r.movement,
                spread: r.spread,
                length_ms: last.max(0.0) as u32,
                patterns: patterns.map(|p| p.to_vec()),
                patterns_version: crate::patterns::VERSION,
            })
            .collect(),
    )
}

/// The charts (by chart file hash, unpadded) with a rated track whose leaderboard hash is
/// `hash` (unpadded), as last kept.
pub fn charts_with_track(hash: &str) -> HashSet<String> {
    load()
        .into_iter()
        .filter(|(_, tracks)| tracks.iter().flatten().any(|t| t.hash == hash))
        .map(|(chart, _)| chart.trim_end_matches('=').to_string())
        .collect()
}

/// Every rated track of the library as last kept, by its leaderboard hash (for player stats).
pub fn local_ratings() -> HashMap<String, TrackRating> {
    load().into_values().flatten().flatten().map(|t| (t.hash.clone(), t)).collect()
}

/// Rates a batch, with a note of what's being read kept meanwhile (see `marker_file`).
fn rate_batch(batch: &[(String, Arc<LocalChart>)], tiers: &mut Rated, save_now: bool) {
    let marker = marker_file();
    if let Some(p) = &marker {
        let names: Vec<&str> = batch.iter().map(|(h, _)| h.as_str()).collect();
        let _ = std::fs::write(p, names.join("\n"));
    }
    let done: Vec<(String, Option<Vec<TrackRating>>)> = std::thread::scope(|s| {
        let chunk = batch.len().div_ceil(THREADS).max(1);
        let threads: Vec<_> = batch
            .chunks(chunk)
            .map(|part| {
                s.spawn(move || {
                    lower_priority();
                    part.iter().map(|(h, c)| (h.clone(), rated(c))).collect::<Vec<_>>()
                })
            })
            .collect();
        threads.into_iter().filter_map(|t| t.join().ok()).flatten().collect()
    });
    tiers.extend(done);
    if save_now {
        save(tiers);
    }
    if let Some(p) = &marker {
        let _ = std::fs::remove_file(p);
    }
}

/// The ratings as last kept, if there are any.
pub async fn kept() -> Option<Event> {
    let r = tokio::task::spawn_blocking(load).await.unwrap_or_default();
    kept_of(&r)
}

fn kept_of(r: &Rated) -> Option<Event> {
    (!r.is_empty()).then(|| Event::Kept(Arc::new(tiers(r)), Arc::new(patterns(r))))
}

/// Rates the charts not rated yet (the rest come from the last time).
pub fn rate(charts: Vec<Arc<LocalChart>>) -> impl futures::Stream<Item = Event> {
    iced::stream::channel(8, async move |mut tx: Sender<Event>| {
        let mut tiers = tokio::task::spawn_blocking(load).await.unwrap_or_default();
        let marker = marker_file().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        let (careful, bad) = interrupted(&marker);
        if let Some(h) = bad {
            tiers.insert(h, None);
        }
        let mut seen = HashSet::new();
        let todo: Vec<(String, Arc<LocalChart>)> = charts
            .into_iter()
            .filter_map(|c| Some((c.chart_hash.clone()?, c)))
            .filter(|(h, _)| !tiers.get(h).is_some_and(complete) && seen.insert(h.clone()))
            .collect();
        let total = todo.len();
        if let Some(kept) = kept_of(&tiers).filter(|_| total > 0) {
            let _ = tx.send(kept).await;
        }
        let (one_by_one, rest): (Vec<_>, Vec<_>) = todo.into_iter().partition(|(h, _)| careful.contains(h));
        let batches: Vec<Vec<(String, Arc<LocalChart>)>> =
            one_by_one.into_iter().map(|c| vec![c]).chain(rest.chunks(BATCH).map(<[_]>::to_vec)).collect();
        let mut done = 0;
        let count = batches.len();
        for (n, batch) in batches.into_iter().enumerate() {
            let _ = tx.send(Event::Progress(done, total)).await;
            done += batch.len();
            // Charts read one at a time (after a crash) are saved each time; the rest now and then,
            // and at the end.
            let save_now = batch.len() == 1 || (n + 1) % SAVE_EVERY == 0 || n + 1 == count;
            let mut t = std::mem::take(&mut tiers);
            match tokio::task::spawn_blocking(move || {
                rate_batch(&batch, &mut t, save_now);
                t
            })
            .await
            {
                Ok(t) => tiers = t,
                Err(_) => {
                    tiers = load();
                    break;
                }
            }
        }
        let _ = tx.send(Event::Done(Arc::new(self::tiers(&tiers)), Arc::new(self::patterns(&tiers)))).await;
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kept_ratings_serve_until_read_again() {
        let track = TrackRating { instrument: "guitar".into(), tier: 5, patterns: Some(vec![0.1; crate::patterns::COUNT + 1]), patterns_version: crate::patterns::VERSION - 1, ..Default::default() };
        let r: Rated = [("a".to_string(), Some(vec![track]))].into();
        // Its patterns were found the old way: it's read again, but known meanwhile.
        assert!(!complete(&r["a"]));
        let Some(Event::Kept(t, p)) = kept_of(&r) else { panic!() };
        assert_eq!((t["a"], p["a"][0]), (Some(5), 0.1));
        assert!(kept_of(&Rated::new()).is_none());
    }

    #[test]
    fn finds_the_chart_that_crashed() {
        // Closed part-way through a batch: those are read one at a time next.
        let (careful, bad) = interrupted("a\nb\nc");
        assert_eq!((careful.len(), bad), (3, None));
        // Closed while reading just one: that one isn't read again.
        assert_eq!(interrupted("b"), (HashSet::new(), Some("b".into())));
        assert_eq!(interrupted(""), (HashSet::new(), None));
    }

    /// Rates the whole library (TRUSS_TEST_RATE=1): only reads, and saves nothing.
    #[test]
    fn rate_real_library() {
        if std::env::var("TRUSS_TEST_RATE").is_err() {
            return;
        }
        #[derive(serde::Deserialize)]
        struct Charts {
            charts: Vec<Arc<LocalChart>>,
        }
        let path = crate::settings::cache_dir().unwrap().join("library.msgpack");
        let c: Charts = rmp_serde::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let start = std::time::Instant::now();
        let mut counts = std::collections::BTreeMap::new();
        let mut crashed = Vec::new();
        std::thread::scope(|s| {
            let threads: Vec<_> = c
                .charts
                .chunks(c.charts.len().div_ceil(THREADS).max(1))
                .map(|part| {
                    s.spawn(move || {
                        part.iter()
                            .map(|c| {
                                std::panic::catch_unwind(|| rated(c).and_then(|t| t.into_iter().find(|x| x.instrument == "guitar")).map(|x| x.tier))
                                    .map_err(|_| c.path.clone())
                            })
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            for r in threads.into_iter().flat_map(|t| t.join().unwrap()) {
                match r {
                    Ok(t) => *counts.entry(t).or_insert(0) += 1,
                    Err(p) => crashed.push(p),
                }
            }
        });
        println!("RATED in {:?}: {counts:?}", start.elapsed());
        println!("CRASHED {}: {crashed:?}", crashed.len());
    }
}

#[cfg(test)]
mod local_study {
    use super::*;

    /// Not a check: rates the whole real library in memory (saves nothing) and shows how many of
    /// a kept player's unrated Expert scores it rates. TRUSS_LOCAL_STUDY=<player id>.
    #[test]
    #[ignore]
    fn unrated_scores_rated_locally() {
        let id = std::env::var("TRUSS_LOCAL_STUDY").unwrap();
        #[derive(serde::Deserialize)]
        struct Charts {
            charts: Vec<Arc<LocalChart>>,
        }
        let dir = crate::settings::cache_dir().unwrap();
        let c: Charts = rmp_serde::from_slice(&std::fs::read(dir.join("library.msgpack")).unwrap()).unwrap();
        let start = std::time::Instant::now();
        let all: Vec<TrackRating> = std::thread::scope(|s| {
            let threads: Vec<_> = c
                .charts
                .chunks(c.charts.len().div_ceil(THREADS).max(1))
                .map(|part| s.spawn(move || part.iter().filter_map(|c| std::panic::catch_unwind(|| rated(c)).ok().flatten()).flatten().collect::<Vec<_>>()))
                .collect();
            threads.into_iter().flat_map(|t| t.join().unwrap()).collect()
        });
        println!("RATED {} tracks from {} charts in {:?}", all.len(), c.charts.len(), start.elapsed());
        let local: HashMap<String, TrackRating> = all.into_iter().map(|t| (t.hash.clone(), t)).collect();
        let p: crate::players::Player = serde_json::from_slice(&std::fs::read(dir.join("players").join(format!("{id}.json"))).unwrap()).unwrap();
        for (label, r) in [("bundled", crate::players::Ratings::bundled()), ("with local", crate::players::Ratings::bundled().with_local(local))] {
            let v = crate::players::build_stats(&p, &r);
            println!("{label}: matched {} of {} (local {}), skill {:?}", v["match"]["matched"], v["match"]["ratable"], v["match"]["local"], v["skill"]["best"]);
        }
    }
}
