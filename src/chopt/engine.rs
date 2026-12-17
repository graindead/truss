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

/// The CHOpt release whose rules (and results) are followed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Version {
    /// Clone Hero v1.1's rules.
    #[default]
    V1_19,
    /// The last release with Clone Hero v1.0's rules, which the tournament build (4080) uses.
    V1_13,
}

impl Version {
    pub const ALL: [Version; 2] = [Version::V1_19, Version::V1_13];
    pub fn number(self) -> &'static str {
        match self {
            Version::V1_19 => "1.19",
            Version::V1_13 => "1.13.2",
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
        })
    }
}

/// Clone Hero's five-fret guitar rules (standard or precision mode).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Engine {
    pub precision: bool,
    pub version: Version,
}

impl Engine {
    pub fn clone_hero(precision: bool, version: Version) -> Self {
        Engine { precision, version }
    }
    pub fn base_note_value(&self) -> i32 {
        50
    }
    pub fn burst_size(&self) -> f64 {
        0.25
    }
    pub fn clean_play_bonus(&self) -> i32 {
        if self.version.is_old() { 0 } else { 2 }
    }
    pub fn timing_window(&self, early_gap: f64, late_gap: f64) -> f64 {
        if !self.precision {
            return 0.07;
        }
        let total = early_gap.clamp(0.0, 0.0525) + late_gap.clamp(0.0, 0.0525);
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
