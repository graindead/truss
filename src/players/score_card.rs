//! One leaderboard score as a picture: what was played and how, and where the points came from,
//! as on the leaderboard site's score page. The same picture is shown in Truss and saved.

use crate::ch_sprites::Crown;
use super::card_png::{Align, Card, Colors, write_png};
use super::ratings::{is_hidden, strip_tags};
use crate::leaderboard_ui::thousands;
use open_chl_api::Score;

/// The card's size, in card units (it's drawn at twice that).
pub const W: f32 = 1200.0;
pub const H: f32 = 584.0;
/// In a score that isn't the server's: a number, and points, that aren't known.
pub const UNKNOWN: u32 = u32::MAX;
pub const NO_POINTS: i64 = -1;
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

/// The six numbers: (number, what it's out of, what it is).
fn stats(s: &Score) -> [(u32, Option<u32>, &'static str); 6] {
    let [a, b, c] = if s.instrument.contains("drums") {
        [(s.excess_hits, None, "Overhits"), (s.ghosts_hit, Some(s.ghost_note_count), "Ghost notes"), (s.accents_hit, Some(s.accent_note_count), "Accents")]
    } else {
        [(s.excess_hits, None, "Overstrums"), (s.ghost_inputs, None, "Ghost inputs"), (s.squeezes, None, "Squeezes")]
    };
    [
        (s.notes_hit, Some(s.note_count), "Notes"),
        (s.max_combo, None, "Max combo"),
        (s.sp_phrases_hit, Some(s.sp_phrase_count), "Star Power phrases"),
        a,
        b,
        c,
    ]
}

/// Where the points came from; together they're the total (but for some drum runs, whose
/// dynamics earn a little the server doesn't list).
fn parts(s: &Score) -> [(&'static str, i64); 6] {
    // The first scores sent (May 2026) came without their combo bonus: it's what's left over.
    let listed = s.note_score + s.sustain_score + s.combo_score + s.sp_score + s.ghost_score + s.solo_score;
    let combo = if s.combo_score == 0 && s.note_score != NO_POINTS { (s.total_score - listed).max(0) } else { s.combo_score };
    [
        ("Combo bonus", combo),
        ("Notes", s.note_score),
        ("Star Power", s.sp_score),
        ("Solo bonus", s.solo_score),
        ("Sustains", s.sustain_score),
        ("Clean play", s.ghost_score),
    ]
}

/// A name on one line, on two of about the same length when it's too long for that, or on three.
fn lines(name: &str, max: f32, width: impl Fn(&str) -> f32) -> Vec<String> {
    if width(name) <= max {
        return vec![name.to_string()];
    }
    let halves = name.match_indices(' ').map(|(i, _)| (&name[..i], name[i..].trim_start()));
    let best = halves.map(|(a, b)| (width(a).max(width(b)), a, b)).min_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((_, a, b)) = best.filter(|b| b.0 <= max) {
        return vec![a.to_string(), b.to_string()];
    }
    wrap(name, max, 3, width)
}

/// Text over up to this many lines, broken between words. What's left goes on the last one, to
/// be cut short when it's drawn.
fn wrap(s: &str, max: f32, rows: usize, width: impl Fn(&str) -> f32) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for word in s.split_whitespace() {
        let full = out.len() == rows;
        match out.last_mut() {
            Some(l) if full || width(&format!("{l} {word}")) <= max => {
                l.push(' ');
                l.push_str(word);
            }
            _ => out.push(word.to_string()),
        }
    }
    out
}

/// A chart's charters with their commas spaced evenly ("A,B , C" is "A, B, C").
fn charters(s: &str) -> String {
    s.split(',').map(str::trim).filter(|c| !c.is_empty()).collect::<Vec<_>>().join(", ")
}

/// The most points the chart can give, for the card.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Optimal {
    /// Not known for this score.
    Unknown,
    Working,
    Found(i64),
}

/// The crown a score gets.
pub fn crown(s: &Score, optimal: Optimal) -> Option<Crown> {
    match optimal {
        _ if !s.is_fc && !s.is_pfc => None,
        Optimal::Found(o) if s.total_score >= o => Some(if s.is_pfc { Crown::OptimalPerfect } else { Crown::OptimalFull }),
        _ if s.is_pfc => Some(Crown::Perfect),
        _ => Some(Crown::Full),
    }
}

/// The pictures on a card: the song's cover, and the game's crown for a full combo.
#[derive(Default)]
pub struct Art {
    pub cover: Option<image::RgbaImage>,
    pub crown: Option<image::RgbaImage>,
}

/// Draws a score's card.
pub fn draw(s: &Score, optimal: Optimal, art: &Art, k: Colors) -> Option<Picture> {
    use Align::{Center, Left, Right};
    let shown = |t: &str, or: &str| match strip_tags(t) {
        t if t.trim().is_empty() || is_hidden(&t) => or.to_string(),
        t => t,
    };
    let mut c = Card::new(W, H, k)?;
    c.rect(0.0, 0.0, W, H, k.bg);
    if let Some(cover) = &art.cover {
        c.blurred(cover);
        c.wash(0.0, 0.0, W, H, 0.0, k.bg, 0.82);
    }
    let line = |c: &mut Card, x: f32, y: f32, w: f32| c.wash(x, y, w, 1.0, 0.0, k.text, 0.14);
    // How full something is.
    let bar = |c: &mut Card, x: f32, y: f32, w: f32, h: f32, part: f32, colour| {
        c.wash(x, y, w, h, h / 2.0, k.text, 0.13);
        if part > 0.0 {
            c.rounded(x, y, (w * part.min(1.0)).max(h), h, h / 2.0, colour, None);
        }
    };

    // The song.
    let (x, w) = (36.0, 324.0);
    let name = shown(&s.name, "Hidden song");
    match &art.cover {
        Some(cover) => c.cover(cover, x, 36.0, w, 10.0),
        None => {
            c.rounded(x, 36.0, w, w, 10.0, k.raised, Some(k.line));
            let first = name.chars().find(|ch| ch.is_alphanumeric()).map_or("?".to_string(), |ch| ch.to_uppercase().to_string());
            c.text(&first, x + w / 2.0, 252.0, 150.0, true, k.accent, w - 20.0, Center);
        }
    }
    let mut y = 407.0;
    // A long name is written smaller before it's cut short.
    let size = if name.chars().count() > 44 { 21.0 } else { 27.0 };
    let name = lines(&name, w, |t| c.width(t, size, true));
    for l in &name {
        c.text(l, x, y, size, true, k.text, w, Left);
        y += size * 1.15;
    }
    c.text(&shown(&s.artist, ""), x, y + 1.0, 18.0, false, k.text, w, Left);
    let charter = charters(&shown(&s.charter, ""));
    if !charter.is_empty() {
        c.text("Charted by", x, y + 34.0, 13.0, false, k.muted, w, Left);
        for (i, l) in wrap(&charter, w, 2, |t| c.width(t, 15.0, true)).iter().enumerate() {
            c.text(l, x, y + 54.0 + i as f32 * 20.0, 15.0, true, k.text, w, Left);
        }
    }

    // What it was played with.
    let (x, right) = (404.0, W - 40.0);
    let w = right - x;
    let mut chips = vec![
        crate::leaderboard::instrument_label(&s.instrument),
        crate::leaderboard::difficulty_label(&s.difficulty),
        format!("{}% speed", super::watch::speed(s)),
        controller(&s.controller_type),
    ];
    match s.modifiers.len() {
        // (Nor are the modifiers known when the controller isn't.)
        0 if s.controller_type.is_empty() => {}
        0 => chips.push("No modifiers".into()),
        1 | 2 => chips.extend(s.modifiers.iter().map(|m| words(m))),
        n => chips.push(format!("{n} modifiers")),
    }
    let mut left = right;
    for t in chips.iter().rev().filter(|t| *t != "–" && !t.is_empty()) {
        let wide = c.width(t, 14.0, false) + 20.0;
        left -= wide;
        c.wash(left, 34.0, wide, 27.0, 6.0, k.text, 0.1);
        c.text(t, left + 10.0, 52.5, 14.0, false, k.text, wide, Left);
        left -= 6.0;
    }

    // Who, their place, and when.
    let mut room = left - x - 12.0;
    let place = s.placement.map(|p| format!("#{}", thousands(p.into())));
    if let Some(p) = &place {
        room -= c.width(p, 24.0, true) + 12.0;
    }
    let who = shown(&s.username, "Unknown player");
    // A long name is written smaller before it's cut short.
    let size = (34.0 * room / c.width(&who, 34.0, true).max(1.0)).clamp(22.0, 34.0);
    let wide = c.text(&who, x, 63.0, size, true, k.text, room, Left);
    if let Some(p) = &place {
        c.text(p, x + wide + 12.0, 63.0, 24.0, true, k.accent, 120.0, Left);
    }
    c.text(&when(&s.created_at), x, 88.0, 15.0, false, k.muted, 300.0, Left);

    // The score, and how good it was. (Lower without an optimal score to show under it.)
    let down = if optimal == Optimal::Unknown { 24.0 } else { 0.0 };
    c.text(&thousands(s.total_score), x - 3.0, 180.0 + down, 78.0, true, k.text, 520.0, Left);
    let mut at = x;
    for _ in 0..s.stars.min(7) {
        c.star(at + 9.5, 212.0 + down, 10.0, GOLD);
        at += 22.0;
    }
    if at > x {
        at += 9.0;
    }
    let accuracy = s.accuracy.as_deref().map(|a| format!("{}% accuracy", a.trim_end_matches(".0")));
    let failed = s.failed_in_run.then(|| "failed during the run".to_string());
    let about = [accuracy, failed].into_iter().flatten().collect::<Vec<_>>().join("  ·  ");
    c.text(&about, at, 218.0 + down, 18.0, false, k.text, 360.0, Left);
    if s.is_fc || s.is_pfc {
        let combo = if s.is_pfc { "Perfect full combo" } else { "Full combo" };
        let (size, colour) = if art.crown.is_some() { (15.0, k.text) } else { (21.0, GOLD) };
        let wide = c.text(combo, right, 218.0 + down, size, true, colour, 280.0, Right).max(96.0);
        if let Some(crown) = &art.crown {
            c.icon(crown, right - wide / 2.0, 116.0 + down, 76.0);
        }
    }
    match optimal {
        Optimal::Unknown => {}
        Optimal::Working => bar(&mut c, x, 241.0, w, 8.0, 0.0, k.accent),
        // (A few perfect runs are up to 6 points over what CHOpt works out.)
        Optimal::Found(o) if s.total_score >= o => {
            bar(&mut c, x, 241.0, w, 8.0, 1.0, GOLD);
            c.text("Optimal score", x, 273.0, 16.0, true, GOLD, w, Left);
        }
        Optimal::Found(o) => {
            let part = s.total_score as f64 / o as f64;
            bar(&mut c, x, 241.0, w, 8.0, part as f32, k.accent);
            // Rounded down: only the best there is gets to 100%.
            c.text(&format!("{:.1}% of optimal", (part * 1000.0).floor() / 10.0), x, 273.0, 16.0, false, k.muted, w, Left);
            c.text(&thousands(o), right, 273.0, 16.0, false, k.muted, w, Right);
        }
    }

    line(&mut c, x, 299.0, w);
    for (i, (n, of, label)) in stats(s).into_iter().enumerate() {
        let (px, py) = (x + (i % 3) as f32 * (w + 20.0) / 3.0, 342.0 + (i / 3) as f32 * 65.0);
        let known = n != UNKNOWN;
        let number = if known { thousands(n.into()) } else { "–".into() };
        let wide = c.text(&number, px, py, 25.0, true, if known { k.text } else { k.muted }, 150.0, Left);
        if let Some(of) = of.filter(|_| known) {
            c.text(&format!("of {}", thousands(of.into())), px + wide + 6.0, py, 16.0, false, k.muted, 100.0, Left);
        }
        c.text(label, px, py + 23.0, 14.0, false, k.muted, w / 3.0, Left);
    }

    line(&mut c, x, 452.0, w);
    let parts = parts(s);
    // Each bar is that part's share of the whole score.
    let total = s.total_score.max(1);
    let pw = (w - 56.0) / 3.0;
    for (i, (label, points)) in parts.into_iter().enumerate() {
        let (px, py) = (x + (i % 3) as f32 * (pw + 28.0), 490.0 + (i / 3) as f32 * 47.0);
        c.text(label, px, py, 15.0, false, k.text, pw - 80.0, Left);
        let number = if points == NO_POINTS { "–".into() } else { thousands(points) };
        c.text(&number, px + pw, py, 16.0, true, k.text, 100.0, Right);
        bar(&mut c, px, py + 10.0, pw, 4.0, points as f32 / total as f32, k.accent);
    }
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
        assert_eq!(when("nonsense"), "");
        let s = Score { username: "A/B".into(), name: "<color=#f00>What?</color>".into(), ..Default::default() };
        assert_eq!(file_name(&s), "A／B - What？ score.png");
    }

    #[test]
    fn a_missing_combo_bonus_is_worked_out() {
        let s = Score { total_score: 100, note_score: 50, solo_score: 10, ..Default::default() };
        assert_eq!(parts(&s)[0], ("Combo bonus", 40));
        assert_eq!(parts(&Score { combo_score: 30, ..s })[0], ("Combo bonus", 30));
    }

    #[test]
    fn drums_have_their_own_boxes() {
        let labels = |i: &str| stats(&Score { instrument: i.into(), ..Default::default() }).map(|b| b.2);
        assert_eq!(labels("guitar")[3..], ["Overstrums", "Ghost inputs", "Squeezes"]);
        assert_eq!(labels("prodrums")[3..], ["Overhits", "Ghost notes", "Accents"]);
    }

    #[test]
    fn long_names_take_two_lines() {
        let wide = |t: &str| t.chars().count() as f32;
        assert_eq!(lines("Short", 10.0, wide), ["Short"]);
        assert_eq!(lines("In the Court of the Dragon", 14.0, wide), ["In the Court", "of the Dragon"]);
        assert_eq!(lines("Supercalifragilistic", 10.0, wide), ["Supercalifragilistic"]);
        assert_eq!(charters("Jarvis9999,GiometriQ , Leftygod999,"), "Jarvis9999, GiometriQ, Leftygod999");
        assert_eq!(wrap("aaa, bbb, ccc, ddd", 9.0, 2, wide), ["aaa, bbb,", "ccc, ddd"]);
        // What doesn't fit on the third is cut short when it's drawn.
        assert_eq!(lines("one two three four five six", 9.0, wide), ["one two", "three", "four five six"]);
    }

    /// An empty score still draws; TRUSS_TEST_SCORES=<a player's kept scores (.json)>: checks
    /// that every score's parts add up, and saves a few cards next to it.
    #[test]
    fn draws_scores() {
        let none = Art::default();
        let (w, h, px) = draw(&Score::default(), Optimal::Unknown, &none, Colors::KUSHA).unwrap();
        assert_eq!((w, h, px.len()), (2400, 1168, 2400 * 1168 * 4));
        let count = |s: &Score, o, art: &Art, c: [u8; 3]| draw(s, o, art, Colors::KUSHA).unwrap().2.chunks(4).filter(|p| p[..3] == c).count();
        // One that's the best there is says so, in gold.
        let s = Score { total_score: 100, ..Default::default() };
        let gold = |o| count(&s, o, &none, GOLD);
        assert!(gold(Optimal::Found(100)) > 100 && gold(Optimal::Found(94)) == gold(Optimal::Found(100)));
        assert_eq!((gold(Optimal::Found(101)), gold(Optimal::Working)), (0, 0));
        // Only full combos get a crown, a purple one with the most points there are.
        let run = |is_fc, is_pfc| Score { total_score: 100, is_fc, is_pfc, ..Default::default() };
        assert_eq!(crown(&run(false, false), Optimal::Found(100)), None);
        assert_eq!(crown(&run(true, false), Optimal::Found(100)), Some(Crown::OptimalFull));
        assert_eq!(crown(&run(true, true), Optimal::Found(100)), Some(Crown::OptimalPerfect));
        assert_eq!(crown(&run(true, true), Optimal::Found(101)), Some(Crown::Perfect));
        assert_eq!(crown(&run(true, false), Optimal::Working), Some(Crown::Full));
        let green = |w, h| Some(image::RgbaImage::from_pixel(w, h, image::Rgba([1, 250, 2, 255])));
        let art = Art { crown: green(64, 50), cover: None };
        assert!(count(&Score { is_fc: true, ..Default::default() }, Optimal::Unknown, &art, [1, 250, 2]) > 0);
        assert_eq!(count(&Score::default(), Optimal::Unknown, &art, [1, 250, 2]), 0);
        // Covers of any shape fill the square.
        for (w, h) in [(1, 1), (300, 20), (20, 300)] {
            let art = Art { cover: green(w, h), crown: None };
            assert!(count(&Score::default(), Optimal::Unknown, &art, [1, 250, 2]) > 600 * 600);
        }
        let Ok(file) = std::env::var("TRUSS_TEST_SCORES") else { return };
        let p: super::super::fetch::Player = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        for s in p.scores.iter().filter(|s| !s.instrument.contains("drums") && s.note_score != NO_POINTS) {
            assert_eq!(parts(s).iter().map(|p| p.1).sum::<i64>(), s.total_score, "{}", s.name);
        }
        let find = |f: &dyn Fn(&&Score) -> bool| p.scores.iter().find(f);
        let picks = [find(&|s| s.is_pfc && s.solo_score > 0), find(&|s| s.is_fc && !s.is_pfc), find(&|s| !s.is_fc && s.modifiers.len() > 1), p.scores.iter().max_by_key(|s| s.name.len())];
        for (i, s) in picks.into_iter().flatten().enumerate() {
            let out = std::path::Path::new(&file).with_file_name(format!("score-{i}.png"));
            let cover = image::open(std::path::Path::new(&file).with_file_name(format!("cover-{i}.png"))).ok().map(|c| c.to_rgba8());
            let optimal = [Optimal::Found(s.total_score), Optimal::Found(s.total_score * 5 / 4), Optimal::Unknown][i % 3];
            let crown = crown(s, optimal).and_then(crate::ch_sprites::crown);
            save(draw(s, optimal, &Art { cover, crown }, Colors::from_theme(&crate::themes::scallop_theme())).unwrap(), &out).unwrap();
            println!("SAVED {}", out.display());
        }
    }
}
