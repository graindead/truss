//! What goes with a CHOpt-TR path: easier ones and what they cost, and what to do when a phrase or
//! an activation is missed. (Truss's own: CHOpt has nothing like it.)

use super::processed::Path;
use super::song::NoteTrack;
use super::{Options, Search};
use super::Song;
use std::sync::atomic::AtomicBool;

/// The squeezes tried for an easier path.
const SQUEEZES: [u32; 4] = [75, 50, 25, 0];
/// How long after an activation should have been, in beats, it counts as missed.
const TOO_LATE: f64 = 4.0;

/// The best path with less squeeze.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Easier {
    pub squeeze: u32,
    /// What it scores less than the best path.
    pub lost: i32,
}

/// What went wrong, counted from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slip {
    Phrase(usize),
    Activation(usize),
}

/// The best that's left after a slip, everything before it having gone to plan.
#[derive(Debug, Clone, PartialEq)]
pub struct Backup {
    pub slip: Slip,
    /// Where it happens, in beats.
    pub at: f64,
    /// Where to activate from there on, in beats.
    pub next: Vec<f64>,
    /// Those are the best path's.
    pub same: bool,
    /// What the path scores less for it.
    pub lost: i32,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct More {
    pub easier: Vec<Easier>,
    pub backups: Vec<Backup>,
}

fn starts(path: &Path) -> Vec<usize> {
    path.activations.iter().map(|a| a.act_start).collect()
}

/// Works all of it out. `None` if cancelled, or there's too much to look through.
pub fn more(song: Song, opts: &Options, cancel: &AtomicBool) -> Option<More> {
    let track = song.tracks.get(&(opts.instrument, opts.difficulty))?.clone();
    let search = Search::new(song, opts);
    let whole = search.process(&track);
    let best = search.path(&whole, cancel, &[], 0)?;
    let mut out = More { easier: easier(&search, &track, opts, &best, cancel)?, backups: vec![] };
    let planned = starts(&best);
    let points = &whole.points;
    let beat = |p: usize| points.get(p).position.beat;
    let backup = |slip, at, from: usize, path: Path| {
        let all = starts(&path);
        let kept = planned.iter().take_while(|s| **s < from).count();
        let next = || all.iter().skip(kept);
        Backup { slip, at, next: next().map(|&s| beat(s)).collect(), same: next().eq(planned.iter().skip(kept)), lost: best.score_boost - path.score_boost }
    };

    // A missed phrase: the chart without it.
    let ends: Vec<usize> = (0..points.len()).filter(|&i| points.get(i).is_sp_granting_note).collect();
    if ends.len() == track.sp_phrases().len() {
        for (i, &end) in ends.iter().enumerate() {
            let mut without = track.clone();
            let mut phrases = track.sp_phrases().to_vec();
            phrases.remove(i);
            without.set_sp_phrases(phrases);
            let song = search.process(&without);
            if song.points.len() != points.len() {
                continue;
            }
            // Everything up to its end has been done as planned; or up to its start, when an
            // activation inside it needs its whammy.
            let first = track.sp_phrases()[i].position as f64 / search.song.resolution as f64;
            let start = (0..end).rev().take_while(|&p| beat(p) >= first).last().unwrap_or(end);
            for from in [end + 1, start] {
                let done: Vec<usize> = planned.iter().copied().filter(|s| *s < from).collect();
                let path = search.path(&song, cancel, &done, from)?;
                if starts(&path).starts_with(&done) {
                    out.backups.push(backup(Slip::Phrase(i + 1), beat(end), from, path));
                    break;
                }
            }
        }
    }
    // A missed activation: the next one is later.
    for (i, &start) in planned.iter().enumerate() {
        let from = (start..points.len()).find(|&p| beat(p) >= beat(start) + TOO_LATE).unwrap_or(points.len());
        let path = search.path(&whole, cancel, &planned[..i], from)?;
        if starts(&path).starts_with(&planned[..i]) {
            let mut b = backup(Slip::Activation(i + 1), beat(start), start, path);
            b.same = false;
            out.backups.push(b);
        }
    }
    out.backups.sort_by(|a, b| a.at.total_cmp(&b.at));
    Some(out)
}

fn easier(search: &Search, track: &NoteTrack, opts: &Options, best: &Path, cancel: &AtomicBool) -> Option<Vec<Easier>> {
    let mut out: Vec<Easier> = vec![];
    for squeeze in SQUEEZES.into_iter().filter(|s| *s < opts.squeeze) {
        let search = search.with_squeeze(squeeze);
        let path = search.path(&search.process(track), cancel, &[], 0)?;
        let e = Easier { squeeze, lost: best.score_boost - path.score_boost };
        // As good with less squeeze: only that one.
        if out.last().is_some_and(|l| l.lost >= e.lost) {
            out.pop();
        }
        out.push(e);
    }
    Some(out)
}
