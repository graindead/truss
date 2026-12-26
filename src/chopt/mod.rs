// Ported from CHOpt (https://github.com/GenericMadScientist/CHOpt), the Star Power optimiser for
// Clone Hero by Raymond Wright. Copyright (C) 2020-2026 Raymond Wright. Rust port for Truss.
//
// This program is free software: you can redistribute it and/or modify it under the terms of
// the GNU General Public License as published by the Free Software Foundation, either version 3
// of the License, or (at your option) any later version.
//
// This program is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY;
// without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See
// the GNU General Public License for more details.

//! Star Power path optimiser: a Rust port of CHOpt's Clone Hero engine for five-fret
//! instruments. Finds the activations that score the most and draws the path as an image.

mod builder;
pub mod draw;
mod engine;
mod more;
mod optimiser;
mod plan;
mod points;
mod processed;
mod song;
mod sp;
mod sprites;
mod time;

pub use builder::PathImage;
pub use engine::Version;
pub use more::{More, Slip, more};
pub use plan::Plan;
pub use song::{Difficulty, Instrument, Song};

use std::sync::atomic::AtomicBool;

/// Which game rules and how the player plays (all as in CHOpt's options).
#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    /// The CHOpt release to match, or CHOpt-TR. A song is read for one (see `load`), and its paths are too.
    pub version: Version,
    pub instrument: Instrument,
    pub difficulty: Difficulty,
    /// Clone Hero's precision mode (tighter timing windows).
    pub precision: bool,
    /// Squeeze, 0-100 %.
    pub squeeze: u32,
    /// Early whammy, 0-100 %.
    pub early_whammy: u32,
    /// Milliseconds of whammy lost at the start of each sustain.
    pub lazy_whammy_ms: u32,
    /// Milliseconds after an activation before whammy counts again.
    pub whammy_delay_ms: u32,
    /// CHOpt-TR only: let go of whammied sustains early where they overlap, which counts the
    /// overlap twice.
    pub overlaps: bool,
    /// Calibration, -200..200 ms (not offered in Truss: only for comparing with CHOpt).
    pub video_lag_ms: i32,
    /// Song speed in %, a multiple of 5.
    pub speed: u32,
    pub lefty: bool,
    /// How solid activations are drawn, 0-100 %.
    pub activation_opacity: u32,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            version: Version::default(),
            instrument: Instrument::Guitar,
            difficulty: Difficulty::Expert,
            precision: false,
            squeeze: 100,
            early_whammy: 100,
            lazy_whammy_ms: 0,
            whammy_delay_ms: 0,
            overlaps: false,
            video_lag_ms: 0,
            speed: 100,
            lefty: false,
            activation_opacity: 33,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Output {
    /// CHOpt's text summary: the path, scores and how to hit each activation.
    pub summary: String,
    pub image: PathImage,
    pub plan: std::sync::Arc<Plan>,
}

/// Reads a chart as this CHOpt release does: `notes` is a notes.chart or notes.mid, `ini` the
/// song.ini (may be empty).
pub fn load(notes: &[u8], is_midi: bool, ini: &[u8], version: Version) -> Result<Song, String> {
    let meta = song::parse_ini(ini);
    if is_midi { song::parse_midi(notes, &meta, version) } else { song::parse_chart(notes, &meta, version) }
}

/// A song made ready to look for paths in, with these options.
struct Search {
    song: Song,
    tm: time::TempoMap,
    time_map: time::SpTimeMap,
    settings: points::PathingSettings,
}

impl Search {
    fn new(mut song: Song, opts: &Options) -> Self {
        let speed = (opts.speed.clamp(5, 5000) / 5 * 5) as i32;
        song.speedup(speed);
        let engine = engine::Engine { speed, ..engine::Engine::clone_hero(opts.precision, song.version) };
        let mut settings = points::PathingSettings::new(engine);
        settings.squeeze = squeeze(opts.squeeze);
        // Independent of squeeze, as in CHOpt.
        settings.early_whammy = opts.early_whammy.min(100) as f64 / 100.0;
        settings.lazy_whammy = opts.lazy_whammy_ms as f64 / 1000.0;
        settings.whammy_delay = opts.whammy_delay_ms as f64 / 1000.0;
        settings.overlaps = opts.overlaps;
        settings.video_lag = opts.video_lag_ms.clamp(-200, 200) as f64 / 1000.0;
        let tm = song.tempo_map.clone();
        let time_map = time::SpTimeMap::new(tm.clone(), engine.sp_mode());
        Search { song, tm, time_map, settings }
    }

    fn with_squeeze(&self, percent: u32) -> Self {
        let mut settings = self.settings.clone();
        settings.squeeze = squeeze(percent);
        Search { song: self.song.clone(), tm: self.tm.clone(), time_map: self.time_map.clone(), settings }
    }

    fn process(&self, track: &song::NoteTrack) -> processed::ProcessedSong {
        processed::ProcessedSong::new(track, &self.time_map, &[], &self.settings)
    }

    /// The best path that activates on each of `done`, and otherwise not before `from`.
    fn path(&self, song: &processed::ProcessedSong, cancel: &AtomicBool, done: &[usize], from: usize) -> Option<processed::Path> {
        let mut optimiser = optimiser::Optimiser::new(song, cancel, &self.settings);
        (optimiser.done, optimiser.from) = (done.to_vec(), from);
        optimiser.optimal_path()
    }
}

fn squeeze(percent: u32) -> f64 {
    (percent.min(100) as f64 / 100.0).max(0.001)
}

/// The frets still held from earlier notes at an early release, a bit each.
fn held_at(track: &song::NoteTrack, tm: &time::TempoMap, l: &sp::LetGo) -> u8 {
    let before = track.notes.iter().take_while(|n| n.position < l.next);
    before.fold(0, |held, n| (0..6).filter(|&i| n.lengths[i] > 0 && tm.tick_to_beats(n.position + n.lengths[i]) > l.beat).fold(held, |h, i| h | 1 << i))
}

/// Finds the best path, by the rules the song was read for. `cancel` stops it early (returning an error).
pub fn run(song: Song, opts: &Options, cancel: &AtomicBool) -> Result<Output, String> {
    let Some(track) = song.tracks.get(&(opts.instrument, opts.difficulty)).cloned() else {
        return Err(format!("This chart has no {} {} part.", opts.difficulty, opts.instrument));
    };
    let search = Search::new(song, opts);
    let Search { song, tm, time_map, .. } = &search;
    let mut image = PathImage::new(song, &track, &format!("{} {}", opts.difficulty, opts.instrument), opts.lefty);
    image.set_activation_opacity(opts.activation_opacity);
    let processed = search.process(&track);
    let optimiser = optimiser::Optimiser::new(&processed, cancel, &search.settings);
    let Some(path) = optimiser.optimal_path() else {
        return Err(if optimiser.gave_up() { "This chart has too many possible paths to look through." } else { "Cancelled" }.into());
    };
    let mut summary = processed.path_summary(&path);
    image.add_sp_phrases(&track, tm, &[]);
    image.add_sp_acts(&processed.points, tm, &path);
    image.add_measure_values(&processed.points, tm, &path);
    image.add_sp_percent_values(&processed.sp_data, time_map, &processed.points, &path, &processed);
    image.set_total_score(&processed, &path);
    if let Some(last) = path.activations.last() {
        // Where sustains are let go of early, up to the end of the last activation.
        let end = processed.points.get(last.act_end).position.beat;
        image.let_go = processed.sp_data.let_go.iter().filter(|l| l.beat <= end).map(|l| (l.beat, (l.late * 1000.0).round() as i32, held_at(&track, tm, l))).collect();
        let mut measures: Vec<usize> = image.let_go.iter().map(|(b, ..)| image.measure(*b)).collect();
        measures.dedup();
        if !measures.is_empty() {
            let runs = measures.chunk_by(|a, b| b - a == 1).map(|r| if r.len() == 1 { r[0].to_string() } else { format!("{}-{}", r[0], r[r.len() - 1]) });
            summary += &format!("\nEarly releases: measure{} {}", if measures.len() == 1 { "" } else { "s" }, runs.collect::<Vec<_>>().join(", "));
        }
    }
    let plan = Plan::new(&processed.points, tm, &path, &image.blue_ranges).into();
    Ok(Output { summary, image, plan })
}

#[cfg(test)]
mod tests;
