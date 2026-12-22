//! One leaderboard score as a picture: what was played and how, and where the points came from,
//! as on the leaderboard site's score page. The same picture is shown in Truss and saved.

use super::card_png::{Align, Card, Colors, write_png};
use super::ratings::{is_hidden, strip_tags};
use crate::leaderboard_ui::thousands;
use open_chl_api::Score;

/// The card's size, in card units (it's drawn at twice that).
pub const W: f32 = 1200.0;
pub const H: f32 = 545.0;
/// The left part: the song, the settings and the player.
const LEFT: f32 = 400.0;
const GOLD: [u8; 3] = [0xe0, 0xb0, 0x40];

/// RGBA pixels, `(width, height, data)`.
pub type Picture = (u32, u32, Vec<u8>);

/// A modifier's or controller's key as words: "allStrums" -> "All Strums", "HOPOsToTaps" ->
/// "HOPOs To Taps".
fn words(key: &str) -> String {
    let mut out = String::new();
    let mut lower_before = false;
    for (i, c) in key.chars().enumerate() {
        if c.is_uppercase() && lower_before {
            out.push(' ');
        }
        out.extend(c.to_uppercase().filter(|_| i == 0).chain(Some(c).filter(|_| i > 0)));
        lower_before = c.is_lowercase() || c.is_ascii_digit();
    }
    out
}

fn controller(key: &str) -> String {
    match key {
        "5Fret" => "5 Fret".into(),
        "6Fret" => "6 Fret".into(),
        // The site calls the 7-lane one (four pads and three cymbals) 4 lane.
        "7LaneDrums" => "4 Lane Drums".into(),
        "5LaneDrums" => "5 Lane Drums".into(),
        "" => "–".into(),
        k => words(k),
    }
}

/// "8 August 2026, 17:28", in this computer's time.
fn when(created_at: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(created_at).map(|t| t.with_timezone(&chrono::Local).format("%-d %B %Y, %H:%M").to_string()).unwrap_or_default()
}

/// "4,170/4,175 (-5)"
fn out_of(hit: u32, all: u32) -> String {
    format!("{}/{} (-{})", thousands(hit.into()), thousands(all.into()), thousands(all.saturating_sub(hit).into()))
}

/// The six boxes: (heading, number, small print).
fn boxes(s: &Score) -> [(&'static str, String, String); 6] {
    let n = |v: u32| thousands(v.into());
    let sp = if s.time_in_sp > 0 { format!("{}s in Star Power", s.time_in_sp / 1000) } else { String::new() };
    let none = String::new;
    let [a, b, c] = if s.instrument.contains("drums") {
        [("OVERHITS", n(s.excess_hits)), ("GHOST NOTES", out_of(s.ghosts_hit, s.ghost_note_count)), ("ACCENTS", out_of(s.accents_hit, s.accent_note_count))]
    } else {
        [("OVERSTRUMS", n(s.excess_hits)), ("GHOST INPUTS", n(s.ghost_inputs)), ("SQUEEZES", n(s.squeezes))]
    };
    [
        ("NOTES", out_of(s.notes_hit, s.note_count), none()),
        ("MAX COMBO", n(s.max_combo), none()),
        ("STAR POWER PHRASES", out_of(s.sp_phrases_hit, s.sp_phrase_count), sp),
        (a.0, a.1, none()),
        (b.0, b.1, none()),
        (c.0, c.1, none()),
    ]
}

/// Where the points came from; together they're the total (but for some drum runs, whose
/// dynamics earn a little the server doesn't list).
fn parts(s: &Score) -> [(&'static str, i64); 6] {
    // The first scores sent (May 2026) came without their combo bonus: it's what's left over.
    let listed = s.note_score + s.sustain_score + s.combo_score + s.sp_score + s.ghost_score + s.solo_score;
    let combo = if s.combo_score == 0 { (s.total_score - listed).max(0) } else { s.combo_score };
    [
        ("Note score", s.note_score),
        ("Sustain score", s.sustain_score),
        ("Combo bonus", combo),
        ("Star Power score", s.sp_score),
        ("Ghost score", s.ghost_score),
        ("Solo bonus", s.solo_score),
    ]
}

/// Draws a score's card, with the most points the chart can give when that's known.
/// A full combo gets the game's crown for it, if there's one to draw.
pub fn draw(s: &Score, optimal: Option<i64>, crown: Option<&image::RgbaImage>, k: Colors) -> Option<Picture> {
    use Align::{Left, Right};
    let shown = |t: &str, or: &str| match strip_tags(t) {
        t if t.trim().is_empty() || is_hidden(&t) => or.to_string(),
        t => t,
    };
    let mut c = Card::new(W, H, k)?;
    c.rect(0.0, 0.0, W, H, k.bg);
    c.rect(0.0, 0.0, LEFT, H, k.raised);
    c.rect(LEFT, 0.0, 1.0, H, k.line);

    // The song.
    let (x, w) = (28.0, LEFT - 56.0);
    // A long name is written smaller before it's cut short.
    let name = shown(&s.name, "Hidden song");
    let size = (27.0 * 23.0 / name.chars().count().max(1) as f32).clamp(17.0, 27.0);
    c.text(&name, x, 62.0, size, true, k.text, w, Left);
    c.text(&shown(&s.artist, ""), x, 92.0, 18.0, false, k.text, w, Left);
    let charter = shown(&s.charter, "");
    if !charter.is_empty() {
        let label = c.text("Charter", x, 124.0, 17.0, false, k.muted, w, Left);
        c.text(&charter, x + label + 6.0, 124.0, 17.0, true, k.text, w - label - 6.0, Left);
    }

    // What it was played with.
    c.text("PLAYED WITH", x, 172.0, 15.0, true, k.muted, w, Left);
    let mods = s.modifiers.iter().map(|m| words(m)).collect::<Vec<_>>().join(", ");
    let rows = [
        ("INSTRUMENT", crate::leaderboard::instrument_label(&s.instrument)),
        ("DIFFICULTY", crate::leaderboard::difficulty_label(&s.difficulty)),
        ("SPEED", format!("{}%", super::watch::speed(s))),
        ("CONTROLLER", controller(&s.controller_type)),
        ("MODIFIERS", mods.clone()),
    ];
    for (i, (label, value)) in rows.iter().enumerate() {
        let y = 209.0 + i as f32 * 38.0;
        c.text(label, x, y, 14.0, true, k.muted, 112.0, Left);
        let (value, bold, colour) = if value.is_empty() { ("No modifiers", false, k.muted) } else { (value.as_str(), true, k.text) };
        c.text(value, x + 122.0, y, 19.0, bold, colour, w - 122.0, Left);
    }

    // Who, and when.
    c.rect(x, 396.0, w, 1.0, k.line);
    c.text("SUBMITTED BY", x, 432.0, 15.0, true, k.muted, w, Left);
    c.text(&shown(&s.username, "Unknown player"), x, 464.0, 24.0, true, k.text, w, Left);
    c.text(&when(&s.created_at), x, 492.0, 17.0, false, k.muted, w, Left);

    // The score, and how good it was.
    let (x, right) = (LEFT + 33.0, W - 33.0);
    let w = right - x;
    // (A little higher when there's an optimal score to come under it.)
    let lift = if crate::optimal::possible(s) { 14.0 } else { 0.0 };
    c.text("SCORE", x, 54.0 - lift, 15.0, true, k.muted, 200.0, Left);
    c.text(&thousands(s.total_score), x, 116.0 - lift, 62.0, true, k.text, 440.0, Left);
    // (A few perfect runs are up to 6 points over what CHOpt works out.)
    match optimal {
        Some(o) if s.total_score >= o => c.text("OPTIMAL SCORE", x, 132.0, 18.0, true, GOLD, 440.0, Left),
        Some(o) => c.text(&format!("Optimal {}", thousands(o)), x, 132.0, 18.0, false, k.muted, 440.0, Left),
        None => 0.0,
    };
    // (One line up without a full combo to show.)
    let fc = s.is_fc || s.is_pfc;
    let crown = crown.filter(|_| fc);
    let up = if crown.is_some() { -18.0 } else if fc { 0.0 } else { 28.0 };
    let combo = if s.is_pfc { "PERFECT FULL COMBO" } else { "FULL COMBO" };
    if let Some(crown) = crown {
        let wide = c.text(combo, right, 80.0, 17.0, true, k.text, 280.0, Right);
        c.icon(crown, right - wide / 2.0, 14.0, 48.0);
    } else if fc {
        c.text(combo, right, 58.0, 21.0, true, GOLD, 280.0, Right);
    }
    let accuracy = s.accuracy.as_deref().map(|a| format!("{}% accuracy", a.trim_end_matches(".0")));
    let about = [accuracy, (s.stars > 0).then(|| format!("{} stars", s.stars))].into_iter().flatten().collect::<Vec<_>>().join("  ·  ");
    c.text(&about, right, 86.0 - up, 18.0, false, k.text, 280.0, Right);
    let place = s.placement.map(|p| format!("#{}", thousands(p.into())));
    let failed = s.failed_in_run.then(|| "failed during the run".to_string());
    c.text(&[place, failed].into_iter().flatten().collect::<Vec<_>>().join("  ·  "), right, 113.0 - up, 18.0, false, k.muted, 280.0, Right);

    let (gap, tall) = (10.0, 82.0);
    let bw = (w - 2.0 * gap) / 3.0;
    for (i, (label, number, small)) in boxes(s).iter().enumerate() {
        let (bx, by) = (x + (i % 3) as f32 * (bw + gap), 144.0 + (i / 3) as f32 * (tall + gap));
        c.rounded(bx, by, bw, tall, 10.0, k.raised, Some(k.line));
        c.text(label, bx + 14.0, by + 26.0, 14.0, true, k.muted, bw - 28.0, Left);
        c.text(number, bx + 14.0, by + 54.0, 23.0, true, k.text, bw - 28.0, Left);
        c.text(small, bx + 14.0, by + 73.0, 13.0, false, k.muted, bw - 28.0, Left);
    }

    c.text("SCORE BREAKDOWN", x, 364.0, 15.0, true, k.muted, w, Left);
    let half = (w - 34.0) / 2.0;
    for (i, (label, points)) in parts(s).iter().enumerate() {
        let (px, py) = (x + (i % 2) as f32 * (half + 34.0), 400.0 + (i / 2) as f32 * 35.0);
        c.text(label, px, py, 19.0, false, k.text, half - 110.0, Left);
        c.text(&thousands(*points), px + half, py, 19.0, true, k.text, 110.0, Right);
    }
    c.text("Truss", right, 522.0, 14.0, false, k.muted, 100.0, Right);
    Some(c.finish())
}

/// What a saved card is called: "player - song score.png".
pub fn file_name(s: &Score) -> String {
    let name = crate::download::sanitize_filename(&format!("{} - {} score", strip_tags(&s.username), strip_tags(&s.name)));
    format!("{name}.png")
}

pub fn save(picture: Picture, path: &std::path::Path) -> Result<(), String> {
    write_png(picture, path)
}

/// Puts the picture on the clipboard.
pub fn copy((width, height, data): &Picture) -> Result<(), String> {
    let img = arboard::ImageData { width: *width as usize, height: *height as usize, bytes: data.into() };
    arboard::Clipboard::new().and_then(|mut c| c.set_image(img)).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_as_words() {
        assert_eq!(["allStrums", "HOPOsToTaps", "modFull", "Gamepad"].map(words), ["All Strums", "HOPOs To Taps", "Mod Full", "Gamepad"]);
        assert_eq!((controller("5Fret"), controller("7LaneDrums")), ("5 Fret".into(), "4 Lane Drums".into()));
        assert_eq!(out_of(4170, 4175), "4,170/4,175 (-5)");
        assert_eq!(when("nonsense"), "");
        let s = Score { username: "A/B".into(), name: "<color=#f00>What?</color>".into(), ..Default::default() };
        assert_eq!(file_name(&s), "A／B - What？ score.png");
    }

    #[test]
    fn a_missing_combo_bonus_is_worked_out() {
        let s = Score { total_score: 100, note_score: 50, solo_score: 10, ..Default::default() };
        assert_eq!(parts(&s)[2], ("Combo bonus", 40));
        assert_eq!(parts(&Score { combo_score: 30, ..s })[2], ("Combo bonus", 30));
    }

    #[test]
    fn drums_have_their_own_boxes() {
        let labels = |i: &str| boxes(&Score { instrument: i.into(), ..Default::default() }).map(|b| b.0);
        assert_eq!(labels("guitar")[3..], ["OVERSTRUMS", "GHOST INPUTS", "SQUEEZES"]);
        assert_eq!(labels("prodrums")[3..], ["OVERHITS", "GHOST NOTES", "ACCENTS"]);
    }

    /// An empty score still draws; TRUSS_TEST_SCORES=<a player's kept scores (.json)>: checks
    /// that every score's parts add up, and saves a few cards next to it.
    #[test]
    fn draws_scores() {
        let (w, h, px) = draw(&Score::default(), None, None, Colors::KUSHA).unwrap();
        assert_eq!((w, h, px.len()), (2400, 1090, 2400 * 1090 * 4));
        // One that's the best there is says so, in gold.
        let s = Score { total_score: 100, instrument: "guitar".into(), difficulty: "expert".into(), ..Default::default() };
        let gold = |o| draw(&s, Some(o), None, Colors::KUSHA).unwrap().2.chunks(4).filter(|p| p[..3] == GOLD).count();
        assert!(gold(100) > 100 && gold(94) == gold(100));
        assert_eq!(gold(101), 0);
        // Only full combos get a crown.
        let crown = image::RgbaImage::from_pixel(64, 50, image::Rgba([1, 250, 2, 255]));
        let crowned = |s: &Score| draw(s, None, Some(&crown), Colors::KUSHA).unwrap().2.chunks(4).any(|p| p[..3] == [1, 250, 2]);
        assert!(crowned(&Score { is_pfc: true, is_fc: true, ..Default::default() }));
        assert!(crowned(&Score { is_fc: true, ..Default::default() }));
        assert!(!crowned(&Score::default()));
        let Ok(file) = std::env::var("TRUSS_TEST_SCORES") else { return };
        let p: super::super::fetch::Player = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        for s in p.scores.iter().filter(|s| !s.instrument.contains("drums")) {
            assert_eq!(parts(s).iter().map(|p| p.1).sum::<i64>(), s.total_score, "{}", s.name);
        }
        let find = |f: &dyn Fn(&&Score) -> bool| p.scores.iter().find(f);
        let picks = [find(&|s| s.is_pfc && s.solo_score > 0), find(&|s| s.is_fc && !s.is_pfc), find(&|s| !s.is_fc && s.modifiers.len() > 1), p.scores.iter().max_by_key(|s| s.name.len())];
        for (i, s) in picks.into_iter().flatten().enumerate() {
            let out = std::path::Path::new(&file).with_file_name(format!("score-{i}.png"));
            save(draw(s, Some(s.total_score + if s.is_pfc { 0 } else { 12_345 }), crate::ch_sprites::crown(s.is_pfc).as_ref(), Colors::from_theme(&crate::themes::scallop_theme())).unwrap(), &out).unwrap();
            println!("SAVED {}", out.display());
        }
    }
}
