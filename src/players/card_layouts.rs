//! The other pictures a player's card, or two players' comparison, can be saved as, drawn like a
//! score's card: the picture blurred behind, big numbers and thin lines. (The first one is
//! `card_png`'s.)

use super::Loaded;
use super::card_png::{self, Align, Card, Colors, fc_credit, song_name, with_instrument};
use super::score_card::Picture;
use super::versus::{self, Shared, Versus};
use super::view::{self, hours, instrument, num, pct1, thousands, word};
use crate::game_time::OpenTime;
use Align::{Center, Left, Right};
use serde_json::Value;

const GOLD: [u8; 3] = [0xe0, 0xb0, 0x40];

/// The shapes a card can be saved in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Layout {
    #[default]
    Wide,
    Tall,
    Banner,
    Classic,
}

impl Layout {
    pub const ALL: [Layout; 4] = [Layout::Wide, Layout::Tall, Layout::Banner, Layout::Classic];

    pub fn label(self) -> &'static str {
        match self {
            Layout::Wide => "Wide",
            Layout::Tall => "Tall",
            Layout::Banner => "Banner",
            Layout::Classic => "Classic",
        }
    }

    /// Its width and height, in card units.
    pub fn size(self) -> (f32, f32) {
        match self {
            Layout::Wide | Layout::Classic => (1200.0, 630.0),
            Layout::Tall => (1080.0, 1350.0),
            Layout::Banner => (1200.0, 300.0),
        }
    }
}

/// Draws one player's card. `open`: how long the game has been open, for your own.
pub fn draw(layout: Layout, l: &Loaded, open: Option<&OpenTime>, k: Colors) -> Option<Picture> {
    if layout == Layout::Classic {
        return card_png::draw(l, open, k);
    }
    let (w, h) = layout.size();
    let mut c = Card::new(w, h, k)?;
    c.behind([l.picture_rgba.as_ref(), None]);
    match layout {
        Layout::Tall => tall(&mut c, l, open),
        Layout::Banner => banner(&mut c, l),
        _ => wide(&mut c, l, open),
    }
    Some(c.finish())
}

/// Draws two players' comparison. `other_fc`: whose hardest FC is the other speed's.
pub fn draw_versus(layout: Layout, a: &Loaded, b: &Loaded, other_fc: [bool; 2], k: Colors) -> Option<Picture> {
    if layout == Layout::Classic {
        return card_png::draw_versus(a, b, other_fc, k);
    }
    let (w, h) = layout.size();
    let mut c = Card::new(w, h, k)?;
    c.behind([a.picture_rgba.as_ref(), b.picture_rgba.as_ref()]);
    let v = versus::compare(&a.runs, &b.runs, 5);
    match layout {
        Layout::Tall => versus_tall(&mut c, [a, b], &v, other_fc),
        Layout::Banner => versus_banner(&mut c, [a, b], &v),
        _ => versus_wide(&mut c, [a, b], &v, other_fc),
    }
    Some(c.finish())
}

// ---------- Pieces ----------

fn hairline(c: &mut Card, x: f32, y: f32, w: f32) {
    let text = c.k.text;
    c.wash(x, y, w, 1.0, 0.0, text, 0.14);
}

/// Where this card came from, along its bottom.
fn foot(c: &mut Card, l: &Loaded, x: f32, right: f32, y: f32) {
    let k = c.k;
    c.text("Truss", x, y, 15.0, true, k.text, 100.0, Left);
    let date = word(&l.stats, "/fetchedAt").get(..10).unwrap_or("");
    c.text(&format!("Tiers by Fretwork  ·  {date}"), right, y, 14.0, false, k.muted, 400.0, Right);
}

fn rank(l: &Loaded) -> Option<String> {
    num(&l.stats, "/player/ranks/totalScore").map(|r| format!("#{}", thousands(r)))
}

fn since(l: &Loaded) -> String {
    let d = chrono::NaiveDate::parse_from_str(word(&l.stats, "/player/since"), "%Y-%m-%d");
    d.map(|d| d.format("Member since %B %Y").to_string()).unwrap_or_default()
}

/// The name, smaller if it's long, and the rank by total score after it.
fn name(c: &mut Card, l: &Loaded, x: f32, y: f32, size: f32, max: f32) {
    let k = c.k;
    let rank = rank(l);
    let small = size * 0.62;
    let room = max - rank.as_ref().map_or(0.0, |r| c.width(r, small, true) + 10.0);
    let wide = c.fitted(&l.name, x, y, (size, size * 0.5), true, k.text, room);
    if let Some(r) = rank {
        c.text(&r, x + wide + 10.0, y, small, true, k.accent, max, Left);
    }
}

/// The big number, and what it is. `align`: which way it goes from `x`.
fn rating(c: &mut Card, l: &Loaded, x: f32, y: f32, size: f32, align: Align) {
    let k = c.k;
    let Some(p) = num(&l.stats, "/skill/best") else { return };
    // (A big digit has some room of its own on its left.)
    let nudge = if align == Left { size * 0.035 } else { 0.0 };
    c.text(&thousands(p), x - nudge, y, size, true, k.text, 560.0, align);
    let label = format!("Truss Rating on {}", instrument(word(&l.stats, "/skill/bestInstrument")).to_lowercase());
    let small = (size * 0.22).max(14.0);
    c.text(&label, x, y + small * 1.8, small, false, k.muted, 400.0, align);
}

/// Full combos by tier: a bar in the tiers' colours, then how many of each.
fn combos(c: &mut Card, l: &Loaded, x: f32, y: f32, w: f32, chip: f32) {
    let k = c.k;
    let tiers = view::fc_tiers(&l.stats);
    let all: f64 = tiers.iter().map(|t| t.1).sum();
    if all == 0.0 {
        return;
    }
    let (gap, high) = (2.5, chip * 0.5);
    let room = w - gap * (tiers.len() - 1) as f32;
    // (Every tier shows, however few there are of it.)
    let sizes: Vec<f32> = tiers.iter().map(|t| (room * (t.1 / all) as f32).max(5.0)).collect();
    let fit = room / sizes.iter().sum::<f32>();
    let mut at = x;
    for ((tier, _), size) in tiers.iter().zip(&sizes) {
        let size = size * fit;
        c.rounded(at, y, size, high, (high / 2.0).min(size / 2.0), card_png::tier_colour(*tier), None);
        at += size + gap;
    }
    // What there's room for, from the hardest.
    let counts: Vec<(f64, String)> = tiers.iter().map(|(t, n)| (*t, thousands(*n))).collect();
    let widths: Vec<f32> = counts.iter().map(|(_, n)| chip + 6.0 + c.width(n, chip * 0.75, true) + 14.0).collect();
    let (mut from, mut used) = (counts.len(), 0.0);
    while from > 0 && used + widths[from - 1] <= w + 14.0 {
        from -= 1;
        used += widths[from];
    }
    let (mut at, y) = (x, y + high + chip * 0.5);
    for ((tier, n), wide) in counts.iter().zip(&widths).skip(from) {
        c.chip(*tier, at, y, chip, chip * 0.22);
        c.text(n, at + chip + 6.0, y + chip * 0.77, chip * 0.75, true, k.text, 100.0, Left);
        at += wide;
    }
}

/// A full combo: its tier, song and artist.
fn fc(c: &mut Card, f: &Value, x: f32, y: f32, w: f32, chip: f32) {
    let k = c.k;
    c.chip(num(f, "/tier").unwrap_or(0.0), x, y, chip, chip * 0.18);
    let tx = x + chip + 12.0;
    let speed = num(f, "/speed").filter(|s| *s != 100.0).map(|s| format!("{s:.0}%"));
    let mut room = w - chip - 12.0;
    if let Some(s) = &speed {
        let wide = c.width(s, chip * 0.32, false) + 14.0;
        c.wash(x + w - wide, y + chip * 0.24, wide, chip * 0.52, 5.0, k.text, 0.1);
        c.text(s, x + w - wide / 2.0, y + chip * 0.61, chip * 0.32, false, k.text, wide, Center);
        room -= wide + 10.0;
    }
    c.fitted(song_name(f), tx, y + chip * 0.42, (chip * 0.42, chip * 0.32), true, k.text, room);
    c.fitted(&with_instrument(f, fc_credit(f)), tx, y + chip * 0.86, (chip * 0.31, chip * 0.27), false, k.muted, room);
}

/// The hardest FC at 100% and the hardest sped up, or the one there is.
fn hardest(l: &Loaded) -> Vec<&Value> {
    view::both_fcs(&l.stats).map_or_else(|| view::hardest_fc(&l.stats, false).0.into_iter().collect(), Vec::from)
}

fn hardest_fcs(c: &mut Card, l: &Loaded, x: f32, y: f32, w: f32, chip: f32) {
    let k = c.k;
    let all = hardest(l);
    c.text(if all.len() > 1 { "Hardest FCs" } else { "Hardest FC" }, x, y, chip * 0.33, false, k.muted, w, Left);
    for (i, f) in all.iter().enumerate() {
        fc(c, f, x, y + 12.0 + i as f32 * (chip + 10.0), w, chip);
    }
    if all.is_empty() {
        c.text("None on a rated chart yet", x, y + chip * 0.8, chip * 0.4, false, k.text, w, Left);
    }
}

/// The eight numbers, four on a line.
fn numbers(c: &mut Card, l: &Loaded, open: Option<&OpenTime>, x: f32, y: f32, w: f32, size: f32, shown: usize) {
    let k = c.k;
    for (i, (n, label)) in view::card_numbers(&l.stats, None).into_iter().take(shown).enumerate() {
        let (px, py) = (x + (i % 4) as f32 * w / 4.0, y + (i / 4) as f32 * size * 2.55);
        let (label, rank) = label.split_once("  ·  ").map_or((label.as_str(), None), |(l, r)| (l, Some(r.to_string())));
        let wide = c.text(&n, px, py, size, true, k.text, w / 4.0 - 10.0, Left);
        if let Some(r) = rank {
            c.text(&r, px + wide + 7.0, py, size * 0.58, false, k.muted, w / 4.0 - wide - 14.0, Left);
        }
        let label = match open.filter(|_| i == view::HOURS) {
            Some(o) => format!("{label}  ·  {} open", hours(Some(o.ms as f64))),
            None => label.to_string(),
        };
        c.text(&view::capital(&label), px, py + size * 0.85, (size * 0.54).max(12.0), false, k.muted, w / 4.0 - 10.0, Left);
    }
}

/// An artist and how much they're played, over a thin bar.
fn artist(c: &mut Card, a: &Value, most: f64, x: f32, y: f32, w: f32, size: f32) {
    let k = c.k;
    let plays = num(a, "/plays").unwrap_or(0.0);
    let n = format!("{} plays", thousands(plays));
    let wide = c.text(&n, x + w, y, size, true, k.text, w, Right);
    c.text(word(a, "/artist"), x, y, size, false, k.text, w - wide - 10.0, Left);
    c.wash(x, y + size * 0.55, w, 4.0, 2.0, k.text, 0.13);
    c.rounded(x, y + size * 0.55, (w * (plays / most) as f32).max(4.0), 4.0, 2.0, k.accent, None);
}

fn artists(l: &Loaded) -> (&[Value], f64) {
    let all = l.stats.pointer("/player/topArtists").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    (all, all.first().and_then(|a| num(a, "/plays")).unwrap_or(1.0).max(1.0))
}

/// The runs worth the most TR.
fn top_runs(c: &mut Card, l: &Loaded, x: f32, y: f32, w: f32, rows: usize, row: f32) {
    let k = c.k;
    let runs = l.stats.pointer("/skill/instruments/0/top").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let (chip, size) = (row * 0.68, row * 0.41);
    c.text("Top runs", x, y, size * 0.9, false, k.muted, w, Left);
    for (i, r) in runs.iter().take(rows).enumerate() {
        let ry = y + 12.0 + i as f32 * row;
        let base = ry + chip * 0.5 + size * 0.36;
        c.chip(num(r, "/tier").unwrap_or(0.0), x, ry, chip, chip * 0.2);
        let points = num(r, "/points").map(|p| format!("{p:.0} TR")).unwrap_or_default();
        c.text(&points, x + w, base, size, true, k.text, 120.0, Right);
        let full = r.pointer("/fc").and_then(Value::as_bool) == Some(true);
        let how = if full { "FC".to_string() } else { pct1(num(r, "/accuracy")) };
        c.text(&how, x + w - size * 6.0, base, size, full, if full { GOLD } else { k.muted }, 100.0, Right);
        let tx = x + chip + 12.0;
        let end = x + w - size * 9.6;
        let speed = num(r, "/speed").filter(|s| *s != 100.0).map(|s| format!("{s:.0}%"));
        let wide = c.fitted(song_name(r), tx, base, (size, size * 0.8), true, k.text, end - tx);
        let rest = [Some(word(r, "/artist").to_string()).filter(|a| !a.is_empty()), speed].into_iter().flatten().collect::<Vec<_>>().join("  ·  ");
        if end - tx - wide > 70.0 && !rest.is_empty() {
            c.text(&rest, tx + wide + 10.0, base, size * 0.85, false, k.muted, end - tx - wide - 10.0, Left);
        }
    }
}

// ---------- One player ----------

fn wide(c: &mut Card, l: &Loaded, open: Option<&OpenTime>) {
    let k = c.k;
    let (x, w) = (36.0, 290.0);
    c.face(l, x, 36.0, w, 12.0, k.raised);
    name(c, l, x, 376.0, 36.0, w);
    c.text(&since(l), x, 402.0, 15.0, false, k.muted, w, Left);
    let (all, most) = artists(l);
    c.text("Top artists", x, 446.0, 14.0, false, k.muted, w, Left);
    for (i, a) in all.iter().take(3).enumerate() {
        artist(c, a, most, x, 474.0 + i as f32 * 38.0, w, 16.0);
    }

    let (x, right) = (374.0, 1164.0);
    let w = right - x;
    rating(c, l, x, 112.0, 84.0, Left);
    hardest_fcs(c, l, x + 400.0, 50.0, w - 400.0, 42.0);
    combos(c, l, x, 176.0, w, 20.0);
    hairline(c, x, 236.0, w);
    numbers(c, l, open, x, 278.0, w, 26.0, 8);
    hairline(c, x, 390.0, w);
    top_runs(c, l, x, 420.0, w, 4, 36.0);
    foot(c, l, 36.0, right, 608.0);
}

fn tall(c: &mut Card, l: &Loaded, open: Option<&OpenTime>) {
    let k = c.k;
    let (x, right) = (56.0, 1024.0);
    let w = right - x;
    c.face(l, x, 56.0, 210.0, 16.0, k.raised);
    let tx = x + 210.0 + 32.0;
    name(c, l, tx, 144.0, 58.0, right - tx);
    c.text(&since(l), tx, 184.0, 23.0, false, k.muted, right - tx, Left);
    let mut at = tx;
    let played = l.stats.pointer("/player/instruments").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    for i in played.iter().take(3) {
        let t = instrument(word(i, "/instrument"));
        let wide = c.width(t, 20.0, false) + 26.0;
        c.wash(at, 206.0, wide, 36.0, 8.0, k.text, 0.1);
        c.text(t, at + 13.0, 231.0, 20.0, false, k.text, wide, Left);
        at += wide + 8.0;
    }
    rating(c, l, x, 398.0, 122.0, Left);
    hardest_fcs(c, l, x + 484.0, 318.0, w - 484.0, 54.0);
    combos(c, l, x, 486.0, w, 27.0);
    hairline(c, x, 562.0, w);
    numbers(c, l, open, x, 618.0, w, 35.0, 8);
    hairline(c, x, 766.0, w);
    top_runs(c, l, x, 808.0, w, 6, 52.0);
    hairline(c, x, 1156.0, w);
    let (all, most) = artists(l);
    c.text("Top artists", x, 1196.0, 19.0, false, k.muted, w, Left);
    for (i, a) in all.iter().take(3).enumerate() {
        artist(c, a, most, x + i as f32 * (w + 32.0) / 3.0, 1236.0, (w - 64.0) / 3.0, 20.0);
    }
    foot(c, l, x, right, 1312.0);
}

fn banner(c: &mut Card, l: &Loaded) {
    let k = c.k;
    c.face(l, 36.0, 36.0, 228.0, 12.0, k.raised);
    name(c, l, 292.0, 76.0, 42.0, 330.0);
    c.text(&since(l), 292.0, 104.0, 15.0, false, k.muted, 330.0, Left);
    rating(c, l, 292.0, 208.0, 82.0, Left);
    let (x, right) = (660.0, 1164.0);
    let w = right - x;
    numbers(c, l, None, x, 62.0, w, 23.0, 4);
    hairline(c, x, 106.0, w);
    combos(c, l, x, 126.0, w, 18.0);
    hairline(c, x, 180.0, w);
    let all = hardest(l);
    let part = (w + 20.0) / all.len().max(1) as f32;
    for (i, f) in all.iter().enumerate() {
        fc(c, f, x + i as f32 * part, 198.0, part - 20.0, 40.0);
    }
    foot(c, l, 292.0, right, 272.0);
}

// ---------- Two players ----------

/// Who's who, at the two ends: pictures, names, ranks and Truss Ratings, `side` big.
fn faces(c: &mut Card, both: [&Loaded; 2], x: f32, right: f32, y: f32, side: f32, room: f32) {
    let k = c.k;
    c.face(both[0], x, y, side, 12.0, k.raised);
    c.face(both[1], right - side, y, side, 12.0, k.raised);
    let size = side * 0.27;
    for (i, l) in both.into_iter().enumerate() {
        let (tx, align) = if i == 0 { (x + side + 18.0, Left) } else { (right - side - 18.0, Right) };
        let fit = c.size_to_fit(&l.name, size, size * 0.42, true, room);
        c.text(&l.name, tx, y + side * 0.36, fit, true, k.text, room, align);
        if let Some(r) = rank(l) {
            c.text(&r, tx, y + side * 0.62, size * 0.68, true, k.accent, room, align);
        }
        c.text(&since(l), tx, y + side * 0.84, size * 0.44, false, k.muted, room, align);
    }
}

/// The better number in the accent colour, the other fainter; both plain when they're level.
fn ahead(k: Colors, o: std::cmp::Ordering) -> card_png::Rgb {
    match o {
        std::cmp::Ordering::Greater => k.accent,
        std::cmp::Ordering::Equal => k.text,
        std::cmp::Ordering::Less => k.muted,
    }
}

/// How many charts each is ahead on, around `x`, and the ones they share.
fn score(c: &mut Card, v: &Versus, x: f32, y: f32, size: f32) {
    let k = c.k;
    let colour = |me: usize, them: usize| ahead(k, me.cmp(&them));
    c.text("–", x, y, size, true, k.muted, 100.0, Center);
    c.text(&thousands(v.a_wins as f64), x - size * 0.55, y, size, true, colour(v.a_wins, v.b_wins), 240.0, Right);
    c.text(&thousands(v.b_wins as f64), x + size * 0.55, y, size, true, colour(v.b_wins, v.a_wins), 240.0, Left);
    let label = match (v.shared, v.ties) {
        (0, _) => "No charts in common".to_string(),
        (n, 0) => format!("{} shared charts", thousands(n as f64)),
        (n, t) => format!("{} shared charts  ·  {} tied", thousands(n as f64), thousands(t as f64)),
    };
    let small = (size * 0.3).max(14.0);
    c.text(&label, x, y + small * 1.9, small, false, k.muted, 460.0, Center);
}

/// The same as a bar in three parts: the charts one is ahead on, tied, and the other.
fn score_bar(c: &mut Card, v: &Versus, x: f32, y: f32, w: f32, high: f32) {
    let k = c.k;
    let all = (v.a_wins + v.b_wins + v.ties) as f32;
    if all == 0.0 {
        return c.wash(x, y, w, high, high / 2.0, k.text, 0.13);
    }
    const GAP: f32 = 3.0;
    let side = |lit: bool| if lit { (k.accent, 1.0) } else { (k.text, 0.42) };
    let parts = [(v.a_wins, side(v.a_wins > v.b_wins)), (v.ties, (k.text, 0.13)), (v.b_wins, side(v.b_wins > v.a_wins))];
    let parts: Vec<_> = parts.into_iter().filter(|p| p.0 > 0).collect();
    let room = w - GAP * (parts.len() - 1) as f32;
    let mut at = x;
    for (n, (colour, alpha)) in parts {
        let wide = room * n as f32 / all;
        c.wash(at, y, wide.max(2.0), high, (high / 2.0).min(wide / 2.0), colour, alpha);
        at += wide + GAP;
    }
}

/// One number of both players', and a bar shared between them.
fn duel(c: &mut Card, d: &view::Duel, x: f32, y: f32, w: f32, size: f32) {
    let k = c.k;
    let a = c.text(&d.shown[0], x, y, size, true, ahead(k, d.lead.cmp(&0)), w * 0.36, Left);
    let b = c.text(&d.shown[1], x + w, y, size, true, ahead(k, 0.cmp(&d.lead)), w * 0.36, Right);
    let room = w - 2.0 * a.max(b) - 12.0;
    let small = c.size_to_fit(d.label, size * 0.72, size * 0.55, false, room);
    c.text(d.label, x + w / 2.0, y, small, false, k.muted, room, Center);
    let (high, y) = (size * 0.25, y + size * 0.5);
    let cut = (w - 3.0) * d.share;
    for (won, x, w) in [(d.lead > 0, x, cut), (d.lead < 0, x + cut + 3.0, w - 3.0 - cut)] {
        let (colour, alpha) = if won { (k.accent, 1.0) } else { (k.text, 0.22) };
        c.wash(x, y, w.max(2.0), high, high / 2.0, colour, alpha);
    }
}

fn duels(both: [&Loaded; 2], labels: &[&str]) -> Vec<view::Duel> {
    let all = view::duels(&both[0].stats, &both[1].stats);
    labels.iter().filter_map(|l| all.iter().find(|d| d.label == *l).cloned()).collect()
}

/// The hardest FC and the full combos by tier, for one side.
fn side_fcs(c: &mut Card, l: &Loaded, other: bool, x: f32, y: f32, w: f32, chip: f32) {
    let k = c.k;
    c.text("Hardest FC", x, y, chip * 0.33, false, k.muted, w, Left);
    match view::hardest_fc(&l.stats, other).0 {
        Some(f) => fc(c, f, x, y + 12.0, w, chip),
        None => {
            c.text("None on a rated chart yet", x, y + chip * 0.85, chip * 0.4, false, k.text, w, Left);
        }
    }
    combos(c, l, x, y + chip + 30.0, w, chip * 0.42);
}

fn versus_wide(c: &mut Card, both: [&Loaded; 2], v: &Versus, other_fc: [bool; 2]) {
    let (x, right) = (36.0, 1164.0);
    let w = right - x;
    faces(c, both, x, right, 36.0, 124.0, 380.0);
    rating(c, both[0], x, 232.0, 68.0, Left);
    rating(c, both[1], right, 232.0, 68.0, Right);
    score(c, v, 600.0, 226.0, 56.0);
    score_bar(c, v, x, 282.0, w, 10.0);
    hairline(c, x, 316.0, w);
    let part = (w - 72.0) / 3.0;
    let list = duels(both, &["Average accuracy", "Full combos", "Total score", "Stars", "Highest combo", "Hours played"]);
    for (i, d) in list.iter().enumerate() {
        duel(c, d, x + (i % 3) as f32 * (part + 36.0), 354.0 + (i / 3) as f32 * 52.0, part, 21.0);
    }
    hairline(c, x, 440.0, w);
    let half = (w - 48.0) / 2.0;
    for (i, l) in both.into_iter().enumerate() {
        side_fcs(c, l, other_fc[i], x + i as f32 * (half + 48.0), 470.0, half, 44.0);
    }
    foot(c, both[0], x, right, 612.0);
}

/// Charts a player is furthest ahead on.
fn leads(c: &mut Card, title: &str, rows: &[Shared], flip: bool, x: f32, y: f32, w: f32) {
    let k = c.k;
    c.text(title, x, y, 18.0, false, k.muted, w, Left);
    let acc = |(a, fc): (f64, bool)| if fc { "FC".to_string() } else { format!("{a:.1}%") };
    for (i, r) in rows.iter().enumerate() {
        let y = y + 36.0 + i as f32 * 52.0;
        let (me, them) = if flip { (r.b, r.a) } else { (r.a, r.b) };
        c.text(&acc(them), x + w, y + 8.0, 18.0, false, k.muted, 80.0, Right);
        c.text(&acc(me), x + w - 80.0, y + 8.0, 18.0, true, k.accent, 80.0, Right);
        let name = if r.name.is_empty() { "Hidden song" } else { &r.name };
        c.fitted(name, x, y, (19.0, 16.0), true, k.text, w - 160.0);
        c.text(&r.artist, x, y + 21.0, 15.0, false, k.muted, w - 160.0, Left);
    }
}

fn versus_tall(c: &mut Card, both: [&Loaded; 2], v: &Versus, other_fc: [bool; 2]) {
    let (x, right) = (56.0, 1024.0);
    let w = right - x;
    faces(c, both, x, right, 56.0, 170.0, 280.0);
    rating(c, both[0], x, 346.0, 96.0, Left);
    rating(c, both[1], right, 346.0, 96.0, Right);
    score(c, v, 540.0, 336.0, 58.0);
    score_bar(c, v, x, 420.0, w, 14.0);
    hairline(c, x, 466.0, w);
    let half = (w - 52.0) / 2.0;
    let list = duels(
        both,
        &["Average accuracy", "Accuracy by notes", "Full combos", "Hardest FC at 100%", "Total score", "Stars", "Notes hit", "Highest combo", "Songs played", "Hours played"],
    );
    for (i, d) in list.iter().enumerate() {
        duel(c, d, x + (i % 2) as f32 * (half + 52.0), 512.0 + (i / 2) as f32 * 58.0, half, 23.0);
    }
    hairline(c, x, 788.0, w);
    for (i, l) in both.into_iter().enumerate() {
        side_fcs(c, l, other_fc[i], x + i as f32 * (half + 52.0), 828.0, half, 52.0);
    }
    hairline(c, x, 978.0, w);
    leads(c, &format!("{} is furthest ahead", both[0].name), &v.a_leads, false, x, 1016.0, half);
    leads(c, &format!("{} is furthest ahead", both[1].name), &v.b_leads, true, x + half + 52.0, 1016.0, half);
    foot(c, both[0], x, right, 1322.0);
}

fn versus_banner(c: &mut Card, both: [&Loaded; 2], v: &Versus) {
    let (x, right) = (36.0, 1164.0);
    let w = right - x;
    faces(c, both, x, right, 30.0, 104.0, 184.0);
    rating(c, both[0], x + 324.0, 88.0, 46.0, Left);
    rating(c, both[1], right - 324.0, 88.0, 46.0, Right);
    score(c, v, 600.0, 82.0, 40.0);
    score_bar(c, v, x, 156.0, w, 10.0);
    let part = (w - 90.0) / 4.0;
    let list = duels(both, &["Average accuracy", "Full combos", "Total score", "Stars"]);
    for (i, d) in list.iter().enumerate() {
        duel(c, d, x + i as f32 * (part + 30.0), 212.0, part, 19.0);
    }
    foot(c, both[0], x, right, 274.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every shape draws, even for someone with nothing to show.
    #[test]
    fn empty_cards_draw() {
        let l = || Loaded { name: "A".into(), stats: serde_json::json!({}), picture: None, picture_rgba: None, backdrop: None, runs: Default::default() };
        for layout in Layout::ALL {
            let (w, h) = layout.size();
            for picture in [draw(layout, &l(), None, Colors::KUSHA), draw_versus(layout, &l(), &l(), [false; 2], Colors::KUSHA)] {
                let (pw, ph, px) = picture.unwrap();
                assert_eq!((pw as f32, ph as f32, px.len()), (w * 2.0, h * 2.0, (w * h * 16.0) as usize), "{layout:?}");
            }
        }
    }
}
