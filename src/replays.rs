//! Older plays, from the replays Clone Hero's test builds saved (Replays\*.replay). Each holds
//! how many notes were hit in every section, but neither the sections' names nor which chart it
//! was: those come from the library chart with that song and artist whose sections have the same
//! numbers of notes. Plays that fit no chart are left out. The replays are only read.

use crate::library::LocalChart;
use crate::sections::{Detail, Outcome, Play, Plays, Section};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The results come first in a replay, before the notes and the buttons pressed.
const HEAD: u64 = 64 << 10;

#[derive(Debug, PartialEq)]
struct Replay {
    song: String,
    artist: String,
    player: String,
    /// When it was played (ms since 1970).
    at: i64,
    difficulty: &'static str,
    speed: u32,
    /// Notes and hits in each section.
    sections: Vec<(u32, u32)>,
    outcome: Option<Outcome>,
}

/// Reads a replay's results. None unless everything adds up.
fn parse(b: &[u8]) -> Option<Replay> {
    let int = |at: usize| Some(i32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?));
    let mut at = 4;
    // Song, artist, album, genre, year, charter, icon; the length; player, game version.
    let mut texts = Vec::new();
    for n in 0..9 {
        if n == 7 {
            at += 4;
        }
        let len = usize::try_from(int(at)?).ok().filter(|l| *l < 4096)?;
        texts.push(String::from_utf8_lossy(b.get(at + 4..at + 4 + len)?).into_owned());
        at += 4 + len;
    }
    let end = at + b.get(at..)?.windows(4).position(|w| w == b"CHNF")?;
    // Where the section count and the hit total (then the note total) are, in the two layouts.
    let (sections, totals) = [(155, 79), (159, 87)].into_iter().find_map(|(count, totals)| {
        let n = usize::try_from(int(at + count)?).ok().filter(|n| (1..4096).contains(n))?;
        let first = at + count + 4;
        if first + n * 8 + 11 != end {
            return None;
        }
        let pairs: Vec<(u32, u32)> = (0..n)
            .map(|i| Some((u32::try_from(int(first + i * 8)?).ok()?, u32::try_from(int(first + i * 8 + 4)?).ok()?)))
            .collect::<Option<_>>()?;
        let sum = |f: fn(&(u32, u32)) -> u32| pairs.iter().map(|p| i64::from(f(p))).sum::<i64>();
        let adds_up = sum(|p| p.1) == i64::from(int(at + totals)?) && sum(|p| p.0) == i64::from(int(at + totals + 4)?);
        (adds_up && pairs.iter().all(|(notes, hit)| hit <= notes)).then_some((pairs, at + totals))
    })?;
    // Ten numbers before the totals: the score without its bonuses, the solo and clean play
    // bonuses, the longest streak, the last one, extra strums, then what the first is made of.
    let n = |i: usize| int(totals - 40 + i * 4).map(i64::from);
    let outcome = || {
        let (base, notes) = (n(0)?, i64::from(int(totals + 4)?));
        let stars = *b.get(end - 11)?;
        let adds_up = base > 0 && stars <= 7 && n(6)? + n(7)? + n(8)? + n(9)? == base;
        let count = |v: Option<i64>| u32::try_from(v?).ok();
        // After the totals: Star Power phrases hit, and in the song.
        let phrases = (count(n(12))?, count(n(13))?);
        let detail = Detail {
            notes: n(6)?,
            sustains: n(7)?,
            combo: n(8)?,
            sp: n(9)?,
            solo: n(1)?,
            clean: n(2)?,
            phrases,
            streak: count(n(3))?,
            excess: count(n(5))?,
            ..Default::default()
        };
        adds_up.then_some(Outcome { score: base + n(1)? + n(2)?, stars, fc: n(3)? >= notes, pfc: false, detail: Some(detail) })
    };
    let outcome = outcome();
    let mut texts = texts.into_iter();
    Some(Replay {
        song: texts.next()?,
        artist: texts.next()?,
        player: texts.nth(5)?,
        at: i64::from_le_bytes(b.get(at + 30..at + 38)?.try_into().ok()?),
        difficulty: *["easy", "medium", "hard", "expert"].get(usize::try_from(int(at + 17)?).ok()?)?,
        speed: u32::try_from(int(at + 25)?).ok().filter(|s| (1..=1000).contains(s))?,
        sections,
        outcome,
    })
}

/// A chart's part: how many notes are in each section, with its name.
struct Part {
    instrument: &'static str,
    difficulty: &'static str,
    sections: Vec<(String, u32)>,
}

fn parts(path: &Path) -> Vec<Part> {
    let parsed = crate::leaderboard::local_note_files(path).and_then(|(files, ini)| crate::trackhash::parse_files(&files, ini.as_deref()));
    let Ok(p) = parsed else { return Vec::new() };
    if p.sections.is_empty() {
        return Vec::new();
    }
    p.tracks
        .iter()
        .map(|t| {
            let mut sections: Vec<(String, u32)> = p.section_names.iter().map(|n| (n.clone(), 0)).collect();
            for note in t.note_groups.iter().filter_map(|g| g.first()) {
                // Notes before the first section count towards it, as in the game.
                let i = p.sections.partition_point(|s| s.tick <= note.tick).saturating_sub(1);
                if let Some(s) = sections.get_mut(i) {
                    s.1 += 1;
                }
            }
            Part { instrument: t.instrument, difficulty: t.difficulty, sections }
        })
        .collect()
}

/// How well a replay's sections fit a part's: 0 exactly, more for notes on a border counted in
/// the section next to it. None when it's another chart.
fn fit(replay: &[(u32, u32)], part: &[(String, u32)]) -> Option<u32> {
    if replay.len() != part.len() || replay.iter().map(|r| r.0).sum::<u32>() != part.iter().map(|p| p.1).sum::<u32>() {
        return None;
    }
    let (mut a, mut b, mut off) = (0u32, 0u32, 0);
    for (r, p) in replay.iter().zip(part) {
        a += r.0;
        b += p.1;
        let d = a.abs_diff(b);
        if d > 3 {
            return None;
        }
        off += d;
    }
    Some(off)
}

/// The play, named after the best fitting part (its sections that have notes, as the game's own
/// results list them).
fn play(r: &Replay, charts: &[(String, Vec<Part>)]) -> Option<Play> {
    let mut best: Option<(u32, &String, &Part, Vec<Section>)> = None;
    for (md5, parts) in charts {
        for part in parts.iter().filter(|p| p.difficulty == r.difficulty) {
            // Some replays list the sections without notes and some don't.
            let filled = |s: &(String, u32)| s.1 > 0;
            let named: Vec<(String, u32)> =
                if r.sections.len() == part.sections.len() { part.sections.clone() } else { part.sections.iter().filter(|s| filled(s)).cloned().collect() };
            let Some(off) = fit(&r.sections, &named) else { continue };
            if best.as_ref().is_none_or(|b| off < b.0) {
                let sections = r.sections.iter().zip(named).filter(|(n, _)| n.0 > 0).map(|((notes, hit), (name, _))| Section { name, hit: *hit, notes: *notes });
                best = Some((off, md5, part, sections.collect()));
            }
        }
    }
    let (_, md5, part, sections) = best?;
    // As the game's results name them.
    let name = |k: &str| k.chars().take(1).flat_map(char::to_uppercase).chain(k.chars().skip(1)).collect::<String>();
    Some(Play {
        chart: md5.clone(),
        at: chrono::DateTime::from_timestamp_millis(r.at)?.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        player: 0,
        who: r.player.clone(),
        replay: true,
        instrument: name(part.instrument),
        difficulty: name(part.difficulty),
        speed: r.speed,
        sections,
        outcome: r.outcome.clone(),
    })
}

fn plain(s: &str) -> String {
    crate::api::strip_tags(s).trim().to_lowercase()
}

/// Which charts a replay was last compared with, by its file name and size: it isn't looked at
/// again until they change.
type Tried = HashMap<String, u64>;

/// Adds the plays in the game's replays to the kept ones, on a thread of its own (it runs at a
/// low priority). The kept plays, when there were new.
pub async fn import(catalog: Vec<Arc<LocalChart>>) -> Option<Arc<Plays>> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || tx.send(import_now(&catalog)));
    rx.await.ok().flatten()
}

fn import_now(catalog: &[Arc<LocalChart>]) -> Option<Arc<Plays>> {
    crate::library::lower_priority();
    let cache = crate::settings::cache_dir().map(|d| {
        // (From before scores were read too: every replay is read once more.)
        for old in ["replays-tried.msgpack", "replays-read.msgpack"] {
            let _ = std::fs::remove_file(d.join(old));
        }
        d.join("replays-scores.msgpack")
    });
    let mut tried: Tried = cache.as_ref().and_then(|p| std::fs::read(p).ok()).and_then(|b| rmp_serde::from_slice(&b).ok()).unwrap_or_default();
    let before = tried.clone();
    let new = read(&crate::game_time::player_folders(), catalog, &mut tried);
    // Noted only once they're kept, so closing Truss halfway loses none.
    let all = crate::sections::add(new);
    if tried != before
        && let (Some(p), Ok(b)) = (&cache, rmp_serde::to_vec(&tried))
        && let Err(e) = std::fs::write(p, b)
    {
        log::warn!("couldn't note which replays were read: {e}");
    }
    all
}

fn read(folders: &[PathBuf], catalog: &[Arc<LocalChart>], tried: &mut Tried) -> Vec<Play> {
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    for e in folders.iter().filter_map(|d| std::fs::read_dir(d.join("Replays")).ok()).flatten().flatten() {
        let p = e.path();
        if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("replay")) {
            files.push((format!("{} {}", e.file_name().to_string_lossy(), e.metadata().map_or(0, |m| m.len())), p));
        }
    }
    if files.is_empty() {
        return Vec::new();
    }
    let mut by_song: HashMap<(String, String), Vec<&Arc<LocalChart>>> = HashMap::new();
    for c in catalog {
        by_song.entry((plain(&c.name), plain(&c.artist))).or_default().push(c);
    }
    // By song, so each chart's notes are read once however often it was played.
    let mut songs: HashMap<(String, String), Vec<Replay>> = HashMap::new();
    for (key, path) in files {
        let mut head = Vec::new();
        let read = std::fs::File::open(&path).and_then(|f| f.take(HEAD).read_to_end(&mut head));
        let Some(r) = read.ok().and_then(|_| parse(&head)) else { continue };
        let song = (plain(&r.song), plain(&r.artist));
        let Some(charts) = by_song.get(&song) else { continue };
        let mut ids: Vec<_> = charts.iter().map(|c| (&c.path, &c.chart_hash)).collect();
        ids.sort();
        let mut h = std::hash::DefaultHasher::new();
        ids.hash(&mut h);
        if tried.insert(key, h.finish()) != Some(h.finish()) {
            songs.entry(song).or_default().push(r);
        }
    }
    let mut plays = Vec::new();
    for (song, replays) in songs {
        let charts: Vec<(String, Vec<Part>)> =
            by_song[&song].iter().filter_map(|c| Some((crate::local_scores::notes_md5_text(c)?, parts(&c.path)))).collect();
        plays.extend(replays.iter().filter_map(|r| play(r, &charts)));
    }
    plays
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A replay of the given layout: (where the section count is, where the totals are).
    fn replay((count, totals): (usize, usize), pairs: &[(i32, i32)]) -> Vec<u8> {
        let mut b = vec![0; 4];
        let text = |b: &mut Vec<u8>, s: &str| {
            b.extend((s.len() as i32).to_le_bytes());
            b.extend(s.as_bytes());
        };
        for s in ["Song", "Artist", "Album", "Genre", "2012", "Charter", "icon"] {
            text(&mut b, s);
        }
        b.extend(1234i32.to_le_bytes());
        text(&mut b, "nick");
        text(&mut b, "v1");
        let mut h = vec![0u8; count + 4];
        let mut put = |at: usize, v: i32| h[at..at + 4].copy_from_slice(&v.to_le_bytes());
        put(17, 3);
        put(25, 100);
        put(totals, pairs.iter().map(|p| p.1).sum());
        put(totals + 4, pairs.iter().map(|p| p.0).sum());
        put(totals + 8, 3);
        put(totals + 12, 4);
        put(count, pairs.len() as i32);
        // 1,000 (600 + 50 + 300 + 50), a solo bonus of 200 and 30 for clean play; streak 29.
        for (i, v) in [1000, 200, 30, 29, 5, 0, 600, 50, 300, 50].into_iter().enumerate() {
            put(totals - 40 + i * 4, v);
        }
        h[30..38].copy_from_slice(&1_766_861_870_123i64.to_le_bytes());
        b.extend(h);
        b.extend(pairs.iter().flat_map(|p| [p.0.to_le_bytes(), p.1.to_le_bytes()].concat()));
        b.extend([6, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        b.extend(b"CHNF....");
        b
    }

    fn part(counts: &[u32]) -> Vec<(String, u32)> {
        counts.iter().enumerate().map(|(i, n)| (format!("S{i}"), *n)).collect()
    }

    #[test]
    fn reads_both_layouts() {
        for layout in [(155, 79), (159, 87)] {
            let r = parse(&replay(layout, &[(10, 9), (20, 20)])).unwrap();
            assert_eq!((r.song.as_str(), r.player.as_str(), r.difficulty, r.speed), ("Song", "nick", "expert", 100));
            assert_eq!(r.sections, [(10, 9), (20, 20)]);
            let o = r.outcome.unwrap();
            assert_eq!((o.score, o.stars, o.fc), (1230, 6, false));
            let d = o.detail.unwrap();
            assert_eq!((d.notes, d.sustains, d.combo, d.sp, d.solo, d.clean), (600, 50, 300, 50, 200, 30));
            assert_eq!((d.phrases, d.streak, d.excess, d.squeezes), ((3, 4), 29, 0, None));
        }
        // More hits than notes, or cut short.
        assert_eq!(parse(&replay((155, 79), &[(10, 11)])), None);
        let b = replay((155, 79), &[(10, 9)]);
        assert_eq!(parse(&b[..b.len() - 12]), None);
        assert_eq!(parse(&b[..20]), None);
    }

    #[test]
    fn finds_the_chart_that_was_played() {
        let r = parse(&replay((155, 79), &[(10, 9), (0, 0), (20, 20)])).unwrap();
        let chart = |md5: &str, counts: &[u32]| (md5.to_string(), vec![Part { instrument: "guitar", difficulty: "expert", sections: part(counts) }]);
        // The exact one is chosen over one with a note across the border; others don't fit.
        let p = play(&r, &[chart("A", &[9, 0, 21]), chart("B", &[10, 0, 20]), chart("C", &[20, 0, 10]), chart("D", &[10, 20])]).unwrap();
        assert_eq!((p.chart.as_str(), p.instrument.as_str(), p.difficulty.as_str(), p.who.as_str()), ("B", "Guitar", "Expert", "nick"));
        assert_eq!(p.sections.iter().map(|s| (s.name.as_str(), s.hit, s.notes)).collect::<Vec<_>>(), [("S0", 9, 10), ("S2", 20, 20)]);
        assert_eq!(p.at, "2025-12-27T18:57:50.123Z");
        assert!(play(&r, &[chart("A", &[9, 0, 21])]).is_some());
        assert!(play(&r, &[chart("C", &[20, 0, 10]), chart("E", &[10, 0, 21])]).is_none());
    }

    /// This computer's replays against its library: RP_SONGS is the songs folder.
    #[test]
    #[ignore]
    fn reads_my_replays() {
        let lib = crate::library::scan_blocking(&[PathBuf::from(std::env::var("RP_SONGS").unwrap())]);
        let mut tried = Tried::new();
        let t = std::time::Instant::now();
        let folders = crate::game_time::player_folders();
        let plays = read(&folders, &lib.catalog, &mut tried);
        eprintln!("RP {} plays of {} replays in {:.1?}", plays.len(), tried.len(), t.elapsed());
        let songs: std::collections::HashSet<_> = plays.iter().map(|p| &p.chart).collect();
        eprintln!("RP {} charts, {} by nick, {} with misses", songs.len(), plays.iter().filter(|p| p.who == "nick").count(), plays.iter().filter(|p| p.sections.iter().any(|s| s.hit < s.notes)).count());
        let t = std::time::Instant::now();
        assert!(read(&folders, &lib.catalog, &mut tried).is_empty());
        eprintln!("RP again in {:.1?}", t.elapsed());
    }
}
