//! The scores Clone Hero keeps on this computer (scoredata.bin and scoresext.bin), for the
//! Library page beside the ones on its leaderboard server (`scores`): plays made offline, or
//! from before the leaderboards, are only here. The files name a chart by the MD5 of its notes
//! file, so the library's are worked out once, in the background, and kept. The game's files
//! are only read.

use crate::library::{LocalChart, lower_priority};
use crate::scores::Best;
use md5::{Digest, Md5};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

type Md5Sum = [u8; 16];

/// What the game keeps about one chart.
#[derive(Debug, Clone, Default)]
pub struct Chart {
    /// The best play on each instrument.
    pub best: Vec<Best>,
    /// Times played, on any instrument.
    pub plays: u32,
    /// The MD5 of its notes file, as the game's results write it.
    pub notes: String,
}

/// The library's charts, by `chart_hash`: also those not played, with just their `notes`.
pub type LocalScores = HashMap<String, Chart>;

/// The score files as they were when read (path, size, modified time).
pub type Stamp = Vec<(PathBuf, u64, Option<std::time::SystemTime>)>;

/// Reads the numbers of a score file in order; None past its end.
struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (head, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*head)
    }
    fn u8(&mut self) -> Option<u8> {
        self.take::<1>().map(|b| b[0])
    }
    fn u16(&mut self) -> Option<u16> {
        self.take().map(u16::from_le_bytes)
    }
    fn u32(&mut self) -> Option<u32> {
        self.take().map(u32::from_le_bytes)
    }
}

/// The game's instrument numbers, as the leaderboards name them. Others (8 is the whole band's
/// score together) aren't one player's play of a part.
fn instrument(n: u16) -> Option<&'static str> {
    Some(match n {
        0 => "guitar",
        1 => "bass",
        2 => "rhythm",
        3 => "guitarcoop",
        4 => "guitarghl",
        5 => "bassghl",
        6 => "drums",
        7 => "keys",
        _ => return None,
    })
}

/// scoresext.bin: whether each play was perfect, and its score as the leaderboards count it
/// (0 for plays older than that).
fn parse_ext(bytes: &[u8]) -> Option<HashMap<(Md5Sum, u16), (bool, u32)>> {
    let mut r = Reader(bytes);
    let (_version, charts) = (r.u32()?, r.u32()?);
    let mut out = HashMap::new();
    for _ in 0..charts {
        let id = r.take::<16>()?;
        for _ in 0..r.u8()? {
            let (inst, perfect, score) = (r.u16()?, r.u8()? != 0, r.u32()?);
            r.u32()?;
            out.insert((id, inst), (perfect, score));
        }
    }
    r.0.is_empty().then_some(out)
}

/// scoredata.bin: every chart played, how often, and the best play on each instrument. None when it isn't
/// laid out as expected (a newer game's, or half written).
fn parse(bytes: &[u8], ext: &HashMap<(Md5Sum, u16), (bool, u32)>) -> Option<HashMap<Md5Sum, Chart>> {
    let mut r = Reader(bytes);
    let (_version, charts) = (r.u32()?, r.u32()?);
    let mut out: HashMap<Md5Sum, Chart> = HashMap::new();
    for _ in 0..charts {
        let id = r.take::<16>()?;
        let parts = r.u8()?;
        let [a, b, c] = r.take::<3>()?;
        let chart = out.entry(id).or_default();
        chart.plays = u32::from_le_bytes([a, b, c, 0]);
        for _ in 0..parts {
            let inst = r.u16()?;
            let (difficulty, percent, fc) = (r.u8()?, r.u8()?, r.u8()? != 0);
            let speed = u32::from(r.u16()?);
            let stars = r.u8()?;
            let (_modifiers, score) = (r.u32()?, r.u32()?);
            let Some(instrument) = instrument(inst) else { continue };
            let Some(difficulty) = ["easy", "medium", "hard", "expert"].get(usize::from(difficulty)) else { continue };
            // Slowed-down plays aren't counted, as with the server's.
            if speed < 100 {
                continue;
            }
            let (perfect, online_score) = ext.get(&(id, inst)).copied().unwrap_or_default();
            chart.best.push(Best {
                instrument: instrument.into(),
                difficulty: (*difficulty).into(),
                speed,
                stars,
                is_fc: fc,
                is_pfc: fc && perfect,
                total_score: u64::from(if online_score > 0 { online_score } else { score }),
                accuracy: percent.to_string(),
                file_score: u64::from(score),
                ..Default::default()
            });
        }
    }
    r.0.is_empty().then_some(out)
}

/// Where the game keeps its scores: in its own folder (GameData) or, from older versions, its
/// folder in AppData.
fn folders() -> Vec<PathBuf> {
    crate::ch_sprites::find_install().map(|d| d.join("GameData")).into_iter().chain(crate::scores::game_data_dir()).collect()
}

fn stamp(folders: &[PathBuf]) -> Stamp {
    folders
        .iter()
        .flat_map(|d| [d.join("scoredata.bin"), d.join("scoresext.bin")])
        .filter_map(|p| std::fs::metadata(&p).ok().map(|m| (p, m.len(), m.modified().ok())))
        .collect()
}

/// Every play in the folders' score files, by the chart's MD5. None when a file couldn't be
/// made sense of.
fn read_files(folders: &[PathBuf]) -> Option<HashMap<Md5Sum, Chart>> {
    let mut all: HashMap<Md5Sum, Chart> = HashMap::new();
    for d in folders {
        let Ok(bytes) = std::fs::read(d.join("scoredata.bin")) else { continue };
        let ext = std::fs::read(d.join("scoresext.bin")).ok().and_then(|b| parse_ext(&b)).unwrap_or_default();
        for (id, chart) in parse(&bytes, &ext)? {
            let c = all.entry(id).or_default();
            c.best.extend(chart.best);
            // The game copied its older folder's scores into the newer one, counts included.
            c.plays = c.plays.max(chart.plays);
        }
    }
    Some(all)
}

/// An MD5 as the game's results write it: in capitals.
fn text(id: Md5Sum) -> String {
    id.iter().map(|b| format!("{b:02X}")).collect()
}

/// `notes_md5`, that way.
pub fn notes_md5_text(c: &LocalChart) -> Option<String> {
    notes_md5(c).map(text)
}

/// The MD5 of a chart's notes file.
fn notes_md5(c: &LocalChart) -> Option<Md5Sum> {
    let name = c.chart_file.as_ref()?;
    let bytes = if c.is_sng() {
        let index = crate::sng::read_index(&c.path).ok()?;
        let entry = index.files.iter().find(|f| &f.name == name)?;
        crate::sng::read_entry(&c.path, &index, entry).ok()?
    } else {
        std::fs::read(c.path.join(name)).ok()?
    };
    Some(Md5::digest(&bytes).into())
}

/// The library's MD5s by `chart_hash`, from the kept ones in `cache` and the files of any new
/// charts.
fn library_md5s(charts: &[Arc<LocalChart>], cache: Option<&Path>) -> HashMap<String, Md5Sum> {
    let kept: HashMap<String, Md5Sum> = cache.and_then(|p| std::fs::read(p).ok()).and_then(|b| rmp_serde::from_slice(&b).ok()).unwrap_or_default();
    let had = kept.len();
    let by_hash: HashMap<&String, &Arc<LocalChart>> = charts.iter().filter_map(|c| Some((c.chart_hash.as_ref()?, c))).collect();
    let mut all: HashMap<String, Md5Sum> = kept.into_iter().filter(|(h, _)| by_hash.contains_key(h)).collect();
    let todo: Vec<(&String, &Arc<LocalChart>)> = by_hash.into_iter().filter(|(h, _)| !all.contains_key(*h)).collect();
    if todo.is_empty() && all.len() == had {
        return all;
    }
    let progress = &crate::progress::LIBRARY.start(todo.len());
    let fresh: Vec<(String, Md5Sum)> = std::thread::scope(|s| {
        let threads: Vec<_> = todo
            .chunks(todo.len().div_ceil(4).max(1))
            .map(|part| {
                s.spawn(move || {
                    lower_priority();
                    let md5 = |c: &LocalChart| {
                        let id = notes_md5(c);
                        progress.one();
                        id
                    };
                    part.iter().filter_map(|(h, c)| Some(((*h).clone(), md5(c)?))).collect::<Vec<_>>()
                })
            })
            .collect();
        threads.into_iter().filter_map(|t| t.join().ok()).flatten().collect()
    });
    all.extend(fresh);
    if let Some(p) = cache
        && let Ok(b) = rmp_serde::to_vec(&all)
    {
        let _ = p.parent().map(std::fs::create_dir_all);
        let tmp = p.with_extension("msgpack.tmp");
        if std::fs::write(&tmp, b).is_ok() {
            let _ = std::fs::rename(&tmp, p);
        }
    }
    all
}

/// `library_md5s` with the ones kept in Truss's cache. One at a time, so a second caller finds
/// what the first one read.
fn kept_md5s(charts: &[Arc<LocalChart>]) -> HashMap<String, Md5Sum> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    library_md5s(charts, crate::settings::cache_dir().map(|d| d.join("notes-md5.msgpack")).as_deref())
}

/// The MD5 of each library chart's notes file, by `chart_hash`, as the game's results write them.
pub fn library_notes(charts: &[Arc<LocalChart>]) -> HashMap<String, String> {
    kept_md5s(charts).into_iter().map(|(h, id)| (h, text(id))).collect()
}

/// Your local plays of the library's charts. `last` is the files' stamp when these charts' were
/// last read: None when nothing changed since, or a file can't be read right now.
pub async fn read(charts: Vec<Arc<LocalChart>>, last: Option<Stamp>) -> Option<(Stamp, Arc<LocalScores>)> {
    tokio::task::spawn_blocking(move || {
        let folders = folders();
        let now = stamp(&folders);
        if last.as_ref() == Some(&now) {
            return None;
        }
        let plays = read_files(&folders)?;
        if plays.is_empty() {
            return Some((now, Arc::default()));
        }
        let known = |id| Chart { notes: text(id), ..plays.get(&id).cloned().unwrap_or_default() };
        let scores = kept_md5s(&charts).into_iter().map(|(h, id)| (h, known(id))).collect();
        Some((now, Arc::new(scores)))
    })
    .await
    .ok()
    .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: Md5Sum = [7; 16];

    /// (instrument, difficulty, percent, full combo, speed, score)
    type Play = (u16, u8, u8, u8, u16, u32);

    fn data(plays: &[Play]) -> Vec<u8> {
        let mut b = [20211009u32.to_le_bytes(), 1u32.to_le_bytes()].concat();
        b.extend(ID);
        b.extend([plays.len() as u8, 3, 0, 0]);
        for (inst, diff, percent, fc, speed, score) in plays {
            b.extend(inst.to_le_bytes());
            b.extend([*diff, *percent, *fc]);
            b.extend(speed.to_le_bytes());
            b.push(6);
            b.extend(1u32.to_le_bytes());
            b.extend(score.to_le_bytes());
        }
        b
    }

    fn ext(inst: u16, perfect: u8, score: u32) -> Vec<u8> {
        let mut b = [20251011u32.to_le_bytes(), 1u32.to_le_bytes()].concat();
        b.extend(ID);
        b.push(1);
        b.extend(inst.to_le_bytes());
        b.push(perfect);
        b.extend(score.to_le_bytes());
        b.extend([0; 4]);
        b
    }

    #[test]
    fn reads_the_games_files() {
        // A full combo on guitar, a band score, and a slowed-down play of bass.
        let d = data(&[(0, 3, 100, 1, 130, 237640), (8, 3, 80, 0, 100, 999999), (1, 3, 100, 1, 75, 500)]);
        let e = parse_ext(&ext(0, 1, 238230)).unwrap();
        let all = parse(&d, &e).unwrap();
        assert_eq!(all[&ID].plays, 3);
        let [b] = all[&ID].best.as_slice() else { panic!("{all:?}") };
        assert_eq!((b.instrument.as_str(), b.difficulty.as_str(), b.speed, b.stars), ("guitar", "expert", 130, 6));
        assert_eq!((b.is_fc, b.is_pfc, b.total_score, b.accuracy.as_str()), (true, true, 238230, "100"));
        // Without the newer file: the score from this one, and not known to be perfect.
        let old = &parse(&d, &HashMap::new()).unwrap()[&ID].best[0];
        assert_eq!((old.is_fc, old.is_pfc, old.total_score), (true, false, 237640));
        // Cut short, or with more than expected: not guessed at.
        assert!(parse(&d[..d.len() - 1], &e).is_none());
        assert!(parse(&[d.as_slice(), &[0]].concat(), &e).is_none());
        assert!(parse(b"", &e).is_none() && parse_ext(b"abc").is_none());
    }

    #[test]
    fn matches_library_charts_by_their_notes_and_keeps_the_md5s() {
        let dir = crate::test_dir().join(format!("truss-local-scores-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("notes.chart"), "abc").unwrap();
        let mut c = crate::library::test_chart("Band", "Song", 1);
        c.path = dir.clone();
        c.chart_file = Some("notes.chart".into());
        c.chart_hash = Some("h1".into());
        let charts = [Arc::new(c)];
        let cache = dir.join("cache").join("md5.msgpack");
        // MD5("abc"), from RFC 1321.
        let want: Md5Sum = [0x90, 0x01, 0x50, 0x98, 0x3c, 0xd2, 0x4f, 0xb0, 0xd6, 0x96, 0x3f, 0x7d, 0x28, 0xe1, 0x7f, 0x72];
        assert_eq!(library_md5s(&charts, Some(&cache)), HashMap::from([("h1".to_string(), want)]));
        // Kept: the file isn't read again, and a chart that's gone is forgotten.
        std::fs::write(dir.join("notes.chart"), "different").unwrap();
        assert_eq!(library_md5s(&charts, Some(&cache))["h1"], want);
        assert!(library_md5s(&[], Some(&cache)).is_empty());
        assert_ne!(library_md5s(&charts, Some(&cache))["h1"], want);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Not a check: this computer's real scores on its real library (only reads; the MD5s are
    /// kept under TRUSS_CACHE_DIR, which must have library.msgpack). TRUSS_LOCAL_SCORES_ID=<id>
    #[test]
    #[ignore]
    fn real_scores() {
        #[derive(serde::Deserialize)]
        struct Charts {
            charts: Vec<Arc<LocalChart>>,
        }
        let cache = PathBuf::from(std::env::var_os("TRUSS_CACHE_DIR").unwrap());
        let c: Charts = rmp_serde::from_slice(&std::fs::read(cache.join("library.msgpack")).unwrap()).unwrap();
        let folders = folders();
        let plays = read_files(&folders).unwrap();
        println!("{folders:?}: {} charts played", plays.len());
        let t = std::time::Instant::now();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (stamp, local) = rt.block_on(read(c.charts.clone(), None)).unwrap();
        println!("{} library charts matched in {:?}", local.len(), t.elapsed());
        let t = std::time::Instant::now();
        assert!(rt.block_on(read(c.charts.clone(), Some(stamp))).is_none());
        rt.block_on(read(c.charts.clone(), None)).unwrap();
        println!("again in {:?}", t.elapsed());
        let web = std::env::var("TRUSS_LOCAL_SCORES_ID").ok().and_then(|i| crate::scores::kept(i.parse().unwrap())).unwrap_or_default();
        let count = |f: &dyn Fn(&LocalChart) -> Option<Best>| {
            let b: Vec<Best> = c.charts.iter().filter_map(|c| f(c)).collect();
            (b.len(), b.iter().filter(|b| b.is_fc).count(), b.iter().filter(|b| b.near_fc(5)).count())
        };
        println!("website: (played, FCs, near FCs) {:?}", count(&|c| web.best(&c.artist, &c.name, &c.charter).cloned()));
        println!("both:    {:?}", count(&|c| crate::scores::with_local(web.best(&c.artist, &c.name, &c.charter), c.chart_hash.as_ref().and_then(|h| local.get(h)).map_or(&[], |l| l.best.as_slice()))));
        println!("sng charts: {}, matched {}", c.charts.iter().filter(|c| c.is_sng()).count(), c.charts.iter().filter(|c| c.is_sng() && c.chart_hash.as_ref().is_some_and(|h| local.contains_key(h))).count());
    }
}
