//! Chart preview panel: state, messages, controls and keyboard shortcuts.

use crate::api::Chart;
use crate::audio::Player;
use crate::chart::{self, InstrumentType, instrument_type};
use crate::patterns::{Pattern, Stretch};
use crate::preview::{Highway, LoadEvent, Loaded, RenderTrack, load, prepare_track};
use crate::textures::TextureSet;
use iced::widget::{button, canvas, center, column, container, pick_list, progress_bar, row, slider, text};
use iced::{Alignment, Color, Element, Length, Subscription, Task, Theme};
use std::sync::Arc;
use std::time::Instant;

/// Every preview starts this quiet (0..=1), however loud the last one was set: charts vary a lot.
const START_VOLUME: f32 = 0.05;

#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    pub key: &'static str,
    pub label: &'static str,
}
impl std::fmt::Display for Choice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label)
    }
}

fn instrument_label(i: &str) -> &'static str {
    crate::api::INSTRUMENTS.iter().find(|(k, _)| *k == i).map(|(_, l)| *l).unwrap_or("Unknown")
}
fn difficulty_label(d: &str) -> &'static str {
    crate::api::DIFFICULTIES.iter().find(|(k, _)| *k == d).map(|(_, l)| *l).unwrap_or("Unknown")
}

enum Status {
    Loading(f32),
    Ready,
    Failed(String),
}

#[derive(Debug, Clone)]
pub enum Msg {
    Load(LoadEvent),
    Textures(InstrumentType, Result<Arc<TextureSet>, String>),
    TogglePlay,
    Scrub(f64),
    ScrubEnd,
    Volume(f32),
    Instrument(Choice),
    Difficulty(Choice),
    Frame,
    Key(iced::keyboard::Event),
    ToggleExpand,
    Close,
    /// Practice: go to a section, loop the one playing, play slower.
    Section(SectionChoice),
    /// Opens or closes the section list.
    ToggleSections,
    ToggleLoop,
    /// The next (or the previous) place the pattern being looped is at.
    NextStretch(bool),
    Speed(SpeedChoice),
}

/// A section of the chart, by its place in the list (its name is only what's shown).
#[derive(Debug, Clone)]
pub struct SectionChoice {
    i: usize,
    label: String,
}

impl PartialEq for SectionChoice {
    fn eq(&self, other: &Self) -> bool {
        self.i == other.i
    }
}


/// A playback speed, in percent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpeedChoice(u32);

impl std::fmt::Display for SpeedChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}%", self.0)
    }
}

/// Practice speeds offered, as in Clone Hero's practice mode (in steps of 5%).
const SPEEDS: [u32; 11] = [100, 95, 90, 85, 80, 75, 70, 65, 60, 55, 50];

/// How long before a section it starts when gone to (or looped back to), so its first notes
/// come in from up the highway.
const SECTION_LEAD_MS: f64 = 1000.0;
/// How long a looped pattern plays on for after its last note.
const PATTERN_TAIL_MS: f64 = 300.0;

/// A note pattern being looped: everywhere it is in the chart, and which of those is playing.
struct Looped {
    pattern: Pattern,
    stretches: Vec<Stretch>,
    at: usize,
}

pub struct Panel {
    pub md5: String,
    title: String,
    status: Status,
    loaded: Option<Arc<Loaded>>,
    instrument: &'static str,
    difficulty: &'static str,
    track: Option<RenderTrack>,
    textures: Option<Arc<TextureSet>>,
    volume: f32,
    muted: bool,
    expanded: bool,
    scrub: Option<f64>,
    anim_origin: Instant,
    pref_instrument: Option<String>,
    pref_difficulty: Option<String>,
    load_handle: iced::task::Handle,
    /// The section being looped: (start, end) in chart ms.
    looping: Option<(f64, f64)>,
    /// When that's a note pattern instead.
    pattern: Option<Looped>,
    /// A pattern to loop once the chart is loaded.
    wanted: Option<Pattern>,
    /// The section list is open (a drop-down from its button).
    sections_open: bool,
}

impl Drop for Panel {
    fn drop(&mut self) {
        self.load_handle.abort();
    }
}

impl Panel {
    pub fn open(
        chart: Arc<Chart>,
        pref_instrument: Option<String>,
        pref_difficulty: Option<String>,
        keep_video: bool,
        local: Option<std::path::PathBuf>,
    ) -> (Self, Task<Msg>) {
        let title = format!(
            "{} — {}",
            crate::api::strip_tags(chart.name.as_deref().unwrap_or("?")),
            crate::api::strip_tags(chart.artist.as_deref().unwrap_or("?"))
        );
        // Fetch textures for the likely instrument while the chart downloads.
        let guess = instrument_type(pref_instrument.as_deref().unwrap_or("guitar"));
        let (load_task, load_handle) = Task::run(load(chart.clone(), keep_video, local), Msg::Load).abortable();
        let tex = Task::perform(crate::ch_sprites::chart_textures(guess), move |r| Msg::Textures(guess, r));
        let panel = Self {
            md5: chart.md5.clone(),
            title,
            status: Status::Loading(0.0),
            loaded: None,
            instrument: "guitar",
            difficulty: "expert",
            track: None,
            textures: crate::textures::cached(guess),
            volume: START_VOLUME,
            muted: false,
            expanded: false,
            scrub: None,
            anim_origin: Instant::now(),
            pref_instrument,
            pref_difficulty,
            load_handle,
            looping: None,
            pattern: None,
            wanted: None,
            sections_open: false,
        };
        (panel, Task::batch([load_task, tex]))
    }

    /// Goes to where the chart (its Expert guitar, which patterns are of) has the most of `p` in
    /// one place, and loops that. Before the chart is loaded: as soon as it is.
    pub fn show_pattern(&mut self, p: Pattern) -> Task<Msg> {
        let Some(l) = &self.loaded else {
            self.wanted = Some(p);
            return Task::none();
        };
        let track = l.parsed.tracks.iter().find(|t| (t.instrument, t.difficulty) == ("guitar", "expert"));
        let stretches = track.map(|t| crate::patterns::stretches(t, p)).unwrap_or_default();
        // The first of the longest.
        let Some(at) = (0..stretches.len()).rev().max_by_key(|i| stretches[*i].notes) else { return Task::none() };
        self.pattern = Some(Looped { pattern: p, stretches, at });
        let task = self.select("guitar", "expert");
        self.loop_stretch();
        task
    }

    /// The pattern being looped (or about to be).
    pub fn pattern(&self) -> Option<Pattern> {
        self.pattern.as_ref().map(|l| l.pattern).or(self.wanted)
    }

    fn loop_stretch(&mut self) {
        let Some(s) = self.pattern.as_ref().and_then(|l| l.stretches.get(l.at)).copied() else { return };
        self.looping = Some((s.start, s.end + PATTERN_TAIL_MS));
        self.scrub = None;
        if let Some(p) = self.player() {
            p.seek((s.start - SECTION_LEAD_MS).max(0.0));
            p.play();
        }
    }

    fn player(&self) -> Option<&Player> {
        self.loaded.as_ref().map(|l| &l.player)
    }

    pub fn is_playing(&self) -> bool {
        self.player().is_some_and(|p| p.is_playing())
    }

    fn available(&self) -> Vec<(&'static str, &'static str)> {
        let Some(l) = &self.loaded else { return Vec::new() };
        l.parsed.tracks.iter().filter(|t| !t.note_groups.is_empty()).map(|t| (t.instrument, t.difficulty)).collect()
    }

    /// Selects a track and makes sure textures for its instrument type are loaded.
    fn select(&mut self, instrument: &'static str, difficulty: &'static str) -> Task<Msg> {
        self.instrument = instrument;
        self.difficulty = difficulty;
        self.track = self.loaded.as_ref().and_then(|l| prepare_track(&l.parsed, instrument, difficulty));
        let itype = instrument_type(instrument);
        if self.textures.as_ref().is_some_and(|t| t.itype == itype) {
            return Task::none();
        }
        // The usual ones straight away if they're loaded; Clone Hero's own replace them when
        // they're ready.
        self.textures = crate::textures::cached(itype);
        Task::perform(crate::ch_sprites::chart_textures(itype), move |r| Msg::Textures(itype, r))
    }

    fn apply_volume(&self) {
        if let Some(p) = self.player() {
            p.set_volume(if self.muted { 0.0 } else { self.volume });
        }
    }

    fn seek_relative(&self, delta_ms: f64) {
        if let Some(p) = self.player() {
            p.seek(p.position_ms() + delta_ms);
        }
    }

    /// Returns `true` as the second value when the panel should close.
    pub fn update(&mut self, msg: Msg) -> (Task<Msg>, bool) {
        match msg {
            Msg::Load(LoadEvent::Progress(p)) => {
                if let Status::Loading(_) = self.status {
                    self.status = Status::Loading(p);
                }
            }
            Msg::Load(LoadEvent::Done(Ok(loaded))) => {
                self.loaded = Some(loaded);
                let avail = self.available();
                let instr = self
                    .pref_instrument
                    .as_deref()
                    .and_then(|p| avail.iter().find(|(i, _)| *i == p))
                    .or_else(|| chart::INSTRUMENTS.iter().find_map(|i| avail.iter().find(|(ai, _)| ai == i)))
                    .map(|(i, _)| *i);
                let Some(instr) = instr else {
                    self.status = Status::Failed("This chart has no playable tracks".into());
                    return (Task::none(), false);
                };
                let diff = self
                    .pref_difficulty
                    .as_deref()
                    .and_then(|p| avail.iter().find(|(i, d)| *i == instr && *d == p))
                    .or_else(|| {
                        chart::DIFFICULTIES.iter().find_map(|d| avail.iter().find(|(i, ad)| *i == instr && ad == d))
                    })
                    .map(|(_, d)| *d)
                    .unwrap_or("expert");
                let mut task = self.select(instr, diff);
                self.status = Status::Ready;
                self.anim_origin = Instant::now();
                self.apply_volume();
                if let Some(p) = self.player() {
                    p.play();
                }
                if let Some(p) = self.wanted.take() {
                    task = Task::batch([task, self.show_pattern(p)]);
                }
                return (task, false);
            }
            Msg::Load(LoadEvent::Done(Err(e))) => self.status = Status::Failed(e),
            Msg::Textures(itype, Ok(t)) => {
                if instrument_type(self.instrument) == itype {
                    self.textures = Some(t);
                }
            }
            Msg::Textures(itype, Err(e)) => {
                if instrument_type(self.instrument) == itype && self.textures.is_none() {
                    self.status = Status::Failed(format!("Couldn't load preview graphics: {e}"));
                }
            }
            Msg::TogglePlay => {
                if let Some(p) = self.player() {
                    if p.is_playing() {
                        p.pause()
                    } else {
                        p.play()
                    }
                }
            }
            Msg::Scrub(ms) => self.scrub = Some(ms),
            Msg::ScrubEnd => {
                if let (Some(ms), Some(p)) = (self.scrub.take(), self.player()) {
                    p.seek(ms);
                }
            }
            Msg::Volume(v) => {
                self.volume = v;
                self.muted = false;
                self.apply_volume();
            }
            Msg::Instrument(c) => {
                let avail = self.available();
                let diff = if avail.contains(&(c.key, self.difficulty)) {
                    self.difficulty
                } else {
                    chart::DIFFICULTIES.iter().copied().find(|d| avail.contains(&(c.key, *d))).unwrap_or("expert")
                };
                return (self.select(c.key, diff), false);
            }
            Msg::Difficulty(c) => return (self.select(self.instrument, c.key), false),
            Msg::Frame => {
                // Back to the start of the looped section once it's over.
                if let (Some((start, end)), Some(p)) = (self.looping, self.player())
                    && self.scrub.is_none()
                    && p.position_ms() >= end
                {
                    p.seek((start - SECTION_LEAD_MS).max(0.0));
                }
            }
            Msg::Key(iced::keyboard::Event::KeyPressed { key, .. }) => {
                use iced::keyboard::{Key, key::Named};
                match key.as_ref() {
                    Key::Named(Named::Space) => return self.update(Msg::TogglePlay),
                    Key::Named(Named::ArrowLeft) => self.seek_relative(-5000.0),
                    Key::Named(Named::ArrowRight) => self.seek_relative(5000.0),
                    Key::Named(Named::ArrowUp) => return self.update(Msg::Volume((self.volume + 0.05).min(1.0))),
                    Key::Named(Named::ArrowDown) => return self.update(Msg::Volume((self.volume - 0.05).max(0.0))),
                    Key::Named(Named::Escape) => return (Task::none(), true),
                    Key::Character("m") => {
                        self.muted = !self.muted;
                        self.apply_volume();
                    }
                    _ => {}
                }
            }
            Msg::Key(_) => {}
            Msg::ToggleExpand => self.expanded = !self.expanded,
            Msg::Close => return (Task::none(), true),
            Msg::ToggleSections => self.sections_open = !self.sections_open,
            Msg::Section(c) => {
                self.sections_open = false;
                let spans = self.sections();
                if let (Some(&(start, end)), Some(p)) = (spans.get(c.i), self.player()) {
                    p.seek((start - SECTION_LEAD_MS).max(0.0));
                    if self.looping.is_some() {
                        self.looping = Some((start, end));
                    }
                    self.pattern = None;
                }
            }
            Msg::NextStretch(next) => {
                if let Some(l) = &mut self.pattern {
                    let n = l.stretches.len();
                    l.at = (l.at + if next { 1 } else { n - 1 }) % n;
                    self.loop_stretch();
                }
            }
            Msg::ToggleLoop => {
                self.pattern = None;
                self.wanted = None;
                self.looping = match self.looping {
                    Some(_) => None,
                    None => self.current_section().map(|i| self.sections()[i]),
                };
            }
            Msg::Speed(SpeedChoice(pct)) => {
                if let Some(p) = self.player() {
                    p.set_speed(pct as f64 / 100.0);
                }
            }
        }
        (Task::none(), false)
    }

    /// `max_fps`: frame-rate cap while playing (0 = every display refresh). Redrawing at a
    /// 240 Hz monitor's rate costs 4x the CPU of 60 FPS for little visible benefit.
    pub fn subscription(&self, max_fps: u32) -> Subscription<Msg> {
        let keys = iced::keyboard::listen().map(Msg::Key);
        if !self.is_playing() {
            return keys;
        }
        let frames = if max_fps == 0 {
            iced::window::frames().map(|_| Msg::Frame)
        } else {
            iced::time::every(std::time::Duration::from_secs_f64(1.0 / max_fps as f64)).map(|_| Msg::Frame)
        };
        Subscription::batch([keys, frames])
    }

    pub fn expanded(&self) -> bool {
        self.expanded
    }

    /// Each section of the chart as (start, end) in chart ms: up to the next one, the last to
    /// the end of the song.
    fn sections(&self) -> Vec<(f64, f64)> {
        let (Some(loaded), Some(p)) = (&self.loaded, self.player()) else { return Vec::new() };
        let s = &loaded.parsed.sections;
        s.iter().enumerate().map(|(i, t)| (t.ms, s.get(i + 1).map_or(p.end_ms(), |n| n.ms))).collect()
    }

    /// The section playing now.
    fn current_section(&self) -> Option<usize> {
        let pos = self.scrub.or_else(|| self.player().map(|p| p.position_ms()))?;
        let spans = self.sections();
        spans.iter().rposition(|&(start, _)| start <= pos).or((!spans.is_empty()).then_some(0))
    }

    /// Each section with its name as the chart gives it (colour tags and all), or "Section N".
    fn section_choices(&self) -> Vec<SectionChoice> {
        let Some(loaded) = self.loaded.as_ref() else { return Vec::new() };
        let names = &loaded.parsed.section_names;
        (0..self.sections().len())
            .map(|i| SectionChoice { i, label: names.get(i).filter(|n| !n.is_empty()).cloned().unwrap_or_else(|| format!("Section {}", i + 1)) })
            .collect()
    }

    /// The open section list: every name in its colours, the current one marked, scrolling
    /// when there are more than fit. Shown as a drop-down from the section button.
    fn section_list(&self) -> Element<'_, Msg> {
        let current = self.current_section();
        let items = self.section_choices().into_iter().map(|c| {
            let here = current == Some(c.i);
            button(crate::rich::view_wrapped(&c.label, 12, iced::Font::DEFAULT, None))
                .width(Length::Fill)
                .padding([5, 10])
                .style(crate::style::quiet_button(here))
                .on_press(Msg::Section(c))
                .into()
        });
        let list = iced::widget::scrollable(column(items).spacing(1).padding(iced::Padding { right: 10.0, ..Default::default() }));
        container(list).width(Length::Fill).padding(4).style(crate::style::panel_solid).into()
    }

    /// The pattern being looped, and which place in the chart this is of all it's in.
    fn pattern_row(&self) -> Option<Element<'_, Msg>> {
        let l = self.pattern.as_ref()?;
        let step = |label: &'static str, next: bool| {
            button(text(label).size(12)).padding([4, 10]).style(crate::style::secondary).on_press_maybe((l.stretches.len() > 1).then_some(Msg::NextStretch(next)))
        };
        let name = text(l.pattern.name()).size(13).font(crate::BOLD).width(Length::Fill);
        let place = text(format!("{} of {}", l.at + 1, l.stretches.len())).size(12).style(crate::style::muted_text);
        Some(row![name, place, step("‹", false), step("›", true)].spacing(8).align_y(Alignment::Center).into())
    }

    /// The practice row: sections, loop, and speed.
    fn practice_row(&self) -> Option<Element<'_, Msg>> {
        let player = self.player()?;
        let choices = self.section_choices();
        let speed = SpeedChoice((player.speed() * 100.0).round() as u32);
        let speeds: Vec<SpeedChoice> = SPEEDS.iter().map(|&s| SpeedChoice(s)).collect();
        let mut r = row![].spacing(6).align_y(Alignment::Center);
        if !choices.is_empty() {
            // Section names can carry Clone Hero colour tags, which a plain dropdown would show as
            // text; this one draws them (`rich`), cut off at its edge rather than wrapping.
            let current = self.current_section().and_then(|i| choices.get(i));
            let label: Element<'_, Msg> = match current {
                Some(c) => crate::rich::view(&c.label, 12, iced::Font::DEFAULT, None),
                None => text("Sections").size(12).style(crate::style::muted_text).into(),
            };
            let opener = button(
                row![container(label).width(Length::Fill).clip(true), text(if self.sections_open { "▴" } else { "▾" }).size(11)]
                    .spacing(6)
                    .align_y(Alignment::Center),
            )
            .padding([4, 8])
            .width(Length::Fill)
            .style(crate::style::quiet_button(self.sections_open))
            .on_press(Msg::ToggleSections);
            // A normal drop-down: under the button (or above it when there's more room there).
            let menu = self.sections_open.then(|| self.section_list());
            r = r.push(crate::drop_down::DropDown::new(opener, menu).min_width(220.0).max_height(320.0).on_dismiss(Msg::ToggleSections));
            let looping = self.looping.is_some();
            r = r.push(
                button(text(if looping { "Looping" } else { "Loop" }).size(12))
                    .padding([4, 8])
                    .style(if looping { button::primary } else { crate::style::secondary })
                    .on_press(Msg::ToggleLoop),
            );
        } else if self.pattern.is_some() {
            r = r.push(iced::widget::space().width(Length::Fill));
            r = r.push(button(text("Looping").size(12)).padding([4, 8]).style(button::primary).on_press(Msg::ToggleLoop));
        } else {
            r = r.push(text("No sections").size(12).width(Length::Fill));
        }
        r = r.push(pick_list(speeds, Some(speed), Msg::Speed).text_size(12).padding([4, 8]).width(78));
        Some(r.into())
    }

    /// Compact player that sits in the sidebar in place of the album art.
    pub fn view(&self, stage_height: f32) -> Element<'_, Msg> {
        let stage: Element<'_, Msg> = match (&self.status, &self.track, &self.textures, self.player()) {
            (Status::Failed(e), ..) => center(text(e.clone()).size(13).style(text::danger).center()).padding(12).into(),
            (Status::Ready, Some(track), Some(tex), Some(player)) => {
                let time_ms = self.scrub.unwrap_or_else(|| player.position_ms());
                let anim_ms = self.anim_origin.elapsed().as_millis() as u64;
                canvas(Highway { track, textures: tex, time_ms, anim_ms, game_speed: game_speed(tex) }).width(Length::Fill).height(Length::Fill).into()
            }
            (Status::Loading(p), ..) => center(
                column![
                    text(if *p < 1.0 { "Downloading chart…" } else { "Preparing…" }).size(13),
                    progress_bar(0.0..=1.0, *p).girth(4).length(180),
                ]
                .spacing(10)
                .align_x(Alignment::Center),
            )
            .into(),
            _ => center(text("Loading graphics…").size(13)).into(),
        };
        // The border goes on top of the canvas, so the highway can't cover it.
        let outline = |color: Color| {
            move |_: &Theme| container::Style {
                background: Some(color.into()),
                border: iced::Border {
                    radius: crate::preview::STAGE_RADIUS.into(),
                    width: 1.0,
                    color: Color::from_rgba(1.0, 1.0, 1.0, 0.08),
                },
                ..Default::default()
            }
        };
        let stage = iced::widget::stack![
            container(stage).width(Length::Fill).height(Length::Fill).style(outline(Color::BLACK)),
            container(iced::widget::space()).width(Length::Fill).height(Length::Fill).style(outline(Color::TRANSPARENT)),
        ]
        .width(Length::Fill)
        .height(stage_height);

        let small = |label: &'static str, msg: Msg| {
            button(text(label).size(12)).padding([4, 8]).style(crate::style::secondary).on_press(msg)
        };
        let window_buttons = row![
            small(if self.expanded { "Shrink" } else { "Expand" }, Msg::ToggleExpand),
            small("Close", Msg::Close),
        ]
        .spacing(6);

        let controls: Element<'_, Msg> = match self.player() {
            Some(player) => {
                let end = player.end_ms();
                let pos = self.scrub.unwrap_or_else(|| player.position_ms());
                let avail = self.available();
                let instruments: Vec<Choice> = chart::INSTRUMENTS
                    .iter()
                    .filter(|i| avail.iter().any(|(ai, _)| ai == *i))
                    .map(|i| Choice { key: i, label: instrument_label(i) })
                    .collect();
                let difficulties: Vec<Choice> = chart::DIFFICULTIES
                    .iter()
                    .filter(|d| avail.contains(&(self.instrument, **d)))
                    .map(|d| Choice { key: d, label: difficulty_label(d) })
                    .collect();
                let cur_i = Choice { key: self.instrument, label: instrument_label(self.instrument) };
                let cur_d = Choice { key: self.difficulty, label: difficulty_label(self.difficulty) };
                column![
                    row![
                        button(text(if player.is_playing() { "Pause" } else { "Play" }).size(13).width(44).center())
                            .padding([5, 10])
                            .style(button::primary)
                            .on_press(Msg::TogglePlay),
                        text(format!("{} / {}", fmt_time(pos), fmt_time(end))).size(12).width(Length::Fill),
                        window_buttons,
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                    slider(0.0..=end, pos, Msg::Scrub).on_release(Msg::ScrubEnd).step(10.0),
                    row![
                        pick_list(instruments, Some(cur_i), Msg::Instrument)
                            .text_size(12)
                            .padding([4, 8])
                            .width(Length::FillPortion(3)),
                        pick_list(difficulties, Some(cur_d), Msg::Difficulty)
                            .text_size(12)
                            .padding([4, 8])
                            .width(Length::FillPortion(2)),
                    ]
                    .spacing(6),
                    row![
                        text(if self.muted { "Muted" } else { "Volume" }).size(12).width(48),
                        slider(0.0..=1.0, self.volume, Msg::Volume).step(0.01f32),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                ]
                .extend(self.pattern_row())
                .extend(self.practice_row())
                .spacing(6)
                .into()
            }
            None => row![iced::widget::space().width(Length::Fill), window_buttons].into(),
        };

        column![stage, controls].spacing(8).into()
    }
}

fn fmt_time(ms: f64) -> String {
    let s = (ms.max(0.0) / 1000.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

/// Note speed and highway length in Clone Hero's layout: Settings', else the player's own.
fn game_speed(tex: &crate::textures::TextureSet) -> Option<crate::preview::GameSpeed> {
    let g = tex.game.as_ref()?;
    let look = crate::ch_sprites::preview_look();
    Some(crate::preview::GameSpeed {
        note_speed: look.note_speed.unwrap_or(g.note_speed),
        highway_length: look.highway_length.unwrap_or(g.highway_length),
    })
}
