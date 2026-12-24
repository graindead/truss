//! Named note patterns in an Expert guitar track (trills, castles, walls, ladders…), as the
//! Clone Hero wiki and players name them, for the tags in a chart's details. Only fast single
//! notes count (under 125 ms apart, over 8 a second); a chord, an open note or a pause starts a
//! new run. Once a pattern is complete, every note of it counts, those leading up to it too.

use crate::chart::{Track, nf, nt};

/// Notes further apart than this (ms) aren't a pattern run.
const FAST_MS: f64 = 125.0;
/// Stamina strumming: strummed single notes this close together (ms; 10 or more a second, 16ths
/// at 150 BPM)…
const STAMINA_MS: f64 = 100.0;
/// …this many in all (R-R-R-R-Y-Y-Y-Y-B-B-B-B-O-O-O-O). Fast runs of at least `STAMINA_PIECE`
/// strums join up across a short break (`STAMINA_BREAK_MS` at most, with at most one note in it:
/// a slower note, a chord or a HOPO), which doesn't rest the strumming arm.
const STAMINA_RUN: usize = 16;
const STAMINA_PIECE: usize = 4;
const STAMINA_BREAK_MS: f64 = 500.0;

/// Notes back and forth between two frets that make a trill. Four are only the same step twice,
/// as ladders and other runs often have (R-G Y-R B-Y O-B O-B).
const TRILL: usize = 5;

/// How many notes `jumping_steps` looks at.
const STEP_NOTES: usize = 8;

/// Goes up when the patterns are found differently, so that shares kept from before are redone.
pub const VERSION: u32 = 10;

/// How many patterns there are.
pub const COUNT: usize = 17;
/// A track's shares of each pattern (0 to 1, in `Pattern::ALL` order), then its number of notes.
pub type Shares = [f32; COUNT + 1];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pattern {
    Trills,
    Triplets,
    Quads,
    Quints,
    Ladders,
    TripleZigs,
    QuadZigs,
    QuintZigs,
    ModifiedZigs,
    Chimneys,
    ReverseChimneys,
    ModifiedChimneys,
    Castles,
    Walls,
    Sweeps,
    ModifiedSweeps,
    StaminaStrumming,
}

impl Pattern {
    pub const ALL: [Pattern; COUNT] = [
        Pattern::Trills,
        Pattern::Triplets,
        Pattern::Quads,
        Pattern::Quints,
        Pattern::Ladders,
        Pattern::TripleZigs,
        Pattern::QuadZigs,
        Pattern::QuintZigs,
        Pattern::ModifiedZigs,
        Pattern::Chimneys,
        Pattern::ReverseChimneys,
        Pattern::ModifiedChimneys,
        Pattern::Castles,
        Pattern::Walls,
        Pattern::Sweeps,
        Pattern::ModifiedSweeps,
        Pattern::StaminaStrumming,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Pattern::Trills => "Trills",
            Pattern::Triplets => "Triplets",
            Pattern::Quads => "Quads",
            Pattern::Quints => "Quints",
            Pattern::Ladders => "Ladders",
            Pattern::TripleZigs => "Triple zigs",
            Pattern::QuadZigs => "Quad zigs",
            Pattern::QuintZigs => "Quint zigs",
            Pattern::ModifiedZigs => "Modified zigs",
            Pattern::Chimneys => "Chimneys",
            Pattern::ReverseChimneys => "Reverse chimneys",
            Pattern::ModifiedChimneys => "Modified chimneys",
            Pattern::Castles => "Castles",
            Pattern::Walls => "Walls",
            Pattern::Sweeps => "Sweeps",
            Pattern::ModifiedSweeps => "Modified sweeps",
            Pattern::StaminaStrumming => "Stamina strumming",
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
            Pattern::TripleZigs => "R-Y-B-Y R-Y-B-Y",
            Pattern::QuadZigs => "G-R-Y-B-Y-R",
            Pattern::ModifiedZigs => "R-B-O-B-Y R-B-O-B-Y",
            Pattern::QuintZigs => "G-R-Y-B-O-B-Y-R",
            Pattern::Chimneys => "B-G-R-Y-R-G",
            Pattern::ReverseChimneys => "G-Y-R-G-R-Y",
            Pattern::ModifiedChimneys => "G-B-R-Y G-B-R-Y",
            Pattern::Castles => "R-G-Y-G-B-G-O-G",
            Pattern::Walls => "Y-O-R-O-G-O",
            Pattern::Sweeps => "G-R-Y-R-Y-B",
            Pattern::ModifiedSweeps => "G-R-Y-B-Y-R-Y-R",
            Pattern::StaminaStrumming => "R-R-R-R-Y-Y-Y-Y-B-B-B-B-O-O-O-O strummed",
        }
    }
}

/// One note (or chord) of a track, with the patterns it's part of.
pub struct Noted {
    pub tick: i64,
    /// When it's played (ms), at normal speed.
    pub ms: f64,
    pub chord: bool,
    pub patterns: [bool; COUNT],
}

/// Every note of `t`, with its patterns. They're always those at normal speed, however fast the
/// chart was played: a chart has the same ones everywhere in Truss.
pub fn by_note(t: &Track) -> Vec<Noted> {
    let (times, masks, strums) = notes(t);
    let ticks = t.note_groups.iter().filter(|g| mask(g) != 0).map(|g| g[0].tick);
    let found = found(&times, &masks, &strums);
    ticks.zip(times).zip(masks).zip(found).map(|(((tick, ms), m), patterns)| Noted { tick, ms, chord: m.count_ones() > 1, patterns }).collect()
}

/// A stretch of a track with a pattern in it (ms).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stretch {
    pub start: f64,
    pub end: f64,
    /// How many of its notes are the pattern's.
    pub notes: usize,
}

/// Where in `t` the pattern is, in order. Runs of it less than a second apart are one stretch.
pub fn stretches(t: &Track, p: Pattern) -> Vec<Stretch> {
    const APART_MS: f64 = 1000.0;
    let mut out: Vec<Stretch> = Vec::new();
    for n in by_note(t).into_iter().filter(|n| n.patterns[p as usize]) {
        match out.last_mut() {
            Some(s) if n.ms - s.end < APART_MS => (s.end, s.notes) = (n.ms, s.notes + 1),
            _ => out.push(Stretch { start: n.ms, end: n.ms, notes: 1 }),
        }
    }
    out
}

/// How much of `t`'s notes each pattern takes up (0 to 1), in `Pattern::ALL` order.
pub fn shares(t: &Track) -> Shares {
    let (times, masks, strums) = notes(t);
    shares_of(&times, &masks, &strums)
}

/// A chord's frets: bit 0 green … bit 4 orange, bit 7 open.
fn mask(g: &[crate::chart::Note]) -> u8 {
    g.iter().fold(0, |m, n| {
        m | match n.ty {
            nt::OPEN => 1 << 7,
            ty @ nt::GREEN..=nt::ORANGE => 1 << (ty - nt::GREEN),
            _ => 0,
        }
    })
}

/// A track's notes as `found` takes them.
fn notes(t: &Track) -> (Vec<f64>, Vec<u8>, Vec<bool>) {
    let (mut times, mut masks, mut strums) = (Vec::new(), Vec::new(), Vec::new());
    for g in &t.note_groups {
        let m = mask(g);
        if m != 0 {
            times.push(g[0].ms);
            masks.push(m);
            strums.push(g[0].flags & (nf::HOPO | nf::TAP) == 0 && m.count_ones() == 1);
        }
    }
    (times, masks, strums)
}

/// `shares` for notes given as `found` takes them.
fn shares_of(times: &[f64], masks: &[u8], strums: &[bool]) -> Shares {
    let n = times.len();
    let found = found(times, masks, strums);
    let mut out = [0.0; COUNT + 1];
    out[COUNT] = n as f32;
    if n > 0 {
        for (k, o) in out.iter_mut().enumerate().take(COUNT) {
            *o = found.iter().filter(|f| f[k]).count() as f32 / n as f32;
        }
    }
    out
}

/// The patterns each note is part of, for notes given as times (ms), fret masks (bit 0 green …
/// bit 4 orange, bit 7 open) and whether each is a strummed single note.
fn found(times: &[f64], masks: &[u8], strums: &[bool]) -> Vec<[bool; COUNT]> {
    let n = times.len();
    let mut found = vec![[false; COUNT]; n];
    let mut run: Vec<i32> = Vec::new();
    let mut idx: Vec<usize> = Vec::new();
    // The last note of each stretch of `jumping_steps`.
    let mut jumps: Vec<usize> = Vec::new();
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
        if jumping_steps(&run) {
            jumps.push(i);
        }
        for (p, len) in in_run(&run) {
            for &j in &idx[idx.len() - len..] {
                found[j][p as usize] = true;
            }
            // Back and forth in the middle of a sweep (R-Y-B Y-B Y-B-O) isn't a trill: it comes
            // from the fret before and goes on to the one after.
            if p == Pattern::Sweeps {
                for &j in &idx[idx.len() - len + 1..idx.len() - 1] {
                    found[j][Pattern::Trills as usize] = false;
                }
            }
            // Nor is a zig's wiggle (G-R-Y-R-Y-R).
            if p == Pattern::ModifiedZigs {
                for &j in &idx[idx.len() - len..] {
                    found[j][Pattern::Trills as usize] = false;
                }
            }
        }
    }
    // A ladder starting over isn't jumping steps, nor are quads and quints. Short triplets inside
    // of those (O-B Y-R B-Y R-G) aren't triplets, unless they began before.
    for last in jumps {
        let steps = last + 1 - STEP_NOTES..=last;
        if steps.clone().any(|j| [Pattern::Ladders, Pattern::Quads, Pattern::Quints].iter().any(|p| found[j][*p as usize])) {
            continue;
        }
        let began = *steps.start() > 0 && found[*steps.start() - 1][Pattern::Triplets as usize];
        for f in &mut found[steps] {
            f[Pattern::Triplets as usize] &= began;
            f[Pattern::Sweeps as usize] = true;
        }
    }
    // The slope with the wiggle is a sweep by itself, but the loop has its own name.
    for f in &mut found {
        f[Pattern::Sweeps as usize] &= !f[Pattern::ModifiedSweeps as usize];
    }
    // Where a trill starts or ends on another fret (B-O-B-O-B-O-G-O-B) looks like a wall or a
    // castle. Those have to be one without the trill's notes, bar the one they can share.
    for p in [Pattern::Castles as usize, Pattern::Walls as usize] {
        for f in &mut found {
            f[p] &= !f[Pattern::Trills as usize];
        }
        for part in found.chunk_by_mut(|a, b| a[p] == b[p]).filter(|part| part.len() < 5) {
            for f in part {
                f[p] = false;
            }
        }
    }
    // Stamina strumming: fast runs of strummed single notes (any frets), joined across short
    // breaks; the joined stretch counts once it has enough strums.
    let mut pieces: Vec<(usize, usize)> = Vec::new(); // [first, last] note of each fast run
    let mut start = 0;
    for i in 0..=n {
        if i < n && strums[i] && i > start && strums[i - 1] && times[i] - times[i - 1] <= STAMINA_MS {
            continue;
        }
        if i > start && strums[start] && i - start >= STAMINA_PIECE {
            pieces.push((start, i - 1));
        }
        start = i;
    }
    let mut k = 0;
    while k < pieces.len() {
        let (first, mut last) = pieces[k];
        let mut strummed = last - first + 1;
        while let Some(&(a, b)) = pieces.get(k + 1) {
            if a - last > 2 || times[a] - times[last] > STAMINA_BREAK_MS {
                break;
            }
            strummed += b - a + 1;
            last = b;
            k += 1;
        }
        if strummed >= STAMINA_RUN {
            for f in &mut found[first..=last] {
                f[Pattern::StaminaStrumming as usize] = true;
            }
        }
        k += 1;
    }
    found
}

/// Whether a run's last notes are two-note steps, all up or all down, that jump about (R-G O-B Y-R
/// B-Y), which is a sweep too: three different steps of four, so it's not quads (O-B-Y-R again and
/// again), and not climbing evenly, which is a ladder.
fn jumping_steps(r: &[i32]) -> bool {
    let Some(last) = r.len().checked_sub(STEP_NOTES).map(|a| &r[a..]) else { return false };
    let steps: Vec<(i32, i32)> = last.chunks(2).map(|s| (s[0], s[1] - s[0])).collect();
    let moves: Vec<i32> = steps.windows(2).map(|w| w[1].0 - w[0].0).collect();
    let same_way = steps[0].1.abs() == 1 && steps.iter().all(|s| s.1 == steps[0].1);
    let ladder = moves.windows(2).any(|m| m[0] == m[1] && m[0].abs() == 1);
    let mut different: Vec<i32> = steps.iter().map(|s| s.0).collect();
    different.sort_unstable();
    different.dedup();
    same_way && !moves.contains(&0) && !ladder && different.len() >= 3
}

/// Zigs over this many frets.
fn zigs_of(frets: usize) -> Pattern {
    match frets {
        ..=3 => Pattern::TripleZigs,
        4 => Pattern::QuadZigs,
        _ => Pattern::QuintZigs,
    }
}

/// Whether a run ends with a loop of `p` notes twice, the same but for its highest note, or its
/// lowest (R-Y-B-Y R-Y-O-Y).
fn end_changes(r: &[i32], p: usize) -> bool {
    let Some(from) = r.len().checked_sub(2 * p) else { return false };
    let (a, b) = r[from..].split_at(p);
    let mut changed = (0..p).filter(|&j| a[j] != b[j]);
    let (Some(t), None) = (changed.next(), changed.next()) else { return false };
    let end = |c: &[i32], s: i32| (0..p).all(|j| j == t || c[j] * s < c[t] * s);
    (end(a, 1) && end(b, 1)) || (end(a, -1) && end(b, -1))
}

/// A zig with a wiggle, two notes played twice, in a loop of `c`: at the zig's top or bottom
/// (G-R-Y-R-Y-R) it's a modified zig; halfway (G-R-Y-B-Y-R-Y-R) that slope is a sweep, so it's a
/// modified sweep.
fn wiggle(c: &[i32]) -> Option<Pattern> {
    let p = c.len();
    let (low, high) = (*c.iter().min()?, *c.iter().max()?);
    (0..p).find_map(|o| {
        let q = |j: usize| c[(o + j) % p];
        // Without the wiggle's first two notes it's a plain zig.
        let zig = |t: usize| {
            let m = p - 2;
            let z = |j: usize| q(2 + (t + j) % m);
            (0..m / 2).all(|j| z(j) < z(j + 1)) && (1..m).all(|j| z(j) == z(m - j))
        };
        if q(0) != q(2) || q(1) != q(3) || !(0..p - 2).any(zig) {
            return None;
        }
        let at_an_end = [q(0), q(1)].iter().any(|f| *f == low || *f == high);
        Some(if at_an_end { Pattern::ModifiedZigs } else { Pattern::ModifiedSweeps })
    })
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
                if k >= TRILL && (0..TRILL - 2).all(|j| r[k - 1 - j] == r[k - 3 - j]) {
                    out.push((Pattern::Trills, TRILL));
                }
            } else if (3..=5).contains(&p) && distinct == p && turns == 2 && (ups == p - 1 || downs == p - 1) {
                // One way, then the jump back.
                let kind = [Pattern::Triplets, Pattern::Quads, Pattern::Quints][p - 3];
                out.push((kind, 2 * p));
            } else if p >= 4 && p % 2 == 0 && turns == 2 && ups == downs && distinct == p / 2 + 1 {
                // Straight up then straight down.
                out.push((zigs_of(distinct), 2 * p));
            } else if turns == 2 && ups >= 2 && downs >= 2 {
                // Up through some frets and back down through others: a triple zig one way and a
                // quad zig the other, say.
                out.push((Pattern::ModifiedZigs, 2 * p));
            } else if p == 4 && turns == 4 && distinct == 4 {
                // A chimney without the way back down: a low note held, a high one tapped, then
                // the two between.
                out.push((Pattern::ModifiedChimneys, 2 * p));
            } else if p >= 6 && p % 2 == 0 {
                // A top note, then a zig below it that goes up and back down (B-G-R-Y-R-G, or
                // Y-G-R-Y-R-G peaking on the top note itself); reverse chimneys upside down.
                // (Of four notes, every other one is the same: a castle or a wall.)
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
    // Triplets, quads, and triple and quad zigs whose end note (the top one, or the bottom one)
    // changes.
    for p in [3, 4, 6].into_iter().filter(|&p| end_changes(r, p)) {
        let c = &r[k - p..];
        let one_way = |s: i32| (0..p).filter(|&j| (c[(j + 1) % p] - c[j]) * s > 0).count() == p - 1;
        let mirrored = p % 2 == 0 && (0..p).any(|t| (1..p).all(|j| c[(t + j) % p] == c[(t + p - j) % p]) && (0..p / 2).all(|j| c[(t + j) % p] > c[(t + j + 1) % p]));
        if mirrored {
            out.push((zigs_of(p / 2 + 1), 2 * p));
        } else if p == 3 && c[0] != c[1] && c[1] != c[2] && c[0] != c[2] {
            out.push((Pattern::Triplets, 2 * p));
        } else if p == 4 && (one_way(1) || one_way(-1)) {
            out.push((Pattern::Quads, 2 * p));
        }
    }
    for p in [6, 8].into_iter().filter(|&p| k >= 2 * p && r[k - p..] == r[k - 2 * p..k - p]) {
        let c = &r[k - p..];
        if let Some(kind) = wiggle(c) {
            out.push((kind, 2 * p));
        }
        // Back to the same fret every other note, with one of the three others on its far side
        // (G-R-O-R-B-R): zigs and castles in one, or zigs and walls.
        for start in [0, 1].into_iter().filter(|_| p == 6) {
            let pedal = c[start];
            let others = [c[1 - start], c[3 - start], c[5 - start]];
            let different = others[0] != others[1] && others[1] != others[2] && others[0] != others[2];
            let above = others.iter().filter(|x| **x > pedal).count();
            if different && !others.contains(&pedal) && c[start + 2] == pedal && c[start + 4] == pedal && (1..=2).contains(&above) {
                out.push((Pattern::TripleZigs, 2 * p));
                out.push((if above == 2 { Pattern::Castles } else { Pattern::Walls }, 2 * p));
            }
        }
    }
    if k >= 6 {
        let d = |j: usize| r[k - j] - r[k - j - 1]; // the j-th latest step
        // Ladders: two-note steps, R-G Y-R B-Y O-B (up 2, down 1), or the mirror.
        let lad = |a: i32, b: i32| (1..=5).all(|j| d(j) == if j % 2 == 1 { a } else { b });
        // Or skipping a rung (R-G B-Y O-B): three steps back, each starting further on.
        let skips = [1, -1].iter().any(|s| [5, 3, 1].iter().all(|j| d(*j) == -s) && (d(4) - s) * s > 0 && (d(2) - s) * s > 0);
        if skips || lad(-1, 2) || lad(2, -1) || lad(1, -2) || lad(-2, 1) {
            out.push((Pattern::Ladders, 6));
        }
        // Sweeps: up, up, back one, up, up (G-R-Y then R-Y-B), looping or climbing on, or the
        // same going down. Triplets that jump on the way in or out are too (O-Y-R Y-R-G). Or with
        // one more step back on the way (R-Y-B Y-B Y-B-O).
        let sweep = |steps: &[i32]| k > steps.len() && [1, -1].iter().any(|s| steps.iter().rev().enumerate().all(|(j, x)| d(j + 1) == s * x));
        let triplets = |a: &[i32]| a[1] == a[3] && a[2] == a[4] && [1, -1].iter().any(|s| [0, 1, 3, 4].iter().all(|&j| (a[j + 1] - a[j]) * s > 0));
        if triplets(&r[k - 6..]) {
            out.push((Pattern::Sweeps, 6));
        } else if sweep(&[1, 1, -1, 1, -1, 1, 1]) {
            out.push((Pattern::Sweeps, 8));
        }
        // Castles: every other note goes back to the same fret, the lowest around it (it can be
        // anchored). Walls: the same around the highest (it can't, so it's tapped each time).
        // The notes in between have to differ each time, or it's (partly) a trill.
        for start in [k - 1, k - 2] {
            let pedal = r[start];
            let held = (0..3).all(|j| start >= 2 * j && r[start - 2 * j] == pedal);
            let alternating = (0..5).all(|j| (r[k - 1 - j] == pedal) != (r[k - 2 - j] == pedal));
            let others: Vec<i32> = r[k - 6..].iter().copied().filter(|x| *x != pedal).collect();
            if held && alternating && others.len() == 3 && others.windows(2).all(|w| w[0] != w[1]) {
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

/// Whether a chart is full of a pattern (`share` of its notes, 0 to 1): about
/// the top 5% of charts for each (measured on 24,000 library charts), and at least 2% of the
/// notes, so a rare pattern needs a real section of it rather than one passing run.
pub fn shown(p: Pattern, share: f32) -> bool {
    let top_5_percent = match p {
        Pattern::Trills => 0.127,
        Pattern::Triplets => 0.115,
        Pattern::TripleZigs => 0.053,
        Pattern::Castles => 0.039,
        Pattern::QuadZigs => 0.041,
        Pattern::Quads => 0.053,
        Pattern::Walls => 0.02,
        Pattern::Sweeps => 0.184,
        Pattern::StaminaStrumming => 0.28,
        Pattern::Ladders | Pattern::Quints | Pattern::QuintZigs | Pattern::ModifiedZigs | Pattern::Chimneys | Pattern::ReverseChimneys | Pattern::ModifiedChimneys | Pattern::ModifiedSweeps => 0.0,
    };
    share >= f32::max(top_5_percent, 0.02)
}

/// How many notes of a pattern make a real section of it, whatever the chart's length: more than
/// 85% of library charts have (measured on 31,700 Expert guitar charts), and at least 64.
fn section_notes(p: Pattern) -> f32 {
    let p85 = match p {
        Pattern::Trills => 105.0,
        Pattern::StaminaStrumming => 141.0,
        Pattern::Sweeps => 179.0,
        Pattern::Triplets => 104.0,
        _ => 0.0,
    };
    f32::max(p85, 64.0)
}

/// Whether a track is good practice for pattern `k`: it's full of it (`shown`), or has a real section of it.
pub fn tagged(s: &Shares, k: usize) -> bool {
    let p = Pattern::ALL[k];
    shown(p, s[k]) || s[k] * s[COUNT] >= section_notes(p)
}

/// How much of a track's notes a pattern has to be for the pattern filters, in percent (0: it's
/// in there at all).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Density(pub u8);

impl Density {
    pub const ALL: [Density; 6] = [Density(0), Density(2), Density(5), Density(10), Density(25), Density(50)];

    /// Whether a track passes: each pattern asked for is in it, this much; the ones not to be
    /// aren't.
    pub fn passes(self, s: &Shares, wanted: &[Option<bool>; COUNT]) -> bool {
        let has = |k: usize| s[k] > 0.0 && s[k] >= f32::from(self.0) / 100.0;
        wanted.iter().enumerate().all(|(k, want)| want.is_none_or(|w| has(k) == w))
    }
}

impl std::fmt::Display for Density {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            0 => f.write_str("Any amount"),
            n => write!(f, "{n}%+ of the notes"),
        }
    }
}

/// The patterns in a track, most first.
pub fn present(s: &Shares) -> Vec<Pattern> {
    let mut found: Vec<(Pattern, f32)> = Pattern::ALL.into_iter().zip(s.iter().copied()).filter(|(_, share)| *share > 0.0).collect();
    found.sort_by(|a, b| b.1.total_cmp(&a.1));
    found.into_iter().map(|(p, _)| p).collect()
}

/// The patterns of a library chart's Expert guitar track, with their shares, if it has one.
pub fn for_local_chart(path: &std::path::Path) -> (Option<Shares>, crate::sections::Starts) {
    let parsed = crate::leaderboard::local_note_files(path).and_then(|(files, ini)| crate::trackhash::parse_files(&files, ini.as_deref()));
    let Ok(parsed) = parsed else { return Default::default() };
    let guitar = parsed.tracks.iter().find(|t| t.difficulty == "expert" && t.instrument == "guitar").map(shares);
    let starts = parsed.section_names.iter().zip(&parsed.sections).map(|(n, t)| (n.clone(), t.ms)).collect();
    (guitar, starts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_where_a_pattern_is() {
        use crate::chart::{Note, nf};
        // Trills at 1 s and 1.9 s (a rest of under a second), then a longer one at 10 s.
        let run = |start: f64, frets: &'static str| {
            frets.chars().enumerate().map(move |(i, c)| {
                let ms = start + i as f64 * 60.0;
                vec![Note { tick: ms as i64, length: 0, ms, ms_length: 0.0, ty: nt::GREEN + "GRYBO".find(c).unwrap() as u8, flags: nf::HOPO }]
            })
        };
        let t = Track {
            instrument: "guitar",
            difficulty: "expert",
            star_power: vec![],
            solo: vec![],
            flex: vec![],
            freestyle: vec![],
            rejected_star_power: vec![],
            note_groups: run(1000.0, "GRGRGRGR").chain(run(1900.0, "GRGRGRGR")).chain(run(10000.0, "YBYBYBYBYBYBYBYBYBYB")).collect(),
        };
        let found = stretches(&t, Pattern::Trills);
        let [a, b] = found.as_slice() else { panic!("{found:?}") };
        assert_eq!((a.start, a.end, a.notes), (1000.0, 1900.0 + 7.0 * 60.0, 16));
        assert_eq!((b.start, b.end, b.notes), (10000.0, 10000.0 + 19.0 * 60.0, 20));
        assert!(stretches(&t, Pattern::Quints).is_empty());
    }

    /// Which patterns cover the last note of a run written as fret letters.
    fn names(frets: &str) -> Vec<&'static str> {
        // 60 ms apart: fast enough to count.
        let masks: Vec<u8> = frets.chars().filter(|c| c.is_ascii_alphabetic()).map(|c| 1 << "GRYBO".find(c).unwrap()).collect();
        let times: Vec<f64> = (0..masks.len()).map(|i| i as f64 * 60.0).collect();
        let mut all: Vec<&'static str> = Pattern::ALL.into_iter().zip(shares_of(&times, &masks, &vec![false; masks.len()])).filter(|(_, s)| *s > 0.0).map(|(p, _)| p.name()).collect();
        all.sort_unstable();
        all
    }

    /// Stamina strumming's share of a run of strummed notes (letters; "+" a chord, "h" a HOPO)
    /// `gap` ms apart; "_" adds `gap` ms of rest before the next note.
    fn stamina(frets: &str, gap: f64) -> f32 {
        let (mut masks, mut strums, mut times, mut t) = (Vec::new(), Vec::new(), Vec::new(), 0.0);
        for c in frets.chars().filter(|c| !"- ".contains(*c)) {
            if c == '_' {
                t += gap;
                continue;
            }
            masks.push(if c == '+' { 3 } else { 1 << "GRYBOh".find(c).unwrap().min(4) });
            strums.push(!"+h".contains(c));
            times.push(t);
            t += gap;
        }
        shares_of(&times, &masks, &strums)[Pattern::StaminaStrumming as usize]
    }

    /// Not a check: where each pattern's top 5% starts among the library's Expert guitar charts
    /// (TRUSS_PATTERN_LIB = a songs folder; charts are only read). Sets `shown`'s thresholds.
    #[test]
    #[ignore]
    fn library_shares() {
        fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            let Ok(rd) = std::fs::read_dir(dir) else { return };
            let mut is_chart = false;
            for e in rd.flatten() {
                let p = e.path();
                let name = e.file_name().to_string_lossy().to_ascii_lowercase();
                if p.is_dir() {
                    walk(&p, out);
                } else if name.ends_with(".sng") {
                    out.push(p);
                } else if name == "notes.chart" || name == "notes.mid" {
                    is_chart = true;
                }
            }
            if is_chart {
                out.push(dir.to_path_buf());
            }
        }
        let mut charts = Vec::new();
        walk(std::path::Path::new(&std::env::var("TRUSS_PATTERN_LIB").unwrap()), &mut charts);
        // Spread over the threads evenly: a pack's charts are next to each other.
        let charts = &charts;
        let all: Vec<Shares> = std::thread::scope(|s| {
            let read = |t: usize| move || charts.iter().skip(t).step_by(6).filter_map(|c| for_local_chart(c).0).collect::<Vec<_>>();
            let threads: Vec<_> = (0..6).map(|t| s.spawn(read(t))).collect();
            threads.into_iter().flat_map(|t| t.join().unwrap()).collect()
        });
        println!("{} charts with Expert guitar", all.len());
        for (k, p) in Pattern::ALL.iter().enumerate() {
            let mut v: Vec<f32> = all.iter().map(|s| s[k]).collect();
            v.sort_by(f32::total_cmp);
            let at = |q: f64| v[((v.len() - 1) as f64 * q) as usize];
            let any = v.iter().filter(|x| **x > 0.0).count() as f64 / v.len() as f64 * 100.0;
            let mut c: Vec<f32> = all.iter().map(|s| s[k] * s[COUNT]).collect();
            c.sort_by(f32::total_cmp);
            let cat = |q: f64| c[((c.len() - 1) as f64 * q) as usize];
            println!("{:18} notes p85 {:.0}  p90 {:.0}  p95 {:.0}", p.name(), cat(0.85), cat(0.90), cat(0.95));
            let tags = |f: &dyn Fn(&Shares) -> bool| all.iter().filter(|s| f(s)).count() as f64 / all.len() as f64 * 100.0;
            println!(
                "{:18} in {any:5.1}%  p90 {:.3}  p95 {:.3}  p98 {:.3}  tagged {:4.1}% (by share {:4.1}%)",
                p.name(),
                at(0.90),
                at(0.95),
                at(0.98),
                tags(&|s| tagged(s, k)),
                tags(&|s| shown(*p, s[k]))
            );
        }
    }

    /// Not a check: one chart's pattern shares and what its notes look like (TRUSS_PATTERN_CHART).
    #[test]
    #[ignore]
    fn one_chart() {
        let path = std::path::PathBuf::from(std::env::var("TRUSS_PATTERN_CHART").unwrap());
        let (files, ini) = crate::leaderboard::local_note_files(&path).unwrap();
        let parsed = crate::trackhash::parse_files(&files, ini.as_deref()).unwrap();
        let t = parsed.tracks.iter().find(|t| t.difficulty == "expert" && t.instrument == "guitar").unwrap();
        let s = shares(t);
        for (k, p) in Pattern::ALL.iter().enumerate() {
            println!("{:18} {:.3} {:5.0} notes{}", p.name(), s[k], s[k] * s[COUNT], if tagged(&s, k) { "  tag" } else { "" });
        }
        let g = &t.note_groups;
        let (mut chords, mut taps, mut hopos, mut fast) = (0, 0, 0, 0);
        for (i, n) in g.iter().enumerate() {
            chords += usize::from(n.len() > 1);
            taps += usize::from(n[0].flags & nf::TAP != 0);
            hopos += usize::from(n[0].flags & nf::HOPO != 0);
            fast += usize::from(i > 0 && n[0].ms - g[i - 1][0].ms < FAST_MS);
        }
        println!("{} notes: {chords} chords, {taps} taps, {hopos} hopos, {fast} under {FAST_MS} ms after the last", g.len());
        let mut gaps: Vec<f64> = g.windows(2).map(|w| w[1][0].ms - w[0][0].ms).collect();
        gaps.sort_by(f64::total_cmp);
        println!("gap p10 {:.0} p25 {:.0} p50 {:.0} ms", gaps[gaps.len() / 10], gaps[gaps.len() / 4], gaps[gaps.len() / 2]);
    }

    /// Not a check: one chart's sections (TRUSS_PATTERN_CHART), with their notes and patterns.
    #[test]
    #[ignore]
    fn one_charts_sections() {
        let path = std::path::PathBuf::from(std::env::var("TRUSS_PATTERN_CHART").unwrap());
        let (files, ini) = crate::leaderboard::local_note_files(&path).unwrap();
        let parsed = crate::trackhash::parse_files(&files, ini.as_deref()).unwrap();
        let t = parsed.tracks.iter().find(|t| t.difficulty == "expert" && t.instrument == "guitar").unwrap();
        let notes = by_note(t);
        let masks: Vec<u8> = t.note_groups.iter().map(|g| mask(g)).filter(|m| *m != 0).collect();
        for (i, name) in parsed.section_names.iter().enumerate() {
            let start = parsed.sections[i].ms;
            let end = parsed.sections.get(i + 1).map_or(f64::INFINITY, |s| s.ms);
            let mut line = String::new();
            let mut counts = [0; COUNT];
            let mut last = f64::NEG_INFINITY;
            for (n, m) in notes.iter().zip(&masks).filter(|(n, _)| n.ms >= start - 1.0 && n.ms < end - 1.0) {
                if n.ms - last >= FAST_MS && last.is_finite() {
                    line += "| ";
                }
                last = n.ms;
                line.extend("GRYBO".chars().enumerate().filter(|(f, _)| m & (1 << f) != 0).map(|(_, c)| c));
                line.push(' ');
                (0..COUNT).for_each(|k| counts[k] += usize::from(n.patterns[k]));
            }
            let found: Vec<String> = Pattern::ALL.iter().zip(counts).filter(|(_, c)| *c > 0).map(|(p, c)| format!("{} {c}", p.name())).collect();
            println!("SE {}:{:04.1} [{name}] => {}\nSE    {line}", (start / 60000.0) as u32, start / 1000.0 % 60.0, found.join(", "));
        }
    }

    /// Not a check: where one chart has a pattern, note by note (TRUSS_PATTERN_CHART,
    /// TRUSS_PATTERN as its name): the pattern's own in capitals.
    #[test]
    #[ignore]
    fn one_charts_stretches() {
        let path = std::path::PathBuf::from(std::env::var("TRUSS_PATTERN_CHART").unwrap());
        let want = std::env::var("TRUSS_PATTERN").unwrap();
        let (files, ini) = crate::leaderboard::local_note_files(&path).unwrap();
        let parsed = crate::trackhash::parse_files(&files, ini.as_deref()).unwrap();
        let t = parsed.tracks.iter().find(|t| t.difficulty == "expert" && t.instrument == "guitar").unwrap();
        let p = Pattern::ALL.into_iter().find(|p| p.name() == want).unwrap();
        let notes = by_note(t);
        let all = stretches(t, p);
        for (i, s) in all.iter().enumerate() {
            let mut line = String::new();
            for (n, g) in notes.iter().zip(t.note_groups.iter().filter(|g| mask(g) != 0)).filter(|(n, _)| n.ms >= s.start - 600.0 && n.ms <= s.end + 600.0) {
                let m = mask(g);
                let frets: String = "grybo".chars().enumerate().filter(|(f, _)| m & (1 << f) != 0).map(|(_, c)| c).collect();
                line += &if n.patterns[p as usize] { frets.to_uppercase() } else { frets };
                line.push(' ');
            }
            println!("ST {} of {} {}:{:05.2} {} notes: {line}", i + 1, all.len(), (s.start / 60000.0) as u32, s.start / 1000.0 % 60.0, s.notes);
        }
    }

    #[test]
    fn finds_stamina_strumming() {
        let run = "R-R-R-R-Y-Y-Y-Y-B-B-B-B-O-O-O-O";
        // 16 strums at 11 a second: all of it. Slower than 10 a second, or one short: none.
        assert_eq!(stamina(run, 90.0), 1.0);
        assert_eq!(stamina(run, 110.0), 0.0);
        assert_eq!(stamina("R-R-R-R-Y-Y-Y-Y-B-B-B-B-O-O-O", 90.0), 0.0);
        // A short break joins two runs: a rest under half a second, or one chord or HOPO.
        let eight = "R-R-R-R-Y-Y-Y-Y";
        assert_eq!(stamina(&format!("{eight}-_-_-_-{eight}"), 90.0), 1.0);
        assert!(stamina(&format!("{eight}-+-{eight}"), 90.0) == 1.0 && stamina(&format!("{eight}-h-{eight}"), 90.0) == 1.0);
        // A longer rest or two notes in the break don't.
        assert_eq!(stamina(&format!("{eight}-_-_-_-_-_-_-{eight}"), 90.0), 0.0);
        assert_eq!(stamina(&format!("{eight}-+-+-{eight}"), 90.0), 0.0);
        // Nor do bits too short to be a run (3 strums between chords).
        assert_eq!(stamina("R-R-R-+-R-R-R-+-R-R-R-+-R-R-R-+-R-R-R-+-R-R-R", 90.0), 0.0);
        // Longer runs count whole, among other notes: 20 of 25.
        assert_eq!(stamina("G-R-Y-B-O-G-R-Y-B-O-G-R-Y-B-O-G-R-Y-B-O-+-+-+-+-+", 90.0), 0.8);
    }

    #[test]
    fn density() {
        let mut s = [0.0; COUNT + 1];
        (s[0], s[4], s[COUNT]) = (0.01, 0.3, 1000.0);
        assert_eq!(present(&s), [Pattern::Ladders, Pattern::Trills]);
        let mut want = [None; COUNT];
        want[0] = Some(true);
        want[Pattern::Castles as usize] = Some(false);
        assert!(Density(0).passes(&s, &want) && !Density(2).passes(&s, &want));
        // Not wanted: a little of it is fine once an amount is picked.
        want[0] = Some(false);
        assert!(!Density(0).passes(&s, &want) && Density(2).passes(&s, &want));
    }

    #[test]
    fn names_the_wiki_examples() {
        assert_eq!(names("G-R-G-R-G-R"), ["Trills"]);
        // The same step twice among ladders (Prevail), or in passing, isn't a trill.
        assert_eq!(names("R-G-O-B-Y-R-B-Y-R-G-R-G-Y-R-B-Y-O-B-O-B-Y-R-B-Y-R-G"), ["Ladders", "Sweeps"]);
        assert!(names("O-Y-R-Y-R-O").is_empty());
        // Five notes are, and one that moves up is trills, not a castle.
        assert_eq!(names("Y-R-Y-R-Y"), ["Trills"]);
        assert_eq!(names("G-R-G-R-G-Y-G-Y-G-B-G-B"), ["Trills"]);
        assert_eq!(names("Y-R-G-Y-R-G-Y-R-G"), ["Triplets"]);
        assert_eq!(names("R-G-Y-R-B-Y-O-B"), ["Ladders"]);
        // Going down; and skipping a rung, either way (OG Pattern Practice).
        assert_eq!(names("B-O-Y-B-R-Y-G-R-B-O-Y-B-R-Y-G-R"), ["Ladders"]);
        assert_eq!(names("R-G-B-Y-O-B-R-G-B-Y-O-B-R-G-B-Y"), ["Ladders"]);
        assert_eq!(names("B-O-R-Y-G-R-B-O-R-Y-G-R"), ["Ladders"]);
        assert_eq!(names("R-Y-B-Y-R-Y-B-Y-R"), ["Triple zigs"]);
        assert_eq!(names("G-R-Y-B-Y-R-G-R-Y-B-Y-R"), ["Quad zigs"]);
        // With another top note each time they still are, and so are quads.
        assert_eq!(names("R-Y-B-Y-R-Y-O-Y-R-Y-B-Y-R-Y-O-Y"), ["Triple zigs"]);
        assert_eq!(names("G-R-Y-B-Y-R-G-R-Y-O-Y-R-G-R-Y-B"), ["Quad zigs"]);
        assert_eq!(names("G-B-Y-R-G-O-Y-R-G-B-Y-R-G-O-Y-R"), ["Quads"]);
        assert_eq!(names("B-Y-R-O-Y-R-B-Y-R-O-Y-R"), ["Triplets"]);
        // Up through some frets and down through others.
        assert_eq!(names("R-B-O-B-Y-R-B-O-B-Y-R-B-O-B-Y"), ["Modified zigs"]);
        assert_eq!(names("G-R-Y-B-Y-G-R-Y-B-Y"), ["Modified zigs"]);
        assert_eq!(names("G-B-R-Y-G-B-R-Y-G-B-R-Y"), ["Modified chimneys"]);
        // A zig with a wiggle at its top or bottom; halfway it's a sweep and the way back.
        assert_eq!(names("G-R-Y-R-Y-R-G-R-Y-R-Y-R"), ["Modified zigs"]);
        assert_eq!(names("G-R-G-R-Y-R-G-R-G-R-Y-R-G-R-G-R-Y-R"), ["Modified zigs"]);
        assert_eq!(names("G-R-Y-B-Y-B-Y-R-G-R-Y-B-Y-B-Y-R"), ["Modified zigs"]);
        assert_eq!(names("G-R-Y-O-Y-R-Y-R-G-R-Y-O-Y-R-Y-R"), ["Modified sweeps"]);
        assert_eq!(names("G-R-Y-R-Y-B-Y-R-G-R-Y-R-Y-B-Y-R"), ["Modified sweeps"]);
        // Around one fret, mostly above it, or mostly below.
        assert_eq!(names("G-R-O-R-B-R-G-R-O-R-B-R"), ["Castles", "Triple zigs"]);
        assert_eq!(names("G-B-R-B-O-B-G-B-R-B-O-B"), ["Triple zigs", "Walls"]);
        // No name for these.
        assert!(names("O-B-O-B-Y-R-O-B-O-B-Y-R").is_empty());
        assert!(names("G-B-Y-B-Y-G-B-Y-B-Y").is_empty());
        // Triplets and quads moving down are a sweep.
        assert_eq!(names("O-Y-R-Y-R-G-O-Y-R-Y-R-G"), ["Sweeps"]);
        assert_eq!(names("O-B-Y-R-B-Y-R-G"), ["Sweeps"]);
        assert_eq!(names("G-R-Y-B-O-B-Y-R-G-R-Y-B-O-B-Y-R"), ["Quint zigs"]);
        assert_eq!(names("B-G-R-Y-R-G-B-G-R-Y-R-G"), ["Chimneys"]);
        assert_eq!(names("G-Y-R-G-R-Y-G-Y-R-G-R-Y"), ["Reverse chimneys"]);
        // TTFAF's intro, and the same with nearby upper notes: both castles.
        assert_eq!(names("R-G-Y-G-B-G-O-G"), ["Castles"]);
        assert_eq!(names("G-R-G-Y-G-R-G-B"), ["Castles"]);
        assert_eq!(names("Y-O-R-O-G-O-B-O"), ["Walls"]);
        // Going between two frets each time (Moonlight Sonata): not chimneys, which look alike.
        assert_eq!(names("B-R-B-Y-B-R-B-Y-B-R-B-Y"), ["Walls"]);
        assert_eq!(names("G-B-G-R-G-B-G-R-G-B-G-R"), ["Castles"]);
        // Trills after one another aren't walls or castles where they meet.
        assert_eq!(names("O-Y-O-Y-O-Y-B-R-B-R-B-R-Y-G-Y-G-Y-G"), ["Trills"]);
        assert_eq!(names("G-Y-G-Y-G-Y-G-B-Y-O"), ["Trills"]);
        // Nor where one ends on another fret (Arpeggios From Hell), or starts on one.
        assert_eq!(names("B-O-B-O-B-O-B-O-G-O-B"), ["Trills"]);
        assert_eq!(names("R-G-Y-G-R-G-R-G-R-G"), ["Trills"]);
        // A trill into a whole castle is both.
        assert_eq!(names("G-R-G-R-G-R-G-Y-G-B-G-O"), ["Castles", "Trills"]);
        // Sweeps looping, climbing on, and going down.
        assert_eq!(names("G-R-Y-R-Y-B-G-R-Y-R-Y-B"), ["Sweeps"]);
        assert_eq!(names("G-R-Y-R-Y-B-Y-B-O"), ["Sweeps"]);
        assert_eq!(names("O-B-Y-B-Y-R-Y-R-G"), ["Sweeps"]);
        // A step more in the middle (The Drug in Me Is You); any longer and it's a trill.
        assert_eq!(names("R-Y-B-Y-B-Y-B-O"), ["Sweeps"]);
        assert_eq!(names("R-Y-B-Y-B-Y-B-Y-B-O"), ["Trills"]);
        // Two-note steps that jump about; not when they climb evenly, nor as quads.
        assert_eq!(names("R-G-O-B-Y-R-B-Y-R-G-O-B"), ["Sweeps"]);
        assert_eq!(names("R-G-Y-R-B-Y-O-B-R-G-Y-R-B-Y-O-B"), ["Ladders"]);
        assert_eq!(names("O-B-Y-R-O-B-Y-R-O-B-Y-R"), ["Quads"]);
        assert_eq!(names("O-B-Y-R-G-O-B-Y-R-G-O-B-Y-R-G"), ["Quints"]);
        assert_eq!(names("G-R-Y-B-O-G-R-Y-B-O-G-R-Y-B-O"), ["Quints"]);
        // A trill (or triplets) that runs into a sweep still is one.
        assert_eq!(names("B-Y-R-B-Y-R-B-Y-R-G-O-B-Y-R"), ["Sweeps", "Triplets"]);
        assert_eq!(names("G-R-G-R-G-R-G-R-Y-R-Y-B"), ["Sweeps", "Trills"]);
    }
}
