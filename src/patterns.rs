//! Named note patterns in an Expert guitar track (trills, castles, walls, ladders…), as the
//! Clone Hero wiki and players name them, for the tags in a chart's details. Only fast single
//! notes count (under 125 ms apart, over 8 a second); a chord, an open note or a pause starts a
//! new run. Once a pattern is complete, every note of it counts, those leading up to it too.

use crate::chart::{Track, nt};

/// Notes further apart than this (ms) aren't a pattern run.
const FAST_MS: f64 = 125.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pattern {
    Trills,
    Triplets,
    Quads,
    Quints,
    Ladders,
    Zigs,
    QuintZigs,
    Chimneys,
    ReverseChimneys,
    Castles,
    Walls,
    Sweeps,
}

impl Pattern {
    pub const ALL: [Pattern; 12] = [
        Pattern::Trills,
        Pattern::Triplets,
        Pattern::Quads,
        Pattern::Quints,
        Pattern::Ladders,
        Pattern::Zigs,
        Pattern::QuintZigs,
        Pattern::Chimneys,
        Pattern::ReverseChimneys,
        Pattern::Castles,
        Pattern::Walls,
        Pattern::Sweeps,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Pattern::Trills => "Trills",
            Pattern::Triplets => "Triplets",
            Pattern::Quads => "Quads",
            Pattern::Quints => "Quints",
            Pattern::Ladders => "Ladders",
            Pattern::Zigs => "Zigs",
            Pattern::QuintZigs => "Quint zigs",
            Pattern::Chimneys => "Chimneys",
            Pattern::ReverseChimneys => "Reverse chimneys",
            Pattern::Castles => "Castles",
            Pattern::Walls => "Walls",
            Pattern::Sweeps => "Sweeps",
        }
    }

    /// What the tag's tooltip says it is.
    pub fn example(self) -> &'static str {
        match self {
            Pattern::Trills => "G-R-G-R",
            Pattern::Triplets => "G-R-Y G-R-Y",
            Pattern::Quads => "G-R-Y-B G-R-Y-B",
            Pattern::Quints => "G-R-Y-B-O G-R-Y-B-O",
            Pattern::Ladders => "R-G Y-R B-Y O-B",
            Pattern::Zigs => "R-Y-B-Y R-Y-B-Y",
            Pattern::QuintZigs => "G-R-Y-B-O-B-Y-R",
            Pattern::Chimneys => "B-G-R-Y-R-G",
            Pattern::ReverseChimneys => "G-Y-R-G-R-Y",
            Pattern::Castles => "R-G-Y-G-B-G-O-G",
            Pattern::Walls => "Y-O-R-O-G-O",
            Pattern::Sweeps => "G-R-Y-R-Y-B",
        }
    }
}

/// How much of `t`'s notes each pattern takes up (0 to 1), in `Pattern::ALL` order.
pub fn shares(t: &Track) -> [f32; 12] {
    let (mut times, mut masks) = (Vec::new(), Vec::new());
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
            times.push(g[0].ms);
            masks.push(m);
        }
    }
    shares_of(&times, &masks)
}

/// `shares` for notes given as times (ms) and fret masks (bit 0 green … bit 4 orange, bit 7 open).
fn shares_of(times: &[f64], masks: &[u8]) -> [f32; 12] {
    let n = times.len();
    let mut found = vec![[false; 12]; n];
    let mut run: Vec<i32> = Vec::new();
    let mut idx: Vec<usize> = Vec::new();
    for i in 0..n {
        let m = masks[i];
        let single = m.count_ones() == 1 && m & 0x80 == 0;
        if !single || (i > 0 && times[i] - times[i - 1] >= FAST_MS) {
            run.clear();
            idx.clear();
        }
        if !single {
            continue;
        }
        run.push(m.trailing_zeros() as i32);
        idx.push(i);
        for (p, len) in in_run(&run) {
            for &j in &idx[idx.len() - len..] {
                found[j][p as usize] = true;
            }
        }
    }
    // The middle of a sweep (R-Y-R-Y in G-R-Y-R-Y-B) looks like a short trill; it isn't one.
    for f in &mut found {
        if f[Pattern::Sweeps as usize] {
            f[Pattern::Trills as usize] = false;
        }
    }
    let mut out = [0.0; 12];
    if n > 0 {
        for (k, o) in out.iter_mut().enumerate() {
            *o = found.iter().filter(|f| f[k]).count() as f32 / n as f32;
        }
    }
    out
}

/// The patterns the latest note of a run of single notes (frets 0–4) completes, each with how
/// many of the run's last notes it takes up.
fn in_run(r: &[i32]) -> Vec<(Pattern, usize)> {
    let mut out = Vec::new();
    let k = r.len();
    // Repeating cycles of 2 to 8 notes (the shortest that repeats, seen twice in a row), named by
    // shape.
    if let Some(p) = (2..=8usize).find(|&p| k >= 2 * p && (0..p).all(|j| r[k - 1 - j] == r[k - 1 - j - p])) {
        let c = &r[k - p..];
        let step = |j: usize| c[(j + 1) % p] - c[j];
        if (0..p).all(|j| step(j) != 0) {
            let ups = (0..p).filter(|&j| step(j) > 0).count();
            let downs = p - ups;
            let turns = (0..p).filter(|&j| (step(j) > 0) != (step((j + 1) % p) > 0)).count();
            let mut v = c.to_vec();
            v.sort_unstable();
            v.dedup();
            let distinct = v.len();
            if p == 2 {
                out.push((Pattern::Trills, 4));
            } else if (3..=5).contains(&p) && distinct == p && turns == 2 && (ups == p - 1 || downs == p - 1) {
                // One way, then the jump back.
                let kind = [Pattern::Triplets, Pattern::Quads, Pattern::Quints][p - 3];
                out.push((kind, 2 * p));
            } else if p >= 4 && p % 2 == 0 && turns == 2 && ups == downs && distinct == p / 2 + 1 {
                // Straight up then straight down.
                out.push((if distinct >= 5 { Pattern::QuintZigs } else { Pattern::Zigs }, 2 * p));
            } else if p >= 4 && p % 2 == 0 {
                // A top note, then a zig below it that goes up and back down (B-G-R-Y-R-G, or
                // Y-G-R-Y-R-G peaking on the top note itself); reverse chimneys upside down.
                let mid = (p - 1) / 2;
                for o in 0..p {
                    let q = |j: usize| c[(o + j) % p];
                    if !(1..p).all(|j| q(j) == q(p - j)) {
                        continue;
                    }
                    if (1..=mid).all(|j| q(j + 1) > q(j)) && q(0) >= q(mid + 1) && q(0) > q(mid) {
                        out.push((Pattern::Chimneys, 2 * p));
                    }
                    if (1..=mid).all(|j| q(j + 1) < q(j)) && q(0) <= q(mid + 1) && q(0) < q(mid) {
                        out.push((Pattern::ReverseChimneys, 2 * p));
                    }
                }
            }
        }
    }
    if k >= 6 {
        let d = |j: usize| r[k - j] - r[k - j - 1]; // the j-th latest step
        // Ladders: two-note steps, R-G Y-R B-Y O-B (up 2, down 1), or the mirror.
        let lad = |a: i32, b: i32| (1..=5).all(|j| d(j) == if j % 2 == 1 { a } else { b });
        if lad(-1, 2) || lad(2, -1) || lad(1, -2) || lad(-2, 1) {
            out.push((Pattern::Ladders, 6));
        }
        // Sweeps: up, up, back one, up, up (G-R-Y then R-Y-B), looping or climbing on, or the
        // same going down.
        let sweep = |s: i32| [s, s, -s, s, s].iter().enumerate().all(|(j, x)| d(5 - j) == *x);
        if sweep(1) || sweep(-1) {
            out.push((Pattern::Sweeps, 6));
        }
        // Castles: every other note goes back to the same fret, the lowest around it (it can be
        // anchored). Walls: the same around the highest (it can't, so it's tapped each time).
        // The notes in between have to differ, or it's a trill.
        for start in [k - 1, k - 2] {
            let pedal = r[start];
            let held = (0..3).all(|j| start >= 2 * j && r[start - 2 * j] == pedal);
            let alternating = (0..5).all(|j| (r[k - 1 - j] == pedal) != (r[k - 2 - j] == pedal));
            let others: Vec<i32> = r[k - 6..].iter().copied().filter(|x| *x != pedal).collect();
            if held && alternating && others.len() == 3 && others.iter().any(|x| *x != others[0]) {
                if others.iter().all(|x| *x > pedal) {
                    out.push((Pattern::Castles, 6));
                }
                if others.iter().all(|x| *x < pedal) {
                    out.push((Pattern::Walls, 6));
                }
            }
        }
    }
    out
}

/// Whether a chart has enough of a pattern (`share` of its notes, 0 to 1) to show its tag: about
/// the top 5% of charts for each (measured on 24,000 library charts), and at least 2% of the
/// notes, so a rare pattern needs a real section of it rather than one passing run.
pub fn shown(p: Pattern, share: f32) -> bool {
    let top_5_percent = match p {
        Pattern::Trills => 0.22,
        Pattern::Triplets => 0.10,
        Pattern::Zigs => 0.055,
        Pattern::Castles => 0.05,
        Pattern::Quads => 0.025,
        Pattern::Walls => 0.022,
        Pattern::Sweeps => 0.134,
        Pattern::Ladders | Pattern::Quints | Pattern::QuintZigs | Pattern::Chimneys | Pattern::ReverseChimneys => 0.0,
    };
    share >= f32::max(top_5_percent, 0.02)
}

/// The patterns of a library chart's Expert guitar track, with their shares, if it has one.
pub fn for_local_chart(path: &std::path::Path) -> Option<[f32; 12]> {
    let (files, ini) = crate::leaderboard::local_note_files(path).ok()?;
    let parsed = crate::trackhash::parse_files(&files, ini.as_deref()).ok()?;
    let t = parsed.tracks.iter().find(|t| t.difficulty == "expert" && t.instrument == "guitar")?;
    Some(shares(t))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Which patterns cover the last note of a run written as fret letters.
    fn names(frets: &str) -> Vec<&'static str> {
        // 60 ms apart: fast enough to count.
        let masks: Vec<u8> = frets.chars().filter(|c| c.is_ascii_alphabetic()).map(|c| 1 << "GRYBO".find(c).unwrap()).collect();
        let times: Vec<f64> = (0..masks.len()).map(|i| i as f64 * 60.0).collect();
        let mut all: Vec<&'static str> = Pattern::ALL.into_iter().zip(shares_of(&times, &masks)).filter(|(_, s)| *s > 0.0).map(|(p, _)| p.name()).collect();
        all.sort_unstable();
        all
    }

    #[test]
    fn names_the_wiki_examples() {
        assert_eq!(names("G-R-G-R-G-R"), ["Trills"]);
        assert_eq!(names("Y-R-G-Y-R-G-Y-R-G"), ["Triplets"]);
        assert_eq!(names("R-G-Y-R-B-Y-O-B"), ["Ladders"]);
        assert_eq!(names("R-Y-B-Y-R-Y-B-Y-R"), ["Zigs"]);
        assert_eq!(names("G-R-Y-B-O-B-Y-R-G-R-Y-B-O-B-Y-R"), ["Quint zigs"]);
        assert_eq!(names("B-G-R-Y-R-G-B-G-R-Y-R-G"), ["Chimneys"]);
        assert_eq!(names("G-Y-R-G-R-Y-G-Y-R-G-R-Y"), ["Reverse chimneys"]);
        // TTFAF's intro, and the same with nearby upper notes: both castles.
        assert_eq!(names("R-G-Y-G-B-G-O-G"), ["Castles"]);
        assert_eq!(names("G-R-G-Y-G-R-G-B"), ["Castles"]);
        assert_eq!(names("Y-O-R-O-G-O-B-O"), ["Walls"]);
        // Sweeps looping, climbing on, and going down.
        assert_eq!(names("G-R-Y-R-Y-B-G-R-Y-R-Y-B"), ["Sweeps"]);
        assert_eq!(names("G-R-Y-R-Y-B-Y-B-O"), ["Sweeps"]);
        assert_eq!(names("O-B-Y-B-Y-R-Y-R-G"), ["Sweeps"]);
    }
}
