//! The player card as a picture to share: Truss Stats' card (laid out at 1200 x 630, saved at
//! twice that), in its colours, drawn without a browser (tiny-skia and cosmic-text).

use super::Loaded;
use crate::game_time::OpenTime;
use cosmic_text::{Attrs, Buffer, Family, Metrics, Shaping, Weight};
use serde_json::Value;
use tiny_skia::{FillRule, FilterQuality, Paint, PathBuilder, Pattern, Pixmap, Rect, SpreadMode, Transform};

const W: f32 = 1200.0;
const H: f32 = 630.0;
/// Saved at twice the size it's laid out at.
const SCALE: f32 = 2.0;

pub(super) type Rgb = [u8; 3];
/// The card's colours: the theme in use's (`from_theme`). Tier chips keep their own colours
/// (`TIERS`) on every theme.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Colors {
    pub(super) bg: Rgb,
    /// The top band of the single-player card.
    tint: Rgb,
    pub(super) accent: Rgb,
    pub(super) raised: Rgb,
    pub(super) line: Rgb,
    pub(super) text: Rgb,
    pub(super) muted: Rgb,
    /// The tier number on its coloured chip.
    chip_text: Rgb,
    /// The other player's part of the head-to-head bar.
    other_bar: Rgb,
}

impl Colors {
    /// Truss's Kusha theme, as Truss Stats draws its cards (the tests check it against
    /// `from_theme`).
    #[cfg(test)]
    pub const KUSHA: Colors = Colors {
        bg: [0x13, 0x19, 0x24],
        tint: [0x17, 0x25, 0x39],
        accent: [0x3b, 0x8e, 0xf0],
        raised: [0x1a, 0x20, 0x2b],
        line: [0x2a, 0x30, 0x3b],
        text: [0xe2, 0xe9, 0xf4],
        muted: [0x93, 0x9a, 0xa6],
        chip_text: [0x13, 0x19, 0x24],
        other_bar: [0x4a, 0x52, 0x62],
    };

    /// The colours of a Truss theme, mixed the way the app mixes them (so Kusha comes out as
    /// `KUSHA`), with a custom theme's own panel and secondary-text colours where it sets them.
    pub fn from_theme(t: &iced::Theme) -> Colors {
        use crate::style;
        let rgb = |c: iced::Color| -> Rgb {
            let [r, g, b, _] = c.into_rgba8();
            [r, g, b]
        };
        let mix = |a: iced::Color, b: iced::Color, f: f32| iced::Color::from_rgb(a.r + (b.r - a.r) * f, a.g + (b.g - a.g) * f, a.b + (b.b - a.b) * f);
        let (bg, fg, accent) = (style::bg(t), style::fg(t), style::accent(t));
        Colors {
            bg: rgb(bg),
            tint: rgb(mix(bg, accent, 0.1)),
            accent: rgb(accent),
            raised: rgb(style::raised(t)),
            line: rgb(style::hairline(t)),
            text: rgb(fg),
            // A touch lighter than the app's (so small text reads on a picture), unless the theme
            // sets its own.
            muted: rgb(style::own_detail(t, style::Detail::Muted).unwrap_or_else(|| mix(bg, fg, 0.62))),
            chip_text: rgb(bg),
            other_bar: rgb(mix(bg, fg, 0.27)),
        }
    }
}
const TIERS: [Rgb; 7] = [
    [0x85, 0x8b, 0x96],
    [0x5c, 0xc8, 0x9c],
    [0xa6, 0xc9, 0x5e],
    [0xf2, 0xc1, 0x4e],
    [0xf0, 0x90, 0x4e],
    [0xeb, 0x5a, 0x6b],
    [0xb6, 0x7c, 0xf2],
];

/// A tier's colour, as on its chip.
pub(super) fn tier_colour(tier: f64) -> Rgb {
    TIERS[(tier as usize).min(6)]
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Align {
    Left,
    Center,
    Right,
}

pub(super) struct Card {
    pix: Pixmap,
    pub(super) k: Colors,
}

fn paint(c: Rgb) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(c[0], c[1], c[2], 255);
    p.anti_alias = true;
    p
}

/// A rectangle with rounded corners, in card units.
fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let (x, y, w, h, r) = (x * SCALE, y * SCALE, w * SCALE, h * SCALE, (r * SCALE).min(w * SCALE / 2.0).min(h * SCALE / 2.0));
    let mut b = PathBuilder::new();
    b.move_to(x + r, y);
    b.line_to(x + w - r, y);
    b.quad_to(x + w, y, x + w, y + r);
    b.line_to(x + w, y + h - r);
    b.quad_to(x + w, y + h, x + w - r, y + h);
    b.line_to(x + r, y + h);
    b.quad_to(x, y + h, x, y + h - r);
    b.line_to(x, y + r);
    b.quad_to(x, y, x + r, y);
    b.close();
    b.finish()
}

/// The middle of a picture, cut to this shape (width over height).
fn middle(img: &image::RgbaImage, shape: f32) -> image::RgbaImage {
    let (w, h) = (img.width().max(1), img.height().max(1));
    let (cw, ch) = if w as f32 / h as f32 > shape { (((h as f32 * shape) as u32).max(1), h) } else { (w, ((w as f32 / shape) as u32).max(1)) };
    image::imageops::crop_imm(img, (w - cw.min(w)) / 2, (h - ch.min(h)) / 2, cw, ch).to_image()
}

/// A player's picture, blurred like the cover behind a score's card, for behind their page
/// (stretched to its shape there). Mostly see-through, as the page's colour is under it. Three of
/// them: even, fading out towards the right, and towards the left.
pub(super) fn backdrop((w, h, px): &(u32, u32, Vec<u8>)) -> Option<[iced::widget::image::Handle; 3]> {
    const SIZE: (u32, u32) = (600, 360);
    let img = image::RgbaImage::from_raw(*w, *h, px.clone())?;
    let small = image::imageops::resize(&middle(&img, 1.67), 150, 90, image::imageops::FilterType::Triangle);
    let big = image::imageops::resize(&image::imageops::blur(&small, 11.0), SIZE.0, SIZE.1, image::imageops::FilterType::CatmullRom);
    let fades: [fn(f32) -> f32; 3] = [|_| 1.0, |x| 1.0 - x, |x| x];
    Some(fades.map(|fade| {
        let mut one = big.clone();
        for (x, y, p) in one.enumerate_pixels_mut() {
            // (Level near its own side, gone by the other.)
            let part = (fade(x as f32 / SIZE.0 as f32) * 1.6 - 0.3).clamp(0.0, 1.0);
            // Fades in from the top, so there's no edge under the bar above the page.
            let down = (y as f32 / SIZE.1 as f32 / 0.3).min(1.0);
            p[3] = (56.0 * part * down * down * (3.0 - 2.0 * down)).round() as u8;
        }
        iced::widget::image::Handle::from_rgba(SIZE.0, SIZE.1, one.into_raw())
    }))
}

impl Card {
    /// An empty card, its size in card units.
    pub(super) fn new(w: f32, h: f32, k: Colors) -> Option<Card> {
        Some(Card { pix: Pixmap::new((w * SCALE) as u32, (h * SCALE) as u32)?, k })
    }

    /// The finished picture: `(width, height, RGBA)`.
    pub(super) fn finish(self) -> (u32, u32, Vec<u8>) {
        let (w, h) = (self.pix.width(), self.pix.height());
        (w, h, self.pix.take())
    }

    pub(super) fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, c: Rgb) {
        if let Some(r) = Rect::from_xywh(x * SCALE, y * SCALE, w * SCALE, h * SCALE) {
            self.pix.fill_rect(r, &paint(c), Transform::identity(), None);
        }
    }

    pub(super) fn rounded(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, fill: Rgb, outline: Option<Rgb>) {
        let Some(path) = rounded(x, y, w, h, r) else { return };
        self.pix.fill_path(&path, &paint(fill), FillRule::Winding, Transform::identity(), None);
        if let Some(o) = outline {
            let stroke = tiny_skia::Stroke { width: 1.5 * SCALE, ..Default::default() };
            self.pix.stroke_path(&path, &paint(o), &stroke, Transform::identity(), None);
        }
    }

    /// A rounded box of a see-through colour.
    pub(super) fn wash(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Rgb, alpha: f32) {
        let Some(path) = rounded(x, y, w, h, r) else { return };
        let mut p = paint(c);
        p.set_color_rgba8(c[0], c[1], c[2], (alpha * 255.0).round() as u8);
        self.pix.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
    }

    /// A star around a point.
    pub(super) fn star(&mut self, x: f32, y: f32, radius: f32, c: Rgb) {
        let mut b = PathBuilder::new();
        for i in 0..10 {
            let r = if i % 2 == 0 { radius } else { radius * 0.45 } * SCALE;
            let (sin, cos) = (i as f32 * std::f32::consts::PI / 5.0).sin_cos();
            let (px, py) = (x * SCALE + r * sin, y * SCALE - r * cos);
            if i == 0 { b.move_to(px, py) } else { b.line_to(px, py) }
        }
        b.close();
        if let Some(path) = b.finish() {
            self.pix.fill_path(&path, &paint(c), FillRule::Winding, Transform::identity(), None);
        }
    }

    /// A cover, cropped to a square, in a rounded box.
    pub(super) fn cover(&mut self, img: &image::RgbaImage, x: f32, y: f32, side: f32, r: f32) {
        let px = (side * SCALE) as u32;
        let img = image::imageops::resize(&middle(img, 1.0), px, px, image::imageops::FilterType::CatmullRom);
        self.picture((px, px, img.as_raw()), x, y, side, r);
    }

    /// A picture, blurred, at the card's size.
    fn blur(&self, img: &image::RgbaImage) -> image::RgbaImage {
        let (w, h) = (self.pix.width(), self.pix.height());
        // Blurred small, then stretched: the same to look at, and much quicker.
        let (sw, sh) = (150, 150 * h / w.max(1));
        let small = image::imageops::resize(&middle(img, w as f32 / h as f32), sw, sh.max(1), image::imageops::FilterType::Triangle);
        let small = image::imageops::blur(&small, 9.0);
        image::imageops::resize(&small, w, h, image::imageops::FilterType::CatmullRom)
    }

    /// A cover, blurred, over the whole card.
    pub(super) fn blurred(&mut self, img: &image::RgbaImage) {
        let big = self.blur(img);
        for (to, from) in self.pix.data_mut().chunks_exact_mut(4).zip(big.pixels()) {
            to.copy_from_slice(&[from[0], from[1], from[2], 255]);
        }
    }

    /// The background of a player's card: their picture, blurred and faint over the theme's
    /// colour. Two players' fade into each other across it.
    pub(super) fn behind(&mut self, pictures: [Option<&(u32, u32, Vec<u8>)>; 2]) {
        const FAINT: f32 = 0.2;
        let two = pictures[1].is_some();
        let bg = self.k.bg;
        let (w, h) = (self.pix.width(), self.pix.height());
        self.rect(0.0, 0.0, w as f32 / SCALE, h as f32 / SCALE, bg);
        let one = |p: Option<&(u32, u32, Vec<u8>)>| p.and_then(|(w, h, px)| image::RgbaImage::from_raw(*w, *h, px.clone())).map(|i| self.blur(&i));
        let big = pictures.map(one);
        for (side, big) in big.iter().enumerate() {
            let Some(big) = big else { continue };
            for (i, (to, from)) in self.pix.data_mut().chunks_exact_mut(4).zip(big.pixels()).enumerate() {
                let x = (i as u32 % w) as f32 / w as f32;
                let part = if !two && side == 0 { 1.0 } else { ((if side == 0 { 1.0 - x } else { x }) * 1.6 - 0.3).clamp(0.0, 1.0) };
                for c in 0..3 {
                    to[c] = (f32::from(to[c]) + (f32::from(from[c]) - f32::from(to[c])) * FAINT * part).round() as u8;
                }
            }
        }
    }

    /// How wide some text is.
    pub(super) fn width(&self, s: &str, size: f32, bold: bool) -> f32 {
        let mut guard = crate::chopt::draw::fonts().lock().unwrap_or_else(|e| e.into_inner());
        let fs = &mut guard.0;
        let px = size * SCALE;
        let mut buf = Buffer::new(fs, Metrics::new(px, px * 1.3));
        buf.set_size(fs, None, None);
        let attrs = Attrs::new().family(Family::Name("Segoe UI")).weight(if bold { Weight::BOLD } else { Weight::NORMAL });
        buf.set_text(fs, s, &attrs, Shaping::Advanced, None);
        buf.shape_until_scroll(fs, false);
        buf.layout_runs().fold(0.0f32, |w, r| w.max(r.line_w)) / SCALE
    }

    /// A picture with see-through parts, this tall, around `x`.
    pub(super) fn icon(&mut self, img: &image::RgbaImage, x: f32, y: f32, h: f32) {
        // tiny-skia wants premultiplied colour (and edges stay clean when it's shrunk that way).
        let mut img = img.clone();
        for p in img.pixels_mut() {
            let a = u16::from(p[3]);
            for c in &mut p.0[..3] {
                *c = (u16::from(*c) * a / 255) as u8;
            }
        }
        let ph = ((h * SCALE).round() as u32).max(1);
        let pw = (ph * img.width() / img.height().max(1)).max(1);
        let mut img = image::imageops::resize(&img, pw, ph, image::imageops::FilterType::Lanczos3);
        for p in img.pixels_mut() {
            let a = p[3];
            p.0[..3].iter_mut().for_each(|c| *c = (*c).min(a));
        }
        let Some(img) = tiny_skia::IntSize::from_wh(pw, ph).and_then(|s| Pixmap::from_vec(img.into_raw(), s)) else { return };
        let (left, top) = ((x * SCALE - pw as f32 / 2.0).round() as i32, (y * SCALE).round() as i32);
        self.pix.draw_pixmap(left, top, img.as_ref(), &tiny_skia::PixmapPaint::default(), Transform::identity(), None);
    }

    /// A picture cropped to a square and fitted to a rounded box.
    fn picture(&mut self, (pw, ph, rgba): (u32, u32, &[u8]), x: f32, y: f32, side: f32, r: f32) {
        let Some(path) = rounded(x, y, side, side, r) else { return };
        // tiny-skia wants premultiplied colour.
        let mut data = rgba.to_vec();
        for p in data.chunks_exact_mut(4) {
            let a = u16::from(p[3]);
            for c in &mut p[..3] {
                *c = (u16::from(*c) * a / 255) as u8;
            }
        }
        let Some(size) = tiny_skia::IntSize::from_wh(pw, ph) else { return };
        let Some(img) = Pixmap::from_vec(data, size) else { return };
        let crop = pw.min(ph) as f32;
        let k = side * SCALE / crop;
        let t = Transform::from_row(k, 0.0, 0.0, k, x * SCALE - (pw as f32 - crop) / 2.0 * k, y * SCALE - (ph as f32 - crop) / 2.0 * k);
        let shader = Pattern::new(img.as_ref(), SpreadMode::Pad, FilterQuality::Bicubic, 1.0, t);
        let p = Paint { shader, anti_alias: true, ..Default::default() };
        self.pix.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
    }

    /// The player's picture in a rounded square, or the first letter of their name.
    pub(super) fn face(&mut self, l: &Loaded, x: f32, y: f32, side: f32, r: f32, fill: Rgb) {
        self.rounded(x, y, side, side, r, fill, Some(self.k.line));
        match &l.picture_rgba {
            Some((w, h, px)) => self.picture((*w, *h, px), x, y, side, r),
            None => {
                let first = l.name.chars().next().map_or("?".to_string(), |ch| ch.to_uppercase().to_string());
                self.text(&first, x + side / 2.0, y + side * 0.7, side * 0.55, true, self.k.accent, side - 8.0, Align::Center);
            }
        }
    }

    /// A tier's number on a square in its colour.
    pub(super) fn chip(&mut self, tier: f64, x: f32, y: f32, side: f32, r: f32) {
        self.rounded(x, y, side, side, r, TIERS[(tier as usize).min(6)], None);
        self.text(&format!("{tier:.0}"), x + side / 2.0, y + side * 0.72, side * 0.6, true, self.k.chip_text, side - 4.0, Align::Center);
    }

    /// The size at which text fits in `max`: `size`, or smaller down to `least`.
    pub(super) fn size_to_fit(&self, s: &str, size: f32, least: f32, bold: bool, max: f32) -> f32 {
        let width = self.width(s, size, bold);
        // A hair smaller than it works out to, as letters don't scale perfectly evenly.
        if width <= max { size } else { (size * max / width * 0.99).max(least) }
    }

    /// Text from `x` that's drawn smaller when it's too long for `max`, down to `sizes.1`, before
    /// any of it is cut off. How wide it came out.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn fitted(&mut self, s: &str, x: f32, y: f32, sizes: (f32, f32), bold: bool, c: Rgb, max: f32) -> f32 {
        let size = self.size_to_fit(s, sizes.0, sizes.1, bold, max);
        self.text(s, x, y, size, bold, c, max, Align::Left)
    }

    /// Text with its baseline at `y`, cut short with "…" to fit `max` wide. How wide it came out.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn text(&mut self, s: &str, x: f32, y: f32, size: f32, bold: bool, c: Rgb, max: f32, align: Align) -> f32 {
        let mut guard = crate::chopt::draw::fonts().lock().unwrap_or_else(|e| e.into_inner());
        let (fs, cache) = &mut *guard;
        let attrs = Attrs::new().family(Family::Name("Segoe UI")).weight(if bold { Weight::BOLD } else { Weight::NORMAL });
        let px = size * SCALE;
        let mut buf = Buffer::new(fs, Metrics::new(px, px * 1.3));
        buf.set_size(fs, None, None);
        let mut shown: Vec<char> = s.chars().collect();
        let mut cut = false;
        let (width, baseline) = loop {
            let t: String = shown.iter().collect::<String>() + if cut { "…" } else { "" };
            buf.set_text(fs, &t, &attrs, Shaping::Advanced, None);
            buf.shape_until_scroll(fs, false);
            let (w, base) = buf.layout_runs().fold((0.0f32, 0.0f32), |(w, b), r| (w.max(r.line_w), if b == 0.0 { r.line_y } else { b }));
            if w <= max * SCALE || shown.is_empty() {
                break (w, base);
            }
            shown.pop();
            cut = true;
        };
        let left = match align {
            Align::Left => x * SCALE,
            Align::Center => x * SCALE - width / 2.0,
            Align::Right => x * SCALE - width,
        };
        let (ox, oy) = (left.round() as i32, (y * SCALE - baseline).round() as i32);
        let mut dots = Vec::new();
        buf.draw(fs, cache, cosmic_text::Color::rgb(c[0], c[1], c[2]), |gx, gy, _, _, col| dots.push((gx, gy, col.a())));
        drop(guard);
        let (w, h) = (self.pix.width() as i32, self.pix.height() as i32);
        let d = self.pix.data_mut();
        for (gx, gy, a) in dots {
            let (px, py) = (ox + gx, oy + gy);
            if a == 0 || px < 0 || py < 0 || px >= w || py >= h {
                continue;
            }
            // The card is opaque underneath, so this is a plain blend.
            let i = ((py * w + px) * 4) as usize;
            let a = u32::from(a);
            for k in 0..3 {
                d[i + k] = ((u32::from(c[k]) * a + u32::from(d[i + k]) * (255 - a)) / 255) as u8;
            }
        }
        width / SCALE
    }
}

/// Draws a player's card: RGBA pixels, `(width, height, data)`.
pub fn draw(l: &Loaded, open: Option<&OpenTime>, k: Colors) -> Option<(u32, u32, Vec<u8>)> {
    use super::view::{instrument, num, thousands, word};
    let s = &l.stats;
    let mut c = Card::new(W, H, k)?;
    let count = |v: Option<f64>| v.map_or("–".to_string(), thousands);
    c.rect(0.0, 0.0, W, H, k.bg);
    c.rect(0.0, 0.0, W, 196.0, k.tint);
    c.rect(0.0, 0.0, 8.0, 196.0, k.accent);

    c.face(l, 44.0, 34.0, 128.0, 22.0, k.raised);
    c.text(&l.name, 198.0, 92.0, 52.0, true, k.text, 640.0, Align::Left);
    let main = s.pointer("/player/instruments/0/instrument").and_then(Value::as_str).map(|i| format!("{} player", instrument(i)));
    let since = chrono::NaiveDate::parse_from_str(word(s, "/player/since"), "%Y-%m-%d").ok().map(|d| d.format("member since %B %Y").to_string());
    let about = [main, since].into_iter().flatten().collect::<Vec<_>>().join("  ·  ");
    c.text(&about, 198.0, 132.0, 22.0, false, k.muted, 640.0, Align::Left);
    if let Some(r) = num(s, "/player/ranks/totalScore") {
        c.text("SCORE RANK", 1156.0, 70.0, 17.0, true, k.muted, 280.0, Align::Right);
        c.text(&format!("#{}", thousands(r)), 1156.0, 130.0, 58.0, true, k.accent, 280.0, Align::Right);
    }

    for (i, (n, label)) in super::view::card_numbers(s, None).into_iter().enumerate() {
        let w = 265.0;
        let (x, y) = (44.0 + (i % 4) as f32 * (w + 17.3), 216.0 + (i / 4) as f32 * 104.0);
        c.rounded(x, y, w, 90.0, 10.0, k.raised, Some(k.line));
        // Hours played and open share a box, side by side.
        let shown = match open {
            Some(o) if i == super::view::HOURS => super::view::both_hours(s, o).to_vec(),
            _ => vec![(n, label)],
        };
        let part = (w - 36.0) / shown.len() as f32;
        // Ten thousand hours or more are a little smaller, to fit in half a box.
        let size = if shown.len() > 1 && shown.iter().any(|(n, _)| n.len() > 5) { 28.0 } else { 34.0 };
        for (j, (n, label)) in shown.iter().enumerate() {
            let x = x + 18.0 + j as f32 * part;
            c.text(n, x, y + 47.0, size, true, k.text, part - 8.0, Align::Left);
            c.text(label, x, y + 74.0, 17.0, false, k.muted, part, Align::Left);
        }
    }

    // Hardest FC and top artists.
    let (half, y) = (547.0, 428.0);
    c.rounded(44.0, y, half, 142.0, 10.0, k.raised, Some(k.line));
    // The hardest at 100% and the hardest sped up, or the one there is.
    let both = super::view::both_fcs(s);
    let (fc, title) = super::view::hardest_fc(s, false);
    c.text(if both.is_some() { "HARDEST FCS" } else { title }, 62.0, y + 32.0, 16.0, true, k.muted, half - 40.0, Align::Left);
    match fc {
        _ if both.is_some() => {
            for (i, f) in both.into_iter().flatten().enumerate() {
                let (chip, y) = (38.0, y + 43.0 + i as f32 * 46.0);
                c.chip(num(f, "/tier").unwrap_or(0.0), 62.0, y, chip, 8.0);
                let wide = half - 36.0 - chip - 14.0 - 70.0;
                c.fitted(song_name(f), 62.0 + chip + 14.0, y + 16.0, (20.0, 14.0), true, k.text, wide);
                c.fitted(&with_instrument(f, fc_credit(f)), 62.0 + chip + 14.0, y + 35.0, (15.0, 12.0), false, k.muted, wide);
                c.text(&format!("{:.0}%", num(f, "/speed").unwrap_or(100.0)), 44.0 + half - 18.0, y + 26.0, 20.0, true, k.muted, 62.0, Align::Right);
            }
        }
        Some(f) => {
            c.chip(num(f, "/tier").unwrap_or(0.0), 62.0, y + 52.0, 64.0, 10.0);
            c.fitted(song_name(f), 144.0, y + 80.0, (25.0, 15.0), true, k.text, half - 120.0);
            c.fitted(&with_instrument(f, fc_about(f)), 144.0, y + 110.0, (18.0, 13.0), false, k.muted, half - 120.0);
        }
        None => {
            c.text("No FC on a rated chart yet", 62.0, y + 84.0, 22.0, false, k.muted, half - 40.0, Align::Left);
        }
    }
    let ax = 44.0 + half + 18.0;
    c.rounded(ax, y, half, 142.0, 10.0, k.raised, Some(k.line));
    c.text("TOP ARTISTS", ax + 18.0, y + 32.0, 16.0, true, k.muted, 300.0, Align::Left);
    let artists = s.pointer("/player/topArtists").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    for (i, a) in artists.iter().take(3).enumerate() {
        let ay = y + 64.0 + i as f32 * 30.0;
        c.text(word(a, "/artist"), ax + 18.0, ay, 21.0, i == 0, k.text, half - 160.0, Align::Left);
        c.text(&format!("{} plays", count(num(a, "/plays"))), ax + half - 18.0, ay, 18.0, false, k.muted, 120.0, Align::Right);
    }
    if artists.is_empty() {
        c.text("None yet", ax + 18.0, y + 84.0, 22.0, false, k.muted, 300.0, Align::Left);
    }

    c.text("Truss", 44.0, 606.0, 17.0, true, k.text, 200.0, Align::Left);
    let date = word(s, "/fetchedAt").get(..10).unwrap_or("");
    let foot = format!("average accuracy is the best run per chart  ·  ratings by Fretwork  ·  {date}");
    c.text(&foot, 1156.0, 606.0, 16.0, false, k.muted, 900.0, Align::Right);

    Some(c.finish())
}

// ---------- Two players compared ----------

/// Comparison card layout, in card units.
const MARGIN: f32 = 28.0;
const GAP: f32 = 16.0;
const HALF_W: f32 = (W - 2.0 * MARGIN - GAP) / 2.0;
const HALF_H: f32 = 472.0;
/// Inside a half: from its edge to what's in it, and between the listed FCs.
const PAD: f32 = 22.0;
const ROW: f32 = 36.0;
/// How many FCs are listed under the hardest one.
const NEXT: usize = 3;

/// A song's name, or a stand-in for one the leaderboards hide.
pub(super) fn song_name(f: &Value) -> &str {
    match super::view::word(f, "/name") {
        "" => "Hidden song",
        n => n,
    }
}

/// What's said under an FC's name, with the instrument after the artist.
pub(super) fn with_instrument(f: &Value, mut about: Vec<String>) -> String {
    let artist = !super::view::word(f, "/artist").is_empty();
    about.insert(usize::from(artist), super::view::instrument(super::view::word(f, "/instrument")).to_string());
    about.join("  ·  ")
}

/// An FC's artist, and any modifiers it was played with.
pub(super) fn fc_credit(f: &Value) -> Vec<String> {
    let mods = f.pointer("/modifiers").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str);
    std::iter::once(super::view::word(f, "/artist")).chain(mods).filter(|t| !t.is_empty()).map(String::from).collect()
}

/// What's said under an FC's name: the artist, how sped up it was, and any modifiers.
fn fc_about(f: &Value) -> Vec<String> {
    use super::view::{num, word};
    let mut about = fc_credit(f);
    if let Some(sp) = num(f, "/speed").filter(|s| *s != 100.0) {
        about.insert(usize::from(!word(f, "/artist").is_empty()), super::view::speed_note(sp, num(f, "/chartTier")));
    }
    about
}

/// One player's half of the comparison card, its top left at `x`, `y`. `wins`: accuracy, FCs
/// and FC rate, where this player is ahead.
fn versus_half(c: &mut Card, l: &Loaded, other_fc: bool, x: f32, y: f32, wins: [bool; 3]) {
    let k = c.k;
    use super::view::{hours, num, pct, pct1, thousands, word};
    let s = &l.stats;
    let inner = HALF_W - 2.0 * PAD;
    let right = x + HALF_W - PAD;
    c.rounded(x, y, HALF_W, HALF_H, 12.0, k.raised, Some(k.line));

    // Picture or first letter, name, rank.
    let (px, py) = (x + PAD, y + PAD);
    c.face(l, px, py, 76.0, 14.0, k.bg);
    let tx = px + 76.0 + 18.0;
    c.text(&l.name, tx, py + 40.0, 34.0, true, k.text, right - tx, Align::Left);
    let rank = num(s, "/player/ranks/totalScore").map(|r| format!("#{} score rank", thousands(r)));
    let since = chrono::NaiveDate::parse_from_str(word(s, "/player/since"), "%Y-%m-%d").ok().map(|d| d.format("since %B %Y").to_string());
    let about = [rank, since].into_iter().flatten().collect::<Vec<_>>().join("  ·  ");
    c.text(&about, tx, py + 68.0, 17.0, false, k.muted, right - tx, Align::Left);

    // Four numbers; where this player is ahead, in the accent colour.
    let count = |v: Option<f64>| v.map_or("–".to_string(), thousands);
    let tiles = [
        (pct(num(s, "/overall/simple")), "accuracy", wins[0]),
        (count(num(s, "/player/stats/totalFcs")), "full combos", wins[1]),
        (pct1(num(s, "/overall/fcRate")), "FC rate", wins[2]),
        (hours(num(s, "/player/stats/totalTimePlayedMs")), "hours played", false),
    ];
    let tw = (inner - 3.0 * 10.0) / 4.0;
    let ty = y + 116.0;
    for (i, (n, label, won)) in tiles.iter().enumerate() {
        let tx = x + PAD + i as f32 * (tw + 10.0);
        c.rounded(tx, ty, tw, 72.0, 9.0, k.bg, None);
        c.text(n, tx + 12.0, ty + 36.0, 24.0, true, if *won { k.accent } else { k.text }, tw - 24.0, Align::Left);
        c.text(label, tx + 12.0, ty + 59.0, 14.0, false, k.muted, tw - 24.0, Align::Left);
    }

    // The hardest FC, as this player's box shows it.
    let fy = y + 204.0;
    c.rounded(x + PAD, fy, inner, 96.0, 9.0, k.bg, None);
    let (fc, title) = super::view::hardest_fc(s, other_fc);
    let mx = x + PAD + 16.0 + 60.0 + 16.0;
    let room = right - 16.0 - mx;
    match fc {
        Some(f) => {
            c.chip(num(f, "/tier").unwrap_or(0.0), x + PAD + 16.0, fy + 18.0, 60.0, 10.0);
            c.text(title, mx, fy + 28.0, 13.0, true, k.muted, room, Align::Left);
            c.fitted(song_name(f), mx, fy + 56.0, (22.0, 15.0), true, k.text, room);
            let mut about = fc_about(f);
            about.extend(num(f, "/harderThan").map(|h| format!("harder than {h:.0}%")));
            c.fitted(&about.join("  ·  "), mx, fy + 80.0, (15.0, 12.0), false, k.muted, room);
        }
        None => {
            c.text("No FC on a rated chart yet", x + PAD + 16.0, fy + 56.0, 20.0, false, k.muted, inner - 32.0, Align::Left);
        }
    }

    // The next hardest FCs: the hardest ones, less the one shown above.
    let shown = fc.map(|f| word(f, "/url"));
    let all = s.pointer("/hardestFcs").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let next: Vec<&Value> = all.iter().filter(|f| Some(word(f, "/url")) != shown).take(NEXT).collect();
    if next.is_empty() {
        return;
    }
    // The list ends PAD above the half's bottom, as far as its content is from its other edges.
    let top = y + HALF_H - PAD - NEXT as f32 * ROW;
    c.text("NEXT HARDEST", x + PAD, top - 12.0, 13.0, true, k.muted, inner, Align::Left);
    for (i, f) in next.iter().enumerate() {
        let ry = top + i as f32 * ROW;
        if i > 0 {
            c.rect(x + PAD, ry, inner, 1.0, k.line);
        }
        // Chip and text centred in the row.
        c.chip(num(f, "/tier").unwrap_or(0.0), x + PAD, ry + 6.0, 24.0, 5.0);
        let pct_w = 56.0;
        if let Some(h) = num(f, "/harderThan") {
            c.text(&format!("{h:.0}%"), right, ry + 24.0, 15.0, false, k.muted, pct_w, Align::Right);
        }
        let nx = x + PAD + 24.0 + 12.0;
        let end = right - pct_w - 8.0;
        // A sped-up run's speed always shows; the artist does when the name leaves room.
        let speed = num(f, "/speed").filter(|s| *s != 100.0).map(|sp| format!("{sp:.0}%"));
        let room = end - nx - if speed.is_some() { 62.0 } else { 0.0 };
        let w = c.fitted(song_name(f), nx, ry + 24.0, (17.0, 13.5), true, k.text, room);
        let ax = nx + w + 8.0;
        let artist = Some(word(f, "/artist").to_string()).filter(|a| !a.is_empty() && room - w > 60.0);
        let rest: Vec<String> = [artist, speed].into_iter().flatten().collect();
        if !rest.is_empty() {
            c.fitted(&format!("·  {}", rest.join("  ·  ")), ax, ry + 24.0, (15.0, 12.0), false, k.muted, end - ax);
        }
    }
}

/// A shared chart a player is furthest ahead on, in a few words.
fn lead(s: &super::versus::Shared, mine: (f64, bool), theirs: (f64, bool)) -> String {
    if mine.1 && !theirs.1 {
        format!("FC'd {}", s.name)
    } else {
        format!("+{:.1}% on {}", mine.0 - theirs.0, s.name)
    }
}

/// Draws two players side by side, and how they do on the charts both played.
pub fn draw_versus(a: &Loaded, b: &Loaded, other_fc: [bool; 2], k: Colors) -> Option<(u32, u32, Vec<u8>)> {
    use super::view::{num, thousands, word};
    let mut c = Card::new(W, H, k)?;
    c.rect(0.0, 0.0, W, H, k.bg);

    // Higher is better on each; a tie marks neither.
    let ahead = |path: &str| match (num(&a.stats, path), num(&b.stats, path)) {
        (Some(x), Some(y)) => [x > y, y > x],
        (x, y) => [x.is_some(), y.is_some()],
    };
    let w = [ahead("/overall/simple"), ahead("/player/stats/totalFcs"), ahead("/overall/fcRate")];
    versus_half(&mut c, a, other_fc[0], MARGIN, MARGIN, [w[0][0], w[1][0], w[2][0]]);
    versus_half(&mut c, b, other_fc[1], W - MARGIN - HALF_W, MARGIN, [w[0][1], w[1][1], w[2][1]]);

    // Head to head.
    let v = super::versus::compare(&a.runs, &b.runs, 1);
    let sy = MARGIN + HALF_H + GAP;
    c.rounded(MARGIN, sy, W - 2.0 * MARGIN, H - MARGIN - sy, 12.0, k.raised, Some(k.line));
    let (lx, base) = (MARGIN + PAD, sy + 66.0);
    c.text("HEAD TO HEAD", lx, sy + 30.0, 13.0, true, k.muted, 200.0, Align::Left);
    let (aw, bw) = (v.a_wins, v.b_wins);
    let colour = |me: usize, them: usize| if me > them { k.accent } else { k.text };
    let w1 = c.text(&thousands(aw as f64), lx, base, 30.0, true, colour(aw, bw), 120.0, Align::Left);
    let w2 = c.text("–", lx + w1 + 10.0, base, 30.0, true, k.muted, 40.0, Align::Left);
    c.text(&thousands(bw as f64), lx + w1 + w2 + 20.0, base, 30.0, true, colour(bw, aw), 120.0, Align::Left);

    // Middle: how many charts they share (and ties, only when there are any: they're rare),
    // the bar, then each player's biggest lead on its own line so neither is cut short.
    let (bx, bar_w) = (MARGIN + 220.0, 660.0);
    let shared = if v.shared == 0 {
        "No charts played by both at the same speed".to_string()
    } else {
        let mut s = format!("{} shared chart{}", thousands(v.shared as f64), if v.shared == 1 { "" } else { "s" });
        if v.ties > 0 {
            s.push_str(&format!("  ·  {} tied", thousands(v.ties as f64)));
        }
        s
    };
    c.text(&shared, bx, sy + 24.0, 13.0, false, k.muted, bar_w, Align::Left);
    let bar_y = sy + 32.0;
    let played = aw + bw + v.ties;
    c.rounded(bx, bar_y, bar_w, 10.0, 5.0, k.other_bar, None);
    if played > 0 {
        let wa = bar_w * aw as f32 / played as f32;
        let wt = bar_w * v.ties as f32 / played as f32;
        c.rect(bx + wa, bar_y, wt, 10.0, k.muted);
        if wa > 0.0 {
            // Rounded on the left only: the rounded end is covered with a square one.
            c.rounded(bx, bar_y, wa, 10.0, 5.0, k.accent, None);
            let sq = 5.0f32.min(wa / 2.0);
            c.rect(bx + wa - sq, bar_y, sq, 10.0, k.accent);
        }
    }
    let leads = [(&a.name, v.a_leads.first().map(|s| lead(s, s.a, s.b))), (&b.name, v.b_leads.first().map(|s| lead(s, s.b, s.a)))];
    let mut ly = sy + 58.0;
    for (who, what) in leads {
        let Some(what) = what else { continue };
        let nw = c.text(who, bx, ly, 14.0, true, k.text, bar_w / 2.0, Align::Left);
        c.text(&format!("'s biggest lead:  {what}"), bx + nw, ly, 14.0, false, k.muted, bar_w - nw, Align::Left);
        ly += 19.0;
    }

    let date = word(&a.stats, "/fetchedAt").get(..10).unwrap_or("");
    let rx = W - MARGIN - PAD;
    c.text("Tiers by Fretwork", rx, sy + 36.0, 15.0, false, k.muted, 220.0, Align::Right);
    c.text(&format!("Truss  ·  {date}"), rx, base, 15.0, false, k.muted, 220.0, Align::Right);

    Some(c.finish())
}

pub(super) fn write_png((w, h, px): (u32, u32, Vec<u8>), path: &std::path::Path) -> Result<(), String> {
    let img = image::RgbaImage::from_raw(w, h, px).ok_or("Couldn't draw the card.")?;
    img.save_with_format(path, image::ImageFormat::Png).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::super::card_layouts::{self, Layout};
    use super::*;

    /// A player kept by the players tab, and their numbers.
    fn kept(file: &str) -> (super::super::fetch::Player, Value) {
        let p: super::super::fetch::Player = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
        let stats = super::super::stats::build(&p, &super::super::ratings::Ratings::bundled());
        (p, stats)
    }

    /// TRUSS_TEST_CARD=<a player's kept scores (.json)>: saves their card next to it.
    #[test]
    fn draws_a_kept_player() {
        let Ok(file) = std::env::var("TRUSS_TEST_CARD") else { return };
        let (p, stats) = kept(&file);
        // A stand-in picture (wider than tall, to check the crop).
        let px: Vec<u8> = (0..300u32 * 200).flat_map(|i| [(i % 300) as u8, (i / 300) as u8, 200, 255]).collect();
        let l = Loaded { name: p.profile.username.clone(), stats, picture: None, picture_rgba: Some((300, 200, px)), backdrop: None, runs: Default::default() };
        let out = std::path::Path::new(&file).with_extension("png");
        write_png(draw(&l, None, Colors::KUSHA).unwrap(), &out).unwrap();
        let open = OpenTime { ms: 1_614_780_000, since: "2026-06-22".into() };
        for layout in Layout::ALL {
            let picture = card_layouts::draw(layout, &l, Some(&open), Colors::KUSHA).unwrap();
            assert_eq!((picture.0 as f32, picture.1 as f32), (layout.size().0 * SCALE, layout.size().1 * SCALE));
            write_png(picture, &out.with_extension(format!("{}.png", layout.label()))).unwrap();
        }
        println!("SAVED {}", out.display());
    }

    /// TRUSS_TEST_VERSUS=<a kept player (.json)>;<another>: saves their comparison card next to
    /// the first.
    #[test]
    fn draws_a_kept_pair() {
        let Ok(files) = std::env::var("TRUSS_TEST_VERSUS") else { return };
        let load = |f: &str| {
            let (p, stats) = kept(f);
            let runs = super::super::versus::runs(&p.scores);
            Loaded { name: super::super::ratings::strip_tags(&p.profile.username), stats, picture: None, picture_rgba: None, backdrop: None, runs }
        };
        let (a, b) = files.split_once(';').unwrap();
        // Once in Kusha, as Truss Stats draws it, and once in Scallop to see another theme.
        for (ext, k) in [("versus.png", Colors::KUSHA), ("versus-scallop.png", Colors::from_theme(&crate::themes::scallop_theme()))] {
            let out = std::path::Path::new(a).with_extension(ext);
            write_png(draw_versus(&load(a), &load(b), [false, false], k).unwrap(), &out).unwrap();
            println!("SAVED {}", out.display());
        }
    }

    /// Kusha, worked out from the theme as a saved card is, gives the card's own Kusha colours
    /// to within a few levels (not visible), so Truss Stats' cards and Truss's match.
    #[test]
    fn kusha_from_its_theme() {
        let from = Colors::from_theme(&crate::themes::kusha_theme());
        let k = Colors::KUSHA;
        for (name, x, y) in [
            ("bg", from.bg, k.bg),
            ("tint", from.tint, k.tint),
            ("accent", from.accent, k.accent),
            ("raised", from.raised, k.raised),
            ("line", from.line, k.line),
            ("text", from.text, k.text),
            ("muted", from.muted, k.muted),
            ("other_bar", from.other_bar, k.other_bar),
        ] {
            let off = x.iter().zip(y).map(|(a, b)| a.abs_diff(b)).max().unwrap();
            assert!(off <= 6, "{name}: {x:?} vs {y:?}");
        }
    }
}
