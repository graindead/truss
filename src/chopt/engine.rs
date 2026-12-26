// Ported from CHOpt (https://github.com/GenericMadScientist/CHOpt)
// Copyright (C) 2021-2026 Raymond Wright. Rust port for Truss.
// Licensed under the GNU General Public License v3.0 or later.

//! Scoring and Star Power rules of the game being optimised for.

use super::time::SpMode;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpEngineValues {
    pub phrase_amount: f64,
    pub unison_phrase_amount: f64,
    pub minimum_to_activate: f64,
}

/// The CHOpt release whose rules (and results) are followed, or Truss's own version of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Version {
    /// Clone Hero v1.1's rules.
    #[default]
    V1_19,
    /// The last release with Clone Hero v1.0's rules, which the tournament build (4080) uses.
    V1_13,
    /// CHOpt-TR: 1.19 with Truss's changes, where Clone Hero v1.1 times things differently. Every
    /// change is only for this version; the other two stay as CHOpt has them.
    Tr,
}

impl Version {
    pub const ALL: [Version; 3] = [Version::V1_19, Version::V1_13, Version::Tr];
    pub fn name(self) -> &'static str {
        match self {
            Version::V1_19 => "CHOpt 1.19",
            Version::V1_13 => "CHOpt 1.13.2",
            Version::Tr => "CHOpt-TR",
        }
    }
    /// Whether this is the older one.
    pub fn is_old(self) -> bool {
        self == Version::V1_13
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Version::V1_19 => "1.19 (v1.1)",
            Version::V1_13 => "1.13.2 (v1.0 / 4080)",
            Version::Tr => "CHOpt-TR (v1.1)",
        })
    }
}

/// Clone Hero's five-fret guitar rules (standard or precision mode).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Engine {
    pub precision: bool,
    pub version: Version,
    /// Song speed in %.
    pub speed: i32,
}

impl Engine {
    pub fn clone_hero(precision: bool, version: Version) -> Self {
        Engine { precision, version, speed: 100 }
    }
    pub fn is_tr(&self) -> bool {
        self.version == Version::Tr
    }
    pub fn base_note_value(&self) -> i32 {
        50
    }
    /// How long before a sustain's end the rest of it is given at once, in beats.
    pub fn burst_size(&self, resolution: i32) -> f64 {
        if !self.is_tr() {
            return 0.25;
        }
        // The game takes a quarter of a beat as long as it'd be at normal speed, so more of a beat
        // the faster the song, in whole ticks.
        let sped_up = resolution as f64 * f64::from(self.speed as f32 / 100.0);
        f64::from(sped_up as i32 / 4) / resolution as f64
    }
    pub fn clean_play_bonus(&self) -> i32 {
        if self.version.is_old() { 0 } else { 2 }
    }
    pub fn timing_window(&self, early_gap: f64, late_gap: f64) -> f64 {
        if !self.precision {
            return 0.07;
        }
        // The game counts half of each gap: the window is only at its widest (50 ms) once the notes
        // either side are 105 ms away.
        let share = if self.is_tr() { 0.5 } else { 1.0 };
        let total = (early_gap * share).clamp(0.0, 0.0525) + (late_gap * share).clamp(0.0, 0.0525);
        0.27619 * total + 0.021
    }
    pub fn early_timing_window(&self, early_gap: f64, late_gap: f64) -> f64 {
        self.timing_window(early_gap, late_gap)
    }
    pub fn late_timing_window(&self, early_gap: f64, late_gap: f64) -> f64 {
        self.timing_window(early_gap, late_gap)
    }
    pub fn has_early_whammy(&self) -> bool {
        true
    }
    pub fn has_whammy_bursts(&self) -> bool {
        !self.version.is_old()
    }
    pub fn max_multiplier(&self) -> i32 {
        4
    }
    pub fn resolution_rounded_whammy(&self) -> bool {
        !self.version.is_old()
    }
    pub fn round_tick_gap(&self) -> bool {
        true
    }
    pub fn sp_engine_values(&self) -> SpEngineValues {
        SpEngineValues { phrase_amount: 0.25, unison_phrase_amount: 0.5, minimum_to_activate: 0.5 }
    }
    pub fn sp_gain_rate(&self) -> f64 {
        1.0 / 30.0
    }
    pub fn sp_mode(&self) -> SpMode {
        SpMode::Measure
    }
    pub fn sust_points_per_beat(&self) -> i32 {
        25
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_chopt_tr_has_the_changed_timing() {
        let ms = |version, gap| (Engine::clone_hero(true, version).timing_window(gap, gap) * 10000.0).round() / 10.0;
        let gaps = [0.0, 0.03, 0.06, 0.08, 0.105, f64::INFINITY];
        assert_eq!(gaps.map(|g| ms(Version::Tr, g)), [21.0, 29.3, 37.6, 43.1, 50.0, 50.0]);
        let burst = |version, speed| Engine { speed, ..Engine::clone_hero(false, version) }.burst_size(192);
        assert_eq!([50, 100, 150, 200].map(|s| burst(Version::Tr, s)), [0.125, 0.25, 0.375, 0.5]);
        for v in [Version::V1_19, Version::V1_13] {
            assert_eq!(gaps.map(|g| ms(v, g)), [21.0, 37.6, 50.0, 50.0, 50.0, 50.0]);
            assert_eq!([50, 100, 150, 200].map(|s| burst(v, s)), [0.25; 4]);
        }
        for v in Version::ALL {
            assert_eq!(Engine::clone_hero(false, v).timing_window(0.03, 0.03), 0.07);
        }
    }
}
