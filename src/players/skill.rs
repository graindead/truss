//! Skill points: one number for how good a player is on an instrument, built the way osu!'s
//! performance points (pp) are. Each counted run earns points from how hard the chart was and how
//! well it was played; a player's total adds their best runs with shrinking weights, so a few
//! great runs count for far more than a pile of easy ones.
//!
//! Following osu!: a difficulty value that grows with the cube of the chart's level, a bonus for
//! long charts, a miss penalty (softer than osu!'s) that's gentler on long charts, a separate accuracy value, the two
//! combined as a 1.1-norm, and a small bonus for how many charts count. osu! splits difficulty
//! into aim and speed; Fretwork rates a chart as one number, so here there's one difficulty value.
//!
//! Only rated Expert runs count, at normal speed or faster, without modifiers that make the
//! notes easier (the same runs as "Hardest FCs"). Unrated charts earn nothing.

/// Shown next to the number: points from different versions of the formula don't compare.
pub const VERSION: &str = "v9";
/// Each run counts this much less than the one above it (osu!'s 0.95).
pub const DECAY: f64 = 0.95;
/// Runs past this many add next to nothing (0.95^100 is under 0.6%), so they're left out.
pub const COUNTED: usize = 100;

/// Difficulty value per level cubed.
const DIFFICULTY: f64 = 1.2;
/// Everything (runs and the bonus) is scaled by this, which changes no one's order: with osu!'s
/// constants as they are, totals came out in the tens of thousands. A 1000-note tier 6 full combo
/// comes to about 145 points.
const SCALE: f64 = 0.35;
/// osu!'s accuracy value for a map of overall difficulty OD is 2.83 x 1.52163^OD x accuracy^24.
/// Clone Hero's hit window is fixed, so this uses OD 8; Precision Mode, with its narrower window,
/// counts as OD 10.
const OD: f64 = 8.0;
const OD_PRECISION: f64 = 10.0;
/// Faster than this counts as this for difficulty. How much harder a chart gets with speed is
/// estimated (Fretwork measured it up to 150%), and far past that the estimate runs away: a
/// 4-note chart at 5000% came out as tier 13.
pub const SPEED_CAP: u32 = 300;
/// Charts with fewer notes than this earn that share of their points (50 notes: a quarter), as a
/// handful of notes shows little whatever the speed. osu! has no such cut; its star rating is
/// already low for tiny maps.
const SHORT: f64 = 200.0;
/// Past LONG_FROM notes, the length bonus grows by this much for each tenfold (osu!'s 0.5, from
/// 2000 notes there; later here, so only medleys and full albums get it).
const LONG_FROM: f64 = 3500.0;
const LONG_BONUS: f64 = 0.5;
/// Misses allowed before a run's points about halve, per square root of its notes.
const MISS_ALLOWANCE: f64 = 1.0;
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

    // osu!'s length bonus: up to 35% more by 2000 notes. Past LONG_FROM notes, LONG_BONUS more for
    // each tenfold (a 35,000-note full album gets 85% more than a short chart).
    let length = 0.95 + 0.4 * (notes / 2000.0).min(1.0) + if notes > LONG_FROM { LONG_BONUS * (notes / LONG_FROM).log10() } else { 0.0 };
    // osu!'s miss penalty shape, 0.96 / (misses / allowance + 1): any miss costs 4%, and the
    // points roughly halve once the misses reach the allowance. osu! allows 4 x ln(objects)^0.94
    // (about 29 at 3500), made for maps where every miss breaks a combo; Clone Hero charts run to
    // thousands of notes and a few misses are a far smaller slip, so the allowance here grows with
    // the square root of the notes instead: about 22 at 500 notes, 59 at 3500.
    let misses = f64::from(p.misses);
    let miss = if misses > 0.0 { 0.96 / (misses / (MISS_ALLOWANCE * notes.sqrt()) + 1.0) } else { 1.0 };
    let difficulty = DIFFICULTY * p.level.max(0.0).powi(3) * length * miss * (0.5 + acc / 2.0);

    // osu!'s accuracy value, which doesn't depend on difficulty, only on the hit window and how
    // many notes the accuracy is measured over.
    let od = if p.precision { OD_PRECISION } else { OD };
    let accuracy = 2.83 * 1.52163_f64.powf(od) * acc.powi(24) * (notes / 1000.0).powf(0.3).min(1.15);

    let short = (f64::from(p.notes) / SHORT).min(1.0);
    short * SCALE * MULTIPLIER * (difficulty.powf(1.1) + accuracy.powf(1.1)).powf(1.0 / 1.1)
}

/// A player's total from their runs' points: best first, each worth DECAY times the one before,
/// plus osu!'s bonus for how many runs count (up to about 146 points here, near the full amount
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
