//! A play held up to the Star Power path it was after: where Star Power was really used, what that
//! came to, and which notes were missed.

use crate::chopt::Plan;
use crate::sections::Play;

/// How far off a note can be hit and still count (seconds). Star Power switched on or off this
/// close to a note may have covered it either way, so it's taken as covered.
const WINDOW: f64 = 0.07;

/// A planned activation, one that was used, or both when they belong together.
#[derive(Debug, Clone, PartialEq)]
pub struct Activation {
    /// Which of the path's it is, from 1. None: it wasn't in the path.
    pub number: Option<usize>,
    /// Where they are, in beats.
    pub planned: Option<(f64, f64)>,
    pub played: Option<(f64, f64)>,
    /// Notes the path wanted covered that came before it was on, and after it had run out.
    pub late: usize,
    pub short: usize,
    /// About what it won or lost against the path, had every note been hit.
    pub points: i64,
}

impl Activation {
    pub fn result(&self) -> String {
        let notes = |n: usize| if n == 1 { "1 note".to_string() } else { format!("{n} notes") };
        match (self.planned, self.played) {
            (Some(_), None) => "Not used".into(),
            (None, _) => "Not in the path".into(),
            _ => match (self.late, self.short) {
                (0, 0) => "On path".into(),
                (l, 0) => format!("{} late", notes(l)),
                (0, s) => format!("Ended {} early", notes(s)),
                (l, s) => format!("{} late, ended {} early", notes(l), notes(s)),
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Comparison {
    pub score: Option<i64>,
    pub sp_score: Option<i64>,
    /// Star Power phrases hit, and in the song.
    pub phrases: Option<(u32, u32)>,
    pub missed: u32,
    /// How many of those came while Star Power was on (None: not known which they were, or when).
    pub missed_in_sp: Option<usize>,
    /// None: when Star Power was used isn't known.
    pub activations: Option<Vec<Activation>>,
    /// Where the missed notes are, in beats.
    pub missed_beats: Vec<f64>,
}

impl Comparison {
    pub fn new(plan: &Plan, play: &Play) -> Self {
        let detail = play.outcome.as_ref().and_then(|o| o.detail.as_ref());
        let ticks = play.missed_ticks.as_deref();
        let inside = |acts: &[(i64, i64)], t: i64| acts.iter().any(|a| (a.0..=a.1).contains(&t));
        Comparison {
            score: play.outcome.as_ref().map(|o| o.score),
            sp_score: detail.map(|d| d.sp),
            phrases: detail.map(|d| d.phrases).filter(|p| p.1 > 0),
            missed: play.missed(),
            missed_in_sp: ticks.zip(play.sp.as_deref()).map(|(m, acts)| m.iter().filter(|t| inside(acts, **t)).count()),
            activations: play.sp.as_deref().map(|acts| activations(plan, acts)),
            missed_beats: ticks.unwrap_or_default().iter().map(|t| plan.place(*t).0).collect(),
        }
    }

    /// Where Star Power was on, in beats.
    pub fn played(&self) -> Vec<(f64, f64)> {
        self.activations.iter().flatten().filter_map(|a| a.played).collect()
    }
}

fn activations(plan: &Plan, played: &[(i64, i64)]) -> Vec<Activation> {
    struct Used {
        beats: (f64, f64),
        at: (f64, f64),
    }
    let end = plan.end();
    // One still on at the end is played out past the last note.
    let used: Vec<Used> = played
        .iter()
        .map(|(on, off)| (plan.place(*on), plan.place(*off)))
        .map(|(on, off)| Used { beats: (on.0, off.0.min(end).max(on.0)), at: (on.1, off.1) })
        .collect();
    // Each goes with the planned one it shares the most time with.
    let mut shared: Vec<(f64, usize, usize)> = Vec::new();
    for (i, p) in plan.activations.iter().enumerate() {
        for (j, u) in used.iter().enumerate() {
            let both = p.beats.1.min(u.beats.1) - p.beats.0.max(u.beats.0);
            if both > 0.0 {
                shared.push((both, i, j));
            }
        }
    }
    shared.sort_by(|a, b| b.0.total_cmp(&a.0));
    let (mut of_plan, mut of_play) = (vec![None; plan.activations.len()], vec![None; used.len()]);
    for (_, i, j) in shared {
        if of_plan[i].is_none() && of_play[j].is_none() {
            (of_plan[i], of_play[j]) = (Some(j), Some(i));
        }
    }
    // What it's worth for one to be on, but for the notes `not` in it.
    let worth = |u: &Used, not: std::ops::Range<usize>| -> i64 {
        let on = plan.scoring.iter().enumerate().filter(|(k, s)| !not.contains(k) && (u.at.0..=u.at.1).contains(&s.at));
        on.map(|(_, s)| i64::from(s.value)).sum()
    };
    let mut out: Vec<Activation> = plan
        .activations
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let u = of_plan[i].map(|j| &used[j]);
            let (mut late, mut short, mut points) = (0, 0, 0i64);
            for s in &plan.scoring[p.first..=p.last] {
                let slack = if s.sustain { 0.0 } else { WINDOW };
                let (before, after) = u.map_or((false, false), |u| (s.at < u.at.0 - slack, s.at > u.at.1 + slack));
                if u.is_none() || before || after {
                    points -= i64::from(s.value);
                }
                late += usize::from(before && !s.sustain);
                short += usize::from(after && !s.sustain);
            }
            if let Some(u) = u {
                points += worth(u, p.first..p.last + 1);
            }
            Activation { number: Some(i + 1), planned: Some(p.beats), played: u.map(|u| u.beats), late, short, points }
        })
        .collect();
    out.extend(used.iter().zip(&of_play).filter(|(_, p)| p.is_none()).map(|(u, _)| Activation {
        number: None,
        planned: None,
        played: Some(u.beats),
        late: 0,
        short: 0,
        points: worth(u, 0..0),
    }));
    let start = |a: &Activation| a.planned.or(a.played).map_or(0.0, |r| r.0);
    out.sort_by(|a, b| start(a).total_cmp(&start(b)));
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::chopt::{self, Options, Output, Version};
    use std::sync::atomic::AtomicBool;

    /// 64 notes a beat apart (192 ticks), Star Power in the first and third measures.
    pub(crate) fn output() -> Output {
        let mut chart = String::from("[Song]\n{\n  Resolution = 192\n}\n[SyncTrack]\n{\n  0 = TS 4\n  0 = B 120000\n}\n[ExpertSingle]\n{\n");
        for i in 0..64 {
            chart.push_str(&format!("  {} = N {} 0\n", i * 192, i % 5));
            if i == 0 || i == 8 {
                chart.push_str(&format!("  {} = S 2 200\n", i * 192));
            }
        }
        chart.push_str("}\n");
        let song = chopt::load(chart.as_bytes(), false, b"", Version::default()).unwrap();
        chopt::run(song, &Options::default(), &AtomicBool::new(false)).unwrap()
    }

    pub(crate) fn play(at: &str, sp: Option<Vec<(i64, i64)>>, missed: &[i64]) -> Play {
        Play {
            chart: "AB".into(),
            at: at.into(),
            player: 0,
            who: String::new(),
            replay: false,
            instrument: "Guitar".into(),
            difficulty: "Expert".into(),
            speed: 100,
            sections: vec![crate::sections::Section { name: "One".into(), hit: 64 - missed.len() as u32, notes: 64 }],
            outcome: None,
            missed_ticks: Some(missed.to_vec()),
            sp,
            alone: true,
        }
    }

    #[test]
    fn activations_are_held_up_to_the_path() {
        let plan = output().plan;
        assert_eq!(plan.activations.len(), 1, "two phrases, one activation");
        let p = plan.activations[0];
        let tick = |i: usize| (plan.scoring[i].beat * 192.0).round() as i64;
        let (first, last) = (tick(p.first), tick(p.last));
        let one = |sp: Vec<(i64, i64)>| activations(&plan, &sp);

        let good = one(vec![(first - 20, last + 20)]);
        assert_eq!((good.len(), good[0].result().as_str(), good[0].points), (1, "On path", 0));
        // A hair after the note is still on it: it may have been hit late.
        assert_eq!(one(vec![(first + 10, last - 10)])[0].result(), "On path");
        // Three beats late: three notes not covered, and any it covers after the end count back.
        let late = &one(vec![(first + 3 * 192 - 60, last + 20)])[0];
        assert_eq!((late.late, late.short, late.result().as_str()), (3, 0, "3 notes late"));
        assert_eq!(late.points, -(p.first..p.first + 3).map(|i| i64::from(plan.scoring[i].value)).sum::<i64>());
        let short = &one(vec![(first - 20, last - 192 + 60)])[0];
        assert_eq!(short.result(), "Ended 1 note early");
        // Never used, or used somewhere else altogether.
        let none = one(vec![]);
        assert_eq!((none[0].result().as_str(), none[0].played), ("Not used", None));
        assert_eq!(none[0].points, -i64::from(plan.boost));
        let other = one(vec![(0, 100)]);
        assert_eq!(other.iter().map(Activation::result).collect::<Vec<_>>(), ["Not in the path", "Not used"]);
        // Still on when the song ends: the game counts it past the last note.
        let past = one(vec![(first - 20, 64 * 192 * 3)]);
        assert_eq!(past[0].played.unwrap().1, plan.end());
    }

    #[test]
    fn a_play_without_activation_times_still_compares() {
        let plan = output().plan;
        let c = Comparison::new(&plan, &play("x", None, &[192, 384]));
        assert_eq!((c.missed, c.missed_in_sp, c.activations.is_none()), (2, None, true));
        assert_eq!(c.missed_beats, [1.0, 2.0]);
        let c = Comparison::new(&plan, &play("x", Some(vec![(300, 900)]), &[192, 384]));
        assert_eq!((c.missed_in_sp, c.played().len()), (Some(1), 1));
    }

    /// The plays kept, against the best paths of the charts in a real library:
    /// TRUSS_TEST_LIBRARY="C:/path/to/Songs" TRUSS_TEST_PLAYS="C:/.../FST.plays" cargo test real_plays -- --nocapture
    /// Only reads. TRUSS_PLAY_OUT=<dir>: saves the first few pictures.
    #[test]
    fn real_plays_score_no_more_than_the_best_path() {
        let (Some(library), Some(file)) = (std::env::var_os("TRUSS_TEST_LIBRARY"), std::env::var_os("TRUSS_TEST_PLAYS")) else { return };
        let plays = crate::sections::history(&std::fs::read(file).unwrap());
        let wanted: std::collections::HashSet<&str> = plays.iter().map(|p| p.chart.as_str()).collect();
        let mut charts = std::collections::HashMap::new();
        let mut folders = vec![std::path::PathBuf::from(library)];
        while let Some(d) = folders.pop() {
            for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                let p = e.path();
                if e.file_type().is_ok_and(|t| t.is_dir()) {
                    folders.push(p);
                } else if matches!(p.file_name().and_then(|n| n.to_str()), Some("notes.chart" | "notes.mid")) {
                    let b = std::fs::read(&p).unwrap_or_default();
                    let id: String = <md5::Md5 as md5::Digest>::digest(&b).iter().map(|b| format!("{b:02X}")).collect();
                    if wanted.contains(id.as_str()) {
                        charts.insert(id, (p, b));
                    }
                }
            }
        }
        let (mut compared, mut over) = (0, 0);
        for p in &plays {
            let (Some((path, notes)), Some(o)) = (charts.get(&p.chart), &p.outcome) else { continue };
            let ini = std::fs::read(path.with_file_name("song.ini")).unwrap_or_default();
            let Ok(song) = chopt::load(notes, path.extension().is_some_and(|e| e == "mid"), &ini, Version::default()) else { continue };
            let opts = Options { speed: p.speed, precision: o.detail.as_ref().is_some_and(|d| d.modifiers.iter().any(|m| m == "precisionMode")), ..Options::default() };
            let Ok(mut out) = chopt::run(song, &opts, &AtomicBool::new(false)) else { continue };
            let c = Comparison::new(&out.plan, p);
            compared += 1;
            over += usize::from(o.score > i64::from(out.image.total_score));
            println!("{:>8} of {:>8}  sp {:>7} of {:>7}  missed {:>3}  {}", o.score, out.image.total_score, c.sp_score.unwrap_or(-1), out.plan.boost, c.missed, out.image.song_name);
            for a in c.activations.iter().flatten() {
                println!("          {:?} path {:?} you {:?} {} {:?}", a.number, a.planned, a.played, a.result(), a.points);
            }
            if let Some(dir) = std::env::var_os("TRUSS_PLAY_OUT").filter(|_| compared <= 3) {
                out.image.missed = c.missed_beats;
                chopt::draw::save_png(&out.image, &std::path::PathBuf::from(dir).join(format!("play-{compared}.png"))).unwrap();
            }
        }
        println!("{compared} of {} plays compared, {over} over the best path", plays.len());
        assert!(compared > 0);
    }
}
