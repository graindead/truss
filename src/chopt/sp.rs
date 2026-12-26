// Ported from CHOpt (https://github.com/GenericMadScientist/CHOpt)
// Copyright (C) 2020-2026 Raymond Wright. Rust port for Truss.
// Licensed under the GNU General Public License v3.0 or later.

//! Star Power drain and whammy gain.

use super::engine::SpEngineValues;
use super::points::PathingSettings;
use super::song::{Note, NoteTrack};
use super::time::{SpPosition, SpTimeMap};
use std::collections::BTreeSet;

const MEASURES_PER_BAR: f64 = 8.0;

/// The least and most Star Power possible at some time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpBar {
    pub min: f64,
    pub max: f64,
    pub values: SpEngineValues,
}

impl SpBar {
    pub fn new(min: f64, max: f64, values: SpEngineValues) -> Self {
        SpBar { min, max, values }
    }
    pub fn full_enough_to_activate(&self) -> bool {
        self.max >= self.values.minimum_to_activate
    }
    pub fn minimum_sufficient_to_activate(&self) -> bool {
        self.min >= self.values.minimum_to_activate
    }
}

#[derive(Debug, Clone, Copy)]
struct SpSustain {
    /// Where its note is: in ticks, or in beats by the 1.13.2 rules (see `note_position`).
    note_position: f64,
    whammy_start: SpPosition,
    whammy_end: SpPosition,
    burst_position: SpPosition,
    releasable_for_burst: bool,
}

#[derive(Debug, Clone, Copy)]
struct BeatRate {
    position: f64,
    net_sp_gain_rate: f64,
}

pub struct SpData {
    beat_rates: Vec<BeatRate>,
    sustains: Vec<SpSustain>,
    last_whammy_point: f64,
    initial_guesses: Vec<usize>,
    sp_gain_rate: f64,
    default_net_sp_gain_rate: f64,
    /// CHOpt 1.13.2's rules: overlapping sustains count as one, with no bursts.
    old_rules: bool,
    /// CHOpt-TR's: whammy is never counted twice.
    pub tr: bool,
    /// When sustains are let go of early (see `let_go`).
    pub let_go: Vec<LetGo>,
    /// When the whammy is held still (see `pause`).
    pub pauses: Vec<Pause>,
}

fn is_note_part_of_phrase(track: &NoteTrack, note: &Note) -> bool {
    track.is_sp_note(note.position)
}

fn note_end(n: &Note) -> i32 {
    n.position + n.max_length()
}

/// Groups of overlapping sustains, to know which note ends each group.
struct ExtendedSustains(Vec<(i32, i32, i32)>);

impl ExtendedSustains {
    fn new(notes: &[Note]) -> Self {
        let mut v: Vec<(i32, i32, i32)> = Vec::new(); // (start, end, terminating note)
        let mut cur: Option<(i32, i32, i32)> = None;
        for n in notes {
            if cur.is_none_or(|c| n.position >= c.1) {
                if let Some(c) = cur {
                    v.push(c);
                }
                cur = Some((n.position, note_end(n), n.position));
            }
            let e = note_end(n);
            if let Some(c) = cur.as_mut()
                && e > c.1
            {
                c.1 = e;
                c.2 = n.position;
            }
        }
        if let Some(c) = cur {
            v.push(c);
        }
        ExtendedSustains(v)
    }
    fn is_ender(&self, n: &Note) -> bool {
        let mut i = self.0.partition_point(|s| s.0 < n.position);
        if i != 0 && (i == self.0.len() || self.0[i].0 > n.position) {
            i -= 1;
        }
        self.0.get(i).is_some_and(|s| s.2 == n.position)
    }
}

fn round_back_to_resolution(beat: f64, resolution: i32) -> f64 {
    (beat * resolution as f64).floor() / resolution as f64
}

fn whammy_spans(track: &NoteTrack, s: &PathingSettings, tm: &SpTimeMap) -> Vec<SpSustain> {
    let engine = &s.engine;
    let ext = ExtendedSustains::new(&track.notes);
    let notes = &track.notes;
    let mut spans = Vec::new();
    for (i, note) in notes.iter().enumerate() {
        if !is_note_part_of_phrase(track, note) {
            continue;
        }
        let t = tm.beats_to_seconds(tm.tick_to_beats(note.position));
        let early_gap = if i > 0 { t - tm.beats_to_seconds(tm.tick_to_beats(notes[i - 1].position)) } else { f64::INFINITY };
        let late_gap = if i + 1 < notes.len() { tm.beats_to_seconds(tm.tick_to_beats(notes[i + 1].position)) - t } else { f64::INFINITY };
        let lengths: BTreeSet<i32> = note.lengths.iter().copied().filter(|l| *l > 0).collect();
        let longest = lengths.iter().next_back().copied();
        for &length in lengths.iter().rev() {
            let early_window = if engine.has_early_whammy() { engine.early_timing_window(early_gap, late_gap) * s.early_whammy } else { 0.0 };
            let mut start_beat = tm.seconds_to_beats(t - early_window);
            if engine.resolution_rounded_whammy() {
                start_beat = round_back_to_resolution(start_beat, track.resolution);
            }
            let whammy_start = tm.pos(start_beat);
            let whammy_end = tm.pos(tm.tick_to_beats(note.position + length));
            let mut burst = whammy_end;
            if engine.has_whammy_bursts() {
                burst.beat = (burst.beat - engine.burst_size(track.resolution)).max(whammy_start.beat);
                burst.sp_measure = tm.beats_to_sp_measures(burst.beat);
            }
            spans.push(SpSustain {
                note_position: note.position as f64,
                whammy_start,
                whammy_end,
                burst_position: burst,
                releasable_for_burst: Some(length) == longest && ext.is_ender(note),
            });
        }
    }
    spans
}

/// A sustain let go of early.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LetGo {
    /// The best moment: the next note is hit right after.
    pub beat: f64,
    /// How late that is for the next note, in seconds (negative: early).
    pub late: f64,
    /// The next note, in ticks.
    pub next: i32,
}

/// CHOpt-TR: a sustain let go of in its last quarter of a beat is whammied to its end at once, and
/// one hit after that is whammied from when it's hit. So where Star Power sustains overlap, letting
/// go of the first before hitting the next (late, if need be) counts the overlap twice. Returns the
/// times it's done.
fn let_go(spans: &mut [SpSustain], track: &NoteTrack, s: &PathingSettings, tm: &SpTimeMap) -> Vec<LetGo> {
    let burst = s.engine.burst_size(track.resolution);
    let seconds = |tick: i32| tm.beats_to_seconds(tm.tick_to_beats(tick));
    let mut before = Vec::new();
    // The spans held, up to here, and which of them ends last.
    let mut last: Option<usize> = None;
    let mut i = 0;
    while i < spans.len() {
        let note = spans[i].note_position;
        let chord = i..i + spans[i..].iter().take_while(|x| x.note_position == note).count();
        if let Some(held) = last.map(|l| spans[l])
            && held.whammy_end.beat > tm.tick_to_beats(note as i32)
        {
            let n = track.notes.partition_point(|x| x.position < note as i32);
            let t = seconds(note as i32);
            let early_gap = if n > 0 { t - seconds(track.notes[n - 1].position) } else { f64::INFINITY };
            let late_gap = track.notes.get(n + 1).map_or(f64::INFINITY, |x| seconds(x.position) - t);
            let latest = tm.seconds_to_beats(t + s.engine.late_timing_window(early_gap, late_gap) * s.squeeze);
            let hit = (held.whammy_end.beat - burst).max(held.whammy_start.beat).max(spans[i].whammy_start.beat);
            if hit <= latest && hit < held.whammy_end.beat {
                spans[last.unwrap_or(i)].releasable_for_burst = true;
                for x in &mut spans[chord.clone()] {
                    x.whammy_start = tm.pos(hit);
                    // (Just after the last one's, or it'd be taken for the same.)
                    let at = (x.whammy_end.beat - burst).max(hit + 1e-9);
                    x.burst_position = SpPosition { beat: at, sp_measure: tm.beats_to_sp_measures(at) };
                }
                // (Whole ticks can put it a hair before the note's window.)
                let earliest = -s.engine.early_timing_window(early_gap, late_gap) * s.early_whammy;
                before.push(LetGo { beat: hit, late: (tm.beats_to_seconds(hit) - t).max(earliest), next: note as i32 });
                last = None;
            }
        }
        for j in chord.clone() {
            if last.is_none_or(|l| spans[j].whammy_end.beat > spans[l].whammy_end.beat) {
                last = Some(j);
            }
        }
        i = chord.end;
    }
    before
}

/// How long a move of the whammy counts for, in seconds.
const WHAMMY_LASTS: f64 = 0.25;
/// How long there is to let go in, in seconds.
const TO_LET_GO: f64 = 0.04;
/// How long after a note its whammy can still count from the note, in seconds, with a little to spare.
const NEW_SUSTAIN: f64 = 0.07;

/// The whammy held still while a sustain is let go of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pause {
    /// When to stop, let go, and whammy again, in beats.
    pub stop: f64,
    pub let_go: f64,
    pub again: f64,
    /// Where the sustain let go of ends, in ticks.
    pub end: i32,
}

/// CHOpt-TR: with two Star Power sustains held, one let go of in its last quarter of a beat is
/// whammied to its end at once. If the whammy then moves again after its last move has run out, the
/// other is whammied from there, so the rest of the first counts twice. Returns the spans with the
/// most of that, and when it's done.
fn pause(spans: &[SpSustain], released: &[LetGo], track: &NoteTrack, s: &PathingSettings, tm: &SpTimeMap) -> (Vec<SpSustain>, Vec<Pause>) {
    let burst = s.engine.burst_size(track.resolution);
    let ticks = |beat: f64| tm.beats_to_ticks(beat);
    let after = |beat: f64, secs: f64| tm.seconds_to_beats(tm.beats_to_seconds(beat) + secs);
    let (mut out, mut pauses) = (Vec::new(), Vec::new());
    let mut i = 0;
    while i < spans.len() {
        // The spans that go on into each other, up to where they're all let go of.
        let (mut j, mut reach) = (i + 1, spans[i].whammy_end.beat);
        while let Some(x) = spans.get(j)
            && (x.note_position == spans[j - 1].note_position
                || (x.note_position < ticks(reach) as f64 && !released.iter().any(|l| l.next as f64 == x.note_position)))
        {
            reach = reach.max(x.whammy_end.beat);
            j += 1;
        }
        let group = &spans[i..j];
        i = j;
        let first = group.iter().map(|x| x.whammy_start.beat).fold(f64::INFINITY, f64::min);
        // Each sustain that ends while another is held: the soonest to whammy again, its end, and the other's note.
        let mut ends: Vec<(f64, f64, f64)> = Vec::new();
        for a in group {
            let end = a.whammy_end.beat;
            let others = group.iter().filter(|b| b.whammy_end.beat > end && b.note_position < ticks(end) as f64);
            let Some(other) = others.min_by(|x, y| x.whammy_start.beat.total_cmp(&y.whammy_start.beat)) else { continue };
            let mut soonest = after((end - burst).max(other.whammy_start.beat), TO_LET_GO).max(after(first, WHAMMY_LASTS + TO_LET_GO));
            for b in group {
                let hit = tm.tick_to_beats(b.note_position as i32);
                if hit < after(soonest, TO_LET_GO) {
                    soonest = soonest.max(after(hit, NEW_SUSTAIN));
                }
            }
            ends.push((soonest, end, other.note_position));
        }
        ends.sort_by(|x, y| x.1.total_cmp(&y.1).then(x.0.total_cmp(&y.0)));
        ends.dedup_by(|x, y| x.1 == y.1);
        // The most from each one on its own or after an earlier one: (gained, again, the earlier one).
        let mut best: Vec<Option<(f64, f64, Option<usize>)>> = Vec::with_capacity(ends.len());
        for &(soonest, end, _) in &ends {
            let mut top: Option<(f64, f64, Option<usize>)> = None;
            let earlier = best.iter().enumerate().filter_map(|(k, b)| b.map(|b| (b.0, after(b.1, WHAMMY_LASTS + TO_LET_GO), Some(k))));
            for (gained, from, k) in std::iter::once((0.0, soonest, None)).chain(earlier) {
                let again = soonest.max(from);
                // Not for next to nothing.
                if end - again >= burst * 0.2 && top.is_none_or(|t| gained + end - again > t.0) {
                    top = Some((gained + end - again, again, k));
                }
            }
            best.push(top);
        }
        let mut k = (0..best.len()).filter(|k| best[*k].is_some()).max_by(|x, y| best[*x].map(|b| b.0).partial_cmp(&best[*y].map(|b| b.0)).unwrap_or(std::cmp::Ordering::Equal));
        let mut done = Vec::new();
        while let Some(n) = k
            && let Some((_, again, before)) = best[n]
        {
            done.push((again, ends[n].1, ends[n].2));
            k = before;
        }
        if let Some(only) = &s.only_pauses {
            done.retain(|d| only.iter().any(|p| p.end == ticks(d.1)));
        }
        if done.is_empty() {
            out.extend_from_slice(group);
            continue;
        }
        done.reverse();
        let (mut from, mut note) = (first, group[0].note_position);
        for (again, end, other) in done {
            let at = SpPosition { beat: again, sp_measure: tm.beats_to_sp_measures(again) };
            out.push(SpSustain { note_position: note, whammy_start: tm.pos(from), whammy_end: tm.pos(end), burst_position: at, releasable_for_burst: true });
            pauses.push(Pause { stop: after(again, -WHAMMY_LASTS), let_go: after(again, -TO_LET_GO / 2.0), again, end: ticks(end) });
            // (Just after the last one's, or it'd be taken for the same.)
            (from, note) = (again + 1e-9, other);
        }
        let last = group.iter().fold(group[0], |l, x| if x.whammy_end.beat > l.whammy_end.beat { *x } else { l });
        let at = last.burst_position.beat.max(from + 1e-9);
        out.push(SpSustain { note_position: note, whammy_start: tm.pos(from), burst_position: SpPosition { beat: at, sp_measure: tm.beats_to_sp_measures(at) }, ..last });
    }
    (out, pauses)
}

/// CHOpt 1.13.2's whammy: one stretch for each run of overlapping Star Power sustains.
fn merged_whammy_spans(track: &NoteTrack, s: &PathingSettings, tm: &SpTimeMap) -> Vec<SpSustain> {
    let notes = &track.notes;
    let seconds = |n: &Note| tm.beats_to_seconds(tm.tick_to_beats(n.position));
    // (start, end, note), in beats.
    let mut ranges: Vec<(f64, f64, f64)> = Vec::new();
    for (i, note) in notes.iter().enumerate().filter(|(_, n)| is_note_part_of_phrase(track, n)) {
        let t = seconds(note);
        let early_gap = if i > 0 { t - seconds(&notes[i - 1]) } else { f64::INFINITY };
        let late_gap = notes.get(i + 1).map_or(f64::INFINITY, |n| seconds(n) - t);
        let early_window = s.engine.early_timing_window(early_gap, late_gap) * s.early_whammy;
        let start = tm.seconds_to_beats(t - early_window + s.lazy_whammy + s.video_lag);
        for &length in note.lengths.iter().filter(|l| **l > 0) {
            let end = tm.tick_to_beats(note.position + length);
            if start < end {
                ranges.push((start, end, tm.tick_to_beats(note.position)));
            }
        }
    }
    ranges.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.total_cmp(&b.2)));
    let mut merged: Vec<(f64, f64, f64)> = Vec::new();
    for r in ranges {
        match merged.last_mut() {
            Some(m) if r.0 <= m.1 => m.1 = m.1.max(r.1),
            _ => merged.push(r),
        }
    }
    merged
        .into_iter()
        .map(|(start, end, note)| {
            let end = tm.pos(end);
            SpSustain { note_position: note, whammy_start: tm.pos(start), whammy_end: end, burst_position: end, releasable_for_burst: false }
        })
        .collect()
}

impl SpData {
    pub fn new(track: &NoteTrack, time_map: &SpTimeMap, s: &PathingSettings) -> Self {
        let engine = &s.engine;
        let gain = engine.sp_gain_rate();
        let tm = &time_map.tempo_map;
        let beat_rates = tm
            .time_sigs()
            .iter()
            .map(|ts| {
                let measure_rate = ts.numerator as f64 * 4.0 / ts.denominator as f64;
                BeatRate { position: tm.tick_to_beats(ts.position), net_sp_gain_rate: gain - 1.0 / (MEASURES_PER_BAR * measure_rate) }
            })
            .collect();
        let old_rules = engine.version.is_old();
        let (mut before, mut pauses) = (Vec::new(), Vec::new());
        let sustains = if old_rules {
            merged_whammy_spans(track, s, time_map)
        } else {
            let mut sustains = whammy_spans(track, s, time_map);
            if s.overlaps && engine.is_tr() {
                before = let_go(&mut sustains, track, s, time_map);
            }
            if s.pauses && engine.is_tr() {
                (sustains, pauses) = pause(&sustains, &before, track, s, time_map);
            }
            for sus in &mut sustains {
                let secs = time_map.beats_to_seconds(sus.whammy_start.beat) + s.lazy_whammy + s.video_lag;
                sus.whammy_start = time_map.pos(time_map.seconds_to_beats(secs));
            }
            sustains.retain(|s| s.whammy_start.beat < s.whammy_end.beat);
            sustains
        };
        let mut d = SpData {
            beat_rates,
            sustains,
            last_whammy_point: f64::NEG_INFINITY,
            initial_guesses: Vec::new(),
            sp_gain_rate: gain,
            default_net_sp_gain_rate: gain - 1.0 / 32.0,
            old_rules,
            tr: engine.is_tr(),
            let_go: before,
            pauses,
        };
        if d.sustains.is_empty() {
            return d;
        }
        d.last_whammy_point = d.sustains.iter().map(|s| s.whammy_end.beat).fold(f64::NEG_INFINITY, f64::max);
        let mut p = 0;
        let mut pos = 0i64;
        while (pos as f64) < d.last_whammy_point {
            while p < d.sustains.len() && d.sustains[p].whammy_end.beat <= pos as f64 {
                p += 1;
            }
            d.initial_guesses.push(p);
            pos += 1;
        }
        d
    }

    fn first_sp_sustain_after(&self, pos: f64) -> usize {
        if self.last_whammy_point <= pos {
            return self.sustains.len();
        }
        let begin = if pos < 0.0 { 0 } else { self.initial_guesses.get(pos as usize).copied().unwrap_or(0) };
        let mut i = begin;
        while i < self.sustains.len() && self.sustains[i].whammy_end.beat <= pos {
            i += 1;
        }
        i
    }

    /// (beat-rate index, position, sp)
    fn initial_prop_state(&self, mut start: f64, end: f64, mut sp: f64) -> (usize, f64, f64) {
        let mut p = self.beat_rates.partition_point(|r| r.position < start);
        if p != 0 {
            p -= 1;
        } else {
            let sub_end = end.min(self.beat_rates.first().map_or(end, |r| r.position));
            sp += (sub_end - start) * self.default_net_sp_gain_rate;
            sp = sp.min(1.0);
            start = sub_end;
        }
        (p, start, sp)
    }

    fn add_reserved_burst(&self, mut sp: f64, reserved: &mut f64) -> f64 {
        if *reserved > 0.0 {
            sp += *reserved * self.sp_gain_rate;
            sp = sp.min(1.0);
        }
        *reserved = 0.0;
        sp
    }

    /// The most SP left at `end` with whammy, or a negative number if it runs out.
    pub fn propagate_sp_over_whammy_max(&self, mut start: SpPosition, end: SpPosition, mut sp: f64, mut last_burst: f64) -> f64 {
        let mut reserved = 0.0;
        let mut end_of_reserved = SpPosition::ZERO;
        let mut p = self.first_sp_sustain_after(start.beat);
        while p < self.sustains.len() && self.sustains[p].whammy_start.beat < end.beat {
            let s = self.sustains[p];
            p += 1;
            if s.burst_position.beat <= last_burst {
                continue;
            }
            if s.whammy_start.beat > start.beat {
                sp -= (s.whammy_start.sp_measure - start.sp_measure) / MEASURES_PER_BAR;
                if sp < 0.0 {
                    sp = self.add_reserved_burst(sp, &mut reserved);
                    if sp < 0.0 {
                        return sp;
                    }
                }
                start = s.whammy_start;
            }
            let sustain_end = if s.releasable_for_burst { s.burst_position } else { s.whammy_end };
            let range_end = end.beat.min(sustain_end.beat);
            sp = self.add_reserved_burst(sp, &mut reserved);
            if start.beat < range_end {
                sp = self.propagate_over_whammy_range(start.beat, range_end, sp);
            }
            if sp < 0.0 || sustain_end.beat >= end.beat {
                return sp;
            }
            // Past where the burst could start, the whammy (and drain) up to here is counted already.
            if !(self.tr && start.beat > sustain_end.beat) {
                start = sustain_end;
            }
            reserved = (s.whammy_end.beat - start.beat).max(0.0);
            end_of_reserved = s.whammy_end;
            last_burst = s.burst_position.beat;
        }
        if reserved > 0.0 && end_of_reserved.sp_measure > start.sp_measure {
            sp -= (end_of_reserved.sp_measure - start.sp_measure) / MEASURES_PER_BAR;
            sp = self.add_reserved_burst(sp, &mut reserved);
            start = end_of_reserved;
        }
        sp - (end.sp_measure - start.sp_measure) / MEASURES_PER_BAR
    }

    /// The least SP left at `end`, with whammy required up to `required_whammy_end`.
    pub fn propagate_sp_over_whammy_min(&self, mut start: SpPosition, end: SpPosition, mut sp: f64, required_whammy_end: SpPosition) -> f64 {
        if required_whammy_end.beat > start.beat {
            let whammy_end = if required_whammy_end.beat < end.beat { required_whammy_end } else { end };
            sp = self.propagate_sp_over_whammy_max(start, whammy_end, sp, f64::NEG_INFINITY);
            start = required_whammy_end;
        }
        if start.beat < end.beat {
            sp -= (end.sp_measure - start.sp_measure) / MEASURES_PER_BAR;
        }
        sp.max(0.0)
    }

    fn propagate_over_whammy_range(&self, start: f64, end: f64, sp: f64) -> f64 {
        let (mut rate, mut pos, mut sp) = self.initial_prop_state(start, end, sp);
        while pos < end {
            let sub_end = match self.beat_rates.get(rate + 1) {
                Some(n) => end.min(n.position),
                None => end,
            };
            sp += (sub_end - pos) * self.beat_rates[rate].net_sp_gain_rate;
            if sp < 0.0 {
                return -1.0;
            }
            sp = sp.min(1.0);
            pos = sub_end;
            rate += 1;
        }
        sp
    }

    pub fn is_in_whammy_ranges(&self, beat: f64) -> bool {
        let p = self.first_sp_sustain_after(beat);
        p < self.sustains.len() && self.sustains[p].whammy_start.beat <= beat
    }

    fn sp_from_whammying_range(&self, start: f64, end: f64) -> f64 {
        if start >= end {
            return 0.0;
        }
        (end - start) * self.sp_gain_rate
    }

    /// What `available_whammy` takes for a note at this beat.
    pub fn note_position(&self, time_map: &SpTimeMap, beat: f64) -> f64 {
        if self.old_rules { beat } else { time_map.beats_to_ticks(beat) as f64 }
    }

    /// Whammy available in [start, end) from notes before `note_pos` (see `note_position`).
    pub fn available_whammy(&self, mut start: f64, end: f64, note_pos: f64) -> f64 {
        let mut total = 0.0;
        if self.old_rules {
            // Negative when `start` is after `end`; the caller adds that stretch back.
            return self.sustains[self.first_sp_sustain_after(start)..]
                .iter()
                .take_while(|s| s.whammy_start.beat < end && s.note_position < note_pos)
                .fold(total, |t, s| t + (s.whammy_end.beat.min(end) - s.whammy_start.beat.max(start)) * self.sp_gain_rate);
        }
        let mut last_burst = f64::NEG_INFINITY;
        let mut p = self.first_sp_sustain_after(start);
        while p < self.sustains.len() && self.sustains[p].whammy_start.beat < end && self.sustains[p].note_position < note_pos && start < end {
            let s = self.sustains[p];
            p += 1;
            if s.burst_position.beat <= last_burst {
                continue;
            }
            total += self.sp_from_whammying_range(s.whammy_start.beat.max(start), s.whammy_end.beat.min(end));
            start = if s.releasable_for_burst { start.max(s.burst_position.beat) } else { start.max(s.whammy_end.beat) };
            last_burst = s.burst_position.beat;
        }
        total
    }

    pub fn available_whammy_all(&self, start: f64, end: f64) -> f64 {
        self.available_whammy(start, end, f64::INFINITY)
    }

    pub fn next_whammy_point(&self, pos: f64) -> f64 {
        let p = self.first_sp_sustain_after(pos);
        match self.sustains.get(p) {
            Some(s) => s.whammy_start.beat.max(pos),
            None => f64::INFINITY,
        }
    }
}
