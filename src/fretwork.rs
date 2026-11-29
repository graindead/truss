//! Fretwork difficulty ratings, from the fretwork-rs crate: a port of the scoring in Fretwork
//! by Staycation (github.com/Staycation44/fretwork, MIT; formulas v3, see its Methodology.md).
//! This module hands the crate the notes Truss has already read and keeps the rating Truss
//! saves; it never writes to song files.
//!
//! A 1 s window slides over the Expert chart in 250 ms steps, measuring note rate and how much
//! the hand moves. Peak, average and median combine into a score `d`, which maps to a 0–6 tier
//! calibrated against official tiers (`remap`) and an open-ended log tier (`tier`).

use crate::chart::{Track, nf, nt};
use fretwork_rs::{Drums, Hit, Instrument, lanes};

pub(crate) use fretwork_rs::{STEP_MS, d_at_speed};

#[derive(Debug, Clone, Copy, PartialEq, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Rating {
    /// Fretwork's difficulty score.
    pub d: f64,
    /// 0–6, spread like official tiers.
    pub remap: u8,
    /// Open-ended (very hard charts go past 6).
    pub tier: u32,
    /// Average hand movement per second: fret changes (5-fret) or newly struck pads (drums).
    pub movement: f64,
    /// How much the note rate swings over the song (Fretwork's coefficient of variation of
    /// notes or hits per second): low for an even chart, high for one with spikes.
    pub spread: f64,
    /// Drums: average single-pedal kicks per second.
    pub kicks: Option<f64>,
    /// Drums: the open-ended tier counting double-kick notes too (when the chart has any).
    pub tier_2x: Option<u32>,
    /// Average notes per second (a chord is one), or none if rated before this was kept.
    pub nps: Option<f64>,
    /// Shares (0 to 1) of the notes that are strummed, tapped, and chords (drums: two pads hit
    /// at once; nothing is strummed or tapped). Truss's own, not Fretwork's.
    pub strums: f64,
    pub taps: f64,
    pub chords: f64,
}

impl Rating {
    fn from_fretwork(r: fretwork_rs::Rating, strums: f64, taps: f64, chords: f64) -> Self {
        Self {
            d: r.d,
            remap: r.remap,
            tier: r.tier,
            movement: r.movement,
            spread: r.spread,
            kicks: r.kicks,
            tier_2x: r.tier_2x,
            nps: Some(r.nps),
            strums,
            taps,
            chords,
        }
    }
}

/// The open-ended tier for a score (drums have their own scale).
pub(crate) fn tier_for(drums: bool, d: f64) -> u32 {
    fretwork_rs::tier(if drums { Instrument::Drums } else { Instrument::Guitar }, d)
}

/// Rates one instrument's Expert track. `None` for instruments Fretwork doesn't rate
/// (6-fret, vocals) or tracks with no notes.
pub fn rate(instrument: &str, expert: &Track) -> Option<Rating> {
    let inst = Instrument::from_name(instrument)?;
    if inst.is_drums() {
        let d = drums(expert);
        let r = fretwork_rs::rate_drums(&d.as_drums())?;
        let chords = d.hands.iter().filter(|h| h.lanes.count_ones() > 1).count() as f64 / d.hands.len() as f64;
        Some(Rating::from_fretwork(r, 0.0, 0.0, chords))
    } else {
        let f = frets(expert);
        let r = fretwork_rs::rate_frets(inst, &f.notes)?;
        let share = |n: usize| n as f64 / f.notes.len() as f64;
        let chords = f.notes.iter().filter(|h| h.lanes.count_ones() > 1).count();
        Some(Rating::from_fretwork(r, share(f.strums), share(f.taps), share(chords)))
    }
}

/// A 5-fret track as Fretwork's note stream (one entry per chord/note: its time and fret mask,
/// bits 0-4 GRYBO, bit 7 open), plus how many are strummed and tapped.
pub(crate) struct Frets {
    pub notes: Vec<Hit>,
    pub strums: usize,
    pub taps: usize,
}

pub(crate) fn frets(t: &Track) -> Frets {
    let mut f = Frets { notes: Vec::new(), strums: 0, taps: 0 };
    for g in &t.note_groups {
        let mut m = 0u8;
        for n in g {
            m |= match n.ty {
                nt::OPEN => lanes::OPEN,
                ty @ nt::GREEN..=nt::ORANGE => 1 << (ty - nt::GREEN),
                _ => 0,
            };
        }
        if m != 0 {
            f.notes.push(Hit::new(g[0].ms, m));
            f.strums += (g[0].flags & nf::STRUM != 0) as usize;
            f.taps += (g[0].flags & nf::TAP != 0) as usize;
        }
    }
    f
}

/// A drum track as Fretwork's streams. Hands: lane mask per hit (red, yellow, blue, green).
/// Kicks: single-pedal kicks and double-kick notes (2x pedal) marked apart, since Fretwork
/// anchors its tiers to the single-pedal reading. Roll lanes as (start, end) ms.
pub(crate) struct DrumNotes {
    pub hands: Vec<Hit>,
    pub kicks: Vec<Hit>,
    pub rolls: Vec<(f64, f64)>,
}

impl DrumNotes {
    pub fn as_drums(&self) -> Drums<'_> {
        Drums { hands: &self.hands, kicks: &self.kicks, rolls: &self.rolls }
    }
}

pub(crate) fn drums(t: &Track) -> DrumNotes {
    let mut d = DrumNotes {
        hands: Vec::new(),
        kicks: Vec::new(),
        rolls: t.flex.iter().map(|(s, _)| (s.ms, s.ms + s.ms_length)).collect(),
    };
    for g in &t.note_groups {
        let (mut m, mut kick) = (0u8, 0u8);
        for n in g {
            match n.ty {
                nt::KICK if n.flags & nf::DOUBLE_KICK == 0 => kick |= lanes::KICK,
                nt::KICK => kick |= lanes::KICK_2X,
                ty @ nt::RED_DRUM..=nt::GREEN_DRUM => m |= 1 << (ty - nt::RED_DRUM),
                _ => {}
            }
        }
        if m != 0 {
            d.hands.push(Hit::new(g[0].ms, m));
        }
        if kick != 0 {
            d.kicks.push(Hit::new(g[0].ms, kick));
        }
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TRUSS_TEST_FRETWORK_DIRS=<dir>|<dir>...: print ratings of chart folders (read only).
    #[test]
    fn rate_real_folders() {
        let Ok(dirs) = std::env::var("TRUSS_TEST_FRETWORK_DIRS") else { return };
        for dir in dirs.split('|') {
            let cp = crate::trackhash::hash_files(&crate::trackhash::chart_files(std::path::Path::new(dir)), None).unwrap();
            let name = std::path::Path::new(dir).file_name().unwrap().to_string_lossy().to_string();
            for (i, r) in cp.ratings {
                println!("{name} | {i}: {r:?}");
            }
            for (i, c) in cp.curves {
                for (s, v) in &c.series {
                    println!("{name} | {i} curve {s}: {} samples, sum {:.9}", v.len(), v.iter().sum::<f64>());
                }
            }
        }
    }

    /// TRUSS_TEST_FRETWORK_ROOT=<folder>: rate up to 400 chart folders under it (read only) and
    /// print the spread of the new numbers, for choosing filter cut-offs.
    #[test]
    fn sample_distribution() {
        let Ok(root) = std::env::var("TRUSS_TEST_FRETWORK_ROOT") else { return };
        fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            let Ok(rd) = std::fs::read_dir(dir) else { return };
            let mut has_chart = false;
            let mut subs = Vec::new();
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_ascii_lowercase();
                if n == "notes.chart" || n == "notes.mid" {
                    has_chart = true;
                } else if e.file_type().is_ok_and(|t| t.is_dir()) {
                    subs.push(e.path());
                }
            }
            if has_chart {
                out.push(dir.to_path_buf());
            }
            for s in subs {
                if out.len() < 400 {
                    walk(&s, out);
                }
            }
        }
        let mut dirs = Vec::new();
        walk(std::path::Path::new(&root), &mut dirs);
        let mut by: std::collections::BTreeMap<String, Vec<Rating>> = Default::default();
        for d in dirs.iter().take(400) {
            if let Ok(cp) = crate::trackhash::hash_files(&crate::trackhash::chart_files(d), None) {
                for (i, r) in cp.ratings {
                    by.entry(i).or_default().push(r);
                }
            }
        }
        let pct = |mut v: Vec<f64>| {
            v.sort_by(|a, b| a.total_cmp(b));
            let at = |p: f64| v.get(((v.len() as f64 - 1.0) * p).round() as usize).copied().unwrap_or(0.0);
            format!("p10 {:.2} p33 {:.2} p50 {:.2} p67 {:.2} p90 {:.2}", at(0.1), at(0.33), at(0.5), at(0.67), at(0.9))
        };
        println!("rated {} folders", dirs.len().min(400));
        for (i, rs) in &by {
            println!("{i} (n={}): spread {}", rs.len(), pct(rs.iter().map(|r| r.spread).collect()));
            println!("{i}: movement {}", pct(rs.iter().map(|r| r.movement).collect()));
            if i == "drums" {
                println!("drums: kicks {}", pct(rs.iter().filter_map(|r| r.kicks).collect()));
                let with2x = rs.iter().filter(|r| r.tier_2x.is_some()).count();
                println!("drums: {with2x} with 2x kick; tier vs 2x: {:?}", rs.iter().filter_map(|r| r.tier_2x.map(|t| (r.tier, t))).take(8).collect::<Vec<_>>());
            }
        }
    }

    #[test]
    fn tiers_and_speed() {
        assert_eq!(tier_for(false, 7.0), 0);
        assert_eq!(tier_for(false, 7.101), 1);
        assert_eq!(tier_for(true, 10.115), 1);
        assert_eq!(d_at_speed(10.0, 100), 10.0);
        assert!(d_at_speed(10.0, 150) > 10.0);
    }

    /// The notes Truss reads reach the crate, and Truss's own shares are filled in.
    #[test]
    fn rates_parsed_tracks() {
        let chart = "[Song]
{
  Resolution = 192
}
[SyncTrack]
{
  0 = B 120000
}
            [ExpertSingle]
{
  0 = N 0 0
  192 = N 0 0
  192 = N 1 0
  384 = N 2 0
  384 = N 6 0
  768 = N 7 0
}
            [ExpertDrums]
{
  0 = N 1 0
  0 = N 0 0
  192 = N 2 0
  192 = N 3 0
  384 = N 32 0
}
";
        let parsed = crate::chart::parse_chart_file(chart.as_bytes(), false, &Default::default()).unwrap();
        let expert = |i: &str| parsed.tracks.iter().find(|t| t.instrument == i && t.difficulty == "expert").unwrap();

        let g = rate("guitar", expert("guitar")).unwrap();
        let notes = frets(expert("guitar")).notes;
        assert_eq!(notes.iter().map(|h| h.lanes).collect::<Vec<_>>(), [lanes::GREEN, lanes::GREEN | lanes::RED, lanes::YELLOW, lanes::OPEN]);
        assert_eq!(g, Rating::from_fretwork(fretwork_rs::rate_frets(Instrument::Guitar, &notes).unwrap(), g.strums, 0.25, 0.25));
        assert_eq!(g.nps, Some(2.0)); // 4 notes over 2 s
        assert!(g.strums > 0.0 && g.strums <= 0.75);
        assert_eq!(rate("guitarghl", expert("guitar")), None);

        let d = rate("drums", expert("drums")).unwrap();
        let notes = drums(expert("drums"));
        assert_eq!(notes.kicks.iter().map(|h| h.lanes).collect::<Vec<_>>(), [lanes::KICK, lanes::KICK_2X]);
        assert_eq!(d, Rating::from_fretwork(fretwork_rs::rate_drums(&notes.as_drums()).unwrap(), 0.0, 0.0, 0.5));
        assert!(d.tier_2x.is_some() && d.kicks.is_some());
    }
}
