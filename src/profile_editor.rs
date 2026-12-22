//! Tools > Profile Editor: edits Clone Hero's profiles.ini (each player's name, colour profile,
//! note speed and the rest). The file is edited line by line, so its order and any keys Truss
//! doesn't know about stay as they were, and a backup is made before each save. Clone Hero
//! writes the file itself when it closes, so saving waits until the game isn't running.

use crate::color_profile::{Profile, ch_hex};
use crate::theme_maker::{Picker, PickerInput, parse_hex, to_hsv};
use iced::widget::{button, canvas, checkbox, column, container, pick_list, row, scrollable, space, text, text_input};
use iced::{Alignment, Color, Element, Length, Task, Theme};
use std::path::PathBuf;

/// Settings with their own control (the rest are listed under "Other settings" as they are).
/// (key, label, what it is)
const SWITCHES: [(&str, &str, &str); 2] = [
    ("lefty_flip", "Lefty flip", "The highway is mirrored for left-handed players."),
    ("show_accuracy_display", "Show accuracy", "Accuracy is shown while playing."),
];
const NUMBERS: [(&str, &str, u32, u32); 2] = [("note_speed", "Note speed", 1, 100), ("highway_length", "Highway length (%)", 20, 1000)];
/// Shown by their own controls, or not settings at all.
const OWN: [&str; 7] = ["player_name", "color_profile_name", "highway_name", "lefty_flip", "show_accuracy_display", "note_speed", "highway_length"];

/// Kept apart and folded away, as few players need them: electronic drum kits plugged in over
/// MIDI, and the controller type Clone Hero sets itself.
const DRUM_KIT: [&str; 5] = ["midi_device_id", "midi_device_name", "dynamics_threshold", "default_sample_velocity", "controller_type"];

/// Settings that are on (1) or off (0), shown as tick boxes.
const ON_OFF: [&str; 8] = ["tilt_activation", "alt_taps", "square_tom_notes", "drum_dynamics_hidden", "show_displayname", "is_bot", "gamepad_mode", "color_shuffle"];

/// A tick box for an on/off setting, if it holds 0 or 1 (anything else is left as text).
fn is_switch(key: &str, value: &str) -> bool {
    ON_OFF.contains(&key) && matches!(value, "0" | "1")
}

/// A setting's name to show: plain words for the ones known, else the key made readable
/// ("default_sample_velocity" -> "Default sample velocity").
fn label_for(key: &str) -> String {
    let known = match key {
        "dynamics_threshold" => "Dynamics threshold",
        "midi_device_id" => "MIDI device ID",
        "midi_device_name" => "MIDI device name",
        "highway_name" => "Highway",
        "tilt_activation" => "Tilt activation",
        "alt_taps" => "Alternate taps",
        "square_tom_notes" => "Square tom notes",
        "drum_dynamics_hidden" => "Hide drum dynamics",
        "show_displayname" => "Show display name",
        "is_bot" => "Bot",
        "gamepad_mode" => "Gamepad mode",
        "controller_type" => "Controller type",
        "color_shuffle" => "Color shuffle",
        "default_sample_velocity" => "Default sample velocity",
        _ => "",
    };
    if !known.is_empty() {
        return known.into();
    }
    let words = key.replace('_', " ");
    let mut c = words.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

/// How the name is coloured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Plain,
    One,
    Gradient,
    /// A colour picked for each letter.
    Letters,
    /// The name with tags written by hand (or kept from a style Truss can't make itself).
    Tags,
}

impl std::fmt::Display for Style {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Style::Plain => "No colour",
            Style::One => "One colour",
            Style::Gradient => "Gradient",
            Style::Letters => "Per letter",
            Style::Tags => "Tags by hand",
        })
    }
}

/// Most colours a gradient can blend through.
const MAX_STOPS: usize = 8;

#[derive(Debug, Clone)]
pub enum Msg {
    Pick(usize),
    Name(String),
    Style(Style),
    Tags(String),
    Bold(bool),
    Italic(bool),
    /// The colour to pick: the gradient stop or letter at this place (0 for one colour).
    Which(usize),
    /// Another colour in the gradient, after the one picked.
    AddStop,
    /// The picked gradient colour taken out.
    RemoveStop,
    Colour(PickerInput),
    ColorProfile(String),
    Highway(String),
    Switch(&'static str, bool),
    Number(&'static str, String),
    Other(String, String),
    /// Show or hide the drum kit settings.
    DrumKit,
    Save,
    Discard,
    Reload,
}

fn mix(a: Color, b: Color, t: f32) -> Color {
    let v = |x: f32, y: f32| (x + (y - x) * t).clamp(0.0, 1.0);
    Color::from_rgb(v(a.r, b.r), v(a.g, b.g), v(a.b, b.b))
}

/// The colour `t` (0 to 1) of the way along a gradient through `stops`, spaced evenly.
fn along(stops: &[Color], t: f32) -> Color {
    match stops {
        [] => Color::WHITE,
        [c] => *c,
        _ => {
            let seg = t.clamp(0.0, 1.0) * (stops.len() - 1) as f32;
            let i = (seg.floor() as usize).min(stops.len() - 2);
            mix(stops[i], stops[i + 1], seg - i as f32)
        }
    }
}

/// How many letters get a colour (spaces don't need one).
fn letter_count(name: &str) -> usize {
    name.chars().filter(|c| !c.is_whitespace()).count()
}

/// Each letter's colour (spaces left out): blended along a gradient's stops, one each, or the
/// one colour throughout.
fn letter_colours(name: &str, style: Style, colours: &[Color]) -> Vec<Color> {
    let n = letter_count(name);
    match style {
        Style::Gradient => {
            let steps = n.saturating_sub(1).max(1) as f32;
            (0..n).map(|i| along(colours, i as f32 / steps)).collect()
        }
        Style::Letters => (0..n).map(|i| colours.get(i).or(colours.last()).copied().unwrap_or(Color::WHITE)).collect(),
        Style::One => vec![colours.first().copied().unwrap_or(Color::WHITE); n],
        Style::Plain | Style::Tags => vec![Color::WHITE; n],
    }
}

/// The name as Clone Hero stores it: rich-text tags around the letters. `colours` are the one
/// colour, a gradient's stops, or each letter's.
pub fn styled_name(name: &str, style: Style, colours: &[Color], bold: bool, italic: bool) -> String {
    let coloured = match style {
        Style::Plain | Style::Tags => name.to_string(),
        Style::One => format!("<color={}>{name}</color>", ch_hex(colours.first().copied().unwrap_or(Color::WHITE))),
        Style::Gradient | Style::Letters => {
            let mut each = letter_colours(name, style, colours).into_iter();
            name.chars()
                .map(|c| if c.is_whitespace() { c.to_string() } else { format!("<color={}>{c}</color>", ch_hex(each.next().unwrap_or(Color::WHITE))) })
                .collect()
        }
    };
    let coloured = if bold { format!("<b>{coloured}</b>") } else { coloured };
    if italic { format!("<i>{coloured}</i>") } else { coloured }
}

/// The `k` stops a gradient would have been made from, worked out from its letters' colours:
/// a stop that falls on a letter is that letter's colour, one between letters is carried on
/// from the two letters beside it on one side. (Only a guess: it's checked by making the name
/// again.)
fn guess_stops(found: &[Color], k: usize) -> Option<Vec<Color>> {
    let n = found.len();
    if n < 2 {
        return found.first().map(|c| vec![*c; k]);
    }
    let span = (n - 1) as f32 / (k - 1) as f32;
    (0..k)
        .map(|j| {
            let p = j as f32 * span;
            if (p - p.round()).abs() < 1e-3 {
                return found.get(p.round() as usize).copied();
            }
            let a = p.floor() as usize;
            let (before, after) = ((j as f32 - 1.0) * span, (j as f32 + 1.0) * span);
            if a >= 1 && (a - 1) as f32 >= before - 1e-3 {
                Some(mix(found[a - 1], found[a], 1.0 + (p - a as f32)))
            } else if a + 2 < n && (a + 2) as f32 <= after + 1e-3 {
                Some(mix(found[a + 1], found[a + 2], p - (a + 1) as f32))
            } else {
                None
            }
        })
        .collect()
}

/// What a stored name was made with, if Truss could have made it: (name, style, colours, bold,
/// italic). Anything else is shown as tags.
fn read_name(stored: &str) -> (String, Style, Vec<Color>, bool, bool) {
    let plain = crate::api::strip_tags(stored);
    let pieces = crate::rich::parse(stored);
    let bold = !pieces.is_empty() && pieces.iter().all(|p| p.bold);
    let italic = !pieces.is_empty() && pieces.iter().all(|p| p.italic);
    // Remade from what was read, it must come out the same (each colour within a shade, as
    // picked colours are rounded when written), or it's kept as it is.
    let try_style = |style: Style, colours: Vec<Color>| same_but_shades(&styled_name(&plain, style, &colours, bold, italic), stored).then_some((style, colours));
    let found: Vec<Color> = stored.match_indices("<color=").filter_map(|(i, _)| parse_hex(stored[i + 7..].get(..7)?)).collect();
    // Gradients with fewer stops than letters (a stop for every letter is just per letter).
    let pick = try_style(Style::Plain, Vec::new())
        .or_else(|| try_style(Style::One, vec![*found.first()?]))
        .or_else(|| (2..=MAX_STOPS).filter(|&k| k == 2 || k < found.len()).find_map(|k| try_style(Style::Gradient, guess_stops(&found, k)?)))
        .or_else(|| if found.is_empty() { None } else { try_style(Style::Letters, found.clone()) });
    match pick {
        Some((style, colours)) => (plain, style, colours, bold, italic),
        None => (plain, Style::Tags, Vec::new(), false, false),
    }
}

/// Whether two tagged names are the same, but for colours a shade or two apart.
fn same_but_shades(a: &str, b: &str) -> bool {
    // The text with every colour taken out, and the colours.
    fn split(s: &str) -> (String, Vec<[u8; 3]>) {
        let (mut text, mut colours, mut rest) = (String::new(), Vec::new(), s);
        while let Some(i) = rest.find("<color=#") {
            text.push_str(&rest[..i + 8]);
            let hex = rest.get(i + 8..i + 14).unwrap_or("");
            match u32::from_str_radix(hex, 16) {
                Ok(v) if hex.len() == 6 => {
                    colours.push([(v >> 16) as u8, (v >> 8) as u8, v as u8]);
                    rest = &rest[i + 14..];
                }
                _ => rest = &rest[i + 8..],
            }
        }
        text.push_str(rest);
        (text, colours)
    }
    let ((ta, ca), (tb, cb)) = (split(a), split(b));
    ta == tb && ca.len() == cb.len() && ca.iter().zip(&cb).all(|(x, y)| x.iter().zip(y).all(|(p, q)| p.abs_diff(*q) <= 2))
}

/// Clone Hero is running (it would write over the file when it closes).
fn game_running() -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // No console window flashing up.
        const NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("tasklist")
            .args(["/FI", "IMAGENAME eq Clone Hero.exe", "/NH", "/FO", "CSV"])
            .creation_flags(NO_WINDOW)
            .output()
            .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).to_ascii_lowercase().contains("clone hero.exe"))
    }
    #[cfg(not(windows))]
    crate::platform::game_running()
}

/// The file: Clone Hero's, or a stand-in for testing (TRUSS_TEST_PROFILES).
fn file() -> Option<PathBuf> {
    match std::env::var_os("TRUSS_TEST_PROFILES") {
        Some(p) => Some(PathBuf::from(p)),
        None => crate::ch_sprites::profiles_file(),
    }
}

/// Writes the profiles: the old file kept as profiles.ini.bak first, the new one written beside
/// it and then put in its place, so a failed save never leaves half a file.
fn write(path: &std::path::Path, text: &str) -> Result<(), String> {
    if path.exists() {
        std::fs::copy(path, path.with_extension("ini.bak")).map_err(|e| format!("Couldn't make a backup: {e}"))?;
    }
    let tmp = path.with_extension("ini.truss-tmp");
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

#[derive(Default)]
pub struct ProfileEditor {
    path: Option<PathBuf>,
    /// As read, and as edited.
    saved: Option<Profile>,
    edited: Option<Profile>,
    bom: bool,
    /// The profiles' sections, and the one open.
    sections: Vec<String>,
    open: usize,
    // The name, while it's edited.
    name: String,
    style: Option<Style>,
    tags: String,
    /// The one colour (the first), or a gradient's stops (always two or more).
    stops: Vec<Color>,
    /// Each letter's colour, for Per letter.
    letters: Vec<Color>,
    bold: bool,
    italic: bool,
    /// The stop or letter being picked.
    which: Option<usize>,
    hex: String,
    hsv: (f32, f32, f32),
    /// What happened last (good, message).
    status: Option<(bool, String)>,
    colour_profiles: Vec<String>,
    /// The pictures in Clone Hero's Custom\Highways folder.
    highways: Vec<String>,
    /// The drum kit (MIDI) settings are shown.
    drum_kit: bool,
}

impl ProfileEditor {
    /// Reads the file again (the tab was opened, or Reload).
    pub fn opened(&mut self) {
        self.path = file();
        self.status = None;
        let text = self.path.as_ref().and_then(|p| std::fs::read(p).ok());
        let Some(bytes) = text else {
            self.saved = None;
            self.edited = None;
            return;
        };
        self.bom = bytes.starts_with(&[0xef, 0xbb, 0xbf]);
        let p = Profile::parse(&String::from_utf8_lossy(&bytes));
        let mut sections: Vec<String> = p.sections().into_iter().filter(|s| s.to_ascii_lowercase().starts_with("profile")).collect();
        sections.sort_by_key(|s| s[7..].parse::<u32>().unwrap_or(u32::MAX));
        self.sections = sections;
        self.saved = Some(p.clone());
        self.edited = Some(p);
        self.colour_profiles = crate::color_profile::folder().map(|d| crate::color_profile::list(&d)).unwrap_or_default();
        self.highways = crate::ch_sprites::custom_highways();
        self.open = self.open.min(self.sections.len().saturating_sub(1));
        self.load_name();
    }

    fn section(&self) -> Option<&str> {
        self.sections.get(self.open).map(String::as_str)
    }

    fn get(&self, key: &str) -> String {
        match (&self.edited, self.section()) {
            (Some(p), Some(s)) => p.get(s, key).unwrap_or("").to_string(),
            _ => String::new(),
        }
    }

    fn set(&mut self, key: &str, value: &str) {
        let Some(s) = self.section().map(String::from) else { return };
        if let Some(p) = &mut self.edited {
            p.set(&s, key, value);
        }
    }

    /// The name controls, from the open profile's name.
    fn load_name(&mut self) {
        let stored = self.get("player_name");
        let (name, style, colours, bold, italic) = read_name(&stored);
        self.letters = letter_colours(&name, style, &colours);
        let first = colours.first().copied().unwrap_or(Color::WHITE);
        self.stops = if style == Style::Gradient { colours } else { vec![first; 2] };
        self.name = name;
        self.style = Some(style);
        self.tags = stored;
        (self.bold, self.italic) = (bold, italic);
        self.which = Self::coloured(style).then_some(0);
        self.load_colour();
    }

    /// The style has colours to pick.
    fn coloured(style: Style) -> bool {
        matches!(style, Style::One | Style::Gradient | Style::Letters)
    }

    /// The colours the style uses: each letter's, or the stops (the first alone for one colour).
    fn colours_mut(&mut self) -> &mut Vec<Color> {
        if self.style == Some(Style::Letters) { &mut self.letters } else { &mut self.stops }
    }

    fn load_colour(&mut self) {
        let i = self.which.unwrap_or(0);
        let c = self.colours_mut().get(i).copied().unwrap_or(Color::WHITE);
        self.hex = ch_hex(c);
        self.hsv = to_hsv(c);
    }

    /// Writes the name controls back into the profile.
    fn store_name(&mut self) {
        let style = self.style.unwrap_or(Style::Plain);
        let colours = if style == Style::Letters { &self.letters } else { &self.stops };
        let stored = if style == Style::Tags { self.tags.clone() } else { styled_name(&self.name, style, colours, self.bold, self.italic) };
        if style != Style::Tags {
            self.tags = stored.clone();
        }
        self.set("player_name", &stored);
    }

    fn set_colour(&mut self, c: Color) {
        // As it will be written, so a gradient's colours read back the same.
        let c = parse_hex(&ch_hex(c)).unwrap_or(c);
        let i = self.which.unwrap_or(0);
        if let Some(slot) = self.colours_mut().get_mut(i) {
            *slot = c;
        }
        self.store_name();
    }

    fn changed(&self) -> bool {
        self.edited != self.saved
    }

    pub fn update(&mut self, m: Msg) -> Task<Msg> {
        match m {
            Msg::Pick(i) => {
                self.open = i.min(self.sections.len().saturating_sub(1));
                self.load_name();
            }
            Msg::Name(n) => {
                self.name = n;
                // A letter added takes the last one's colour; one taken away, its colour goes.
                let fill = self.letters.last().or(self.stops.first()).copied().unwrap_or(Color::WHITE);
                self.letters.resize(letter_count(&self.name), fill);
                if self.style == Some(Style::Letters) && self.which.is_some_and(|i| i >= self.letters.len()) {
                    self.which = Some(self.letters.len().saturating_sub(1));
                    self.load_colour();
                }
                self.store_name();
            }
            Msg::Style(s) => {
                let before = self.style.unwrap_or(Style::Plain);
                // Starting a colour off white would look like nothing happened.
                if Self::coloured(s) && self.stops.iter().all(|c| *c == Color::WHITE) {
                    self.stops = vec![Color::from_rgb8(0x3b, 0x8e, 0xf0), Color::from_rgb8(0xb6, 0x7c, 0xf2)];
                }
                // Per letter starts from the colours the name had.
                if s == Style::Letters && before != Style::Letters {
                    let from = if matches!(before, Style::One | Style::Gradient) { before } else { Style::Gradient };
                    self.letters = letter_colours(&self.name, from, &self.stops);
                }
                self.style = Some(s);
                self.which = Self::coloured(s).then_some(0);
                self.load_colour();
                self.store_name();
            }
            Msg::Tags(t) => {
                self.tags = t;
                self.name = crate::api::strip_tags(&self.tags);
                self.store_name();
            }
            Msg::Bold(b) => {
                self.bold = b;
                self.store_name();
            }
            Msg::Italic(b) => {
                self.italic = b;
                self.store_name();
            }
            Msg::Which(w) => {
                self.which = Some(w);
                self.load_colour();
            }
            Msg::AddStop => {
                let n = self.stops.len();
                if n >= 2 && n < MAX_STOPS {
                    // Halfway between the picked stop and the next (or the one before, for the end).
                    let i = self.which.unwrap_or(0).min(n - 2);
                    let c = mix(self.stops[i], self.stops[i + 1], 0.5);
                    self.stops.insert(i + 1, parse_hex(&ch_hex(c)).unwrap_or(c));
                    self.which = Some(i + 1);
                    self.load_colour();
                    self.store_name();
                }
            }
            Msg::RemoveStop => {
                if let Some(i) = self.which.filter(|&i| self.stops.len() > 2 && i < self.stops.len()) {
                    self.stops.remove(i);
                    self.which = Some(i.min(self.stops.len() - 1));
                    self.load_colour();
                    self.store_name();
                }
            }
            Msg::Colour(input) => {
                if let Some(c) = crate::theme_maker::pick(&mut self.hsv, &mut self.hex, input) {
                    self.set_colour(c);
                }
            }
            Msg::ColorProfile(n) => self.set("color_profile_name", &n),
            Msg::Highway(n) => self.set("highway_name", &n),
            Msg::Switch(k, on) => self.set(k, if on { "1" } else { "0" }),
            Msg::Number(k, v) => {
                let v: String = v.chars().filter(char::is_ascii_digit).take(4).collect();
                self.set(k, &v);
            }
            Msg::Other(k, v) => self.set(&k, &v),
            Msg::Discard => {
                self.edited = self.saved.clone();
                self.load_name();
                self.status = None;
            }
            Msg::Reload => self.opened(),
            Msg::DrumKit => self.drum_kit = !self.drum_kit,
            Msg::Save => self.save(),
        }
        Task::none()
    }

    fn save(&mut self) {
        let (Some(path), Some(p)) = (self.path.clone(), self.edited.clone()) else { return };
        if self.name.trim().is_empty() {
            self.status = Some((false, "The name can't be empty.".into()));
            return;
        }
        let keys = self.section().and_then(|sec| Some(self.edited.as_ref()?.keys(sec))).unwrap_or_default();
        // (A setting the profile doesn't have is fine: Clone Hero uses its default.)
        if let Some((k, ..)) = NUMBERS.iter().find(|(k, ..)| keys.iter().any(|x| x == k) && self.get(k).parse::<u32>().is_err()) {
            self.status = Some((false, format!("{k} needs a number.")));
            return;
        }
        if game_running() {
            self.status = Some((false, "Close Clone Hero first: it saves its profiles when it closes, which would undo these changes.".into()));
            return;
        }
        // Changed by someone else since it was read: don't write over that.
        let now = std::fs::read(&path).ok().map(|b| Profile::parse(&String::from_utf8_lossy(&b)));
        if now.as_ref() != self.saved.as_ref() {
            self.status = Some((false, "profiles.ini changed since Truss read it (Clone Hero may have saved it). Press Reload, then make your changes again.".into()));
            return;
        }
        let text = if self.bom { format!("\u{feff}{}", p.to_text()) } else { p.to_text() };
        match write(&path, &text) {
            Ok(()) => {
                self.saved = Some(p);
                self.status = Some((true, "Saved. The old file is kept as profiles.ini.bak.".into()));
            }
            Err(e) => self.status = Some((false, format!("Couldn't save: {e}"))),
        }
    }

    /// One setting of "Other settings": a tick box if it's on/off, else its value to edit.
    fn setting_line(&self, k: String) -> Element<'_, Msg> {
        let value = self.get(&k);
        let key = k.clone();
        let name = label_for(&k);
        let tip = |e: Element<'static, Msg>, k: String| -> Element<'static, Msg> {
            iced::widget::tooltip(e, container(text(k).size(11).font(iced::Font::MONOSPACE)).padding([3, 6]).style(crate::style::panel_solid), iced::widget::tooltip::Position::Top).into()
        };
        if is_switch(&k, &value) {
            tip(
                checkbox(value == "1")
                    .label(name)
                    .text_size(13)
                    .on_toggle(move |on| Msg::Other(key.clone(), if on { "1" } else { "0" }.into()))
                    .style(crate::style::visible_checkbox)
                    .into(),
                k,
            )
        } else {
            row![
                tip(text(name).size(13).width(200).into(), k),
                text_input("", &value).on_input(move |v| Msg::Other(key.clone(), v)).size(13).width(Length::Fill).padding([5, 8]),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into()
        }
    }

    pub fn view(&self) -> Element<'_, Msg> {
        let muted = crate::style::muted_text;
        let heading = |s: &'static str| text(s).size(15).font(crate::BOLD);
        let note = |s: String| text(s).size(12).style(muted);
        let Some(_) = &self.edited else {
            let why = match &self.path {
                Some(p) => format!("Couldn't read {}.", p.display()),
                None => "Clone Hero's profiles.ini wasn't found. Choose Clone Hero's folder in Settings, or start Clone Hero once so it makes one.".into(),
            };
            return container(column![heading("Profile Editor"), note(why)].spacing(8)).padding(20).into();
        };

        // The profiles, by name.
        let mut picks = row![].spacing(6);
        for (i, s) in self.sections.iter().enumerate() {
            let name = self.saved.as_ref().and_then(|p| p.get(s, "player_name")).filter(|n| !n.is_empty()).unwrap_or(s);
            picks = picks.push(
                button(crate::rich::view(name, 13, crate::ch_font::names(), None))
                    .padding([5, 12])
                    .style(crate::style::quiet_button(i == self.open))
                    .on_press(Msg::Pick(i)),
            );
        }

        // The name.
        let style = self.style.unwrap_or(Style::Plain);
        // In Clone Hero's own font (regular weight), so it looks as it will in the game.
        let preview = container(crate::rich::view(&self.tags, 30, crate::ch_font::names(), None))
            .padding([14, 18])
            .width(Length::Fill)
            .clip(true)
            .style(|t: &Theme| iced::widget::container::Style { background: Some(crate::style::raised(t).into()), ..crate::style::panel(t) });
        let mut name = column![
            heading("Name"),
            preview,
            row![
                text_input("Name", &self.name).on_input(Msg::Name).size(14).padding([7, 10]).width(Length::Fill),
                pick_list([Style::Plain, Style::One, Style::Gradient, Style::Letters, Style::Tags], Some(style), Msg::Style).text_size(13).padding([6, 10]),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ]
        .spacing(10);
        if style == Style::Tags {
            name = name.push(text_input("<color=#ff8800>Name</color>", &self.tags).on_input(Msg::Tags).size(13).padding([7, 10]).font(iced::Font::MONOSPACE)).push(note(
                "Clone Hero's rich-text tags: <color=#RRGGBB>…</color>, <b>…</b>, <i>…</i>.".into(),
            ));
        } else {
            name = name.push(
                row![
                    checkbox(self.bold).label("Bold").text_size(13).on_toggle(Msg::Bold).style(crate::style::visible_checkbox),
                    checkbox(self.italic).label("Italic").text_size(13).on_toggle(Msg::Italic).style(crate::style::visible_checkbox),
                ]
                .spacing(16),
            );
        }
        if let Some(sel) = self.which.filter(|_| Self::coloured(style)) {
            let block = |c: Color, w: f32, h: f32| {
                container(space()).width(w).height(h).style(move |_: &Theme| iced::widget::container::Style {
                    background: Some(c.into()),
                    border: iced::Border::default().rounded(3),
                    ..Default::default()
                })
            };
            let mut swatches = row![].spacing(6).align_y(Alignment::Center);
            if style == Style::Gradient {
                let last = self.stops.len().saturating_sub(1);
                for (i, c) in self.stops.iter().enumerate() {
                    let label = match i {
                        0 => "Start".to_string(),
                        _ if i == last => "End".into(),
                        _ => (i + 1).to_string(),
                    };
                    swatches = swatches.push(
                        button(row![block(*c, 16.0, 16.0), text(label).size(13)].spacing(6).align_y(Alignment::Center))
                            .padding([5, 10])
                            .style(crate::style::quiet_button(sel == i))
                            .on_press(Msg::Which(i)),
                    );
                }
                let add = (self.stops.len() < MAX_STOPS).then_some(Msg::AddStop);
                let remove = (self.stops.len() > 2).then_some(Msg::RemoveStop);
                swatches = swatches
                    .push(iced::widget::tooltip(
                        button(text("+").size(14)).padding([3, 10]).style(crate::style::secondary).on_press_maybe(add),
                        container(text("Add a colour after the picked one").size(12)).padding([3, 6]).style(crate::style::panel_solid),
                        iced::widget::tooltip::Position::Top,
                    ))
                    .push(iced::widget::tooltip(
                        button(text("−").size(14)).padding([3, 10]).style(crate::style::secondary).on_press_maybe(remove),
                        container(text("Take out the picked colour").size(12)).padding([3, 6]).style(crate::style::panel_solid),
                        iced::widget::tooltip::Position::Top,
                    ));
            }
            if style == Style::Letters {
                let mut chips = row![].spacing(4);
                for (i, (ch, c)) in self.name.chars().filter(|c| !c.is_whitespace()).zip(&self.letters).enumerate() {
                    let c = *c;
                    chips = chips.push(
                        button(column![text(ch.to_string()).size(18).font(crate::BOLD).color(c), block(c, 14.0, 4.0)].spacing(2).align_x(Alignment::Center))
                            .padding([4, 8])
                            .style(crate::style::quiet_button(sel == i))
                            .on_press(Msg::Which(i)),
                    );
                }
                name = name.push(chips.wrap().vertical_spacing(4)).push(note("Pick a letter, then its colour.".into()));
            }
            let (h, s, v) = self.hsv;
            name = name.push(
                row![swatches.wrap().vertical_spacing(6), space().width(Length::Fill), text_input("#RRGGBB", &self.hex).on_input(|v| Msg::Colour(PickerInput::Hex(v))).size(13).width(100)]
                    .spacing(8)
                    .align_y(Alignment::Center),
            );
            name = name.push(canvas(Picker { h, s, v, on: |h, s, v| Msg::Colour(PickerInput::Hsv(h, s, v)) }).width(Length::Fill).height(150));
        }

        // Settings with their own controls.
        let colour = self.get("color_profile_name");
        let mut colours = self.colour_profiles.clone();
        if !colour.is_empty() && !colours.contains(&colour) {
            colours.insert(0, colour.clone());
        }
        // The highway in use (one of the game's own, say) stays a choice too.
        let highway = self.get("highway_name");
        let mut highways = self.highways.clone();
        for keep in [highway.as_str(), "Default"] {
            if !keep.is_empty() && !highways.iter().any(|h| h == keep) {
                highways.insert(0, keep.to_string());
            }
        }
        let label = |s: &'static str| text(s).size(13).width(170);
        let mut settings = column![
            heading("Settings"),
            row![label("Color profile"), pick_list(colours, (!colour.is_empty()).then_some(colour), Msg::ColorProfile).text_size(13).padding([5, 10])]
                .spacing(8)
                .align_y(Alignment::Center),
            row![label("Highway"), pick_list(highways, (!highway.is_empty()).then_some(highway), Msg::Highway).text_size(13).padding([5, 10])]
                .spacing(8)
                .align_y(Alignment::Center),
        ]
        .spacing(10);
        for (k, l, lo, hi) in NUMBERS {
            settings = settings.push(
                row![
                    label(l),
                    text_input("", &self.get(k)).on_input(move |v| Msg::Number(k, v)).size(13).width(80).padding([5, 8]),
                    note(format!("{lo} to {hi}")),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            );
        }
        for (k, l, about) in SWITCHES {
            settings = settings.push(
                row![
                    checkbox(self.get(k) == "1").label(l).text_size(13).on_toggle(move |on| Msg::Switch(k, on)).style(crate::style::visible_checkbox).width(170),
                    note(about.into()),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            );
        }

        // Everything else: on/off settings as tick boxes, the rest as Clone Hero writes them.
        let mut other = column![heading("Other settings"), note("The rest of this profile. Hover a setting for its name in profiles.ini.".into())].spacing(8);
        let keys = match (&self.edited, self.section()) {
            (Some(p), Some(s)) => p.keys(s),
            _ => Vec::new(),
        };
        let (kit, rest): (Vec<String>, Vec<String>) = keys.into_iter().filter(|k| !OWN.contains(&k.as_str())).partition(|k| DRUM_KIT.contains(&k.as_str()));
        for k in rest {
            other = other.push(self.setting_line(k));
        }
        if !kit.is_empty() {
            let label = format!("{}  Advanced", if self.drum_kit { "▾" } else { "▸" });
            other = other.push(button(text(label).size(13)).padding([6, 0]).style(crate::style::subtle).on_press(Msg::DrumKit));
            if self.drum_kit {
                for k in kit {
                    other = other.push(self.setting_line(k));
                }
            } else {
                other = other.push(note("Drum kit (MIDI) settings, and the controller type Clone Hero sets itself. Most players never need these.".into()));
            }
        }

        let changed = self.changed();
        let mut actions = row![
            button(text("Save").size(14)).padding([8, 18]).style(button::primary).on_press_maybe(changed.then_some(Msg::Save)),
            button(text("Discard changes").size(13)).padding([7, 12]).style(crate::style::secondary).on_press_maybe(changed.then_some(Msg::Discard)),
            button(text("Reload").size(13)).padding([7, 12]).style(crate::style::secondary).on_press(Msg::Reload),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        if let Some((good, s)) = &self.status {
            let good = *good;
            actions = actions.push(text(s.clone()).size(12).style(move |t: &Theme| if good { text::success(t) } else { text::danger(t) }));
        }
        let path = self.path.as_ref().map_or(String::new(), |p| p.display().to_string());
        let page = column![
            heading("Profile Editor"),
            note(format!("Edits Clone Hero's profiles ({path}). Close Clone Hero before saving: it saves this file itself when it closes.")),
            picks.wrap(),
            actions,
            row![column![name, settings].spacing(24).width(Length::FillPortion(3)), column![other].width(Length::FillPortion(2))].spacing(32),
        ]
        .spacing(16)
        .max_width(1100);
        scrollable(container(page).padding(20)).height(Length::Fill).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setting_names() {
        assert_eq!(label_for("is_bot"), "Bot");
        assert_eq!(label_for("some_new_thing"), "Some new thing");
        assert!(is_switch("alt_taps", "1") && !is_switch("alt_taps", "2") && !is_switch("note_speed", "1"));
    }

    #[test]
    fn names_with_colour() {
        let red = Color::from_rgb8(255, 0, 0);
        let green = Color::from_rgb8(0, 255, 0);
        let blue = Color::from_rgb8(0, 0, 255);
        assert_eq!(styled_name("nick", Style::Plain, &[red], false, false), "nick");
        assert_eq!(styled_name("nick", Style::One, &[red], true, false), "<b><color=#FF0000>nick</color></b>");
        let g = styled_name("a b", Style::Gradient, &[red, blue], false, false);
        assert_eq!(g, "<color=#FF0000>a</color> <color=#0000FF>b</color>");
        // Through three colours: red, green at the middle letter, then blue.
        let three = styled_name("abcde", Style::Gradient, &[red, green, blue], false, false);
        assert_eq!(three, "<color=#FF0000>a</color><color=#808000>b</color><color=#00FF00>c</color><color=#008080>d</color><color=#0000FF>e</color>");
        let each = styled_name("ni ck", Style::Letters, &[red, green, blue, red], false, true);
        assert_eq!(each, "<i><color=#FF0000>n</color><color=#00FF00>i</color> <color=#0000FF>c</color><color=#FF0000>k</color></i>");
        // A gradient a shade off from Truss's own maths (colours rounded) still reads as one.
        assert_eq!(read_name("<color=#9B36EB>a</color><color=#A859EF>b</color><color=#B67CF2>c</color>").1, Style::Gradient);
        // Read back as what made it.
        for (s, style) in [("nick", Style::Plain), ("<b><color=#FF0000>nick</color></b>", Style::One), (g.as_str(), Style::Gradient), (three.as_str(), Style::Gradient), (each.as_str(), Style::Letters), ("<color=red>ni</color>ck", Style::Tags)] {
            let (_, got, ..) = read_name(s);
            assert_eq!(got, style, "{s}");
        }
        assert_eq!(read_name(&three).2.len(), 3);
    }

    #[test]
    fn gradients_read_back() {
        // Stops that fall between letters are worked out again from the letters beside them.
        let stops = [Color::from_rgb8(0x3b, 0x8e, 0xf0), Color::from_rgb8(0xf2, 0x7c, 0x3b), Color::from_rgb8(0x20, 0xd0, 0x60), Color::from_rgb8(0xb6, 0x7c, 0xf2)];
        for name in ["graindead", "Clone Hero player", "abcdef", "nicknick"] {
            for k in 2..=4 {
                let stored = styled_name(name, Style::Gradient, &stops[..k], true, false);
                let (plain, style, colours, bold, _) = read_name(&stored);
                assert_eq!((plain.as_str(), bold), (name, true));
                assert_eq!((style, colours.len()), (Style::Gradient, k), "{name}");
                assert!(same_but_shades(&styled_name(name, style, &colours, true, false), &stored), "{name} {k}");
            }
        }
    }

    #[test]
    fn gradient_stops_added_and_removed() {
        let mut e = ProfileEditor { name: "graindead".into(), style: Some(Style::Gradient), stops: vec![Color::from_rgb8(255, 0, 0), Color::from_rgb8(0, 0, 255)], which: Some(1), ..Default::default() };
        let _ = e.update(Msg::AddStop);
        assert_eq!((e.stops.len(), e.which), (3, Some(1)));
        assert_eq!(ch_hex(e.stops[1]), "#800080");
        for _ in 0..10 {
            let _ = e.update(Msg::AddStop);
        }
        assert_eq!(e.stops.len(), MAX_STOPS);
        for _ in 0..10 {
            let _ = e.update(Msg::RemoveStop);
        }
        assert_eq!(e.stops.len(), 2);
        // Per letter starts from the gradient's colours, and follows the name's length.
        let _ = e.update(Msg::Style(Style::Letters));
        assert_eq!(e.letters.len(), 9);
        assert_eq!(e.letters[0], e.stops[0]);
        let _ = e.update(Msg::Which(8));
        let _ = e.update(Msg::Name("grain".into()));
        assert_eq!((e.letters.len(), e.which), (5, Some(4)));
    }

    #[test]
    fn saves_only_what_changed() {
        let dir = crate::test_dir().join("profile-editor");
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join("profiles.ini");
        let original = "[profile0]\r\nnote_speed = 13\r\nplayer_name = nick\r\nmystery = 7\r\n\r\n[profile1]\r\nplayer_name = other\r\n";
        std::fs::write(&file, original).unwrap();
        let mut e = ProfileEditor { path: Some(file.clone()), ..Default::default() };
        let p = Profile::parse(original);
        e.sections = vec!["profile0".into(), "profile1".into()];
        (e.saved, e.edited) = (Some(p.clone()), Some(p));
        e.load_name();
        let _ = e.update(Msg::Style(Style::One));
        let _ = e.update(Msg::Colour(PickerInput::Hex("#00ff00".into())));
        let _ = e.update(Msg::Number("note_speed", "15x".into()));
        let _ = e.update(Msg::Save);
        assert!(e.status.as_ref().is_some_and(|s| s.0), "{:?}", e.status);
        let saved = std::fs::read_to_string(&file).unwrap();
        assert_eq!(saved, "[profile0]\r\nnote_speed = 15\r\nplayer_name = <color=#00FF00>nick</color>\r\nmystery = 7\r\n\r\n[profile1]\r\nplayer_name = other\r\n");
        assert_eq!(std::fs::read_to_string(dir.join("profiles.ini.bak")).unwrap(), original);
        // Changed on disk meanwhile: not written over.
        let _ = e.update(Msg::Name("nicky".into()));
        std::fs::write(&file, original).unwrap();
        let _ = e.update(Msg::Save);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), original);
        let _ = std::fs::remove_dir_all(dir);
    }
}
