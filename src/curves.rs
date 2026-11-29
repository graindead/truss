//! Difficulty-over-time curves for the Library page's graphs (the same as Truss Index's), from
//! the fretwork-rs crate: a port of Fretwork's render curves (functions/curves.py, by
//! Staycation, MIT).
//!
//! The 1 s windows stepped every 250 ms that the rating uses are turned into per-second rates
//! and smoothed by a single-pole low-pass (time constant 2 s) run forwards then backwards, so
//! peaks don't lag. The D line is the sum of the curves, without the song-level stamina and
//! variation factors, as in Fretwork.
//!
//! Notes are read the same way as for the ratings (`fretwork::frets` / `drums`).

use crate::chart::Track;
use fretwork_rs::Instrument;

pub use fretwork_rs::curves::Curves;

pub fn curves(instrument: &str, expert: &Track) -> Option<Curves> {
    let inst = Instrument::from_name(instrument)?;
    if inst.is_drums() {
        fretwork_rs::curves::drum_curves(&crate::fretwork::drums(expert).as_drums())
    } else {
        fretwork_rs::curves::fret_curves(inst, &crate::fretwork::frets(expert).notes)
    }
}
