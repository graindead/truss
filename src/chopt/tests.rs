// Tests ported from CHOpt's optimiser_unittest.cpp (overlap guitar paths).
// Copyright (C) 2020-2026 Raymond Wright. Licensed under the GNU GPL v3.0 or later.

use super::engine::{Engine, Version};
use super::optimiser::Optimiser;
use super::points::PathingSettings;
use super::processed::{Path, ProcessedSong};
use super::song::*;
use super::time::{SpMode, SpTimeMap, TempoMap};
use std::sync::atomic::AtomicBool;

/// The CHOpt release the comparisons below run as: CHOPT_VERSION (as its name), else the usual one.
fn version() -> Version {
    let wanted = std::env::var("CHOPT_VERSION").unwrap_or_default();
    Version::ALL.into_iter().find(|v| v.name() == wanted).unwrap_or_default()
}

fn note(pos: i32) -> Note {
    make_note(pos, 0, GREEN)
}
fn sus(pos: i32, len: i32) -> Note {
    make_note(pos, len, GREEN)
}
fn gry(pos: i32) -> Note {
    make_chord(pos, &[(GREEN, 0), (RED, 0), (YELLOW, 0)])
}
fn sp(position: i32, length: i32) -> StarPower {
    StarPower { position, length }
}

fn track(notes: Vec<Note>, phrases: Vec<StarPower>) -> NoteTrack {
    let mut t = NoteTrack::new(notes, 192, false, false, 65, Version::V1_19);
    t.set_sp_phrases(phrases);
    t
}

fn optimise_with(notes: Vec<Note>, phrases: Vec<StarPower>, s: PathingSettings) -> (Path, ProcessedSong) {
    let t = track(notes, phrases);
    let tm = SpTimeMap::new(TempoMap::default(), SpMode::Measure);
    let song = ProcessedSong::new(&t, &tm, &[], &s);
    let cancel = AtomicBool::new(false);
    let path = Optimiser::new(&song, &cancel, &s).optimal_path().unwrap();
    (path, song)
}

fn optimise(notes: Vec<Note>, phrases: Vec<StarPower>) -> Path {
    optimise_with(notes, phrases, PathingSettings::new(Engine::clone_hero(false, Version::V1_19))).0
}

fn check_act(path: &Path, i: usize, start: usize, end: usize, sp_start: f64, sp_end: f64) {
    let a = &path.activations[i];
    assert_eq!((a.act_start, a.act_end), (start, end), "act {i} points");
    assert!((a.sp_start - sp_start).abs() < 0.01, "act {i} sp_start {} vs {sp_start}", a.sp_start);
    assert!((a.sp_end - sp_end).abs() < 0.01, "act {i} sp_end {} vs {sp_end}", a.sp_end);
}

#[test]
fn simplest_song_with_a_non_empty_path() {
    let p = optimise(vec![note(0), note(192), note(384)], vec![sp(0, 50), sp(192, 50)]);
    assert_eq!(p.score_boost, 50);
    assert_eq!(p.activations.len(), 1);
    check_act(&p, 0, 2, 2, 2.0, 18.0);
}

#[test]
fn simplest_song_with_multiple_acts() {
    let p = optimise(
        vec![note(0), note(192), gry(384), note(3840), note(4032), gry(10368)],
        vec![sp(0, 50), sp(192, 50), sp(3840, 50), sp(4032, 50)],
    );
    assert_eq!(p.score_boost, 300);
    assert_eq!(p.activations.len(), 2);
    check_act(&p, 0, 2, 2, 2.0, 18.0);
    check_act(&p, 1, 5, 5, 54.0, 70.0);
}

/// Simplest songs with an act containing more than one note (576), and with an act that must
/// go as long as possible (3360).
#[test]
fn simplest_song_with_an_act_over_two_notes() {
    for last in [576, 3360] {
        let p = optimise(vec![note(0), note(192), note(384), note(last)], vec![sp(0, 50), sp(192, 50)]);
        assert_eq!(p.score_boost, 100);
        check_act(&p, 0, 2, 3, 2.0, 18.0);
    }
}

#[test]
fn simplest_song_where_greedy_algorithm_fails() {
    let p = optimise(
        vec![note(0), note(192), note(384), make_chord(3840, &[(GREEN, 0), (RED, 0)])],
        vec![sp(0, 50), sp(192, 50)],
    );
    assert_eq!(p.score_boost, 100);
    check_act(&p, 0, 3, 3, 20.0, 36.0);
}

#[test]
fn simplest_song_where_a_phrase_must_be_hit_early() {
    let p = optimise(
        vec![note(0), note(192), note(384), note(3224), note(9378), note(15714), note(15715)],
        vec![sp(0, 50), sp(192, 50), sp(3224, 50), sp(9378, 50)],
    );
    assert_eq!(p.score_boost, 150);
    check_act(&p, 0, 2, 2, 0.8958, 16.8958);
    check_act(&p, 1, 5, 6, 81.84375, 97.84375);
}

#[test]
fn simplest_song_where_activations_ending_late_matter() {
    let mut notes = vec![note(0), note(192), note(384), sus(3234, 1440)];
    notes.extend((10944..=10953).map(note));
    let p = optimise(notes, vec![sp(0, 50), sp(192, 50), sp(3234, 50)]);
    assert_eq!(p.score_boost, 750);
    assert_eq!(p.activations.len(), 1);
}

#[test]
fn early_whammy_at_start_of_an_sp_phrase_is_always_counted() {
    let p = optimise(vec![sus(0, 1420), note(1500), note(1600)], vec![sp(0, 1550)]);
    assert_eq!(p.score_boost, 50);
    assert_eq!(p.activations.len(), 1);
}

#[test]
fn whammy_just_before_the_activation_point_is_not_double_counted() {
    let p = optimise(vec![sus(192, 1440), note(1632), note(6336)], vec![sp(192, 1), sp(1632, 1)]);
    assert!(p.score_boost < 100);
}

#[test]
fn activation_right_after_a_sp_sustain_is_drawn_correctly() {
    let p = optimise(vec![sus(0, 1488), sus(2880, 3264)], vec![sp(0, 1)]);
    assert!(p.activations[0].sp_start >= 15.0);
}

#[test]
fn songs_ending_in_es1_are_pathed_correctly() {
    let p = optimise(
        vec![note(0), note(192), note(384), note(576), note(768), note(4032), note(4224)],
        vec![sp(0, 50), sp(192, 50), sp(4032, 50)],
    );
    assert_eq!(p.score_boost, 150);
    assert_eq!(p.activations.len(), 1);
}

#[test]
fn compressed_whammy_is_specified_correctly() {
    let p = optimise(
        vec![sus(192, 192), note(672), gry(1000), note(3840), note(9984), gry(10176)],
        vec![sp(192, 50), sp(672, 50), sp(3840, 50), sp(9984, 50)],
    );
    let a = p.activations[0];
    assert_eq!(p.score_boost, 300);
    assert_eq!(p.activations.len(), 2);
    assert!(a.whammy_end > 1.06 && a.whammy_end < 1.74, "{}", a.whammy_end);
    assert!(a.sp_start < 3.6);
}

#[test]
fn acts_covering_the_last_note_do_not_compress_whammy() {
    let p = optimise(vec![sus(0, 1536), note(1728)], vec![sp(0, 50)]);
    assert!(p.activations[0].whammy_end > 16.0);
}

#[test]
fn use_next_point_to_work_out_compressed_whammy() {
    let p = optimise(
        vec![note(0), note(192), gry(384), note(3350), note(3360), note(9504), gry(9696)],
        vec![sp(0, 50), sp(192, 50), sp(3350, 50), sp(9504, 50)],
    );
    assert!(p.activations[0].whammy_end > 17.45, "{}", p.activations[0].whammy_end);
}

#[test]
fn forbidden_squeeze_does_not_grant_extra_whammy_next_act() {
    let p = optimise(
        vec![note(0), note(192), note(768), sus(3840, 192), note(4224), sus(19200, 192), note(38400), note(41990)],
        vec![sp(0, 1), sp(192, 1), sp(3840, 576), sp(19200, 1)],
    );
    assert_eq!(p.score_boost, 200);
}

#[test]
fn easier_activations_are_chosen_where_possible() {
    let p = optimise(vec![note(0), note(192), note(384), note(3504), note(9600), note(12672)], vec![sp(0, 1), sp(192, 1)]);
    assert!(p.activations[0].sp_start > 20.0);
}

#[test]
fn early_whammy_from_a_note_cannot_be_obtained_until_the_note_is_hit() {
    let p = optimise(vec![sus(0, 1392), sus(1536, 192)], vec![sp(0, 1), sp(1536, 1)]);
    assert_eq!(p.score_boost, 28);
}

#[test]
fn does_not_crash_with_positive_video_lag() {
    let mut s = PathingSettings::new(Engine::clone_hero(false, Version::V1_19));
    s.video_lag = 0.1;
    let (p, _) = optimise_with(vec![sus(192, 192)], vec![sp(192, 1)], s);
    assert_eq!(p.score_boost, 0);
}

#[test]
fn whammy_delay_is_handled_correctly() {
    let mut notes = vec![note(0), note(192), note(768), sus(3840, 1420), note(5376)];
    notes.extend((0..7).map(|i| note(13056 + 192 * i)));
    let mut s = PathingSettings::new(Engine::clone_hero(false, Version::V1_19));
    s.whammy_delay = 0.1;
    let (p, _) = optimise_with(notes, vec![sp(0, 1), sp(192, 1), sp(3840, 1728)], s);
    assert_eq!(p.activations.len(), 2);
    assert_eq!(p.score_boost, 550);
}

#[test]
fn act_end_is_constrained_by_next_act_start() {
    let mut notes = vec![sus(0, 1440), note(1536), sus(4608, 1420), note(6144)];
    notes.extend((19200..=19206).map(note));
    let p = optimise(notes, vec![sp(0, 1), sp(4608, 1537)]);
    assert!(p.activations[0].sp_end < 23.9, "{}", p.activations[0].sp_end);
}

#[test]
fn whammy_delay_to_stop_early_halfbar_is_considered() {
    let mut notes = vec![note(0), sus(192, 1536)];
    notes.extend((0..10).map(|i| note(1728 + 192 * i)));
    notes.push(note(5476));
    notes.extend((0..5).map(|i| note(19200 + 192 * i)));
    let p = optimise(notes, vec![sp(0, 1), sp(192, 1540), sp(5476, 1), sp(19200, 1)]);
    assert_eq!(p.activations.len(), 2);
    assert_eq!(p.score_boost, 1000);
}

#[test]
fn summary_matches_chopt_format() {
    let (p, song) = optimise_with(
        vec![note(0), note(192), gry(384), note(3840), note(4032), gry(10368)],
        vec![sp(0, 50), sp(192, 50), sp(3840, 50), sp(4032, 50)],
        PathingSettings::new(Engine::clone_hero(false, Version::V1_19)),
    );
    let s = song.path_summary(&p);
    assert!(s.starts_with("Path: 2-2\nNo SP score: "), "{s}");
    assert!(s.contains("Average multiplier: "), "{s}");
    assert!(s.contains("\n2: NN (GRY)"), "{s}");
}

// ---------- CHOpt 1.13.2 ----------

/// A track and its song, by the 1.13.2 rules.
fn old_song(notes: Vec<Note>, phrases: Vec<StarPower>) -> (ProcessedSong, PathingSettings) {
    let mut t = NoteTrack::new(notes, 192, false, false, 65, Version::V1_13);
    t.set_sp_phrases(phrases);
    let tm = SpTimeMap::new(TempoMap::default().with_old_arithmetic(), SpMode::Measure);
    let s = PathingSettings::new(Engine::clone_hero(false, Version::V1_13));
    (ProcessedSong::new(&t, &tm, &[], &s), s)
}

fn old_optimise(notes: Vec<Note>, phrases: Vec<StarPower>) -> Path {
    let (song, s) = old_song(notes, phrases);
    Optimiser::new(&song, &AtomicBool::new(false), &s).optimal_path().unwrap()
}

#[test]
fn old_rules_place_sustain_ticks_as_1_13_2_did() {
    let (song, _) = old_song(vec![sus(768, 15)], vec![]);
    let points: Vec<(f64, i32)> = song.points.points.iter().map(|p| (p.position.beat, p.value)).collect();
    assert_eq!(points, [(4.0, 50), (768.5 / 192.0, 3)]);
    // Uneven sustains, and no clean play bonus.
    let (song, _) = old_song(vec![make_chord(0, &[(GREEN, 1504), (RED, 1504), (YELLOW, 736)])], vec![]);
    assert_eq!(song.no_sp_score(), 686);
}

#[test]
fn old_search_finds_the_same_simple_paths() {
    let p = old_optimise(vec![note(0), note(192), note(384)], vec![sp(0, 50), sp(192, 50)]);
    assert_eq!(p.score_boost, 50);
    check_act(&p, 0, 2, 2, 2.0, 18.0);
    let p = old_optimise(
        vec![note(0), note(192), gry(384), note(3840), note(4032), gry(10368)],
        vec![sp(0, 50), sp(192, 50), sp(3840, 50), sp(4032, 50)],
    );
    assert_eq!(p.score_boost, 300);
    check_act(&p, 0, 2, 2, 2.0, 18.0);
    check_act(&p, 1, 5, 5, 54.0, 70.0);
    let p = old_optimise(vec![note(0), note(192), note(768), sus(3840, 192), note(4224), sus(19200, 192), note(38400), note(41990)], vec![
        sp(0, 1),
        sp(192, 1),
        sp(3840, 576),
        sp(19200, 1),
    ]);
    assert_eq!(p.score_boost, 200);
}

#[test]
fn old_search_survives_a_marathon() {
    // A phrase every four measures for about nine hours at 120 BPM.
    let notes = (0..16000).map(|i| note(i * 768)).collect();
    let phrases = (0..4000).map(|i| sp(i * 3072, 1)).collect();
    assert!(old_optimise(notes, phrases).activations.len() > 1000);
}

/// A long Star Power sustain, as charts that end on a 999999 BPM section have: every tick could
/// start or end an activation.
#[test]
fn both_searches_give_up_on_endless_choices() {
    let notes = vec![note(0), note(192), sus(384, 8_000)];
    let phrases = vec![sp(0, 1), sp(192, 1), sp(384, 1)];
    let (new, s_new) = {
        let s = PathingSettings::new(Engine::clone_hero(false, Version::V1_19));
        (optimise_with(notes.clone(), phrases.clone(), s.clone()).1, s)
    };
    let (old, s_old) = old_song(notes, phrases);
    for (song, s) in [(new, s_new), (old, s_old)] {
        let cancel = AtomicBool::new(false);
        let mut o = Optimiser::new(&song, &cancel, &s);
        assert!(o.optimal_path().is_some() && !o.gave_up());
        o.most = 100;
        assert!(o.optimal_path().is_none() && o.gave_up());
    }
}

#[test]
fn versions_read_charts_differently() {
    let chart = "[Song]\n{\n  Resolution = 192\n}\n[SyncTrack]\n{\n  0 = TS 4\n  0 = B 120000\n}\n[ExpertSingle]\n{\n  0 = N 0 0\n  0 = N 7 0\n  192 = N 1 0\n}\n";
    let notes = |v| {
        let s = super::load(chart.as_bytes(), false, b"", v).unwrap();
        s.tracks[&(Instrument::Guitar, Difficulty::Expert)].notes.iter().map(|n| n.colours()).collect::<Vec<_>>()
    };
    // Clone Hero v1.0 has no open chords: a fret with an open is just the open.
    assert_eq!(notes(Version::V1_19), [1 << GREEN | 1 << OPEN, 1 << RED]);
    assert_eq!(notes(Version::V1_13), [1 << OPEN, 1 << RED]);
    let total = |v| {
        let song = super::load(chart.as_bytes(), false, b"", v).unwrap();
        super::run(song, &super::Options::default(), &AtomicBool::new(false)).unwrap().image.total_score
    };
    assert_eq!((total(Version::V1_19), total(Version::V1_13)), (50 * 3 + 2 * 2, 50 * 2));
}

/// Runs the optimiser over real charts when TRUSS_TEST_LIBRARY is set (read only), printing
/// timings and any failures.
#[test]
fn real_library_paths() {
    let Some(dir) = std::env::var_os("TRUSS_TEST_LIBRARY") else { return };
    let limit: usize = std::env::var("TRUSS_TEST_LIMIT").ok().and_then(|v| v.parse().ok()).unwrap_or(200);
    let lib = crate::library::scan_blocking(&[std::path::PathBuf::from(dir)]);
    let (mut ok, mut failed, mut slowest) = (0, 0, (0.0f64, String::new()));
    let total = std::time::Instant::now();
    for c in lib.catalog.iter().filter(|c| !c.is_sng()).take(limit) {
        let Some(f) = c.chart_file.as_ref() else { continue };
        let Ok(notes) = std::fs::read(c.path.join(f)) else { continue };
        let ini = std::fs::read(c.path.join("song.ini")).unwrap_or_default();
        let song = match super::load(&notes, f.to_lowercase().ends_with(".mid"), &ini, version()) {
            Ok(s) => s,
            Err(e) => {
                println!("LOAD {}: {e}", c.path.display());
                failed += 1;
                continue;
            }
        };
        let Some(&(inst, diff)) = song.tracks.keys().find(|k| k.1 == Difficulty::Expert) else { continue };
        let opts = super::Options { instrument: inst, difficulty: diff, ..Default::default() };
        let t = std::time::Instant::now();
        let cancel = AtomicBool::new(false);
        match super::run(song, &opts, &cancel) {
            Ok(out) => {
                ok += 1;
                let secs = t.elapsed().as_secs_f64();
                if secs > slowest.0 {
                    slowest = (secs, format!("{} | {}", c.path.display(), out.summary.lines().next().unwrap_or("")));
                }
            }
            Err(e) => {
                println!("RUN {}: {e}", c.path.display());
                failed += 1;
            }
        }
    }
    println!("{ok} ok, {failed} failed in {:?}; slowest {:.2}s: {}", total.elapsed(), slowest.0, slowest.1);
}

/// A chart folder's notes.mid (or notes.chart) and song.ini.
fn load_dir(dir: &std::path::Path) -> Song {
    let (f, midi) = if dir.join("notes.mid").exists() { ("notes.mid", true) } else { ("notes.chart", false) };
    super::load(&std::fs::read(dir.join(f)).unwrap(), midi, &std::fs::read(dir.join("song.ini")).unwrap_or_default(), version()).unwrap()
}

/// About `n` loose (not .sng) charts spread evenly over the library at `lib`.
fn library_sample(lib: std::ffi::OsString, n: usize) -> Vec<std::sync::Arc<crate::library::LocalChart>> {
    let lib = crate::library::scan_blocking(&[std::path::PathBuf::from(lib)]);
    let charts: Vec<_> = lib.catalog.into_iter().filter(|c| !c.is_sng() && c.chart_file.is_some()).collect();
    let step = (charts.len() / n).max(1);
    charts.into_iter().step_by(step).take(n).collect()
}

/// A library chart's file, and the chart loaded from it.
fn load_library_chart(c: &crate::library::LocalChart) -> (std::path::PathBuf, Result<Song, String>) {
    let f = c.chart_file.as_ref().unwrap();
    let file = c.path.join(f);
    let ini = std::fs::read(c.path.join("song.ini")).unwrap_or_default();
    let song = super::load(&std::fs::read(&file).unwrap(), f.to_lowercase().ends_with(".mid"), &ini, version());
    (file, song)
}

#[test]
fn profile_one_chart() {
    let Some(dir) = std::env::var_os("CHOPT_PROFILE") else { return };
    let song = load_dir(std::path::Path::new(&dir));
    let t = std::time::Instant::now();
    let out = super::run(song, &super::Options::default(), &AtomicBool::new(false)).unwrap();
    eprintln!("total {:?}\n{}", t.elapsed(), out.summary.lines().take(4).collect::<Vec<_>>().join("\n"));
}

#[test]
fn render_one_chart() {
    let (Some(dir), Some(out)) = (std::env::var_os("CHOPT_RENDER"), std::env::var_os("CHOPT_OUT")) else { return };
    let song = load_dir(std::path::Path::new(&dir));
    let mut opts = super::Options::default();
    if std::env::var_os("CHOPT_OVERLAPS").is_some() {
        (opts.version, opts.overlaps) = (Version::Tr, true);
    }
    if std::env::var_os("CHOPT_PAUSES").is_some() {
        (opts.version, opts.pauses) = (Version::Tr, true);
    }
    if std::env::var_os("CHOPT_MEDIUM").is_some() {
        opts.difficulty = Difficulty::Medium;
    }
    let out_img = super::run(song, &opts, &AtomicBool::new(false)).unwrap();
    eprintln!("{}", out_img.summary);
    let t = std::time::Instant::now();
    super::draw::save_png(&out_img.image, std::path::Path::new(&out)).unwrap();
    eprintln!("drawn in {:?}", t.elapsed());
}

/// Writes the port's summaries for a spread of library charts (CHOPT_DUMP=dir), for comparing
/// with CHOpt's own output.
#[test]
fn dump_for_comparison() {
    let (Some(lib), Some(out)) = (std::env::var_os("TRUSS_TEST_LIBRARY"), std::env::var_os("CHOPT_DUMP")) else { return };
    let out = std::path::PathBuf::from(out);
    let (mut list, mut ours) = (String::new(), String::new());
    for c in library_sample(lib, 100) {
        let (file, Ok(song)) = load_library_chart(&c) else { continue };
        if !song.tracks.contains_key(&(Instrument::Guitar, Difficulty::Expert)) {
            continue;
        }
        let opts = if std::env::var_os("CHOPT_ALT").is_some() {
            super::Options { precision: true, squeeze: 50, early_whammy: 30, video_lag_ms: 20, lazy_whammy_ms: 10, whammy_delay_ms: 20, speed: 120, ..Default::default() }
        } else {
            super::Options::default()
        };
        let Ok(o) = super::run(song, &opts, &AtomicBool::new(false)) else { continue };
        list += &format!("{}\n", file.display());
        ours += &format!("### {}\n{}\n", file.display(), o.summary);
    }
    std::fs::write(out.join("list.txt"), list).unwrap();
    std::fs::write(out.join("ours.txt"), ours).unwrap();
}

/// Like `dump_for_comparison`, but every five-fret part and difficulty of CHOPT_N charts
/// spread over the library, recording load/run errors too. Lines in list.txt are
/// "file|instrument|difficulty".
#[test]
fn dump_all_parts() {
    let (Some(lib), Some(out)) = (std::env::var_os("TRUSS_TEST_LIBRARY"), std::env::var_os("CHOPT_DUMP_ALL")) else { return };
    let n: usize = std::env::var("CHOPT_N").ok().and_then(|v| v.parse().ok()).unwrap_or(500);
    let out = std::path::PathBuf::from(out);
    let flag = |i: Instrument| match i {
        Instrument::Guitar => "guitar",
        Instrument::GuitarCoop => "coop",
        Instrument::Bass => "bass",
        Instrument::Rhythm => "rhythm",
        Instrument::Keys => "keys",
    };
    let (mut list, mut ours, mut loads) = (String::new(), String::new(), String::new());
    for c in library_sample(lib, n) {
        let (file, song) = load_library_chart(&c);
        let song = match song {
            Ok(s) => s,
            Err(e) => {
                loads += &format!("{}|{e}\n", file.display());
                continue;
            }
        };
        for &(inst, diff) in song.tracks.keys() {
            let opts = super::Options { instrument: inst, difficulty: diff, ..Default::default() };
            let key = format!("{}|{}|{}", file.display(), flag(inst), diff.label().to_lowercase());
            let summary = match super::run(song.clone(), &opts, &AtomicBool::new(false)) {
                Ok(o) => o.summary,
                Err(e) => format!("ERROR {e}"),
            };
            list += &format!("{key}\n");
            ours += &format!("### {key}\n{summary}\n");
        }
    }
    std::fs::write(out.join("list.txt"), list).unwrap();
    std::fs::write(out.join("ours.txt"), ours).unwrap();
    std::fs::write(out.join("load_errors.txt"), loads).unwrap();
}

#[test]
fn midi_event_counts() {
    let Some(f) = std::env::var_os("CHOPT_MIDI") else { return };
    let data = std::fs::read(f).unwrap();
    let smf = midly::Smf::parse(&data).unwrap();
    for (i, t) in smf.tracks.iter().enumerate() {
        let notes = t.iter().filter(|e| matches!(e.kind, midly::TrackEventKind::Midi { .. })).count();
        let last: Vec<String> = t.iter().rev().take(3).map(|e| format!("{:?}", e.kind)).collect();
        eprintln!("track {i}: {} events, {notes} midi; last {:?}", t.len(), last);
    }
}

/// Runs the "file|instrument|difficulty" lines in CHOPT_LIST, writing ours.txt beside it. Lines
/// can go on with "|speed|squeeze|early whammy".
#[test]
fn run_list() {
    let Some(list) = std::env::var_os("CHOPT_LIST") else { return };
    let list = std::path::PathBuf::from(list);
    let mut ours = String::new();
    for line in std::fs::read_to_string(&list).unwrap().lines().filter(|l| !l.is_empty()) {
        let parts: Vec<&str> = line.split('|').collect();
        let file = std::path::Path::new(parts[0]);
        let inst = match parts[1] {
            "guitar" => Instrument::Guitar,
            "coop" => Instrument::GuitarCoop,
            "bass" => Instrument::Bass,
            "rhythm" => Instrument::Rhythm,
            _ => Instrument::Keys,
        };
        let diff = Difficulty::ALL.into_iter().find(|d| d.label().eq_ignore_ascii_case(parts[2])).unwrap();
        let ini = std::fs::read(file.parent().unwrap().join("song.ini")).unwrap_or_default();
        let summary = super::load(&std::fs::read(file).unwrap(), parts[0].to_lowercase().ends_with(".mid"), &ini, version())
            .and_then(|song| {
                let number = |i: usize| parts.get(i).map_or(100, |n| n.parse().unwrap());
                let mut o = super::Options {
                    instrument: inst,
                    difficulty: diff,
                    speed: number(3),
                    squeeze: number(4),
                    early_whammy: number(5),
                    ..Default::default()
                };
                if std::env::var_os("CHOPT_SQZ_EW").is_some() {
                    o = super::Options { squeeze: 30, early_whammy: 100, ..o };
                }
                if std::env::var_os("CHOPT_ALT").is_some() {
                    o = super::Options { precision: true, squeeze: 50, early_whammy: 30, video_lag_ms: 20, lazy_whammy_ms: 10, whammy_delay_ms: 20, speed: 120, ..o };
                }
                super::run(song, &o, &AtomicBool::new(false))
            })
            .map_or_else(|e| format!("ERROR {e}"), |o| o.summary);
        ours += &format!("### {line}\n{summary}\n");
    }
    std::fs::write(list.with_file_name("ours.txt"), ours).unwrap();
}

// ---------- CHOpt-TR ----------

/// Whether half a bar, activated on the note at 384, can last to a note at `end` by way of `mid`.
fn reaches(version: Version, start: Note, mid: Note, end: i32) -> bool {
    use super::processed::{ActValidity, ActivationCandidate};
    use super::sp::SpBar;
    use super::time::SpPosition;
    let phrase = sp(mid.position, 10);
    let mut t = NoteTrack::new(vec![note(0), start, mid, note(end)], 192, false, false, 65, version);
    t.set_sp_phrases(vec![sp(384, 10), phrase]);
    let tm = SpTimeMap::new(TempoMap::default(), SpMode::Measure);
    let song = ProcessedSong::new(&t, &tm, &[], &PathingSettings::new(Engine::clone_hero(false, version)));
    let find = |beat: f64| song.points.points.iter().position(|p| p.position.beat == beat && !p.is_hold_point).unwrap();
    let act = ActivationCandidate {
        act_start: find(2.0),
        act_end: find(end as f64 / 192.0),
        earliest_activation_point: SpPosition { beat: 1.0, sp_measure: 0.25 },
        sp_bar: SpBar::new(0.5, 0.5, song.values),
    };
    song.is_candidate_valid(&act, 1.0, SpPosition::NEG_INF).validity != ActValidity::InsufficientSp
}

#[test]
fn chopt_tr_counts_whammy_once() {
    // The end of a short sustain, on a note that can be hit late enough to be past where it starts.
    // (Both phrases count: a quarter of a bar each.)
    let last = |version, start: fn() -> Note, mid: fn() -> Note| (3500..9000).step_by(4).filter(|&e| reaches(version, start(), mid(), e)).max().unwrap();
    let (old, new) = (Version::V1_19, Version::Tr);
    assert!(last(old, || note(384), || sus(3000, 74)) - last(new, || note(384), || sus(3000, 74)) >= 40);
    // The sustain activated on: not whammied from early and hit late.
    let d = last(old, || sus(384, 400), || note(3000)) - last(new, || sus(384, 400), || note(3000));
    assert!((20..=60).contains(&d), "{d}");
    // Nothing to count twice: the same.
    assert_eq!(last(old, || note(384), || sus(3000, 400)), last(new, || note(384), || sus(3000, 400)));
    assert_eq!(last(old, || note(384), || note(3000)), last(new, || note(384), || note(3000)));
}

#[test]
fn letting_go_early_counts_the_overlap_twice() {
    // At 120 BPM a note can be hit 26.88 ticks early or late. Sustains 158 long, 96 apart, on two frets in turn.
    let whammy = |version, overlaps, length: i32, squeeze: f64| {
        let mut t = NoteTrack::new((0..8).map(|i| make_note(960 + 96 * i, length, i as usize % 2)).chain([note(3000)]).collect(), 192, false, false, 65, version);
        t.set_sp_phrases(vec![sp(960, 700)]);
        let tm = SpTimeMap::new(TempoMap::default(), SpMode::Measure);
        let s = PathingSettings { overlaps, squeeze, ..PathingSettings::new(Engine::clone_hero(false, version)) };
        let d = super::sp::SpData::new(&t, &tm, &s);
        // In ticks.
        ((d.available_whammy_all(0.0, 12.0) * 30.0 * 192.0).round() as i32, d.let_go.len(), d.let_go.first().map_or(0, |l| (l.late * 1000.0).round() as i32))
    };
    let once = 27 + 96 * 7 + 158;
    assert_eq!(whammy(Version::Tr, false, 158, 1.0), (once, 0, 0));
    // Let go 14 ticks after each of the other seven: 48 more each time.
    assert_eq!(whammy(Version::Tr, true, 158, 1.0), (once + 48 * 7, 7, 36));
    // Too late to wait for: the last quarter starts 32 after the next note, or 14 with no squeezing.
    assert_eq!(whammy(Version::Tr, true, 176, 1.0), (once + 18, 0, 0));
    assert_eq!(whammy(Version::Tr, true, 158, 0.001), (once, 0, 0));
    // Shorter ones: the next is hit early, and never before its window.
    assert_eq!(whammy(Version::Tr, true, 100, 1.0).1, 7);
    assert_eq!(whammy(Version::Tr, true, 100, 1.0).2, -70);
    // Only CHOpt-TR.
    for v in [Version::V1_19, Version::V1_13] {
        assert_eq!(whammy(v, true, 158, 1.0), whammy(v, false, 158, 1.0));
    }
}

#[test]
fn holding_the_whammy_still_counts_the_rest_twice() {
    // At 120 BPM a quarter of a second is 96 ticks. A sustain on one fret, let go of in its last 48 with another held.
    let whammy = |version, pauses, notes: Vec<Note>| {
        let mut t = NoteTrack::new(notes.into_iter().chain([note(3000)]).collect(), 192, false, false, 65, version);
        t.set_sp_phrases(vec![sp(960, 1000)]);
        let tm = SpTimeMap::new(TempoMap::default(), SpMode::Measure);
        let s = PathingSettings { pauses, ..PathingSettings::new(Engine::clone_hero(false, version)) };
        let d = super::sp::SpData::new(&t, &tm, &s);
        ((d.available_whammy_all(0.0, 12.0) * 30.0 * 192.0).round() as i32, d.pauses.iter().map(|p| p.end).collect::<Vec<_>>())
    };
    // 40 ms (15.36 ticks) to let go in, so 32.64 are left to count again.
    let two = || vec![make_note(960, 384, 0), make_note(1152, 576, 1)];
    assert_eq!(whammy(Version::Tr, false, two()), (27 + 768, vec![]));
    assert_eq!(whammy(Version::Tr, true, two()), (27 + 768 + 33, vec![1344]));
    // One after the other isn't enough, even with the second hit early.
    let after = || vec![make_note(960, 192, 0), make_note(1152, 576, 1)];
    assert_eq!(whammy(Version::Tr, true, after()), whammy(Version::Tr, false, after()));
    // Ends 60 apart are too close to do both: one of them, as good as the other.
    let three = || vec![make_note(960, 384, 0), make_note(1056, 348, 1), make_note(1152, 576, 2)];
    assert_eq!(whammy(Version::Tr, true, three()), (27 + 768 + 33, vec![1404]));
    for v in [Version::V1_19, Version::V1_13] {
        assert_eq!(whammy(v, true, two()), whammy(v, false, two()));
    }
}

#[test]
fn short_sustains_score_on_an_early_hit() {
    // At 120 BPM a note can be hit 26.88 ticks early or late. The start and end of when the sustain scores, in ticks from the note.
    let window = |version, length| {
        let t = NoteTrack::new(vec![note(0), make_note(960, length, 0)], 192, false, false, 65, version);
        let tm = SpTimeMap::new(TempoMap::default(), SpMode::Measure);
        let points = super::points::PointSet::new(&t, &tm, &[], &PathingSettings::new(Engine::clone_hero(false, version))).points;
        let hold = points.iter().find(|p| p.is_hold_point).unwrap();
        [hold.hit_window_start, hold.hit_window_end].map(|p| (p.beat * 192.0 - 960.0).round() as i32)
    };
    // Not before its last quarter of a beat, 48 ticks from its end.
    assert_eq!([10, 24, 40, 48].map(|l| window(Version::Tr, l)), [[-27, 27], [-24, 27], [-8, 27], [0, 27]]);
    // A longer one scores a bit at a time.
    assert_eq!(window(Version::Tr, 96), [7, 7]);
    assert_eq!(window(Version::V1_19, 24), [0, 0]);
}

#[test]
fn chopt_tr_leaves_short_sustains_out_of_the_base_score() {
    let base = |v| NoteTrack::new(vec![sus(0, 63), sus(192, 64)], 192, false, false, 65, v).base_score();
    assert_eq!((base(Version::V1_19), base(Version::Tr)), (100 + 17, 100 + 9));
}

/// The path that keeps the best one's first activations is the best one, and never better after a slip.
fn check_more(song: &super::Song, o: &super::Options) -> super::More {
    let no = AtomicBool::new(false);
    let search = super::Search::new(song.clone(), o);
    let track = song.tracks[&(o.instrument, o.difficulty)].clone();
    let whole = search.process(&track);
    let best = search.path(&whole, &no, &[], 0).unwrap();
    let starts: Vec<usize> = best.activations.iter().map(|a| a.act_start).collect();
    for k in 0..=starts.len() {
        let from = if k == 0 { 0 } else { starts[k - 1] + 1 };
        let p = search.path(&whole, &no, &starts[..k], from).unwrap();
        assert_eq!(p.score_boost, best.score_boost, "keeping {k}");
        assert!(p.activations.iter().take(k).map(|a| a.act_start).eq(starts[..k].iter().copied()));
    }
    let m = super::more(song.clone(), o, &no).unwrap();
    assert!(m.easier.iter().all(|e| e.lost >= 0) && m.easier.windows(2).all(|w| w[0].lost < w[1].lost && w[0].squeeze > w[1].squeeze));
    assert!(m.backups.iter().all(|b| b.lost >= 0 && (b.same || b.next.iter().all(|n| *n > b.at - 16.0))), "{:?}", m.backups);
    // Each slip has a plan.
    assert_eq!(m.backups.len(), starts.len() + track.sp_phrases().len(), "{starts:?} {:?}", m.backups);
    m
}

#[test]
fn a_missed_phrase_or_activation_has_a_plan() {
    use super::Slip;
    // Two phrases, a dense run, then two more and a denser one.
    let mut notes = vec![note(0), note(192)];
    notes.extend((0..16).map(|i| note(768 + 192 * i)));
    notes.extend([note(6144), note(6336)]);
    notes.extend((0..32).map(|i| note(7680 + 96 * i)));
    let mut song = super::load(b"[Song]\n{\n  Resolution = 192\n}\n[SyncTrack]\n{\n  0 = TS 4\n  0 = B 120000\n}\n[ExpertSingle]\n{\n  0 = N 0 0\n}\n", false, b"", Version::Tr).unwrap();
    let mut t = NoteTrack::new(notes, 192, false, false, 65, Version::Tr);
    t.set_sp_phrases(vec![sp(0, 10), sp(192, 10), sp(6144, 10), sp(6336, 10)]);
    *song.tracks.get_mut(&(Instrument::Guitar, Difficulty::Expert)).unwrap() = t;
    let m = check_more(&song, &super::Options { version: Version::Tr, ..Default::default() });
    let find = |s| m.backups.iter().find(|b| b.slip == s).unwrap();
    // Without the first, nothing until the third has made up for it.
    let b = find(Slip::Phrase(1));
    assert!(!b.same && b.next.len() == 1 && b.next[0] >= 6144.0 / 192.0 && b.lost > 0, "{b:?}");
    // The first activation has been made by the last phrase; there's no second without it.
    let b = find(Slip::Phrase(4));
    assert!(b.next.is_empty() && b.lost > 0, "{b:?}");
    // Late is worse than on time, and still in the first run.
    let b = find(Slip::Activation(1));
    assert!(b.next.len() == 2 && b.next[0] >= b.at + 4.0 && b.lost > 0, "{b:?}");
}

/// The same for the "file|speed|precision" lines in CHOPT_ACTS, with how long each took.
#[test]
fn more_of_list() {
    let Some(list) = std::env::var_os("CHOPT_MORE") else { return };
    for line in std::fs::read_to_string(list).unwrap().lines().filter(|l| !l.is_empty()) {
        let p: Vec<&str> = line.split('|').collect();
        let file = std::path::Path::new(p[0]);
        let ini = std::fs::read(file.parent().unwrap().join("song.ini")).unwrap_or_default();
        let song = super::load(&std::fs::read(file).unwrap(), p[0].to_lowercase().ends_with(".mid"), &ini, Version::Tr).unwrap();
        let o = super::Options { version: Version::Tr, speed: p[1].parse().unwrap(), precision: p[2] == "1", ..Default::default() };
        if !song.tracks.contains_key(&(o.instrument, o.difficulty)) {
            continue;
        }
        check_more(&song, &o);
        let t = std::time::Instant::now();
        let m = super::more(song, &o, &AtomicBool::new(false)).unwrap();
        println!("{:.2}s {} | {:?} | {} plans, {} change, worst {:?}", t.elapsed().as_secs_f64(), p[0].rsplit('\\').nth(1).unwrap_or(p[0]), m.easier.iter().map(|e| (e.squeeze, e.lost)).collect::<Vec<_>>(), m.backups.len(), m.backups.iter().filter(|b| !b.same).count(), m.backups.iter().map(|b| b.lost).max());
    }
}

/// For the "file|speed|precision" lines in CHOPT_ACTS, writes what's read from each chart, its best
/// path and how far activations from a spread of places reach, for checking with something else.
#[test]
fn dump_activations() {
    use super::processed::{ActValidity, ActivationCandidate};
    use super::time::SpPosition;
    let Some(list) = std::env::var_os("CHOPT_ACTS") else { return };
    let list = std::path::PathBuf::from(list);
    let samples: usize = std::env::var("CHOPT_N").ok().and_then(|v| v.parse().ok()).unwrap_or(40);
    let mut out = String::new();
    for line in std::fs::read_to_string(&list).unwrap().lines().filter(|l| !l.is_empty()) {
        let parts: Vec<&str> = line.split('|').collect();
        let file = std::path::Path::new(parts[0]);
        let (speed, precision): (i32, bool) = (parts[1].parse().unwrap(), parts[2] == "1");
        let ini = std::fs::read(file.parent().unwrap().join("song.ini")).unwrap_or_default();
        let mut song = super::load(&std::fs::read(file).unwrap(), parts[0].to_lowercase().ends_with(".mid"), &ini, version()).unwrap();
        let Some(track) = song.tracks.get(&(Instrument::Guitar, Difficulty::Expert)).cloned() else { continue };
        song.speedup(speed);
        let engine = Engine { speed, ..Engine::clone_hero(precision, song.version) };
        let s = PathingSettings { overlaps: std::env::var_os("CHOPT_OVERLAPS").is_some(), ..PathingSettings::new(engine) };
        let tm = SpTimeMap::new(song.tempo_map.clone(), engine.sp_mode());
        let ps = ProcessedSong::new(&track, &tm, &[], &s);
        let n = ps.points.len();
        let path = Optimiser::new(&ps, &AtomicBool::new(false), &s).optimal_path().unwrap();
        let mut reach = Vec::new();
        let mut seed = 12345u64;
        let mut random = |below: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as usize % below.max(1)
        };
        let mut tries = 0;
        while reach.len() < samples && tries < samples * 20 && n > 2 {
            tries += 1;
            let v = 1 + random(n - 1);
            let from = ps.points.get(v - 1).max_sqz_hit_window_start;
            let try_start = |p: usize| ps.total_available_sp_with_earliest_pos(from.beat, v, p, ps.points.get(p - 1).hit_window_start);
            let Some(first) = (v + 1..n).find(|&p| try_start(p).0.full_enough_to_activate()) else { continue };
            let p = (first + random(150)).min(n - 1);
            let (bar, start) = try_start(p);
            if !bar.full_enough_to_activate() {
                continue;
            }
            let ok = |q: usize| {
                let c = ActivationCandidate { act_start: p, act_end: q, earliest_activation_point: start, sp_bar: bar };
                ps.is_candidate_valid(&c, 1.0, SpPosition::NEG_INF).validity != ActValidity::InsufficientSp
            };
            let mut last = p;
            for q in p..n {
                if ok(q) {
                    last = q;
                } else if !ps.points.get(q).is_hold_point {
                    break;
                }
            }
            reach.push(serde_json::json!([v, from.beat, p, last, bar.max]));
        }
        let points: Vec<_> = ps.points.points.iter().map(|p| (p.position.beat, p.is_hold_point, p.value, p.base_value)).collect();
        let doc = serde_json::json!({
            "file": parts[0], "speed": speed, "precision": precision, "resolution": track.resolution,
            "notes": track.notes.iter().map(|n| (n.position, n.lengths.to_vec())).collect::<Vec<_>>(),
            "phrases": track.sp_phrases().iter().map(|p| (p.position, p.length)).collect::<Vec<_>>(),
            "solos": track.solos().iter().map(|p| (p.start, p.end, p.value)).collect::<Vec<_>>(),
            "bpms": song.tempo_map.bpms().iter().map(|b| (b.position, b.bpm())).collect::<Vec<_>>(),
            "sigs": song.tempo_map.time_sigs().iter().map(|t| (t.position, t.numerator, t.denominator)).collect::<Vec<_>>(),
            "base": track.base_score(), "no_sp": ps.no_sp_score(), "boost": path.score_boost,
            "acts": path.activations.iter().map(|a| (a.act_start, a.act_end)).collect::<Vec<_>>(),
            "points": points, "reach": reach,
        });
        out += &format!("{doc}\n");
    }
    std::fs::write(list.with_extension("json"), out).unwrap();
}

/// The least squeeze and early whammy, checked against every lower value on real charts.
/// TRUSS_TEST_LIBRARY, CHOPT_N.
#[test]
#[ignore]
fn lowest_is_the_lowest() {
    let Some(lib) = std::env::var_os("TRUSS_TEST_LIBRARY") else { return };
    let n: usize = std::env::var("CHOPT_N").ok().and_then(|v| v.parse().ok()).unwrap_or(12);
    let cancel = AtomicBool::new(false);
    let charts = library_sample(lib, n);
    let failed = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for part in charts.chunks(charts.len().div_ceil(4).max(1)) {
            let (cancel, failed) = (&cancel, &failed);
            s.spawn(move || {
                for c in part {
                    let Ok(song) = load_library_chart(c).1 else { continue };
                    let score = |squeeze, early_whammy| super::run(song.clone(), &super::Options { squeeze, early_whammy, ..Default::default() }, cancel).map(|o| o.plan.boost);
                    let Ok(best) = score(100, 100) else { continue };
                    let t = std::time::Instant::now();
                    let (sq, ew) = super::lowest(song.clone(), &super::Options { squeeze: 30, early_whammy: 40, ..Default::default() }, cancel).unwrap();
                    let took = t.elapsed();
                    let ok = score(sq, ew) == Ok(best);
                    let lower: Vec<_> = (0..sq).filter(|s| score(*s, 100) == Ok(best)).map(|s| (s, 100)).chain((0..ew).filter(|w| score(sq, *w) == Ok(best)).map(|w| (sq, w))).collect();
                    println!("{:<40} squeeze {sq:>3} early whammy {ew:>3}  {took:.2?}  same score {ok}  lower ones {lower:?}", c.name);
                    if !ok || !lower.is_empty() {
                        failed.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }
                }
            });
        }
    });
    assert_eq!(failed.into_inner(), 0);
}
