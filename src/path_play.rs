//! A play held up to the Star Power path it was after: where Star Power was really used, what that
//! came to, and which notes were missed.

use crate::chopt::PathImage;
use crate::chopt::Plan;
use crate::sections::{Play, Squeezed};

/// How far off a note can be hit and still count (seconds). Star Power switched on or off this
/// close to a note may have covered it either way, so it's taken as covered.
const WINDOW: f64 = 0.07;

/// What an activation with nothing wrong with it is called.
pub const ON_PATH: &str = "On path";

/// A note whose timing decided whether Star Power counted for it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Squeeze {
    /// Which of the plan's it is.
    note: Option<usize>,
    pub beat: f64,
    pub kind: Kind,
    /// What it did to the activation's points.
    pub points: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Before it was switched on, but hit late enough to count.
    Squeeze,
    /// The path wanted that one, and it was hit before Star Power was on.
    MissedSqueeze,
    /// After it ran out, but hit early enough to count.
    Reverse,
    /// Hitting it earlier would have made it count.
    MissedReverse,
    /// Before it ran out, but hit after.
    Late,
    /// The end of a phrase, hit after Star Power had run out: it's kept for the next one.
    Saved,
    /// The path wanted that, but the phrase went into the activation that was on.
    NotSaved,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Squeeze => "Squeeze",
            Kind::MissedSqueeze => "Missed squeeze",
            Kind::Reverse => "Reverse squeeze",
            Kind::MissedReverse => "Missed reverse squeeze",
            Kind::Late => "Hit too late",
            Kind::Saved => "Phrase saved",
            Kind::NotSaved => "Phrase not saved",
        }
    }
    pub fn good(self) -> bool {
        matches!(self, Kind::Squeeze | Kind::Reverse | Kind::Saved)
    }
    /// Star Power counted for it.
    fn counted(self) -> bool {
        matches!(self, Kind::Squeeze | Kind::Reverse)
    }
}

/// A planned activation, one that was used, or both when they belong together.
#[derive(Debug, Clone, PartialEq)]
pub struct Activation {
    /// Which of the path's it is, from 1. None: it wasn't in the path.
    pub number: Option<usize>,
    /// Where they are, in beats.
    pub planned: Option<(f64, f64)>,
    pub played: Option<(f64, f64)>,
    /// Notes the path wanted covered that came before it was on, and after it had run out (but for
    /// those in `squeezes`).
    pub late: usize,
    pub short: usize,
    /// In the order they come. Empty, too, when they aren't known.
    pub squeezes: Vec<Squeeze>,
    /// About what it won or lost against the path, had every note been hit.
    pub points: i64,
}

impl Activation {
    pub fn result(&self) -> String {
        let notes = |n: usize| if n == 1 { "1 note".to_string() } else { format!("{n} notes") };
        match (self.planned, self.played) {
            (Some(_), None) => "Not used".into(),
            (None, _) => "Not in the path".into(),
            _ => {
                let lost = |k: Kind| self.squeezes.iter().filter(|s| s.kind == k && (s.points < 0 || k == Kind::NotSaved)).count();
                let several = |n: usize, one: &str, more: &str| if n == 1 { one.to_string() } else { format!("{n} {more}") };
                let mut parts = Vec::new();
                if self.late > 0 {
                    parts.push(format!("{} late", notes(self.late)));
                }
                if self.short > 0 {
                    parts.push(format!("ended {} early", notes(self.short)));
                }
                for (kind, one, more) in [
                    (Kind::MissedSqueeze, "missed squeeze", "missed squeezes"),
                    (Kind::MissedReverse, "missed reverse squeeze", "missed reverse squeezes"),
                    (Kind::Late, "last note hit too late", "last notes hit too late"),
                    (Kind::NotSaved, "phrase not saved", "phrases not saved"),
                ] {
                    match lost(kind) {
                        0 => {}
                        n => parts.push(several(n, one, more)),
                    }
                }
                let all = parts.join(", ");
                let mut letters = all.chars();
                letters.next().map_or(ON_PATH.into(), |c| c.to_uppercase().chain(letters).collect())
            }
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
            activations: play.sp.as_deref().map(|acts| activations(plan, acts, play.squeezed.as_ref(), ticks.unwrap_or_default())),
            missed_beats: ticks.unwrap_or_default().iter().map(|t| plan.place(*t).0).collect(),
        }
    }

    /// Marks the play on a path's picture (over the one there).
    pub fn draw_on(&self, image: &mut PathImage) {
        image.played = self.played();
        image.missed = self.missed_beats.clone();
        image.squeezed = self.activations.iter().flatten().flat_map(|a| &a.squeezes).map(|s| (s.beat, s.kind.good())).collect();
    }

    /// Where Star Power was on, in beats.
    fn played(&self) -> Vec<(f64, f64)> {
        self.activations.iter().flatten().filter_map(|a| a.played).collect()
    }
}

/// Star Power as it was used.
struct Used {
    beats: (f64, f64),
    at: (f64, f64),
}

/// The marked notes, each with the use of Star Power it was closest to.
fn squeezes(plan: &Plan, used: &[Used], marked: &Squeezed) -> Vec<(usize, Squeeze)> {
    let into = marked.into.iter().map(|t| (*t, true));
    let mut all: Vec<(usize, Squeeze)> = into
        .chain(marked.out.iter().map(|t| (*t, false)))
        .filter_map(|(tick, into)| {
            let (beat, at) = plan.place(tick);
            let note = plan.scoring.iter().position(|s| !s.sustain && (s.beat - beat).abs() < 1e-3);
            let far = |u: &Used| if into { (u.at.0 - at).max(at - u.at.1).max(0.0) } else { (u.at.1 - at).abs() };
            let (j, u) = used.iter().enumerate().min_by(|a, b| far(a.1).total_cmp(&far(b.1)))?;
            let kind = match note.map(|k| plan.scoring[k]) {
                _ if into && at <= u.at.0 => Kind::Squeeze,
                _ if into => Kind::Reverse,
                _ if at > u.at.1 => Kind::MissedReverse,
                Some(s) if s.grants => Kind::Saved,
                _ => Kind::Late,
            };
            Some((j, Squeeze { note, beat, kind, points: 0 }))
        })
        .collect();
    all.sort_by(|a, b| a.1.beat.total_cmp(&b.1.beat));
    all
}

fn activations(plan: &Plan, played: &[(i64, i64)], marked: Option<&Squeezed>, missed: &[i64]) -> Vec<Activation> {
    let end = plan.end();
    // One still on at the end is played out past the last note.
    let used: Vec<Used> = played
        .iter()
        .map(|(on, off)| (plan.place(*on), plan.place(*off)))
        .map(|(on, off)| Used { beats: (on.0, off.0.min(end).max(on.0)), at: (on.1, off.1) })
        .collect();
    let marks = marked.map(|m| squeezes(plan, &used, m)).unwrap_or_default();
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
    // Whether Star Power counted for one, by its mark if it has one, else by where it is.
    let mark = |k: usize| marks.iter().find(|(_, s)| s.note == Some(k));
    let covered = |k: usize, j: usize| match mark(k) {
        Some((of, s)) => s.kind.counted() && *of == j,
        None => (used[j].at.0..=used[j].at.1).contains(&plan.scoring[k].at),
    };
    let value = |k: usize| i64::from(plan.scoring[k].value);
    // What it's worth for one to be on, but for the notes `not` in it.
    let worth = |j: usize, not: std::ops::Range<usize>| -> i64 { (0..plan.scoring.len()).filter(|k| !not.contains(k) && covered(*k, j)).map(value).sum() };
    // Its squeezes, against the notes `wanted` in it.
    let its = |j: usize, wanted: std::ops::Range<usize>| -> Vec<Squeeze> {
        let points = |s: &Squeeze| match s.note {
            Some(k) if s.kind.counted() && !wanted.contains(&k) => value(k),
            Some(k) if !s.kind.counted() && wanted.contains(&k) => -value(k),
            _ => 0,
        };
        marks.iter().filter(|(of, _)| *of == j).map(|(_, s)| Squeeze { points: points(s), ..*s }).collect()
    };
    let mut out: Vec<Activation> = plan
        .activations
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let wanted = p.first..p.last + 1;
            let (mut late, mut short, mut points) = (0, 0, 0i64);
            let Some(j) = of_plan[i] else {
                return Activation { number: Some(i + 1), planned: Some(p.beats), played: None, late, short, squeezes: Vec::new(), points: -wanted.map(value).sum::<i64>() };
            };
            let u = &used[j];
            let hit = |k: usize| !missed.iter().any(|t| (plan.place(*t).0 - plan.scoring[k].beat).abs() < 1e-3);
            let mut squeezes = its(j, wanted.clone());
            for k in wanted.clone() {
                let s = &plan.scoring[k];
                // Without the game's marks, one this close to either end may have been covered.
                let slack = if s.sustain || marked.is_some() { 0.0 } else { WINDOW };
                if covered(k, j) || (u.at.0 - slack..=u.at.1 + slack).contains(&s.at) && mark(k).is_none() {
                    continue;
                }
                points -= value(k);
                if s.sustain || mark(k).is_some_and(|(of, _)| *of == j) {
                    continue;
                }
                if marked.is_some() && s.at < u.at.0 && s.at >= u.at.0 - WINDOW && hit(k) {
                    squeezes.push(Squeeze { note: Some(k), beat: s.beat, kind: Kind::MissedSqueeze, points: -value(k) });
                } else {
                    late += usize::from(s.at < u.at.0);
                    short += usize::from(s.at > u.at.1);
                }
            }
            points += worth(j, wanted);
            // A phrase the path wanted hit after Star Power had ended.
            let kept = (p.last + 1..plan.scoring.len()).take_while(|k| plan.scoring[*k].beat <= p.ends).find(|k| plan.scoring[*k].grants);
            if let Some(k) = kept.filter(|k| marked.is_some() && covered(*k, j) && hit(*k)) {
                squeezes.retain(|s| s.note != Some(k));
                squeezes.push(Squeeze { note: Some(k), beat: plan.scoring[k].beat, kind: Kind::NotSaved, points: 0 });
            }
            // Later than that, it wasn't a squeeze that failed.
            if late > 0 {
                let before = squeezes.len();
                squeezes.retain(|s| s.kind != Kind::MissedSqueeze);
                late += before - squeezes.len();
            }
            squeezes.sort_by(|a, b| a.beat.total_cmp(&b.beat));
            Activation { number: Some(i + 1), planned: Some(p.beats), played: Some(u.beats), late, short, squeezes, points }
        })
        .collect();
    out.extend((0..used.len()).filter(|j| of_play[*j].is_none()).map(|j| Activation {
        number: None,
        planned: None,
        played: Some(used[j].beats),
        late: 0,
        short: 0,
        squeezes: its(j, 0..0),
        points: worth(j, 0..0),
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
            squeezed: None,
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
        let one = |sp: Vec<(i64, i64)>| activations(&plan, &sp, None, &[]);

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
    fn squeezes_are_told_apart() {
        let plan = output().plan;
        let p = plan.activations[0];
        let tick = |i: usize| (plan.scoring[i].beat * 192.0).round() as i64;
        let (first, last) = (tick(p.first), tick(p.last));
        let one = |sp: (i64, i64), into: &[i64], out: &[i64]| activations(&plan, &[sp], Some(&Squeezed { into: into.to_vec(), out: out.to_vec() }), &[]).remove(0);
        let kinds = |a: &Activation| a.squeezes.iter().map(|s| (s.kind, s.points)).collect::<Vec<_>>();
        let value = |i: usize| i64::from(plan.scoring[i].value);

        // Both ends squeezed in, as the path has them: nothing won or lost.
        let a = one((first + 10, last - 10), &[first, last], &[]);
        assert_eq!((a.result().as_str(), a.points, kinds(&a)), ("On path", 0, vec![(Kind::Squeeze, 0), (Kind::Reverse, 0)]));
        // The same without the marks: neither counted.
        let a = one((first + 10, last - 10), &[], &[]);
        assert_eq!((a.result().as_str(), a.points), ("Ended 1 note early, missed squeeze", -value(p.first) - value(p.last)));
        // The last one not squeezed in, or hit too late to count.
        let a = one((first - 10, last - 10), &[], &[last]);
        assert_eq!((a.result().as_str(), a.points, kinds(&a)), ("Missed reverse squeeze", -value(p.last), vec![(Kind::MissedReverse, -value(p.last))]));
        let a = one((first - 10, last + 10), &[], &[last]);
        assert_eq!((a.result().as_str(), kinds(&a)), ("Last note hit too late", vec![(Kind::Late, -value(p.last))]));
        // Activated beats after that is just late.
        let a = one((first + 2 * 192 + 10, last + 10), &[], &[]);
        assert_eq!((a.result().as_str(), a.squeezes.len()), ("3 notes late", 0));
        // One the path didn't have.
        let a = one((first - 10, last + 182), &[last + 192], &[]);
        assert_eq!((a.result().as_str(), a.points, kinds(&a)), ("On path", value(p.last + 1), vec![(Kind::Reverse, value(p.last + 1))]));
        let a = one((first - 10, last + 182), &[], &[last + 192]);
        assert_eq!((a.result().as_str(), a.points, kinds(&a)), ("On path", 0, vec![(Kind::MissedReverse, 0)]));

        // The path wants the phrase right after it kept for later.
        let mut plan = Plan::clone(&plan);
        plan.scoring[p.last + 1].grants = true;
        plan.activations[0].ends = plan.scoring[p.last + 1].beat + 0.05;
        let one = |off: i64, out: &[i64], missed: &[i64]| activations(&plan, &[(first - 10, off)], Some(&Squeezed { into: Vec::new(), out: out.to_vec() }), missed).remove(0);
        let a = one(last + 202, &[last + 192], &[]);
        assert_eq!((a.result().as_str(), a.points, kinds(&a)), ("On path", 0, vec![(Kind::Saved, 0)]));
        let a = one(last + 2000, &[], &[]);
        assert_eq!((a.result().as_str(), kinds(&a)), ("Phrase not saved", vec![(Kind::NotSaved, 0)]));
        // Not when it was missed altogether, or Star Power had long ended.
        assert!(one(last + 202, &[], &[last + 192]).squeezes.is_empty());
        assert!(one(last + 5, &[], &[]).squeezes.is_empty());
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
                for s in &a.squeezes {
                    println!("              beat {:.2} {} {}", s.beat, s.kind.label(), s.points);
                }
            }
            if let Some(dir) = std::env::var_os("TRUSS_PLAY_OUT").filter(|_| compared <= 3) {
                c.draw_on(&mut out.image);
                chopt::draw::save_png(&out.image, &std::path::PathBuf::from(dir).join(format!("play-{compared}.png"))).unwrap();
            }
        }
        println!("{compared} of {} plays compared, {over} over the best path", plays.len());
        assert!(compared > 0);
    }
}
