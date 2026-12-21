//! The Truss Rating (TR): one number for how good a player is on an instrument, built the way osu!'s
//! performance points (pp) are. Each counted run earns points from how hard the chart was and how
//! well it was played; a player's total adds their best runs with shrinking weights, so a few
//! great runs count for far more than a pile of easy ones.
//!
//! Following osu!: a difficulty value that grows with the cube of the chart's level (a long
//! chart counts as a higher one), a miss penalty that's gentler on long charts, a separate accuracy value (smaller
//! on easy charts), the two combined as a 1.1-norm, and a small bonus for how many charts count. osu! splits difficulty
//! into aim and speed; Fretwork rates a chart as one number, so here there's one difficulty value.
//!
//! A chart's level is Fretwork's, plus (v12) how much harder or easier its notes make it than
//! Fretwork says: peak note speed, HOPOs and taps, chord changes, reach and the like, fitted on
//! players' runs and kept in the bundled ratings (`Rating::shift`, at most 2 levels either way).
//!
//! Only rated Expert runs count, at normal speed or faster, without modifiers that make the
//! notes easier (the same runs as "Hardest FCs"). Unrated charts earn nothing.

/// Shown next to the number: points from different versions of the formula don't compare.
pub const VERSION: &str = "v12";
/// Each run counts this much less than the one above it (osu!'s 0.95).
pub const DECAY: f64 = 0.95;
/// Runs past this many add next to nothing (0.95^100 is under 0.6%), so they're left out.
pub const COUNTED: usize = 100;

/// Difficulty value per level cubed.
const DIFFICULTY: f64 = 1.2;
/// Everything (runs and the bonus) is scaled by this, which changes no one's order: with osu!'s
/// constants as they are, totals came out in the tens of thousands. A 1000-note tier 6 full combo
/// comes to about 135 points before its shift. (v9's was 0.35, v10's 0.38; v12's shifts raise the
/// charts people play well more than others, so this keeps the median player's total where it
/// was.)
const SCALE: f64 = 0.326;
/// osu!'s accuracy value for a map of overall difficulty OD is 2.83 x 1.52163^OD x accuracy^24.
/// Clone Hero's hit window is fixed, so this uses OD 8; Precision Mode, with its narrower window,
/// counts as OD 10.
const OD: f64 = 8.0;
const OD_PRECISION: f64 = 10.0;
/// Below this level the accuracy value shrinks with the square of the level. osu!'s doesn't look
/// at difficulty, which made any easy full combo worth half of a tier 4 one.
const FULL_ACCURACY_LEVEL: f64 = 6.0;
/// Faster than this counts as this for difficulty. How much harder a chart gets with speed is
/// estimated (Fretwork measured it up to 150%), and far past that the estimate runs away: a
/// 4-note chart at 5000% came out as tier 13.
pub const SPEED_CAP: u32 = 300;
/// Charts with fewer notes than this earn that share of their points (50 notes: a quarter), as a
/// handful of notes shows little whatever the speed. osu! has no such cut; its star rating is
/// already low for tiny maps.
const SHORT: f64 = 200.0;
/// Past LONG_FROM notes, a chart counts as this many levels harder for each tenfold: staying
/// clean for a whole album is hard however even it is. Measured on the best runs of 82 players,
/// beginners to the top 10 (31,000 charts): ten times the notes made a full combo as unlikely
/// as 2.8 more levels did (2.6 to 3.0). A little under that, as the gain in telling players
/// apart levels off.
const LONG_FROM: f64 = 1000.0;
const LONG_LEVELS: f64 = 2.5;
/// Misses allowed before a run's points about halve, per square root of its notes. Chosen by what
/// best told, from half of twelve players' charts, who'd do better on the other half (about
/// 14,000 runs): 0.2 to 0.4 did best (right for 89% of pairs, against 84% with v9's 1.0).
const MISS_ALLOWANCE: f64 = 0.3;
/// osu!'s final multiplier.
const MULTIPLIER: f64 = 1.14;

/// One run, as the formula sees it.
#[derive(Debug, Clone, Copy)]
pub struct Play {
    /// The chart's tier as a continuous number at the speed played (5.5 is halfway through
    /// tier 5; it keeps going past 6). Drums are on the same footing as frets.
    pub level: f64,
    /// Notes in the chart, and those missed or overhit (each one broke the combo).
    pub notes: u32,
    pub misses: u32,
    /// Notes hit, in percent.
    pub accuracy: f64,
    pub precision: bool,
}

/// The points one run earns.
pub fn points(p: Play) -> f64 {
    let notes = f64::from(p.notes.max(1));
    let acc = (p.accuracy / 100.0).clamp(0.0, 1.0);

    // osu!'s length bonus as far as LONG_FROM notes, then extra levels: a 10,000-note album at
    // level 8 counts as level 10.5.
    let length = 0.95 + 0.4 * notes.min(LONG_FROM) / 2000.0;
    let level = p.level.max(0.0) + LONG_LEVELS * (notes / LONG_FROM).log10().max(0.0);
    // osu!'s miss penalty shape, 0.96 / (misses / allowance + 1): any miss costs 4%, and the
    // points roughly halve once the misses reach the allowance. osu! allows 4 x ln(objects)^0.94
    // (about 29 at 3500); here it grows with the square root of the notes: about 7 at 500 notes,
    // 18 at 3500 (see MISS_ALLOWANCE).
    let misses = f64::from(p.misses);
    let miss = if misses > 0.0 { 0.96 / (misses / (MISS_ALLOWANCE * notes.sqrt()) + 1.0) } else { 1.0 };
    let difficulty = DIFFICULTY * level.powi(3) * length * miss * (0.5 + acc / 2.0);

    // osu!'s accuracy value, from the hit window and how many notes the accuracy is measured
    // over; here an easy chart's is smaller too.
    let od = if p.precision { OD_PRECISION } else { OD };
    let easy = (p.level / FULL_ACCURACY_LEVEL).clamp(0.0, 1.0).powi(2);
    let accuracy = 2.83 * 1.52163_f64.powf(od) * acc.powi(24) * (notes / 1000.0).powf(0.3).min(1.15) * easy;

    let short = (f64::from(p.notes) / SHORT).min(1.0);
    short * SCALE * MULTIPLIER * (difficulty.powf(1.1) + accuracy.powf(1.1)).powf(1.0 / 1.1)
}

/// A player's total from their runs' points: best first, each worth DECAY times the one before,
/// plus osu!'s bonus for how many runs count (up to about 158 points here, near the full amount
/// by 1000 runs).
pub fn total(points: impl IntoIterator<Item = f64>) -> f64 {
    let mut p: Vec<f64> = points.into_iter().filter(|p| p.is_finite() && *p > 0.0).collect();
    p.sort_by(|a, b| b.total_cmp(a));
    let weighted: f64 = p.iter().take(COUNTED).zip(std::iter::successors(Some(1.0), |w| Some(w * DECAY))).map(|(p, w)| p * w).sum();
    weighted + bonus(p.len())
}

fn bonus(runs: usize) -> f64 {
    if runs == 0 { 0.0 } else { SCALE * 416.6667 * (1.0 - 0.995_f64.powi(runs.min(1000) as i32)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn play(level: f64, notes: u32, misses: u32) -> Play {
        Play { level, notes, misses, accuracy: 100.0 * f64::from(notes - misses) / f64::from(notes), precision: false }
    }

    #[test]
    fn best_runs_count_most() {
        assert_eq!(total([]), 0.0);
        assert!((total([10.0, 20.0]) - (20.0 + 10.0 * DECAY + bonus(2))).abs() < 1e-9);
        // However many runs, the total stays under 20 times the best one, plus the bonus.
        assert!(total(vec![100.0; 5000]) < 100.0 / (1.0 - DECAY) + SCALE * 417.0);
        assert_eq!(total([f64::NAN, -5.0, 0.0]), 0.0);
    }

    #[test]
    fn points_make_sense() {
        let fc = points(play(6.0, 1000, 0));
        assert!((100.0..200.0).contains(&fc), "{fc}");
        assert!(points(play(8.0, 1000, 0)) > fc);
        assert!(points(play(6.0, 1000, 5)) < fc);
        assert!(points(play(6.0, 1000, 20)) < points(play(6.0, 1000, 5)));
        // What some runs come to (worked out apart from this code too).
        for (level, notes, misses, want) in
            [(6.0, 1000, 0, 134.7), (8.0, 1000, 0, 284.6), (8.0, 1000, 1, 249.7), (8.0, 1000, 10, 140.3), (8.0, 10_000, 0, 617.4), (8.0, 10_000, 5, 512.3)]
        {
            let p = points(play(level, notes, misses));
            assert!((p - want).abs() < 0.1, "{level} {notes} {misses} {p}");
        }
        // A full album's full combo beats a short one two levels up... but not three.
        let album = points(play(8.0, 15_000, 0));
        assert!(album > points(play(10.0, 1000, 0)) && album < points(play(11.0, 1000, 0)));
        // An easy full combo is worth little next to a harder one.
        assert!(points(play(1.0, 1000, 0)) < 0.05 * points(play(4.0, 1000, 0)));
        // The same number of misses hurts less on a longer chart.
        let short = points(play(6.0, 500, 10)) / points(play(6.0, 500, 0));
        let long = points(play(6.0, 3000, 10)) / points(play(6.0, 3000, 0));
        assert!(long > short);
        assert!(points(Play { precision: true, ..play(6.0, 1000, 0) }) > fc);
        for level in [-2.0, 0.0, 3.0, 12.0] {
            for misses in [0, 50, 100] {
                let p = points(play(level, 100, misses));
                assert!(p.is_finite() && p >= 0.0, "{level} {misses} {p}");
            }
        }
        assert!(points(Play { notes: 0, misses: 0, accuracy: 0.0, ..play(5.0, 1, 0) }).is_finite());
        // A handful of notes earns next to nothing, however hard they're rated.
        assert!(points(play(13.0, 4, 0)) < 0.05 * points(play(13.0, 1000, 0)));
        let half = points(play(6.0, 100, 0)) / points(play(6.0, 200, 0));
        assert!((0.4..0.55).contains(&half), "{half}");
    }
}
