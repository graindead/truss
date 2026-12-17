//! Most played: how often, and for how long, a player has played each song, from every run
//! they've submitted. Clone Hero's server lists runs newest first, so after the first time only
//! the new ones are read; what they add up to is kept.

use super::{fetch, stats};
use futures::SinkExt;
use futures::channel::mpsc::Sender;
use open_chl_api::Score;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Mutex;

/// Songs listed, longest played first.
const LISTED: usize = 200;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Song {
    name: String,
    artist: String,
    charter: String,
    runs: u32,
    /// How long the runs took together, at the speeds they were played (ms).
    ms: u64,
    url: Option<String>,
}

/// All of a player's runs, added up.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Played {
    /// When it was done (RFC 3339).
    pub checked_at: String,
    /// The newest run counted.
    newest: u64,
    runs: u64,
    /// By the server's hash of the song.
    songs: HashMap<String, Song>,
}

impl Played {
    /// Counts some runs. The newest one's names and page are the ones shown.
    fn add(&mut self, runs: &[Score]) {
        for s in runs {
            let new = s.score_id >= self.newest;
            self.newest = self.newest.max(s.score_id);
            self.runs += 1;
            let song = self.songs.entry(s.song_hash.clone()).or_default();
            song.runs += 1;
            song.ms += stats::run_ms(s);
            if new || song.name.is_empty() {
                (song.name, song.artist, song.charter) = (stats::shown_name(&s.name), stats::shown_name(&s.artist), stats::shown_name(&s.charter));
                song.url = stats::link(s);
            }
        }
    }
}

/// Added-up runs, ready to show.
#[derive(Debug, Clone)]
pub struct Shown {
    pub checked_at: String,
    pub runs: u64,
    pub songs: usize,
    pub ms: u64,
    pub rows: Vec<Value>,
}

/// A row of the list, as the Stats page's tables take them.
pub fn row(name: &str, artist: &str, charter: &str, url: Option<&str>, runs: u64, ms: Option<u64>) -> Value {
    let by = [artist, charter].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("  ·  ");
    json!({ "name": name, "artist": by, "difficulty": "expert", "url": url, "plays": runs, "time": ms })
}

fn shown(p: &Played) -> Shown {
    let mut songs: Vec<&Song> = p.songs.values().collect();
    songs.sort_by(|a, b| b.ms.cmp(&a.ms).then(b.runs.cmp(&a.runs)).then_with(|| a.name.cmp(&b.name)));
    let rows = songs.iter().take(LISTED).map(|s| row(&s.name, &s.artist, &s.charter, s.url.as_deref(), s.runs.into(), Some(s.ms))).collect();
    Shown { checked_at: p.checked_at.clone(), runs: p.runs, songs: songs.len(), ms: songs.iter().map(|s| s.ms).sum(), rows }
}

#[derive(Debug, Clone)]
pub enum Event {
    /// Pages read, and how many there are.
    Progress(u32, u32),
    Done(Result<Shown, String>),
}

/// The kept runs with the new ones (`rows`, newest first, some maybe counted already), if
/// together they're exactly the `total` the server counts.
fn caught_up(kept: &Played, rows: &[Score], total: u64) -> Option<Played> {
    let new = rows.iter().position(|s| s.score_id <= kept.newest)?;
    let mut all = kept.clone();
    all.add(&rows[..new]);
    (all.runs == total).then_some(all)
}

async fn read_runs(id: u64, progress: impl Fn(u32, u32)) -> Result<Played, String> {
    let f = fetch::fetcher()?;
    let mut kept: Option<Played> = f.cached_played(id).await.filter(|p| p.newest > 0);
    let started = chrono::Utc::now().to_rfc3339();
    let (mut rows, mut seen) = (Vec::new(), std::collections::HashSet::new());
    let mut page = 1;
    let mut all = loop {
        let p = f.runs_page(id, page).await?;
        progress(page, p.total_count.div_ceil(u64::from(p.page_size.max(1))) as u32);
        let last = p.is_last_page() || page >= fetch::MAX_PAGES;
        // A run submitted while we page shifts rows onto the next page.
        rows.extend(p.scores.into_iter().filter(|s| seen.insert(s.score_id)));
        if let Some(k) = kept.as_ref().filter(|k| rows.last().is_some_and(|s: &Score| s.score_id <= k.newest)) {
            match caught_up(k, &rows, p.total_count) {
                Some(all) => break all,
                // They don't add up (a run removed, say): count them all again.
                None => kept = None,
            }
        }
        if last {
            let mut all = Played::default();
            all.add(&rows);
            break all;
        }
        page += 1;
    };
    all.checked_at = started;
    // A failed save only means reading them again next time.
    let _ = f.save_played(id, &all).await;
    Ok(all)
}

/// Reads the runs of player `id` that aren't counted yet, or all of them the first time.
pub fn find(id: u64) -> impl futures::Stream<Item = Event> {
    iced::stream::channel(16, async move |mut tx: Sender<Event>| {
        let progress = Mutex::new(tx.clone());
        let r = read_runs(id, |page, pages| {
            if let Ok(mut tx) = progress.lock() {
                let _ = tx.try_send(Event::Progress(page, pages));
            }
        })
        .await;
        let _ = tx.send(Event::Done(r.map(|p| shown(&p)))).await;
    })
}

/// What was added up last time for player `id`, if it was.
pub async fn kept(id: u64) -> Option<Shown> {
    fetch::fetcher().ok()?.cached_played(id).await.map(|p| shown(&p))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(id: u64, song: &str, secs: u64, speed: u32) -> Score {
        Score { score_id: id, song_hash: song.into(), name: format!("<b>{song}</b>"), artist: "Band".into(), duration: secs * 1000, speed, ..Default::default() }
    }

    #[test]
    fn adds_up_runs_and_lists_the_longest_played_first() {
        let mut p = Played::default();
        p.add(&[run(5, "long", 600, 100), run(4, "short", 60, 100), run(3, "short", 60, 150), run(2, "short", 60, 100)]);
        let s = shown(&p);
        assert_eq!((s.runs, s.songs, s.ms), (4, 2, 760_000));
        let rows: Vec<_> = s.rows.iter().map(|r| (r["name"].as_str().unwrap(), r["plays"].as_u64().unwrap(), r["time"].as_u64().unwrap())).collect();
        // The run at 150% took two thirds as long.
        assert_eq!(rows, [("long", 1, 600_000), ("short", 3, 160_000)]);
    }

    #[test]
    fn only_new_runs_are_added_to_the_kept_ones() {
        let mut kept = Played::default();
        kept.add(&[run(3, "a", 60, 100), run(2, "b", 60, 100)]);
        let page = [run(5, "c", 60, 100), run(4, "a", 60, 100), run(3, "a", 60, 100), run(2, "b", 60, 100)];
        let all = caught_up(&kept, &page, 4).unwrap();
        assert_eq!((all.runs, all.newest, all.songs["a"].runs), (4, 5, 2));
        // Not the server's count (a run was removed): not trusted.
        assert_eq!(caught_up(&kept, &page, 3), None);
        // Nothing kept reached yet.
        assert_eq!(caught_up(&kept, &page[..2], 4), None);
        // Nothing new.
        assert_eq!(caught_up(&kept, &page[2..], 2), Some(kept));
    }
}
