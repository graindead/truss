//! What a path asks for, kept beside its picture so a real play can be held up to it. (Truss's
//! own: CHOpt has nothing like it.)

use super::points::PointSet;
use super::processed::Path;
use super::time::TempoMap;

/// Something that scores: a note, or a step of a sustain.
#[derive(Debug, Clone, Copy)]
pub struct Scoring {
    pub beat: f64,
    /// Seconds into the song, at the speed the path was found for.
    pub at: f64,
    /// What it's worth again under Star Power.
    pub value: i32,
    pub sustain: bool,
    /// The last note of a Star Power phrase.
    pub grants: bool,
}

/// An activation: the first and last of `Plan::scoring` it's meant to cover, and where it's drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Planned {
    pub first: usize,
    pub last: usize,
    pub beats: (f64, f64),
    /// Where it would run out by itself. Past `beats` when the notes there are to be hit after it.
    pub ends: f64,
}

#[derive(Debug, Clone)]
pub struct Plan {
    pub scoring: Vec<Scoring>,
    pub activations: Vec<Planned>,
    /// What the activations add.
    pub boost: i32,
    tempo: TempoMap,
}

impl Plan {
    /// `drawn`: the activations' ranges in the picture, one for each.
    pub fn new(points: &PointSet, tempo: &TempoMap, path: &Path, drawn: &[(f64, f64)]) -> Self {
        Plan {
            scoring: points
                .points
                .iter()
                .map(|p| Scoring { beat: p.position.beat, at: tempo.beats_to_seconds(p.position.beat), value: p.value, sustain: p.is_hold_point, grants: p.is_sp_granting_note })
                .collect(),
            activations: path.activations.iter().zip(drawn).map(|(a, d)| Planned { first: a.act_start, last: a.act_end, beats: *d, ends: a.sp_end }).collect(),
            boost: path.score_boost,
            tempo: tempo.clone(),
        }
    }

    /// A place in the chart, as the game counts it, in beats and in seconds.
    pub fn place(&self, tick: i64) -> (f64, f64) {
        let beat = self.tempo.tick_to_beats(tick.clamp(0, i64::from(i32::MAX)) as i32);
        (beat, self.tempo.beats_to_seconds(beat))
    }

    /// The last thing that scores, in beats.
    pub fn end(&self) -> f64 {
        self.scoring.last().map_or(0.0, |p| p.beat)
    }
}
