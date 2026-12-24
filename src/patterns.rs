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

/// How many patterns there are.
pub const COUNT: usize = 13;
/// A track's shares of each pattern (0 to 1, in `Pattern::ALL` order), then its number of notes.
pub type Shares = [f32; COUNT + 1];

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
    StaminaStrumming,
}

impl Pattern {
    pub const ALL: [Pattern; COUNT] = [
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
        Pattern::StaminaStrumming,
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
            Pattern::Zigs => "R-Y-B-Y R-Y-B-Y",
            Pattern::QuintZigs => "G-R-Y-B-O-B-Y-R",
            Pattern::Chimneys => "B-G-R-Y-R-G",
            Pattern::ReverseChimneys => "G-Y-R-G-R-Y",
            Pattern::Castles => "R-G-Y-G-B-G-O-G",
            Pattern::Walls => "Y-O-R-O-G-O",
            Pattern::Sweeps => "G-R-Y-R-Y-B",
            Pattern::StaminaStrumming => "R-R-R-R-Y-Y-Y-Y-B-B-B-B-O-O-O-O strummed",
        }
    }
}

/// One note (or chord) of a track, with the patterns it's part of.
pub struct Noted {
    pub tick: i64,
    /// When it's played (ms), at the speed asked for.
    pub ms: f64,
    pub chord: bool,
    pub patterns: [bool; COUNT],
}

/// Every note of `t` played at `speed` percent, with its patterns.
pub fn by_note(t: &Track, speed: u32) -> Vec<Noted> {
    let (mut times, masks, strums) = notes(t);
    for ms in &mut times {
        *ms *= 100.0 / f64::from(speed.max(1));
    }
    let ticks = t.note_groups.iter().filter(|g| mask(g) != 0).map(|g| g[0].tick);
    let found = found(&times, &masks, &strums);
    ticks.zip(times).zip(masks).zip(found).map(|(((tick, ms), m), patterns)| Noted { tick, ms, chord: m.count_ones() > 1, patterns }).collect()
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
    // The middle of a sweep (R-Y-R-Y in G-R-Y-R-Y-B) looks like a short trill; it isn't one.
    for f in &mut found {
        if f[Pattern::Sweeps as usize] {
            f[Pattern::Trills as usize] = false;
        }
    }
    found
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
        Pattern::StaminaStrumming => 0.28,
        Pattern::Ladders | Pattern::Quints | Pattern::QuintZigs | Pattern::Chimneys | Pattern::ReverseChimneys => 0.0,
    };
    share >= f32::max(top_5_percent, 0.02)
}

/// How many notes of a pattern make a real section of it, whatever the chart's length: more than
/// 85% of library charts have (measured on 31,700 Expert guitar charts), and at least 64.
fn section_notes(p: Pattern) -> f32 {
    let p85 = match p {
        Pattern::Trills => 161.0,
        Pattern::StaminaStrumming => 141.0,
        Pattern::Sweeps => 125.0,
        Pattern::Triplets => 102.0,
        _ => 0.0,
    };
    f32::max(p85, 64.0)
}

/// Whether a track gets pattern `k`'s tag: it's full of it (`shown`), or has a real section of it.
pub fn tagged(s: &Shares, k: usize) -> bool {
    let p = Pattern::ALL[k];
    shown(p, s[k]) || s[k] * s[COUNT] >= section_notes(p)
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
        let all: Vec<Shares> = charts.iter().filter_map(|c| for_local_chart(c).0).collect();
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
