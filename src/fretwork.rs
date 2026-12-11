//! Fretwork difficulty ratings: a port of the scoring in Fretwork by Staycation
//! (github.com/Staycation44/fretwork, MIT; formulas v3, see its Methodology.md). Only the maths
//! is ported; it runs on notes Truss has already read and never writes to song files.
//!
//! A 1 s window slides over the Expert chart in 250 ms steps, measuring note rate and how much
//! the hand moves. Peak, average and median combine into a score `d`, which maps to a 0–6 tier
//! calibrated against official tiers (`remap`) and an open-ended log tier (`tier`).

use crate::chart::{Track, nf, nt};

pub(crate) const WINDOW_MS: f64 = 1000.0;
pub(crate) const STEP_MS: f64 = 250.0;
const T_REF: f64 = 230.0;
const S_STAM: f64 = 0.20;
pub(crate) const ROLL_CAP_HPS: f64 = 4.0;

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
    /// at once; nothing is strummed or tapped).
    pub strums: f64,
    pub taps: f64,
    pub chords: f64,
}

/// Per-second rate summaries: peak, average over the song, median and spread of active windows.
#[derive(Debug, Default, Clone, Copy)]
struct Stats {
    p: f64,
    a: f64,
    med: f64,
    std: f64,
}

/// Sums `values` (at sorted `times`) over each [start, start + 1 s) window of a grid from 0 to
/// the last event.
pub(crate) fn windowed(times: &[f64], values: &[f64], last: f64) -> Vec<f64> {
    let n = (last / STEP_MS).floor() as usize + 1;
    let mut prefix = Vec::with_capacity(values.len() + 1);
    prefix.push(0.0);
    for v in values {
        prefix.push(prefix.last().unwrap() + v);
    }
    let (mut l, mut r) = (0, 0);
    (0..n)
        .map(|i| {
            let start = i as f64 * STEP_MS;
            while l < times.len() && times[l] < start {
                l += 1;
            }
            r = r.max(l);
            while r < times.len() && times[r] < start + WINDOW_MS {
                r += 1;
            }
            prefix[r] - prefix[l]
        })
        .collect()
}

/// numpy-style median and population standard deviation.
fn median_std(v: &mut [f64]) -> (f64, f64) {
    if v.is_empty() {
        return (0.0, 0.0);
    }
    v.sort_by(|a, b| a.total_cmp(b));
    let n = v.len();
    let med = if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 };
    let mean = v.iter().sum::<f64>() / n as f64;
    let var = v.iter().map(|x| (x - mean) * (x - mean)).sum::<f64>() / n as f64;
    (med, var.sqrt())
}

fn stats(windows: &[f64], total: f64, dur_s: f64, active: &[bool]) -> Stats {
    let mut act: Vec<f64> = windows.iter().zip(active).filter(|(_, a)| **a).map(|(w, _)| *w).collect();
    let (med, std) = median_std(&mut act);
    Stats {
        p: windows.iter().cloned().fold(0.0, f64::max),
        a: if dur_s > 0.0 { total / dur_s } else { 0.0 },
        med,
        std,
    }
}

/// Pseudo-geometric mean of median (guarded by epsilon), average and peak.
fn combo(s: Stats) -> f64 {
    ((s.med + s.a * 0.05) * s.a * s.p).cbrt()
}

fn cv(s: Stats) -> f64 {
    if s.med + s.a > 0.0 { s.std / (s.med + s.a) } else { 0.0 }
}

fn stam(dur_s: f64) -> f64 {
    if dur_s > 0.0 { (dur_s / T_REF).powf(S_STAM) } else { 0.0 }
}

fn remap(d: f64, bins: &[f64; 6]) -> u8 {
    if d <= 0.0 {
        return 0;
    }
    bins.iter().position(|&upper| d <= upper).unwrap_or(6) as u8
}

fn calc_tier(d: f64, base: f64, inc: f64) -> u32 {
    if d < base { 0 } else { ((d / base).ln() / inc).floor() as u32 + 1 }
}

/// Where each scale's tier 1 starts, and the log step from one tier to the next.
const FRETS_SCALE: (f64, f64) = (7.101, 0.1792);
const DRUMS_SCALE: (f64, f64) = (10.115, 0.1516);

fn scale(drums: bool) -> (f64, f64) {
    if drums { DRUMS_SCALE } else { FRETS_SCALE }
}

/// The open-ended tier for a score (drums have their own scale).
pub(crate) fn tier_for(drums: bool, d: f64) -> u32 {
    let (base, inc) = scale(drums);
    calc_tier(d, base, inc)
}

/// The tier as a continuous number (5.5 is halfway through tier 5), so drums and frets can be
/// compared. Below tier 1 it keeps falling, and goes under 0 for the easiest charts.
pub(crate) fn level_for(drums: bool, d: f64) -> f64 {
    let (base, inc) = scale(drums);
    if d <= 0.0 { 0.0 } else { (d / base).ln() / inc + 1.0 }
}

/// How a chart's score grows with speed: d x speed^SPEED_POWER. In theory 1 - S_STAM (0.8):
/// notes and hand movement per second rise with the speed, how even the chart is doesn't
/// change, and the shorter song lowers the stamina part by speed^S_STAM. Rating 300 real
/// charts with their notes sped up to 125% and 150% gave 0.71 instead (median, either speed),
/// as the 1 s windows catch sped-up notes differently.
const SPEED_POWER: f64 = 0.71;

/// The score of a chart played at `speed` percent, from its score at normal speed (an
/// estimate: within a few percent of rating the sped-up notes themselves).
pub(crate) fn d_at_speed(d: f64, speed: u32) -> f64 {
    d * (f64::from(speed) / 100.0).powf(SPEED_POWER)
}

/// Once a chart sped up would last under this many seconds, its score grows only by
/// SPEED_POWER_SHORT with more speed (its notes all land in the same few 1 s windows, and the
/// stamina part keeps shrinking). Fitted on 1,365 real and shortened guitar charts rated sped up
/// to 125-5000% (as in fretwork-rs's d_at_speed_for; the speed_study test below redoes it).
const SPEED_KNEE_S: f64 = 3.0;
const SPEED_POWER_SHORT: f64 = 0.15;

/// d_at_speed for a chart `length_ms` long (0 if unknown): the same until the sped-up chart
/// would last under SPEED_KNEE_S, far slower past that, so a few notes at 5000% don't come out
/// as one of the hardest charts there is.
pub(crate) fn d_at_speed_for(d: f64, speed: u32, length_ms: f64) -> f64 {
    let s = f64::from(speed) / 100.0;
    if s <= 1.0 || length_ms <= 0.0 {
        return d_at_speed(d, speed);
    }
    let knee = (length_ms / 1000.0 / SPEED_KNEE_S).max(1.0);
    let grow = if s <= knee { s.powf(SPEED_POWER) } else { knee.powf(SPEED_POWER) * (s / knee).powf(SPEED_POWER_SHORT) };
    d * grow
}

/// Rates one instrument's Expert track. `None` for instruments Fretwork doesn't rate
/// (6-fret, vocals) or tracks with no notes.
pub fn rate(instrument: &str, expert: &Track) -> Option<Rating> {
    match instrument {
        "guitar" | "guitarcoop" | "rhythm" | "bass" | "keys" => rate_frets(instrument, expert),
        "drums" => rate_drums(expert),
        _ => None,
    }
}

/// A 5-fret track, one entry per chord/note: its time and fret mask (bits 0-4 GRYBO, bit 7
/// open), plus how many are strummed and tapped.
pub(crate) struct Frets {
    pub times: Vec<f64>,
    pub masks: Vec<u8>,
    pub strums: usize,
    pub taps: usize,
}

pub(crate) fn frets(t: &Track) -> Frets {
    let mut f = Frets { times: Vec::new(), masks: Vec::new(), strums: 0, taps: 0 };
    for g in &t.note_groups {
        let mut m = 0u8;
        for n in g {
            m |= match n.ty {
                nt::OPEN => 1 << 7,
                ty @ nt::GREEN..=nt::ORANGE => 1 << (ty - nt::GREEN),
                _ => 0,
            };
        }
        if m != 0 {
            f.times.push(g[0].ms);
            f.masks.push(m);
            f.strums += (g[0].flags & nf::STRUM != 0) as usize;
            f.taps += (g[0].flags & nf::TAP != 0) as usize;
        }
    }
    f
}

/// Fret changes: the larger of frets lifted and frets added (the first note adds all).
pub(crate) fn fret_changes(masks: &[u8]) -> Vec<f64> {
    let mut prev = 0u8;
    masks
        .iter()
        .map(|&m| {
            let c = (prev & !m).count_ones().max((m & !prev).count_ones()) as f64;
            prev = m;
            c
        })
        .collect()
}

fn rate_frets(instrument: &str, t: &Track) -> Option<Rating> {
    let Frets { times, masks, strums, taps } = frets(t);
    let last = *times.last()?;
    let changes = fret_changes(&masks);
    let dur_s = last / 1000.0;
    let nps = windowed(&times, &vec![1.0; times.len()], last);
    let vps = windowed(&times, &changes, last);
    let active: Vec<bool> = nps.iter().map(|v| *v > 0.0).collect();
    let n = stats(&nps, times.len() as f64, dur_s, &active);
    let v = stats(&vps, changes.iter().sum(), dur_s, &active);
    let cov = 1.0 + (cv(n) * cv(v)).sqrt();
    let d = (combo(n) + combo(v)) * cov * stam(dur_s);
    let bins = match instrument {
        "bass" => [5.1, 7.2, 8.6, 10.2, 11.9, 14.1],
        "keys" => [3.5, 6.0, 7.8, 9.7, 11.8, 13.6],
        _ => [7.2, 8.6, 10.3, 12.0, 14.0, 17.1],
    };
    let share = |n: usize| n as f64 / times.len() as f64;
    Some(Rating {
        d,
        remap: remap(d, &bins),
        tier: tier_for(false, d),
        movement: v.a,
        spread: cv(n),
        kicks: None,
        tier_2x: None,
        nps: Some(n.a),
        strums: share(strums),
        taps: share(taps),
        chords: share(masks.iter().filter(|m| m.count_ones() > 1).count()),
    })
}

/// A drum track. Hands: time and lane mask per hit (red, yellow, blue, green). Kicks:
/// single-pedal hits only, since Fretwork anchors its tiers to the 1x reading; `kick2_t` adds
/// the double-kick notes (2x pedal) for the 2x reading.
pub(crate) struct Drums {
    pub hand_t: Vec<f64>,
    pub hand_m: Vec<u8>,
    pub kick_t: Vec<f64>,
    pub kick2_t: Vec<f64>,
}

impl Drums {
    pub fn has_2x(&self) -> bool {
        self.kick2_t.len() > self.kick_t.len()
    }
}

/// Each hand hit split three ways. Roll lanes: hits inside count at a capped rate and add no
/// travel.
pub(crate) struct Hands {
    pub rolls: Vec<(f64, f64)>,
    pub normal: Vec<f64>,
    pub rolled: Vec<f64>,
    /// Newly struck pads.
    pub travel: Vec<f64>,
}

pub(crate) fn drums(t: &Track) -> Drums {
    let mut d = Drums { hand_t: Vec::new(), hand_m: Vec::new(), kick_t: Vec::new(), kick2_t: Vec::new() };
    for g in &t.note_groups {
        let mut m = 0u8;
        let (mut kick, mut kick2) = (false, false);
        for n in g {
            match n.ty {
                nt::KICK if n.flags & nf::DOUBLE_KICK == 0 => kick = true,
                nt::KICK => kick2 = true,
                ty @ nt::RED_DRUM..=nt::GREEN_DRUM => m |= 1 << (ty - nt::RED_DRUM),
                _ => {}
            }
        }
        if m != 0 {
            d.hand_t.push(g[0].ms);
            d.hand_m.push(m);
        }
        if kick {
            d.kick_t.push(g[0].ms);
        }
        if kick || kick2 {
            d.kick2_t.push(g[0].ms);
        }
    }
    d
}

pub(crate) fn hands(t: &Track, d: &Drums) -> Hands {
    let rolls: Vec<(f64, f64)> = t.flex.iter().map(|(s, _)| (s.ms, s.ms + s.ms_length)).collect();
    let in_roll = |x: f64| rolls.iter().any(|&(a, b)| x >= a && x < b);
    let (mut normal, mut rolled, mut travel) = (Vec::new(), Vec::new(), Vec::new());
    let mut prev = 0u8;
    for (&at, &m) in d.hand_t.iter().zip(&d.hand_m) {
        let hits = m.count_ones() as f64;
        let added = (m & !prev).count_ones() as f64;
        prev = m;
        if in_roll(at) {
            normal.push(0.0);
            rolled.push(hits);
            travel.push(0.0);
        } else {
            normal.push(hits);
            rolled.push(0.0);
            travel.push(added);
        }
    }
    Hands { rolls, normal, rolled, travel }
}

/// Per-window hand hits (rolls capped) and travel.
pub(crate) fn hand_rates(d: &Drums, h: &Hands, last: f64) -> (Vec<f64>, Vec<f64>) {
    let hn = windowed(&d.hand_t, &h.normal, last);
    let hr = windowed(&d.hand_t, &h.rolled, last);
    let hps = hn.iter().zip(&hr).map(|(a, b)| a + b.min(ROLL_CAP_HPS)).collect();
    (hps, windowed(&d.hand_t, &h.travel, last))
}

fn rate_drums(t: &Track) -> Option<Rating> {
    let drums = drums(t);
    let has_2x = drums.has_2x();
    let Drums { hand_t, hand_m, kick_t, kick2_t } = &drums;
    let last = *hand_t.last()?;
    let dur_s = last.max(kick_t.last().copied().unwrap_or(0.0)) / 1000.0;
    let hands = hands(t, &drums);
    let Hands { rolls, normal, rolled, travel } = &hands;
    let (hps, tps) = hand_rates(&drums, &hands, last);
    let roll_cap_total = ROLL_CAP_HPS * rolls.iter().map(|(a, b)| (b - a) / 1000.0).sum::<f64>();
    let total_hits = normal.iter().sum::<f64>() + rolled.iter().sum::<f64>().min(roll_cap_total);
    let active: Vec<bool> = hps.iter().map(|v| *v > 0.0).collect();
    let h = stats(&hps, total_hits, dur_s, &active);
    let tr = stats(&tps, travel.iter().sum(), dur_s, &active);

    // One kick reading: (combined kick score, its variation, average kicks per second).
    let kick_reading = |times: &[f64]| match times.last() {
        Some(&kl) => {
            let kps = windowed(times, &vec![1.0; times.len()], kl);
            let act: Vec<bool> = kps.iter().map(|v| *v > 0.0).collect();
            let s = stats(&kps, times.len() as f64, dur_s, &act);
            (combo(s), cv(s), s.a)
        }
        None => (0.0, 0.0, 0.0),
    };
    let score = |(k, cvk, _): (f64, f64, f64)| (combo(h) + combo(tr) + k) * (1.0 + 2.0 * (cv(h) * cvk).sqrt()) * stam(dur_s);
    let single = kick_reading(kick_t);
    let d = score(single);
    let tier_2x = has_2x.then(|| tier_for(true, score(kick_reading(kick2_t))));
    Some(Rating {
        d,
        remap: remap(d, &[9.8, 12.1, 13.6, 15.6, 18.5, 21.8]),
        tier: tier_for(true, d),
        movement: tr.a,
        spread: cv(h),
        kicks: Some(single.2),
        tier_2x,
        nps: Some(h.a),
        strums: 0.0,
        taps: 0.0,
        chords: hand_m.iter().filter(|m| m.count_ones() > 1).count() as f64 / hand_m.len() as f64,
    })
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
                println!("{name} | {i}: D {:.2} remap {} tier {}", r.d, r.remap, r.tier);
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
    fn windows_and_bins() {
        // Notes at 0, 500, 1000 ms: windows start 0,250,...,1000.
        let w = windowed(&[0.0, 500.0, 1000.0], &[1.0, 1.0, 1.0], 1000.0);
        assert_eq!(w, vec![2.0, 2.0, 2.0, 1.0, 1.0]);
        assert_eq!(median_std(&mut [1.0, 3.0, 2.0, 4.0]).0, 2.5);
        assert_eq!(remap(7.2, &[7.2, 8.6, 10.3, 12.0, 14.0, 17.1]), 0);
        assert_eq!(remap(7.21, &[7.2, 8.6, 10.3, 12.0, 14.0, 17.1]), 1);
        assert_eq!(remap(99.0, &[7.2, 8.6, 10.3, 12.0, 14.0, 17.1]), 6);
        assert_eq!(d_at_speed(10.0, 100), 10.0);
        assert!((d_at_speed(10.0, 200) - 10.0 * 2f64.powf(SPEED_POWER)).abs() < 1e-12);
        assert!(d_at_speed(10.0, 50) < 10.0);
        assert_eq!(calc_tier(7.0, 7.101, 0.1792), 0);
        assert_eq!(calc_tier(7.101, 7.101, 0.1792), 1);
        assert_eq!(calc_tier(7.101 * (0.1792f64 * 2.5).exp(), 7.101, 0.1792), 3);
    }
}

#[cfg(test)]
mod speed_study {
    /// Not a check: rates real charts with their notes sped up, to see how a rating really grows
    /// with speed. Reads only. TRUSS_SPEED_STUDY=<songs folder> (every Nth chart, N = TRUSS_SPEED_STRIDE).
    #[test]
    #[ignore]
    fn speed_study() {
        let root = std::path::PathBuf::from(std::env::var("TRUSS_SPEED_STUDY").unwrap());
        let stride: usize = std::env::var("TRUSS_SPEED_STRIDE").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
        let speeds = [100u32, 125, 150, 200, 300, 500, 1000, 2000, 5000];
        let mut files = Vec::new();
        let mut stack = vec![root];
        while let Some(d) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&d) else { continue };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else if matches!(p.file_name().and_then(|n| n.to_str()), Some("notes.chart" | "notes.mid")) {
                    files.push(p);
                }
            }
        }
        files.sort();
        for p in files.iter().step_by(stride) {
            let Ok(data) = std::fs::read(p) else { continue };
            let is_mid = p.extension().is_some_and(|e| e == "mid");
            let Ok(c) = crate::chart::parse_chart_file(&data, is_mid, &crate::chart::Modifiers::default()) else { continue };
            let Some(t) = c.tracks.iter().find(|t| t.instrument == "guitar" && t.difficulty == "expert") else { continue };
            // The chart, and (TRUSS_SPEED_CUTS=1) short charts cut from its first notes.
            let mut cuts = vec![t.clone()];
            if std::env::var("TRUSS_SPEED_CUTS").is_ok() {
                for n in [4usize, 16, 64] {
                    if t.note_groups.len() > n * 2 {
                        let mut c = t.clone();
                        c.note_groups.truncate(n);
                        cuts.push(c);
                    }
                }
            }
            for t in &cuts {
            let notes = t.note_groups.len();
            let Some(base) = super::rate("guitar", t) else { continue };
            if base.d <= 0.0 {
                continue;
            }
            let len = t.note_groups.last().map_or(0.0, |g| g[0].ms) / 1000.0;
            let mut line = format!("ROW\t{notes}\t{len:.1}\t{:.3}", base.d);
            for &sp in &speeds[1..] {
                let mut fast = t.clone();
                for g in &mut fast.note_groups {
                    for n in g {
                        n.ms = n.ms * 100.0 / f64::from(sp);
                    }
                }
                let d = super::rate("guitar", &fast).map_or(0.0, |r| r.d);
                line += &format!("\t{:.3}", d / base.d);
            }
            println!("{line}");
            }
        }
    }
}
