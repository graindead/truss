//! Tools > Star Power paths: finds the best Star Power path for a library chart with the
//! CHOpt port (`crate::chopt`) and shows CHOpt's summary and path image.

use crate::chopt::{self, More, Slip, Difficulty, Instrument, Options, Output, Song, Version};
use crate::library::LocalChart;
use crate::path_play::{Comparison, ON_PATH};
use crate::sections::{Play, Plays};
use crate::settings::Settings;
use iced::widget::{button, column, container, image, mouse_area, pick_list, row, rule, scrollable, slider, text, text_input, toggler};
use iced::{Alignment, Element, Length, Task};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Rows of measures per image strip (each strip is one texture).
const ROWS_PER_STRIP: u32 = 20;

/// What path image files are called until the player changes it.
pub const DEFAULT_NAME: &str = "{artist} - {name} path [{settings}]";
/// What that was before the settings were in it.
pub const FIRST_DEFAULT_NAME: &str = "{artist} - {name} path";

/// What can go in a path image's name: the tag, and its button. Settings spell themselves out
/// ("50% squeeze"); `settings` is every one that isn't at its usual value.
const TAGS: [(&str, &str); 15] = [
    ("artist", "Artist"),
    ("name", "Song"),
    ("charter", "Charter"),
    ("instrument", "Instrument"),
    ("difficulty", "Difficulty"),
    ("score", "Score"),
    ("settings", "Changed settings"),
    ("precision", "Precision"),
    ("squeeze", "Squeeze"),
    ("earlywhammy", "Early whammy"),
    ("lazywhammy", "Lazy whammy"),
    ("whammydelay", "Whammy delay"),
    ("speed", "Speed"),
    ("lefty", "Lefty"),
    ("chopt", "CHOpt version"),
];

/// A choice to keep in settings.
#[derive(Debug, Clone, PartialEq)]
pub enum Keep {
    Version(Version),
    Opacity(u32),
    Folder(Option<PathBuf>),
    Name(String),
}

/// The chart a path image is named after.
struct Named<'a> {
    artist: &'a str,
    /// With the speed on the end when it isn't 100% ("Song (120%)"), as CHOpt titles it.
    name: &'a str,
    charter: &'a str,
    /// None before a path's been found.
    score: Option<i32>,
}

/// Clears up what an empty (or removed) tag leaves behind: "()", a doubled space, dash or comma,
/// one at an end or just inside a bracket.
fn tidy(mut s: String) -> String {
    const LEFT: [(&str, &str); 10] =
        [("()", ""), ("[]", ""), ("  ", " "), (" - - ", " - "), (", , ", ", "), ("[, ", "["), (", ]", "]"), ("(, ", "("), (", )", ")"), (" ,", ",")];
    loop {
        let mut t = LEFT.iter().fold(s.clone(), |t, (from, to)| t.replace(from, to));
        t = t.trim().trim_start_matches("- ").trim_start_matches(", ").trim_end_matches(" -").trim_end_matches(',').to_string();
        if t == s {
            return s;
        }
        s = t;
    }
}

/// A name template with a tag added at the end (the settings in brackets), or taken out if it's there.
fn toggle_tag(template: &str, tag: &str) -> String {
    let tag = format!("{{{tag}}}");
    if template.contains(&tag) {
        return tidy(template.replace(&tag, ""));
    }
    let t = template.trim_end();
    let tag = if tag == "{settings}" { format!("[{tag}]") } else { tag };
    format!("{t}{}{tag}", if t.is_empty() { "" } else { " " })
}

/// A path image's file name (without .png) from its template.
fn image_name(template: &str, c: &Named, o: &Options) -> String {
    let template = if template.trim().is_empty() { DEFAULT_NAME } else { template };
    let precision = if o.precision { "precision" } else { "" }.to_string();
    let lefty = if o.lefty { "lefty" } else { "" }.to_string();
    let squeeze = format!("{}% squeeze", o.squeeze);
    let early = format!("{}% early whammy", o.early_whammy);
    let lazy = format!("{} ms lazy whammy", o.lazy_whammy_ms);
    let delay = format!("{} ms whammy delay", o.whammy_delay_ms);
    let speed = format!("{}% speed", o.speed);
    let overlaps = "early releases".to_string();
    let pauses = "whammy pauses".to_string();
    let chopt = o.version.name().to_string();
    // The name says the speed itself, unless the template does.
    let suffix = format!(" ({}%)", o.speed);
    let says_speed = template.contains("{speed}") || template.contains("{settings}");
    let name = if says_speed { c.name.strip_suffix(suffix.as_str()).unwrap_or(c.name) } else { c.name };
    let value = |tag: &str| -> Option<String> {
        Some(match tag {
            "artist" => crate::api::strip_tags(c.artist),
            "name" => crate::api::strip_tags(name),
            "charter" => crate::api::strip_tags(c.charter),
            "instrument" => o.instrument.to_string(),
            "difficulty" => o.difficulty.to_string(),
            "score" => c.score.map_or("score".into(), |s| s.to_string()),
            "precision" => precision.clone(),
            "squeeze" => squeeze.clone(),
            "earlywhammy" => early.clone(),
            "lazywhammy" => lazy.clone(),
            "whammydelay" => delay.clone(),
            "speed" => speed.clone(),
            "lefty" => lefty.clone(),
            "chopt" => chopt.clone(),
            "settings" => {
                let usual = Options::default();
                [
                    (o.precision, &precision),
                    (o.squeeze != usual.squeeze, &squeeze),
                    (o.early_whammy != usual.early_whammy, &early),
                    (o.lazy_whammy_ms != usual.lazy_whammy_ms, &lazy),
                    (o.whammy_delay_ms != usual.whammy_delay_ms, &delay),
                    (o.overlaps && o.version == Version::Tr, &overlaps),
                    (o.pauses && o.version == Version::Tr, &pauses),
                    (o.speed != usual.speed, &speed),
                    (o.lefty, &lefty),
                    (o.version != usual.version, &chopt),
                ]
                .into_iter()
                .filter(|(changed, _)| *changed)
                .map(|(_, s)| s.as_str())
                .collect::<Vec<_>>()
                .join(", ")
            }
            _ => return None,
        })
    };
    let mut out = String::new();
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        rest = &rest[open..];
        match rest.find('}').and_then(|end| Some((value(&rest[1..end])?, end))) {
            Some((v, end)) => {
                out.push_str(&v);
                rest = &rest[end + 1..];
            }
            // Not a tag: as typed.
            None => {
                out.push('{');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    let out = tidy(out);
    // Short enough that the folder and a " (2)" still fit.
    let mut end = out.len().min(180);
    while !out.is_char_boundary(end) {
        end -= 1;
    }
    let name = crate::download::sanitize_filename(&out[..end]);
    if name.is_empty() { "path".into() } else { name }
}

/// The CHOpt version chosen.
fn version_of(s: &Settings) -> Version {
    match (s.chopt_tr, s.chopt_1_13) {
        (true, _) => Version::Tr,
        (_, true) => Version::V1_13,
        _ => Version::V1_19,
    }
}

/// Where path images go: the chosen folder, or Pictures\Truss (the Photos app can't open images
/// from hidden folders such as AppData: it says the file was moved or renamed).
fn image_folder(s: &Settings) -> Option<PathBuf> {
    s.path_image_folder
        .clone()
        .or_else(|| directories::UserDirs::new().and_then(|u| u.picture_dir().map(|d| d.join("Truss"))))
        .or_else(|| crate::settings::cache_dir().map(|d| d.join("path-images")))
}

pub struct Result_ {
    pub output: Output,
    /// What it was found with (the controls may have moved since).
    opts: Options,
    /// The play drawn on it, and how it went.
    play: Option<Mark>,
    comparison: Option<Comparison>,
    strips: Vec<image::Handle>,
    seconds: f64,
}

impl Result_ {
    /// Draws a path, with a play on it.
    fn new(mut output: Output, opts: Options, play: Option<&Play>, seconds: f64) -> Self {
        let comparison = play.map(|p| Comparison::new(&output.plan, p));
        match &comparison {
            Some(c) => c.draw_on(&mut output.image),
            None => (output.image.played, output.image.missed, output.image.squeezed) = Default::default(),
        }
        Result_ { strips: render_strips(&output), output, opts, play: play.map(mark), comparison, seconds }
    }

    /// Its image's file name, without .png.
    fn file_name(&self, template: &str) -> String {
        let i = &self.output.image;
        image_name(template, &Named { artist: &i.artist, name: &i.song_name, charter: &i.charter, score: Some(i.total_score) }, &self.opts)
    }
}

impl std::fmt::Debug for Result_ {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Result_")
    }
}

/// A play as drawn: when, whose, and whether its missed notes and activations were known (FST's
/// history can bring them a moment after the score).
type Mark = (String, usize, bool, bool);

fn mark(p: &Play) -> Mark {
    (p.at.clone(), p.player, p.missed_ticks.is_some(), p.sp.is_some())
}

/// The play is of the part and speed the path is for, alone, with the notes as charted.
fn fits(p: &Play, o: &Options) -> bool {
    let instrument = match o.instrument {
        Instrument::Guitar => "guitar",
        Instrument::GuitarCoop => "guitarcoop",
        Instrument::Bass => "bass",
        Instrument::Rhythm => "rhythm",
        Instrument::Keys => "keys",
    };
    p.alone && p.speed == o.speed && crate::weak::part(p).is_some_and(|(i, d)| i == instrument && d == o.difficulty.label().to_lowercase()) && crate::weak::same_notes(p)
}

/// An entry of the play picker.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    /// None: no play on the path.
    key: Option<(String, usize)>,
    label: String,
}

impl std::fmt::Display for Choice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

/// The 0–100 gauges.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gauge {
    Squeeze,
    EarlyWhammy,
    Opacity,
}

impl Gauge {
    const ALL: [Gauge; 3] = [Gauge::Squeeze, Gauge::EarlyWhammy, Gauge::Opacity];

    fn index(self) -> usize {
        self as usize
    }
}

#[derive(Default)]
pub struct PathTool {
    query: String,
    chart: Option<Arc<LocalChart>>,
    song: Option<Result<Arc<Song>, String>>,
    loading: bool,
    /// Find the path again once the chart's been read: the CHOpt version changed with one showing.
    rerun: bool,
    opts: Options,
    speed: String,
    lazy: String,
    delay: String,
    /// The gauges' boxes, as typed (each follows its slider).
    gauge_text: [String; 3],
    /// The gauge the arrow keys move: the last one clicked, dragged or typed in.
    gauge: Option<Gauge>,
    /// The gauge (slider or box) under the mouse.
    hovered: Option<Gauge>,
    running: Option<Arc<AtomicBool>>,
    /// The easier paths and backup plans being worked out, and those of the path showing (CHOpt-TR only).
    looking: Option<Arc<AtomicBool>>,
    /// The path being found is the best one, with the least squeeze and early whammy it takes.
    lowest: bool,
    more: Option<Arc<More>>,
    /// The backup plans are open.
    backups: bool,
    run_id: u64,
    result: Option<Result<Arc<Result_>, String>>,
    saved: Option<Result<PathBuf, String>>,
    /// The image made for the path showing, once it's been opened: opening it again reuses it.
    opened: Option<PathBuf>,
    plays: Arc<Plays>,
    /// Clone Hero has FST. Without it no play is shown.
    fst: bool,
    /// What the plays call the open chart (`Play::chart`), once it's been read.
    chart_id: Option<String>,
    /// The picked play, if any.
    pick: Option<(String, usize)>,
}

#[derive(Debug, Clone)]
pub enum Msg {
    /// What the plays call this chart.
    Identified(Arc<LocalChart>, Option<String>),
    /// A play to hold up to the path, or none.
    Play(Choice),
    Query(String),
    Pick(Arc<LocalChart>),
    /// Picks a chart and finds its path.
    Find(Arc<LocalChart>),
    Change,
    Version(Version),
    /// The chart, read for this CHOpt version.
    Loaded(Arc<LocalChart>, Version, Result<Arc<Song>, String>),
    Instrument(Instrument),
    Difficulty(Difficulty),
    Precision(bool),
    /// Count overlapping whammy twice (CHOpt-TR).
    Overlaps(bool),
    Pauses(bool),
    Lefty(bool),
    Squeeze(u32),
    EarlyWhammy(u32),
    /// The activation opacity slider moved, then was let go (the path is drawn again then).
    Opacity(u32),
    OpacitySet,
    /// A gauge's box was typed in.
    GaugeText(Gauge, String),
    /// An arrow key: the last gauge used, one up or down.
    Nudge(i32),
    /// The mouse went over a gauge, or off it.
    Hover(Option<Gauge>),
    /// A click anywhere: on a gauge, it's the one the arrow keys move.
    Clicked,
    /// The path of this run, drawn again.
    Redrawn(u64, Arc<Result_>),
    Speed(String),
    Lazy(String),
    Delay(String),
    Run,
    /// Finds the best path with the least squeeze and early whammy.
    Lowest,
    Stop,
    Done(u64, Result<Arc<Result_>, String>),
    /// This run's easier paths and backup plans.
    More(u64, Option<Arc<More>>),
    /// Find the path again with this much squeeze.
    Easier(u32),
    Backups,
    Save,
    Saved(Option<Result<PathBuf, String>>),
    /// Opens the full image in the system's image viewer.
    Open,
    Opened(Result<PathBuf, String>),
    /// Choose where path images go, the folder chosen, or back to the usual one.
    PickFolder,
    FolderPicked(Option<PathBuf>),
    ResetFolder,
    /// How path images are named: typed, or a tag added to the end (or taken out).
    Name(String),
    ToggleTag(&'static str),
}

/// Reads a library chart's notes and song.ini (folder or .sng) as a CHOpt version does. Read only.
fn load_chart(c: &LocalChart, version: Version) -> Result<Song, String> {
    let file = c.chart_file.clone().ok_or("This chart has no notes file.")?;
    let is_midi = file.to_ascii_lowercase().ends_with(".mid");
    let (notes, ini) = if c.is_sng() {
        let idx = crate::sng::read_index(&c.path)?;
        let entry = idx.files.iter().find(|e| e.name == file).ok_or("The notes file is missing from the .sng.")?;
        (crate::sng::read_entry(&c.path, &idx, entry)?, crate::sng::generate_ini(&idx.metadata).into_bytes())
    } else {
        let notes = std::fs::read(c.path.join(&file)).map_err(|e| format!("Couldn't read {file}: {e}"))?;
        let ini = std::fs::read_dir(&c.path)
            .ok()
            .and_then(|rd| rd.flatten().find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case("song.ini")))
            .and_then(|e| std::fs::read(e.path()).ok())
            .unwrap_or_default();
        (notes, ini)
    };
    chopt::load(&notes, is_midi, &ini, version)
}

fn render_strips(out: &Output) -> Vec<image::Handle> {
    let total = chopt::draw::image_height(&out.image);
    let step = ROWS_PER_STRIP * chopt::draw::ROW_HEIGHT;
    let mut strips = Vec::new();
    let mut y = 0;
    while y < total {
        // The first strip also holds the header.
        let end = if y == 0 { (step + 217).min(total) } else { (y + step).min(total) };
        if let Some((w, h, data)) = chopt::draw::render(&out.image, y, end) {
            strips.push(image::Handle::from_rgba(w, h, data));
        }
        y = end;
    }
    strips
}

fn parse_num<T: std::str::FromStr>(s: &str) -> Option<T> {
    s.trim().trim_end_matches("ms").trim_end_matches('%').trim().parse().ok()
}

impl PathTool {
    #[cfg(test)]
    pub fn chart_path(&self) -> Option<&std::path::Path> {
        self.chart.as_ref().map(|c| c.path.as_path())
    }

    fn reset_inputs(&mut self) {
        self.speed = self.opts.speed.to_string();
        self.lazy = self.opts.lazy_whammy_ms.to_string();
        self.delay = self.opts.whammy_delay_ms.to_string();
        for g in Gauge::ALL {
            self.gauge_text[g.index()] = self.gauge_value(g).to_string();
        }
    }

    fn gauge_value(&self, g: Gauge) -> u32 {
        match g {
            Gauge::Squeeze => self.opts.squeeze,
            Gauge::EarlyWhammy => self.opts.early_whammy,
            Gauge::Opacity => self.opts.activation_opacity,
        }
    }

    /// Sets a gauge (kept to 0–100), and its box unless that's being typed in.
    fn set_gauge(&mut self, g: Gauge, v: u32, typed: bool) {
        let v = v.min(100);
        match g {
            Gauge::Squeeze => self.opts.squeeze = v,
            Gauge::EarlyWhammy => self.opts.early_whammy = v,
            Gauge::Opacity => self.opts.activation_opacity = v,
        }
        if !typed {
            self.gauge_text[g.index()] = v.to_string();
        }
        self.gauge = Some(g);
    }

    /// The arrow keys, once a gauge has been used (a gauge's own box passes on Up and Down; other
    /// text boxes keep them), and clicks (the slider and box keep theirs, so they're watched
    /// here).
    pub fn subscription(&self) -> iced::Subscription<Msg> {
        let clicks = iced::event::listen_with(|e, _, _| match e {
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)) => Some(Msg::Clicked),
            _ => None,
        });
        if self.gauge.is_none() {
            return clicks;
        }
        let keys = iced::keyboard::listen().filter_map(|e| match e {
            iced::keyboard::Event::KeyPressed { key: iced::keyboard::Key::Named(k), .. } => match k {
                iced::keyboard::key::Named::ArrowRight | iced::keyboard::key::Named::ArrowUp => Some(Msg::Nudge(1)),
                iced::keyboard::key::Named::ArrowLeft | iced::keyboard::key::Named::ArrowDown => Some(Msg::Nudge(-1)),
                _ => None,
            },
            _ => None,
        });
        iced::Subscription::batch([clicks, keys])
    }

    fn stop(&mut self) {
        for c in [self.running.take(), self.looking.take()].into_iter().flatten() {
            c.store(true, Ordering::Relaxed);
        }
    }

    /// Works out the easier paths and backup plans of the path showing.
    fn look(&mut self) -> Task<Msg> {
        let (Some(Ok(res)), Some(Ok(song))) = (&self.result, &self.song) else { return Task::none() };
        if res.opts.version != Version::Tr {
            return Task::none();
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.looking = Some(cancel.clone());
        let (id, song, opts) = (self.run_id, song.clone(), res.opts.clone());
        Task::perform(
            async move { tokio::task::spawn_blocking(move || chopt::more((*song).clone(), &opts, &cancel).map(Arc::new)).await.ok().flatten() },
            move |m| Msg::More(id, m),
        )
    }

    /// The plays a path with these options can be compared with, newest first.
    fn fitting<'a>(&'a self, o: &Options) -> impl Iterator<Item = &'a Play> {
        self.chart_id.as_ref().filter(|_| self.fst).and_then(|id| self.plays.get(id)).into_iter().flatten().filter(move |p| fits(p, o))
    }

    /// The one to draw on it.
    fn wanted(&self, o: &Options) -> Option<&Play> {
        let (at, player) = self.pick.as_ref()?;
        self.fitting(o).find(|p| p.at == *at && p.player == *player)
    }

    /// The plays kept, again after each new one. A new one of the path showing is drawn on it.
    pub fn plays(&mut self, plays: Arc<Plays>, fst: bool) -> Task<Msg> {
        let newest = |t: &Self| match &t.result {
            Some(Ok(r)) => t.fitting(&r.opts).next().map(|p| (p.at.clone(), p.player)),
            _ => None,
        };
        let before = newest(self);
        (self.plays, self.fst) = (plays, fst);
        let now = newest(self);
        // With one picked, a new play takes its place.
        if now.is_some() && now != before && self.pick.is_some() {
            self.pick = now;
        }
        self.redraw()
    }

    /// Draws the path showing again if the activation opacity or the play isn't the one it was
    /// drawn with.
    fn redraw(&self) -> Task<Msg> {
        let Some(Ok(res)) = &self.result else { return Task::none() };
        let mut output = res.output.clone();
        let play = self.wanted(&res.opts).cloned();
        if !output.image.set_activation_opacity(self.opts.activation_opacity) && play.as_ref().map(mark) == res.play {
            return Task::none();
        }
        let (id, seconds, opts) = (self.run_id, res.seconds, res.opts.clone());
        Task::future(async move {
            tokio::task::spawn_blocking(move || {
                Msg::Redrawn(id, Arc::new(Result_::new(output, opts, play.as_ref(), seconds)))
            })
            .await
            .ok()
        })
        .and_then(Task::done)
    }

    /// Reads the chosen chart for the chosen CHOpt version.
    fn read_chart(&mut self) -> Task<Msg> {
        let Some(c) = self.chart.clone() else { return Task::none() };
        self.loading = true;
        let version = self.opts.version;
        let (same, of) = (c.clone(), c.clone());
        let identify = Task::perform(
            async move { tokio::task::spawn_blocking(move || crate::local_scores::notes_md5_text(&same)).await.ok().flatten() },
            {
                let c = c.clone();
                move |id| Msg::Identified(c.clone(), id)
            },
        );
        let read = Task::perform(
            async move {
                tokio::task::spawn_blocking(move || load_chart(&c, version).map(Arc::new)).await.map_err(|e| e.to_string()).and_then(|r| r)
            },
            move |r| Msg::Loaded(of.clone(), version, r),
        );
        Task::batch([identify, read])
    }

    /// The options with the typed numbers read in.
    fn typed_options(&self) -> Options {
        Options {
            speed: (parse_num::<u32>(&self.speed).unwrap_or(100).clamp(5, 5000) / 5) * 5,
            lazy_whammy_ms: parse_num(&self.lazy).unwrap_or(0),
            whammy_delay_ms: parse_num(&self.delay).unwrap_or(0),
            ..self.opts.clone()
        }
    }

    /// Returns a choice to keep in settings, when one was made.
    pub fn update(&mut self, m: Msg, s: &Settings) -> (Task<Msg>, Option<Keep>) {
        let keep = match &m {
            Msg::OpacitySet if self.opts.activation_opacity != s.chopt_activation_opacity => Some(Keep::Opacity(self.opts.activation_opacity)),
            Msg::Version(v) if *v != version_of(s) => Some(Keep::Version(*v)),
            Msg::FolderPicked(Some(f)) => Some(Keep::Folder(Some(f.clone()))),
            Msg::ResetFolder => Some(Keep::Folder(None)),
            Msg::Name(n) => Some(Keep::Name(n.clone())),
            Msg::ToggleTag(tag) => Some(Keep::Name(toggle_tag(&s.path_image_name, tag))),
            _ => None,
        };
        if matches!(keep, Some(Keep::Folder(_) | Keep::Name(_))) {
            // The image already made has the old place or name.
            self.opened = None;
        }
        (self.update_inner(m, s), keep)
    }

    fn update_inner(&mut self, m: Msg, s: &Settings) -> Task<Msg> {
        match m {
            Msg::Query(q) => {
                self.query = q;
                // Cleared: ready to type again.
                if self.query.is_empty() {
                    return iced::widget::operation::focus("path-search");
                }
            }
            Msg::Identified(c, id) => {
                if self.chart.as_ref().is_some_and(|now| Arc::ptr_eq(now, &c)) {
                    self.chart_id = id;
                    return self.redraw();
                }
            }
            Msg::Play(c) => {
                self.pick = c.key;
                return self.redraw();
            }
            Msg::Pick(c) => {
                self.stop();
                self.chart = Some(c.clone());
                self.song = None;
                self.result = None;
                self.opened = None;
                self.saved = None;
                self.rerun = false;
                self.chart_id = None;
                self.pick = None;
                self.opts.version = version_of(s);
                if self.speed.is_empty() {
                    self.opts.activation_opacity = s.chopt_activation_opacity.min(100);
                    self.reset_inputs();
                }
                return self.read_chart();
            }
            Msg::Find(c) => {
                // The one that's open stays as it is, but for a path if it has none.
                if self.chart.as_ref().is_some_and(|now| now.path == c.path) {
                    let idle = self.running.is_none() && self.result.is_none();
                    self.rerun |= self.loading;
                    return if idle && !self.loading { self.update_inner(Msg::Run, s) } else { Task::none() };
                }
                let read = self.update_inner(Msg::Pick(c), s);
                self.rerun = true;
                return read;
            }
            Msg::Version(v) => {
                if v == self.opts.version || self.chart.is_none() {
                    return Task::none();
                }
                // The versions read charts differently, so it's read again, then the path that
                // was showing (or being found) is found again.
                self.rerun |= self.running.is_some() || self.result.is_some();
                self.stop();
                self.opts.version = v;
                return self.read_chart();
            }
            Msg::Change => {
                self.stop();
                self.chart = None;
                self.chart_id = None;
                self.pick = None;
                self.song = None;
                self.result = None;
                self.opened = None;
                self.saved = None;
            }
            Msg::Loaded(c, version, r) => {
                if version != self.opts.version || !self.chart.as_ref().is_some_and(|now| Arc::ptr_eq(now, &c)) {
                    return Task::none();
                }
                self.loading = false;
                if let Ok(song) = &r {
                    // Keep the chosen part when the chart has it, else its first part.
                    let insts = song.instruments();
                    if !insts.contains(&self.opts.instrument)
                        && let Some(i) = insts.first()
                    {
                        self.opts.instrument = *i;
                    }
                    let diffs = song.difficulties(self.opts.instrument);
                    if !diffs.contains(&self.opts.difficulty)
                        && let Some(d) = diffs.first()
                    {
                        self.opts.difficulty = *d;
                    }
                }
                self.song = Some(r);
                if std::mem::take(&mut self.rerun) {
                    return self.update_inner(Msg::Run, s);
                }
            }
            Msg::Instrument(i) => {
                self.opts.instrument = i;
                if let Some(Ok(song)) = &self.song {
                    let diffs = song.difficulties(i);
                    if !diffs.contains(&self.opts.difficulty)
                        && let Some(d) = diffs.first()
                    {
                        self.opts.difficulty = *d;
                    }
                }
            }
            Msg::Difficulty(d) => self.opts.difficulty = d,
            Msg::Precision(b) => self.opts.precision = b,
            Msg::Overlaps(b) => self.opts.overlaps = b,
            Msg::Pauses(b) => self.opts.pauses = b,
            Msg::Lefty(b) => self.opts.lefty = b,
            Msg::Squeeze(v) => self.set_gauge(Gauge::Squeeze, v, false),
            Msg::EarlyWhammy(v) => self.set_gauge(Gauge::EarlyWhammy, v, false),
            Msg::Opacity(v) => self.set_gauge(Gauge::Opacity, v, false),
            Msg::OpacitySet => return self.redraw(),
            // Typed and arrow-key changes count straight away; the opacity's is kept and drawn
            // as letting go of its slider would.
            Msg::GaugeText(g, t) => {
                let t: String = t.chars().filter(char::is_ascii_digit).take(3).collect();
                let v = t.parse::<u32>().ok();
                self.gauge_text[g.index()] = t;
                let Some(v) = v else { return Task::none() };
                self.set_gauge(g, v, true);
                if g == Gauge::Opacity {
                    return Task::done(Msg::OpacitySet);
                }
            }
            Msg::Hover(g) => self.hovered = g,
            Msg::Clicked => {
                if self.hovered.is_some() {
                    self.gauge = self.hovered;
                }
            }
            Msg::Nudge(d) => {
                let Some(g) = self.gauge else { return Task::none() };
                let v = self.gauge_value(g).saturating_add_signed(d).min(100);
                if v == self.gauge_value(g) {
                    return Task::none();
                }
                self.set_gauge(g, v, false);
                if g == Gauge::Opacity {
                    return Task::done(Msg::OpacitySet);
                }
            }
            Msg::Redrawn(id, res) => {
                // Not if another path has been found since, or the slider has moved on.
                if id == self.run_id
                    && self.result.is_some()
                    && !res.output.image.clone().set_activation_opacity(self.opts.activation_opacity)
                    && self.wanted(&res.opts).map(mark) == res.play
                {
                    self.result = Some(Ok(res));
                    self.opened = None;
                }
            }
            Msg::Speed(s) => self.speed = s,
            Msg::Lazy(s) => self.lazy = s,
            Msg::Delay(s) => self.delay = s,
            Msg::Run | Msg::Lowest => {
                let lowest = matches!(m, Msg::Lowest);
                let Some(Ok(song)) = self.song.clone() else { return Task::none() };
                self.opts = self.typed_options();
                self.reset_inputs();
                self.stop();
                self.more = None;
                let cancel = Arc::new(AtomicBool::new(false));
                self.running = Some(cancel.clone());
                self.result = None;
                self.opened = None;
                self.saved = None;
                self.run_id += 1;
                let id = self.run_id;
                self.lowest = lowest;
                let (song, mut opts) = ((*song).clone(), self.opts.clone());
                let play = self.wanted(&opts).cloned();
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            let t = std::time::Instant::now();
                            if lowest {
                                (opts.squeeze, opts.early_whammy) = chopt::lowest(song.clone(), &opts, &cancel)?;
                            }
                            let output = chopt::run(song, &opts, &cancel)?;
                            let seconds = t.elapsed().as_secs_f64();
                            Ok(Arc::new(Result_::new(output, opts, play.as_ref(), seconds)))
                        })
                        .await
                        .map_err(|e| e.to_string())
                        .and_then(|r| r)
                    },
                    move |r| Msg::Done(id, r),
                );
            }
            Msg::Stop => {
                self.stop();
            }
            Msg::Done(id, r) => {
                // Only the latest run counts; a stopped one reports "Cancelled".
                if id != self.run_id || matches!(&r, Err(e) if e == "Cancelled") {
                    return Task::none();
                }
                self.running = None;
                if let (true, Ok(res)) = (std::mem::take(&mut self.lowest), &r) {
                    let used = self.gauge;
                    self.set_gauge(Gauge::Squeeze, res.opts.squeeze, false);
                    self.set_gauge(Gauge::EarlyWhammy, res.opts.early_whammy, false);
                    self.gauge = used;
                }
                self.result = Some(r);
                self.opened = None;
                // The slider may have moved, or a song been played, while the path was being found.
                return Task::batch([self.redraw(), self.look()]);
            }
            Msg::More(id, m) => {
                if id == self.run_id {
                    self.looking = None;
                    self.more = m;
                }
            }
            Msg::Easier(squeeze) => {
                self.set_gauge(Gauge::Squeeze, squeeze, false);
                return self.update_inner(Msg::Run, s);
            }
            Msg::Backups => self.backups = !self.backups,
            Msg::Save => {
                let Some(Ok(res)) = &self.result else { return Task::none() };
                let res = res.clone();
                let name = format!("{}.png", res.file_name(&s.path_image_name));
                let dir = image_folder(s).filter(|d| d.is_dir());
                return Task::perform(
                    async move {
                        let mut dialog = rfd::AsyncFileDialog::new().set_title("Save path image").set_file_name(name).add_filter("PNG image", &["png"]);
                        if let Some(d) = dir {
                            dialog = dialog.set_directory(d);
                        }
                        let file = dialog.save_file().await?;
                        let path = file.path().to_path_buf();
                        let p2 = path.clone();
                        Some(
                            tokio::task::spawn_blocking(move || chopt::draw::save_png(&res.output.image, &p2))
                                .await
                                .map_err(|e| e.to_string())
                                .and_then(|r| r)
                                .map(|_| path),
                        )
                    },
                    Msg::Saved,
                );
            }
            Msg::Saved(r) => {
                if r.is_some() {
                    self.saved = r;
                }
            }
            Msg::Open => {
                let Some(Ok(res)) = &self.result else { return Task::none() };
                if let Some(p) = self.opened.clone().filter(|p| p.exists()) {
                    return Task::perform(async move { open_file(&p).map(|_| p) }, Msg::Opened);
                }
                let res = res.clone();
                let base = res.file_name(&s.path_image_name);
                let dir = image_folder(s);
                return Task::perform(
                    async move {
                        let dir = dir.ok_or("No folder to put the image in")?;
                        tokio::task::spawn_blocking(move || {
                            std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
                            // A name that's free ("… (2).png" if taken), so an image a viewer has
                            // open is never replaced under it.
                            let path = (1..)
                                .map(|n| dir.join(if n == 1 { format!("{base}.png") } else { format!("{base} ({n}).png") }))
                                .find(|p| !p.exists())
                                .ok_or("No free file name")?;
                            chopt::draw::save_png(&res.output.image, &path)?;
                            open_file(&path).map(|_| path)
                        })
                        .await
                        .map_err(|e| e.to_string())?
                    },
                    Msg::Opened,
                );
            }
            Msg::Opened(r) => match r {
                Ok(p) => self.opened = Some(p),
                Err(e) => self.saved = Some(Err(format!("couldn't open the image: {e}"))),
            },
            Msg::PickFolder => {
                let from = image_folder(s).filter(|d| d.is_dir());
                return Task::perform(
                    async move {
                        let mut dialog = rfd::AsyncFileDialog::new().set_title("Where path images are saved");
                        if let Some(d) = from {
                            dialog = dialog.set_directory(d);
                        }
                        dialog.pick_folder().await.map(|h| h.path().to_path_buf())
                    },
                    Msg::FolderPicked,
                );
            }
            // Kept in settings (see `update`).
            Msg::FolderPicked(_) | Msg::ResetFolder | Msg::Name(_) | Msg::ToggleTag(_) => {}
        }
        Task::none()
    }

    pub fn view<'a>(&'a self, catalog: &'a [Arc<LocalChart>], settings: &'a Settings) -> Element<'a, Msg> {
        let mut left = column![
            text("Pathing").size(15).font(crate::BOLD),
            row![
                text("Paths generated by CHOpt").size(12).width(Length::Fill),
                pick_list(Version::ALL, Some(version_of(settings)), Msg::Version).text_size(12).padding([4, 8]),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ]
        .spacing(10)
        .width(340);

        match &self.chart {
            None => {
                let search = text_input("Search your library…", &self.query)
                    .id("path-search")
                    .on_input(Msg::Query)
                    .padding(iced::Padding { top: 8.0, bottom: 8.0, left: 8.0, right: crate::style::SEARCH_X });
                left = left.push(crate::style::clearable(search, &self.query, Msg::Query(String::new())));
                let words: Vec<String> = self.query.to_lowercase().split_whitespace().map(str::to_string).collect();
                if !words.is_empty() {
                    let hits: Vec<&Arc<LocalChart>> = catalog
                        .iter()
                        .filter(|c| {
                            let hay = format!("{} {} {}", c.name, c.artist, c.charter).to_lowercase();
                            words.iter().all(|w| hay.contains(w.as_str()))
                        })
                        .take(40)
                        .collect();
                    if hits.is_empty() {
                        left = left.push(text("No charts match.").size(12));
                    }
                    let list = hits.into_iter().fold(column![].spacing(2), |col, c| {
                        col.push(
                            button(
                                column![
                                    text(c.name.clone()).size(13).wrapping(text::Wrapping::None),
                                    text(format!("{} · {}", c.artist, c.charter)).size(11).wrapping(text::Wrapping::None),
                                ]
                                .spacing(1),
                            )
                            .width(Length::Fill)
                            .padding([5, 8])
                            .style(crate::style::subtle)
                            .on_press(Msg::Pick(c.clone())),
                        )
                    });
                    left = left.push(scrollable(list).height(Length::Fill));
                } else if catalog.is_empty() {
                    left = left.push(text("Your library is empty or still being scanned. Add a songs folder in Settings.").size(12));
                }
            }
            Some(c) => {
                left = left.push(
                    row![
                        column![text(c.name.clone()).size(14).font(crate::BOLD), text(format!("{} · {}", c.artist, c.charter)).size(12)]
                            .spacing(2)
                            .width(Length::Fill),
                        button(text("Change").size(12)).padding([4, 10]).style(crate::style::secondary).on_press(Msg::Change),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                );
                match &self.song {
                    None => left = left.push(text("Reading chart…").size(12)),
                    Some(Err(e)) => left = left.push(text(e.clone()).size(12).style(text::danger)),
                    Some(Ok(song)) => {
                        let options = column![self.options_view(song), rule::horizontal(1).style(crate::style::rule), self.images_view(song, settings)].spacing(12);
                        left = left.push(scrollable(options).spacing(6).height(Length::Fill));
                    }
                }
            }
        }

        let right: Element<'a, Msg> = match &self.result {
            None if self.running.is_some() => container(text("Finding the best path… long charts can take a while.").size(13)).padding(20).into(),
            None => container(text("Pick a chart and press Find path.").size(13)).padding(20).into(),
            Some(Err(e)) => container(text(e.clone()).size(13).style(text::danger)).padding(20).into(),
            Some(Ok(res)) => {
                let mut top = column![
                    row![
                        text(format!("Found in {:.2} s with {}", res.seconds, res.opts.version.name())).size(12).width(Length::Fill),
                        button(text("Open image").size(13)).padding([6, 12]).style(crate::style::secondary).on_press(Msg::Open),
                        button(text("Save image…").size(13)).padding([6, 12]).on_press(Msg::Save),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                    container(text(res.output.summary.clone()).size(13).font(iced::Font::MONOSPACE)).padding(10).width(Length::Fill).style(crate::style::panel),
                ]
                .spacing(10);
                top = top.push(self.more.as_ref().and_then(|m| self.more_view(res, m)));
                top = top.push(self.play_view(res));
                match &self.saved {
                    Some(Ok(p)) => top = top.push(text(format!("Saved to {}", p.display())).size(12).style(text::success)),
                    Some(Err(e)) => top = top.push(text(format!("Couldn't save: {e}")).size(12).style(text::danger)),
                    None => {}
                }
                let strips = res.strips.iter().fold(column![], |col, h| col.push(image(h.clone()).width(Length::Fill).filter_method(image::FilterMethod::Linear)));
                // Clicking the path opens it full size, as Open image does.
                let strips = iced::widget::mouse_area(container(strips).max_width(1024)).on_press(Msg::Open).interaction(iced::mouse::Interaction::Pointer);
                scrollable(column![top, strips].spacing(12).padding(16)).height(Length::Fill).into()
            }
        };

        row![container(left).padding(16).height(Length::Fill), rule::vertical(1).style(crate::style::rule), container(right).width(Length::Fill).height(Length::Fill)]
            .height(Length::Fill)
            .into()
    }

    /// Easier paths, and what to do after a slip.
    fn more_view<'a>(&'a self, res: &'a Result_, m: &'a More) -> Option<Element<'a, Msg>> {
        use crate::leaderboard_ui::thousands;
        if res.output.plan.activations.is_empty() {
            return None;
        }
        let muted = crate::style::muted_text;
        let less = |lost: i32| if lost == 0 { "Same score".to_string() } else { thousands(-i64::from(lost)) };
        let mut col = column![].spacing(6);
        if !m.easier.is_empty() {
            col = col.push(text("Easier paths").size(13).font(crate::BOLD));
            for e in &m.easier {
                col = col.push(
                    row![
                        text(format!("Squeeze {}%", e.squeeze)).size(12).width(150),
                        text(thousands(i64::from(res.output.image.total_score - e.lost))).size(12).width(90),
                        text(less(e.lost)).size(12).style(muted).width(Length::Fill),
                        button(text("Show").size(12)).padding([2, 10]).style(crate::style::secondary).on_press(Msg::Easier(e.squeeze)),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                );
            }
        }
        if !m.backups.is_empty() {
            col = col.push(
                row![
                    text("Backup plans").size(13).font(crate::BOLD).width(Length::Fill),
                    button(text(if self.backups { "Hide" } else { "Show" }).size(12)).padding([2, 10]).style(crate::style::secondary).on_press(Msg::Backups),
                ]
                .align_y(Alignment::Center),
            );
        }
        if self.backups && !m.backups.is_empty() {
            let measure = |b: f64| res.output.image.measure(b).to_string();
            col = col.push(row![
                text("Missed").size(12).style(muted).width(150),
                text("Measure").size(12).style(muted).width(90),
                text("Then activate at measure").size(12).style(muted).width(Length::Fill),
                text("Points").size(12).style(muted).width(70).align_x(Alignment::End),
            ]
            .spacing(8));
            for b in &m.backups {
                let slip = match b.slip {
                    Slip::Phrase(n) => format!("Phrase {n}"),
                    Slip::Activation(n) => format!("Activation {n}"),
                };
                let next = match &b.next[..] {
                    [] => "None left".into(),
                    _ if b.same => "Same as the path".into(),
                    n => n.iter().map(|b| measure(*b)).collect::<Vec<_>>().join(", "),
                };
                let quiet = b.same;
                let style = move |t: &iced::Theme| if quiet { crate::style::muted_text(t) } else { text::Style::default() };
                col = col.push(
                    row![
                        text(slip).size(12).width(150),
                        text(measure(b.at)).size(12).width(90),
                        text(next).size(12).style(style).width(Length::Fill),
                        text(thousands(-i64::from(b.lost))).size(12).style(style).width(70).align_x(Alignment::End),
                    ]
                    .spacing(8),
                );
            }
        }
        Some(container(col).padding(10).width(Length::Fill).style(crate::style::panel).into())
    }

    /// The play drawn on the path, and how it went. None: there isn't one of this part.
    fn play_view<'a>(&'a self, res: &'a Result_) -> Option<Element<'a, Msg>> {
        use crate::leaderboard_ui::thousands;
        let who: std::collections::HashSet<&str> = self.fitting(&res.opts).map(|p| p.who.as_str()).collect();
        let mut choices = vec![Choice { key: None, label: "None".into() }];
        choices.extend(self.fitting(&res.opts).map(|p| {
            let mut label = p.when();
            if let Some(o) = &p.outcome {
                label += &format!("  ·  {}", thousands(o.score));
            }
            if who.len() > 1 && !p.who.is_empty() {
                label += &format!("  ·  {}", p.who);
            }
            Choice { key: Some((p.at.clone(), p.player)), label }
        }));
        if choices.len() == 1 {
            return None;
        }
        let key = self.wanted(&res.opts).map(|p| (p.at.clone(), p.player));
        let now = choices.iter().find(|c| c.key == key).cloned();
        let muted = crate::style::muted_text;
        let mut col = column![
            row![text("Your play").size(13).font(crate::BOLD), pick_list(choices, now, Msg::Play).text_size(12).padding([4, 8]).style(crate::style::quiet_pick_list)]
                .spacing(12)
                .align_y(Alignment::Center)
        ]
        .spacing(10);
        if let Some(c) = &res.comparison {
            // "-1,200", "+300", "0"
            let signed = |n: i64| format!("{}{}", if n > 0 { "+" } else { "" }, thousands(n));
            let line = |label: &'static str, value: String, more: String| {
                row![text(label).size(12).style(muted).width(150), text(value).size(12).width(90), text(more).size(12).style(muted)].spacing(8)
            };
            let of = |yours: i64, path: i32| format!("of {}  ({})", thousands(i64::from(path)), signed(yours - i64::from(path)));
            let mut lines = column![].spacing(4);
            if let Some(s) = c.score {
                lines = lines.push(line("Score", thousands(s), of(s, res.output.image.total_score)));
            }
            if let Some(s) = c.sp_score {
                lines = lines.push(line("From Star Power", thousands(s), of(s, res.output.plan.boost)));
            }
            if let Some((hit, all)) = c.phrases {
                lines = lines.push(line("Star Power phrases", hit.to_string(), format!("of {all}")));
            }
            let in_sp = c.missed_in_sp.filter(|n| *n > 0).map(|n| format!("{n} in Star Power")).unwrap_or_default();
            lines = lines.push(line("Missed notes", thousands(i64::from(c.missed)), in_sp));
            col = col.push(lines);
            match &c.activations {
                None => col = col.push(text("Activation times weren't recorded").size(12).style(muted)),
                Some(acts) => {
                    let swatch = |[r, g, b]: [u8; 3], label: String| {
                        let dot = container(iced::widget::space()).width(9).height(9).style(move |_| container::background(iced::Color::from_rgb8(r, g, b)));
                        container(row![dot, text(label).size(12).style(muted)].spacing(6).align_y(Alignment::Center)).width(130)
                    };
                    let place = |r: Option<(f64, f64)>| {
                        let m = |b| res.output.image.measure(b);
                        // (Where it runs out, not the start of the measure after.)
                        r.map_or("–".into(), |(a, b)| match (m(a), m((b - 1e-3).max(a))) {
                            (a, b) if a == b => format!("Measure {a}"),
                            (a, b) => format!("Measures {a}–{b}"),
                        })
                    };
                    let mut table = column![row![
                        text("").size(12).width(24),
                        swatch([0, 0, 255], "Path".into()),
                        swatch(chopt::draw::PLAYED, "You".into()),
                        text("").size(12).width(Length::Fill),
                        text("Points").size(12).style(muted).width(70).align_x(Alignment::End),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center)]
                    .spacing(5);
                    for a in acts {
                        let quiet = a.result() == ON_PATH;
                        let style = move |t: &iced::Theme| if quiet { crate::style::muted_text(t) } else { text::Style::default() };
                        table = table.push(
                            row![
                                text(a.number.map(|n| n.to_string()).unwrap_or_default()).size(12).style(muted).width(24),
                                text(place(a.planned)).size(12).width(130),
                                text(place(a.played)).size(12).width(130),
                                text(a.result()).size(12).style(style).width(Length::Fill),
                                text(signed(a.points)).size(12).style(style).width(70).align_x(Alignment::End),
                            ]
                            .spacing(8),
                        );
                        for s in &a.squeezes {
                            let colour = if s.kind.good() { chopt::draw::SQUEEZED } else { chopt::draw::UNSQUEEZED };
                            let points = if s.points == 0 { String::new() } else { signed(s.points) };
                            table = table.push(
                                row![
                                    text("").size(12).width(24 + 8 + 130),
                                    swatch(colour, place(Some((s.beat, s.beat)))),
                                    text(s.kind.label()).size(12).style(muted).width(Length::Fill),
                                    text(points).size(12).style(muted).width(70).align_x(Alignment::End),
                                ]
                                .spacing(8),
                            );
                        }
                    }
                    col = col.push(table);
                }
            }
        }
        Some(container(col).padding(10).width(Length::Fill).style(crate::style::panel).into())
    }

    /// Where path images go and what they're called, with the name the next one gets.
    fn images_view<'a>(&'a self, song: &'a Song, s: &'a Settings) -> Element<'a, Msg> {
        let muted = |t: &iced::Theme| text::Style { color: Some(crate::style::muted(t)) };
        let small = |label: &'static str, m: Msg| button(text(label).size(12)).padding([4, 10]).style(crate::style::secondary).on_press(m);
        let folder = image_folder(s).map(|d| d.display().to_string()).unwrap_or_default();
        let name = match &self.result {
            Some(Ok(res)) => res.file_name(&s.path_image_name),
            _ => {
                let o = self.typed_options();
                let title = if o.speed == 100 { song.name.clone() } else { format!("{} ({}%)", song.name, o.speed) };
                image_name(&s.path_image_name, &Named { artist: &song.artist, name: &title, charter: &song.charter, score: None }, &o)
            }
        };
        let tags = TAGS.iter().fold(row![].spacing(4), |r, (tag, label)| {
            // Lit when it's in the name.
            let used = s.path_image_name.contains(&format!("{{{tag}}}"));
            r.push(button(text(*label).size(11).wrapping(text::Wrapping::None)).padding([2, 7]).style(crate::style::quiet_button(used)).on_press(Msg::ToggleTag(tag)))
        });
        column![
            text("Path images").size(13).font(crate::BOLD),
            row![
                text("Folder").size(13).width(Length::Fill),
                small("Change…", Msg::PickFolder),
            ]
            .push(s.path_image_folder.is_some().then(|| small("Reset", Msg::ResetFolder)))
            .spacing(6)
            .align_y(Alignment::Center),
            text(folder).size(12).style(muted).wrapping(text::Wrapping::WordOrGlyph),
            row![text("File name").size(13).width(Length::Fill)]
                .push((s.path_image_name != DEFAULT_NAME).then(|| small("Reset", Msg::Name(DEFAULT_NAME.into()))))
                .align_y(Alignment::Center),
            text_input(DEFAULT_NAME, &s.path_image_name).on_input(Msg::Name).padding(6).size(13),
            tags.wrap().vertical_spacing(4),
            text(format!("{name}.png")).size(12).style(muted).wrapping(text::Wrapping::WordOrGlyph),
        ]
        .spacing(8)
        .into()
    }

    fn options_view<'a>(&'a self, song: &'a Song) -> Element<'a, Msg> {
        let o = &self.opts;
        let label = |s: &'static str| text(s).size(13).width(110);
        let num_input = |value: &'a str, msg: fn(String) -> Msg, unit: &'static str| {
            row![text_input("0", value).on_input(msg).on_submit(Msg::Run).padding(5).width(80), text(unit).size(12)]
                .spacing(6)
                .align_y(Alignment::Center)
        };
        // A gauge: its slider (steps of 1; the arrow keys move the last one used), and a box to
        // type its value in.
        let gauge = |g: Gauge, msg: fn(u32) -> Msg| {
            let mut sl = slider(0..=100u32, self.gauge_value(g), msg).step(1u32);
            if g == Gauge::Opacity {
                sl = sl.on_release(Msg::OpacitySet);
            }
            mouse_area(
                row![
                    sl,
                    text_input("0", &self.gauge_text[g.index()]).on_input(move |t| Msg::GaugeText(g, t)).padding(4).size(12).width(44),
                    text("%").size(12),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .on_enter(Msg::Hover(Some(g)))
            .on_exit(Msg::Hover(None))
        };
        let insts = song.instruments();
        let diffs = song.difficulties(o.instrument);
        let running = self.running.is_some();
        let go: Element<'a, Msg> = if running {
            row![
                button(text("Finding path…").size(14)).padding([8, 16]),
                button(text("Stop").size(13)).padding([6, 12]).style(crate::style::secondary).on_press(Msg::Stop),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into()
        } else {
            row![
                button(text("Find path").size(14)).padding([8, 16]).on_press(Msg::Run),
                button(text("Lowest for optimal").size(14)).padding([8, 14]).style(crate::style::secondary).on_press(Msg::Lowest),
            ]
            .spacing(8)
            .into()
        };
        column![
            row![label("Instrument"), pick_list(insts, Some(o.instrument), Msg::Instrument).width(Length::Fill)].spacing(8).align_y(Alignment::Center),
            row![label("Difficulty"), pick_list(diffs, Some(o.difficulty), Msg::Difficulty).width(Length::Fill)].spacing(8).align_y(Alignment::Center),
            column![toggler(o.precision).label("Precision mode").text_size(13).on_toggle(Msg::Precision)]
                .push((o.version == Version::Tr).then(|| toggler(o.overlaps).label("Early releases").text_size(13).on_toggle(Msg::Overlaps)))
                .push((o.version == Version::Tr).then(|| toggler(o.pauses).label("Whammy pauses").text_size(13).on_toggle(Msg::Pauses)))
                .spacing(10),
            rule::horizontal(1).style(crate::style::rule),
            row![label("Squeeze"), gauge(Gauge::Squeeze, Msg::Squeeze)].spacing(8).align_y(Alignment::Center),
            row![label("Early whammy"), gauge(Gauge::EarlyWhammy, Msg::EarlyWhammy)].spacing(8).align_y(Alignment::Center),
            row![label("Lazy whammy"), num_input(&self.lazy, Msg::Lazy, "ms")].spacing(8).align_y(Alignment::Center),
            row![label("Whammy delay"), num_input(&self.delay, Msg::Delay, "ms")].spacing(8).align_y(Alignment::Center),
            row![label("Song speed"), num_input(&self.speed, Msg::Speed, "%")].spacing(8).align_y(Alignment::Center),
            row![label("Activation opacity"), gauge(Gauge::Opacity, Msg::Opacity)].spacing(8).align_y(Alignment::Center),
            toggler(o.lefty).label("Lefty flip").text_size(13).on_toggle(Msg::Lefty),
            go,
        ]
        .spacing(10)
        .into()
    }
}

/// Opens a file with the app Windows uses for its type (as double-clicking it would). Explorer
/// does the opening: asking the shell from this worker thread (where COM isn't set up) could
/// report success without opening anything, which is what happened with the Photos app.
fn open_file(path: &std::path::Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        std::process::Command::new("explorer").arg(path).spawn().map(|_| ()).map_err(|e| e.to_string())
    }
    #[cfg(not(windows))]
    {
        open::that_detached(path).map_err(|e| e.to_string())
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    /// Letting go of the opacity slider keeps the value and redraws only the activations.
    /// TRUSS_OPACITY_OUT=<dir>: also saves the three pictures.
    #[test]
    fn activation_opacity_redraws_the_path() {
        let mut chart = String::from("[Song]\n{\n  Resolution = 192\n}\n[SyncTrack]\n{\n  0 = TS 4\n  0 = B 120000\n}\n[ExpertSingle]\n{\n");
        for i in 0..64 {
            chart.push_str(&format!("  {} = N {} 0\n", i * 192, i % 5));
            if i == 0 || i == 8 {
                chart.push_str(&format!("  {} = S 2 200\n", i * 192));
            }
        }
        chart.push_str("}\n");
        let song = chopt::load(chart.as_bytes(), false, b"", Version::default()).unwrap();
        let output = chopt::run(song, &Options::default(), &AtomicBool::new(false)).unwrap();
        let picture = |percent: u32| {
            let mut img = output.image.clone();
            img.set_activation_opacity(percent);
            if let Some(dir) = std::env::var_os("TRUSS_OPACITY_OUT") {
                chopt::draw::save_png(&img, &PathBuf::from(dir).join(format!("opacity-{percent}.png"))).unwrap();
            }
            chopt::draw::render(&img, 0, chopt::draw::image_height(&img)).unwrap().2
        };
        let (none, usual, solid) = (picture(0), picture(33), picture(100));
        assert!(none != usual && usual != solid, "the activation is drawn at each opacity");
        assert_eq!(usual, chopt::draw::render(&output.image, 0, chopt::draw::image_height(&output.image)).unwrap().2, "33 % is what a path starts with");

        let mut tool = PathTool { result: Some(Ok(Arc::new(Result_::new(output, Options::default(), None, 1.0)))), ..Default::default() };
        // Moving it keeps nothing yet; letting go does, once.
        let mut s = Settings::default();
        assert_eq!(tool.update(Msg::Opacity(80), &s).1, None);
        assert_eq!(tool.update(Msg::OpacitySet, &s).1, Some(Keep::Opacity(80)));
        s.chopt_activation_opacity = 80;
        assert_eq!(tool.update(Msg::OpacitySet, &s).1, None);
        // A redraw for an earlier position (or another run) is dropped.
        let drawn = |percent: u32| {
            let mut output = tool.result.as_ref().unwrap().as_ref().unwrap().output.clone();
            output.image.set_activation_opacity(percent);
            Arc::new(Result_ { output, opts: Options::default(), play: None, comparison: None, strips: Vec::new(), seconds: 1.0 })
        };
        let (old, new) = (drawn(50), drawn(80));
        let opacity = |t: &PathTool| t.result.as_ref().unwrap().as_ref().unwrap().output.image.activation_opacity;
        let _ = tool.update(Msg::Redrawn(0, old), &s);
        assert_eq!(opacity(&tool), 0.33);
        let _ = tool.update(Msg::Redrawn(1, new.clone()), &s);
        assert_eq!(opacity(&tool), 0.33);
        let _ = tool.update(Msg::Redrawn(0, new), &s);
        assert_eq!(opacity(&tool), 0.8);
    }

    /// TRUSS_PLAY_OUT=<dir>: also saves the picture.
    #[test]
    fn a_new_play_is_drawn_on_the_path_showing() {
        use crate::path_play::tests::{output, play};
        let s = Settings::default();
        let plays = |all: Vec<Play>| Arc::new(Plays::from([("AB".to_string(), all)]));
        let chart = Arc::new(crate::library::test_chart("Me", "Test", 0));
        let mut tool = PathTool { chart: Some(chart.clone()), result: Some(Ok(Arc::new(Result_::new(output(), Options::default(), None, 1.0)))), ..Default::default() };
        tool.opts.activation_opacity = 33;
        let wanted = |t: &PathTool| t.wanted(&Options::default()).map(|p| p.at.clone());
        let first = play("1", Some(vec![(3000, 6000)]), &[192, 3840]);
        let _ = tool.plays(plays(vec![first.clone()]), true);
        assert_eq!(wanted(&tool), None, "the chart isn't known yet");
        let _ = tool.update(Msg::Identified(Arc::new(crate::library::test_chart("Me", "Other", 0)), Some("AB".into())), &s);
        assert_eq!(wanted(&tool), None, "that was another chart");
        let _ = tool.update(Msg::Identified(chart, Some("AB".into())), &s);
        assert_eq!(wanted(&tool), None, "none until one is picked");
        let pick = |at: &str| Msg::Play(Choice { key: Some((at.into(), 0)), label: String::new() });
        let _ = tool.update(pick("1"), &s);
        assert_eq!(wanted(&tool).as_deref(), Some("1"));
        // Drawn, unless it's no longer the one to draw.
        let drawn = |p: &Play| Arc::new(Result_::new(output(), Options::default(), Some(p), 1.0));
        let _ = tool.update(Msg::Redrawn(0, drawn(&play("0", None, &[]))), &s);
        let shown = |t: &PathTool| t.result.as_ref().unwrap().as_ref().unwrap().clone();
        assert!(shown(&tool).play.is_none());
        let _ = tool.update(Msg::Redrawn(0, drawn(&first)), &s);
        let r = shown(&tool);
        assert_eq!((r.output.image.played.len(), r.output.image.missed.len()), (1, 2));
        if let Some(dir) = std::env::var_os("TRUSS_PLAY_OUT") {
            chopt::draw::save_png(&r.output.image, &PathBuf::from(dir).join("drawn-play.png")).unwrap();
        }
        assert!(tool.play_view(&r).is_some());
        // An older one picked, then a new play: the new one. With none picked, it stays none.
        let _ = tool.plays(plays(vec![play("2", None, &[]), first.clone()]), true);
        let _ = tool.update(pick("1"), &s);
        assert_eq!(wanted(&tool).as_deref(), Some("1"));
        let _ = tool.plays(plays(vec![play("3", None, &[]), play("2", None, &[]), first.clone()]), true);
        assert_eq!(wanted(&tool).as_deref(), Some("3"));
        // Nothing without FST, and back with it.
        let all = tool.plays.clone();
        let _ = tool.plays(all.clone(), false);
        assert!(wanted(&tool).is_none() && tool.play_view(&r).is_none());
        let _ = tool.plays(all, true);
        assert_eq!(wanted(&tool).as_deref(), Some("3"));
        let _ = tool.update(Msg::Play(Choice { key: None, label: String::new() }), &s);
        let _ = tool.plays(plays(vec![play("4", None, &[]), first.clone()]), true);
        assert_eq!(wanted(&tool), None);
        // Other parts and speeds aren't of this path.
        for other in [Play { speed: 125, ..first.clone() }, Play { difficulty: "Hard".into(), ..first.clone() }, Play { instrument: "Bass".into(), ..first.clone() }, Play { alone: false, ..first.clone() }] {
            assert!(!fits(&other, &Options::default()));
        }
    }

    /// Saves a picture of the page with a made-up play on a real chart's path (nothing opens):
    /// TRUSS_TEST_CHART="C:/…/notes.chart" TRUSS_PLAY_OUT=<dir> cargo test play_page
    #[test]
    fn play_page() {
        use iced::advanced::{Layout, Renderer as _, layout, renderer, renderer::Headless, widget::Tree};
        let (Some(chart), Some(dir)) = (std::env::var_os("TRUSS_TEST_CHART"), std::env::var_os("TRUSS_PLAY_OUT")) else { return };
        let song = chopt::load(&std::fs::read(chart).unwrap(), false, b"", Version::Tr).unwrap();
        let opts = Options { version: Version::Tr, overlaps: true, ..Default::default() };
        let output = chopt::run(song.clone(), &opts, &AtomicBool::new(false)).unwrap();
        let res = song.resolution as f64;
        // The first on path, the second three beats late, the fourth not used, and one of its own.
        let acts = output.plan.activations.iter().enumerate().filter(|(i, _)| *i != 3);
        let mut sp: Vec<(i64, i64)> = acts.map(|(i, a)| (a.beats, if i == 1 { 3.0 } else { 0.0 })).map(|((a, b), by)| (((a + by) * res) as i64, ((b + by) * res) as i64)).collect();
        sp.push(((2.0 * res) as i64, (8.0 * res) as i64));
        let mut play = crate::path_play::tests::play("2026-12-26T09:33:49Z", Some(sp), &[]);
        // The first one's last note reverse squeezed, the third one's too late.
        let last = |i: usize| (output.plan.scoring[output.plan.activations[i].last].beat * res).round() as i64;
        play.squeezed = Some(crate::sections::Squeezed { into: vec![last(0)], out: vec![last(2)] });
        let detail = crate::sections::Detail { sp: i64::from(output.plan.boost) - 9000, phrases: (7, 8), ..Default::default() };
        play.outcome = Some(crate::sections::Outcome { score: i64::from(output.image.total_score) - 12345, stars: 6, fc: false, pfc: false, detail: Some(detail) });
        let more = chopt::more(song.clone(), &opts, &AtomicBool::new(false)).map(Arc::new);
        let mut tool = PathTool { more, backups: true, chart: Some(Arc::new(crate::library::test_chart("Me", "Test", 0))), song: Some(Ok(Arc::new(song))), chart_id: Some("AB".into()), ..Default::default() };
        tool.opts = opts.clone();
        tool.reset_inputs();
        let _ = tool.plays(Arc::new(Plays::from([("AB".to_string(), vec![play.clone()])])), true);
        tool.pick = Some((play.at.clone(), play.player));
        tool.result = Some(Ok(Arc::new(Result_::new(output, opts, Some(&play), 0.4))));
        let s = Settings { chopt_tr: true, ..Default::default() };
        let theme = crate::themes::bridge_dark();
        let size = iced::Size::new(1150.0, 1000.0);
        let mut r = futures::executor::block_on(<iced::Renderer as Headless>::new(iced::Font::DEFAULT, iced::Pixels(16.0), Some("tiny-skia"))).unwrap();
        let mut page: Element<'_, Msg> = tool.view(&[], &s);
        let mut tree = Tree::new(&page);
        let node = page.as_widget_mut().layout(&mut tree, &r, &layout::Limits::new(iced::Size::ZERO, size));
        let all = iced::Rectangle::with_size(size);
        r.reset(all);
        page.as_widget().draw(&tree, &mut r, &theme, &renderer::Style { text_color: theme.palette().text }, Layout::new(&node), iced::mouse::Cursor::Unavailable, &all);
        let pixels = r.screenshot(iced::Size::new(1150, 1000), 1.0, theme.palette().background);
        ::image::save_buffer(PathBuf::from(dir).join("page.png"), &pixels, 1150, 1000, ::image::ColorType::Rgba8).unwrap();
    }

    #[test]
    fn opening_a_chart_finds_its_path() {
        let s = Settings::default();
        let song = || Ok(Arc::new(chopt::load(b"[Song]\n{\n  Resolution = 192\n}\n[SyncTrack]\n{\n  0 = B 120000\n}\n[ExpertSingle]\n{\n  0 = N 0 0\n}\n", false, b"", Version::default()).unwrap()));
        let chart = |n: &str| Arc::new(crate::library::test_chart("Me", n, 0));
        let mut tool = PathTool::default();
        let (one, two, three) = (chart("One"), chart("Two"), chart("Three"));
        let _ = tool.update(Msg::Find(one.clone()), &s);
        assert!(tool.loading && tool.running.is_none());
        let version = tool.opts.version;
        let _ = tool.update(Msg::Loaded(one.clone(), version, song()), &s);
        assert!(tool.running.is_some(), "found once it's read");
        // Again: nothing starts over. Another chart does.
        let id = tool.run_id;
        let _ = tool.update(Msg::Find(one.clone()), &s);
        assert_eq!((tool.run_id, tool.running.is_some()), (id, true));
        let _ = tool.update(Msg::Find(two), &s);
        assert!(tool.loading && tool.running.is_none() && tool.chart.as_ref().unwrap().name == "Two");
        // The first one's, read again meanwhile, is not the second's.
        let _ = tool.update(Msg::Loaded(one, version, song()), &s);
        assert!(tool.loading && tool.song.is_none() && tool.running.is_none());
        // Picked from the list, it waits for Find path.
        let _ = tool.update(Msg::Pick(three.clone()), &s);
        let _ = tool.update(Msg::Loaded(three, version, song()), &s);
        assert!(tool.running.is_none());
    }

    #[test]
    fn easier_paths_are_only_for_chopt_tr() {
        let s = Settings::default();
        for version in Version::ALL {
            let song = chopt::load(b"[Song]\n{\n  Resolution = 192\n}\n[SyncTrack]\n{\n  0 = B 120000\n}\n[ExpertSingle]\n{\n  0 = N 0 0\n}\n", false, b"", version).unwrap();
            let opts = Options { version, ..Default::default() };
            let output = chopt::run(song.clone(), &opts, &AtomicBool::new(false)).unwrap();
            let mut tool = PathTool { song: Some(Ok(Arc::new(song))), run_id: 2, ..Default::default() };
            let _ = tool.update(Msg::Done(2, Ok(Arc::new(Result_::new(output, opts, None, 1.0)))), &s);
            assert_eq!(tool.looking.is_some(), version == Version::Tr);
            // Those of an earlier path are dropped.
            let _ = tool.update(Msg::More(1, Some(Arc::default())), &s);
            assert!(tool.more.is_none());
            let _ = tool.update(Msg::More(2, Some(Arc::default())), &s);
            assert!(tool.more.is_some() && tool.looking.is_none());
            // Another path: with that squeeze, and without these.
            let _ = tool.update(Msg::Easier(50), &s);
            assert!(tool.opts.squeeze == 50 && tool.more.is_none() && tool.running.is_some());
        }
    }

    #[test]
    fn the_lowest_values_move_the_sliders() {
        let s = Settings::default();
        let song = chopt::load(b"[Song]\n{\n  Resolution = 192\n}\n[SyncTrack]\n{\n  0 = B 120000\n}\n[ExpertSingle]\n{\n  0 = N 0 0\n}\n", false, b"", Version::default()).unwrap();
        let mut tool = PathTool { song: Some(Ok(Arc::new(song.clone()))), ..Default::default() };
        let opts = Options { squeeze: 0, early_whammy: 0, ..Options::default() };
        assert_eq!(chopt::lowest(song.clone(), &Options::default(), &AtomicBool::new(false)), Ok((0, 0)));
        let found = |id| Msg::Done(id, Ok(Arc::new(Result_::new(chopt::run(song.clone(), &opts, &AtomicBool::new(false)).unwrap(), opts.clone(), None, 0.1))));
        let _ = tool.update(Msg::Lowest, &s);
        assert!(tool.running.is_some());
        let _ = tool.update(found(1), &s);
        assert_eq!((tool.opts.squeeze, tool.opts.early_whammy, tool.gauge_text[0].as_str(), tool.gauge_text[1].as_str()), (0, 0, "0", "0"));
        // Stopped, then an ordinary one: they stay where they're put.
        let _ = tool.update(Msg::Lowest, &s);
        let _ = tool.update(Msg::Stop, &s);
        let _ = tool.update(Msg::Squeeze(60), &s);
        let _ = tool.update(Msg::Run, &s);
        let _ = tool.update(found(3), &s);
        assert_eq!((tool.opts.squeeze, tool.gauge_text[0].as_str()), (60, "60"));
    }

    #[test]
    fn path_images_are_named_from_the_template() {
        let usual = Options::default();
        let custom = Options { precision: true, squeeze: 50, speed: 120, ..Options::default() };
        let chart = |name| Named { artist: "AC/DC", name, charter: "<color=#ff0000>Me</color>", score: Some(123456) };
        let name = |t: &str, o: &Options| image_name(t, &chart(if o.speed == 100 { "Song: One" } else { "Song: One (120%)" }), o);
        assert_eq!(name(DEFAULT_NAME, &usual), "AC／DC - Song꞉ One path");
        assert_eq!(name(DEFAULT_NAME, &custom), "AC／DC - Song꞉ One path [precision, 50% squeeze, 120% speed]");
        // Left empty, it's the usual name; the speed shows unless the template has it.
        assert_eq!(name(" ", &custom), "AC／DC - Song꞉ One path [precision, 50% squeeze, 120% speed]");
        assert_eq!(name(FIRST_DEFAULT_NAME, &custom), "AC／DC - Song꞉ One (120%) path");
        assert_eq!(name("{name} [{settings}]", &custom), "Song꞉ One [precision, 50% squeeze, 120% speed]");
        let old = Options { version: Version::V1_13, ..Options::default() };
        assert_eq!(name("{name} [{settings}]", &old), "Song꞉ One [CHOpt 1.13.2]");
        let twice = Options { overlaps: true, ..Options::default() };
        assert_eq!(name("{name} [{settings}]", &twice), "Song꞉ One", "it's only in CHOpt-TR");
        assert_eq!(name("{name} [{settings}]", &Options { version: Version::Tr, ..twice }), "Song꞉ One [early releases, CHOpt-TR]");
        let still = Options { pauses: true, ..Options::default() };
        assert_eq!(name("{name} [{settings}]", &still), "Song꞉ One", "it's only in CHOpt-TR");
        assert_eq!(name("{name} [{settings}]", &Options { version: Version::Tr, ..still }), "Song꞉ One [whammy pauses, CHOpt-TR]");
        let ours = Options { version: Version::Tr, ..Options::default() };
        assert_eq!(name("{name} [{settings}]", &ours), "Song꞉ One [CHOpt-TR]");
        // Nothing changed: no empty brackets or stray dashes left.
        assert_eq!(name("{name} [{settings}]", &usual), "Song꞉ One");
        assert_eq!(name("{precision} - {name} - {lefty} - {score}", &usual), "Song꞉ One - 123456");
        assert_eq!(name("{charter} {difficulty} {instrument} {squeeze}", &custom), "Me Expert Lead Guitar 50% squeeze");
        // Something that isn't a tag stays as typed; nothing at all still gets a name.
        assert_eq!(name("{nope} {name", &usual), "{nope} {name");
        assert_eq!(name("{precision}", &usual), "path");
        assert!(name(&"é".repeat(300), &usual).len() <= 180);
        // Every tag the buttons add is one that works.
        for (tag, _) in TAGS {
            assert!(!name(&format!("x{{{tag}}}"), &custom).contains('{'), "{tag}");
        }
    }

    #[test]
    fn a_tag_button_adds_its_tag_then_takes_it_out() {
        let added = toggle_tag(DEFAULT_NAME, "score");
        assert_eq!(added, "{artist} - {name} path [{settings}] {score}");
        assert_eq!(toggle_tag(&added, "score"), DEFAULT_NAME);
        // No stray separators or brackets where it was.
        assert_eq!(toggle_tag(DEFAULT_NAME, "artist"), "{name} path [{settings}]");
        // The settings go out with their brackets, and come back with them.
        assert_eq!(toggle_tag(DEFAULT_NAME, "settings"), FIRST_DEFAULT_NAME);
        assert_eq!(toggle_tag(FIRST_DEFAULT_NAME, "settings"), DEFAULT_NAME);
        assert_eq!(toggle_tag("{name} [{settings}]", "settings"), "{name}");
        assert_eq!(toggle_tag("{name} [{squeeze}, {speed}, {lefty}]", "speed"), "{name} [{squeeze}, {lefty}]");
        assert_eq!(toggle_tag("{name} [{squeeze}, {speed}]", "squeeze"), "{name} [{speed}]");
        // Every copy of one typed twice, and the only one.
        assert_eq!(toggle_tag("{name} {speed} {speed}", "speed"), "{name}");
        assert_eq!(toggle_tag("{name}", "name"), "");
        assert_eq!(toggle_tag("", "name"), "{name}");
    }

    #[test]
    fn changing_the_chopt_version_reads_the_chart_again_then_finds_the_path() {
        let chart = "[Song]\n{\n  Resolution = 192\n}\n[SyncTrack]\n{\n  0 = TS 4\n  0 = B 120000\n}\n[ExpertSingle]\n{\n  0 = N 0 0\n}\n";
        let song = |v| Ok(Arc::new(chopt::load(chart.as_bytes(), false, b"", v).unwrap()));
        let mut s = Settings::default();
        let mut tool = PathTool { chart: Some(Arc::new(crate::library::test_chart("Me", "Test", 0))), song: Some(song(Version::V1_19)), ..Default::default() };
        tool.result = Some(Err("a path".into()));
        assert_eq!(tool.update(Msg::Version(Version::V1_13), &s).1, Some(Keep::Version(Version::V1_13)));
        for v in Version::ALL {
            s.keep_chopt(v);
            assert_eq!(version_of(&s), v);
        }
        s.keep_chopt(Version::V1_13);
        // A chart still being read for the other version is dropped.
        let _ = tool.update(Msg::Loaded(tool.chart.clone().unwrap(), Version::V1_19, song(Version::V1_19)), &s);
        assert!(tool.running.is_none());
        let _ = tool.update(Msg::Loaded(tool.chart.clone().unwrap(), Version::V1_13, song(Version::V1_13)), &s);
        assert!(tool.running.is_some(), "the path showing is found again");
        assert_eq!(tool.song.as_ref().unwrap().as_ref().unwrap().version, Version::V1_13);
        // With no path showing, nothing's found until it's asked for.
        let mut tool = PathTool { chart: Some(Arc::new(crate::library::test_chart("Me", "Test", 0))), ..Default::default() };
        let _ = tool.update(Msg::Version(Version::V1_13), &s);
        let _ = tool.update(Msg::Loaded(tool.chart.clone().unwrap(), Version::V1_13, song(Version::V1_13)), &s);
        assert!(tool.running.is_none() && tool.song.is_some());
    }

    #[test]
    fn folder_and_name_are_kept_and_the_old_image_is_not_reused() {
        let mut s = Settings::default();
        assert!(image_folder(&s).is_some_and(|d| d.ends_with("Truss")));
        let mut tool = PathTool { opened: Some("old.png".into()), ..Default::default() };
        assert_eq!(tool.update(Msg::FolderPicked(None), &s).1, None);
        assert!(tool.opened.is_some(), "a cancelled picker changes nothing");
        assert_eq!(tool.update(Msg::FolderPicked(Some("D:/Paths".into())), &s).1, Some(Keep::Folder(Some("D:/Paths".into()))));
        assert_eq!(tool.opened, None);
        s.path_image_folder = Some("D:/Paths".into());
        assert_eq!(image_folder(&s), Some("D:/Paths".into()));
        assert_eq!(tool.update(Msg::ResetFolder, &s).1, Some(Keep::Folder(None)));
        assert_eq!(tool.update(Msg::ToggleTag("settings"), &s).1, Some(Keep::Name(FIRST_DEFAULT_NAME.into())));
    }
}
