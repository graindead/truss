//! The most points a chart's part can give, by CHOpt's best Star Power path: shown under the
//! score on a score's card.

use crate::chopt::{self, Difficulty, Instrument, Options, Version};
use crate::leaderboard::Source;
use open_chl_api::Score;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// Modifiers that don't change the notes, or what they're worth.
const HARMLESS: [&str; 10] = [
    "allStrums", "allTaps", "HOPOsToTaps", "strumlessHopos", "noFretGhosting", "droplessSustains", "lightsOut", "brutalMode", "mirrorMode", "precisionMode",
];

/// A modifier as the server names it, from the game's own results.
pub fn modifier(name: &str) -> String {
    let plain = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    HARMLESS.iter().find(|h| plain(h) == plain(name)).map_or(name, |h| h).to_string()
}

/// How CHOpt is asked about the part a score was made on. None for parts it doesn't do (drums,
/// 6 fret), speeds it doesn't, and modifiers that change the notes.
fn options(s: &Score) -> Option<Options> {
    let speed = crate::players::watch::speed(s);
    (speed.is_multiple_of(5) && s.modifiers.iter().all(|m| HARMLESS.contains(&m.as_str()))).then_some(())?;
    Some(Options {
        version: Version::V1_19,
        instrument: match s.instrument.as_str() {
            "guitar" => Instrument::Guitar,
            "guitarcoop" => Instrument::GuitarCoop,
            "bass" => Instrument::Bass,
            "rhythm" => Instrument::Rhythm,
            "keys" => Instrument::Keys,
            _ => return None,
        },
        difficulty: match s.difficulty.as_str() {
            "easy" => Difficulty::Easy,
            "medium" => Difficulty::Medium,
            "hard" => Difficulty::Hard,
            "expert" => Difficulty::Expert,
            _ => return None,
        },
        precision: s.modifiers.iter().any(|m| m == "precisionMode"),
        speed,
        ..Default::default()
    })
}

/// What a best score is kept by: scores on the same part, at the same speed and with the same
/// timing, have the same one.
pub type Key = (String, String, String, u32, bool);

pub fn key(s: &Score) -> Option<Key> {
    // (The chart is found by it.)
    (!s.track_hash.is_empty()).then_some(())?;
    let o = options(s)?;
    Some((s.track_hash.clone(), s.instrument.clone(), s.difficulty.clone(), o.speed, o.precision))
}

/// The best score, from the first of these copies of the chart that it was made on.
pub async fn find(s: Score, sources: Vec<Source>, cancel: Arc<AtomicBool>) -> Option<i64> {
    for src in sources {
        let Ok((files, meta)) = crate::leaderboard::note_files(src).await else { continue };
        let (s, cancel) = (s.clone(), cancel.clone());
        let found = tokio::task::spawn_blocking(move || best(&s, &files, meta.as_deref(), &cancel)).await.ok().flatten();
        if found.is_some() {
            return found;
        }
    }
    None
}

/// The best score on the chart in these files (and a .sng's metadata), if it's the one the
/// score was made on.
fn best(s: &Score, files: &[(String, Vec<u8>)], meta: Option<&[(String, String)]>, cancel: &AtomicBool) -> Option<i64> {
    let opts = options(s)?;
    let wanted = s.track_hash.trim_end_matches('=');
    let tracks = crate::trackhash::hash_tracks(files, meta).ok()?;
    tracks.iter().any(|(i, d, h)| *i == s.instrument && *d == s.difficulty && h.trim_end_matches('=') == wanted).then_some(())?;
    let named = |f: &dyn Fn(&str) -> bool| files.iter().find(|(n, _)| f(&n.to_ascii_lowercase())).map(|(_, b)| b.as_slice());
    let ini = match meta {
        Some(m) => crate::sng::generate_ini(m).into_bytes(),
        None => named(&|n| n == "song.ini").unwrap_or_default().to_vec(),
    };
    let (notes, is_midi) = crate::trackhash::notes_file(files)?;
    let song = chopt::load(notes, is_midi, &ini, opts.version).ok()?;
    chopt::run(song, &opts, cancel).ok().map(|o| i64::from(o.image.total_score))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_for_parts_and_modifiers_chopt_does() {
        let s = Score { track_hash: "h".into(), instrument: "guitar".into(), difficulty: "expert".into(), speed: 150, ..Default::default() };
        let some = |s: &Score| key(s).is_some();
        let with = |m: &str| Score { modifiers: vec![m.into()], ..s.clone() };
        assert!(some(&s) && some(&with("mirrorMode")));
        assert_eq!(options(&with("precisionMode")).map(|o| (o.precision, o.speed)), Some((true, 150)));
        assert_ne!(key(&s), key(&with("precisionMode")));
        assert!(!some(&Score { track_hash: String::new(), ..s.clone() }));
        assert_eq!((modifier("BrutalMode"), modifier("Note Shuffle")), ("brutalMode".into(), "Note Shuffle".into()));
        assert!(!some(&with("noteShuffle")) && !some(&with("modFull")));
        assert!(!some(&Score { instrument: "prodrums".into(), ..s.clone() }));
        assert!(!some(&Score { speed: 101, ..s }));
    }

    #[test]
    fn found_only_on_the_chart_the_score_was_made_on() {
        let chart = "[Song]\n{\n Resolution = 192\n}\n[SyncTrack]\n{\n 0 = TS 4\n 0 = B 120000\n}\n[ExpertSingle]\n{\n 768 = N 0 0\n 960 = N 1 0\n}\n";
        let files = vec![("notes.chart".to_string(), chart.as_bytes().to_vec())];
        let hash = crate::trackhash::hash_tracks(&files, None).unwrap()[0].2.clone();
        let s = Score { track_hash: hash, instrument: "guitar".into(), difficulty: "expert".into(), ..Default::default() };
        let go = AtomicBool::new(false);
        // Two notes, and the 2 points each has for a clean hit.
        assert_eq!(best(&s, &files, None, &go), Some(104));
        assert_eq!(best(&Score { track_hash: "other".into(), ..s.clone() }, &files, None, &go), None);
        assert_eq!(best(&Score { difficulty: "hard".into(), ..s }, &files, None, &go), None);
    }

    /// TRUSS_TEST_CACHE=<Truss's cache folder>, with the players' scores kept in it and the
    /// library: how full combos compare with the best score.
    #[test]
    #[ignore]
    fn compares_with_real_scores() {
        let dir = std::path::PathBuf::from(std::env::var("TRUSS_TEST_CACHE").unwrap());
        let songs = std::path::PathBuf::from(std::env::var("RP_SONGS").unwrap());
        type Rated = std::collections::HashMap<String, Option<Vec<crate::library_fretwork::TrackRating>>>;
        let rated: Rated = rmp_serde::from_slice(&std::fs::read(dir.join("library-ratings.msgpack")).unwrap()).unwrap();
        let lib = crate::library::scan_blocking(&[songs]);
        let paths: std::collections::HashMap<&str, &std::path::Path> = lib.catalog.iter().filter_map(|c| Some((c.chart_hash.as_deref()?, &*c.path))).collect();
        let mut by_track = std::collections::HashMap::new();
        for (h, t) in &rated {
            for t in t.iter().flatten() {
                if let Some(p) = paths.get(h.as_str()) {
                    by_track.insert(t.hash.clone(), *p);
                }
            }
        }
        let mut scores: Vec<Score> = Vec::new();
        for e in std::fs::read_dir(dir.join("players")).unwrap().flatten() {
            let b = std::fs::read(e.path()).unwrap();
            if let Ok(p) = serde_json::from_slice::<crate::players::fetch::Player>(&b) {
                scores.extend(p.scores);
            }
        }
        scores.retain(|s| by_track.contains_key(s.track_hash.trim_end_matches('=')));
        scores.sort_by_key(|s| s.score_id.wrapping_mul(0x9E3779B97F4A7C15));
        let odd = |s: &Score| !s.modifiers.is_empty() || crate::players::watch::speed(s) != 100 || s.instrument != "guitar";
        let mut picks: Vec<Score> = scores.iter().filter(|s| odd(s)).take(250).cloned().collect();
        picks.extend(scores.iter().filter(|s| s.is_fc && !odd(s)).take(700).cloned());
        println!("OP {} usable scores, {} picked", scores.len(), picks.len());
        let next = std::sync::atomic::AtomicUsize::new(0);
        let start = std::time::Instant::now();
        std::thread::scope(|t| {
            for _ in 0..6 {
                t.spawn(|| {
                    while let Some(s) = picks.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                        if start.elapsed().as_secs() > 70 {
                            return;
                        }
                        let t = std::time::Instant::now();
                        let (files, meta) = crate::leaderboard::local_note_files(by_track[s.track_hash.trim_end_matches('=')]).unwrap();
                        let b = best(s, &files, meta.as_deref(), &AtomicBool::new(false));
                        println!("OPS\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}", b.unwrap_or(-1), s.total_score, u8::from(s.is_fc), u8::from(s.is_pfc), s.instrument, s.speed, s.modifiers.join("+"), t.elapsed().as_millis(), s.ghost_score, s.name);
                    }
                });
            }
        });
    }
}
