//! Where you miss notes: how many you hit in each section of a song, from the results Clone Hero
//! writes after every play (scorestats.json). It only holds the last play, so each is copied
//! into Truss's own data as it appears. The FST mod keeps the ones Truss wasn't open for, in
//! `FST.plays`, in its `FST` folder next to the game (up to v2.3.0, right next to the game). These
//! files are only read.

use crate::{App, Message, style};
use iced::widget::{column, container, pick_list, row, space, text};
use iced::{Alignment, Element, Length, Theme};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, hash_map::Entry};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::Duration;

/// How often the game's file is looked at (only its size and time, until they change).
const LOOK: Duration = Duration::from_secs(5);
/// Looks between searches for the game's folders (it may be started from somewhere new).
const FOLDERS_EVERY: u32 = 24;
/// A results file is a few KB; one this big isn't one.
const LARGEST: u64 = 4 << 20;
/// FST drops its oldest plays past 8 MB, the next time the game starts.
const LARGEST_HISTORY: u64 = 64 << 20;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Section {
    pub name: String,
    pub hit: u32,
    pub notes: u32,
}

impl Section {
    fn missed(&self) -> u32 {
        self.notes.saturating_sub(self.hit)
    }
}

/// What a play came to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Outcome {
    pub score: i64,
    pub stars: u8,
    /// A full combo, and a perfect one (replays don't say which full combos were perfect).
    pub fc: bool,
    pub pfc: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<Detail>,
}

/// The rest of what a score's card shows.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Detail {
    /// Where the points came from.
    pub notes: i64,
    pub sustains: i64,
    pub combo: i64,
    pub sp: i64,
    pub solo: i64,
    pub clean: i64,
    /// Star Power phrases: hit, and in the song.
    pub phrases: (u32, u32),
    pub streak: u32,
    pub excess: u32,
    /// None: not known (replays).
    pub ghost_inputs: Option<u32>,
    pub squeezes: Option<u32>,
    /// Drums: hit, and in the song.
    pub ghosts: (u32, u32),
    pub accents: (u32, u32),
    /// As the server names them. No controller: these aren't known.
    pub controller: String,
    pub modifiers: Vec<String>,
    pub failed: bool,
}

/// One player's play of a song.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Play {
    /// MD5 of the chart's notes file, in capitals.
    pub chart: String,
    /// When it ended, as the game writes it (UTC).
    pub at: String,
    /// Which of the players at this computer.
    #[serde(default)]
    pub player: usize,
    /// Their name in the game, when it's known.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub who: String,
    /// Read from a replay.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub replay: bool,
    pub instrument: String,
    pub difficulty: String,
    pub speed: u32,
    pub sections: Vec<Section>,
    /// None for plays kept before Truss noted it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<Outcome>,
    /// Which notes were missed, as ticks in the chart: from FST, or worked out from the buttons in
    /// a replay. None: not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missed_ticks: Option<Vec<i64>>,
    /// Where Star Power was switched on and off, as ticks in the chart: from FST. None: not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sp: Option<Vec<(i64, i64)>>,
    /// The notes whose timing decided whether Star Power counted: from FST. None: not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub squeezed: Option<Squeezed>,
    /// The only one playing (plays kept before Truss noted it may not say so).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub alone: bool,
}

/// Notes the game marked as it scored them, as ticks in the chart.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Squeezed {
    /// Hit while Star Power was on, though they're before or after it.
    pub into: Vec<i64>,
    /// Hit without it, right around where it ended.
    pub out: Vec<i64>,
}

impl Play {
    pub fn missed(&self) -> u32 {
        self.sections.iter().map(Section::missed).sum()
    }
    pub fn notes(&self) -> u32 {
        self.sections.iter().map(|s| s.notes).sum()
    }
    /// The same part of the same song at the same speed, so its sections can be compared.
    fn like(&self, o: &Play) -> bool {
        (self.player, &self.instrument, &self.difficulty, self.speed) == (o.player, &o.instrument, &o.difficulty, o.speed)
            && self.sections.len() == o.sections.len()
            && self.sections.iter().zip(&o.sections).all(|(a, b)| a.name == b.name && a.notes == b.notes)
    }
    /// The same play: read twice, or from the results and from its replay (their times differ a
    /// little).
    fn same(&self, o: &Play) -> bool {
        let time = |p: &Play| chrono::DateTime::parse_from_rfc3339(&p.at).ok();
        let near = || matches!((time(self), time(o)), (Some(a), Some(b)) if (a - b).num_minutes().abs() < 10);
        let hits = |p: &Play| p.sections.iter().map(|s| (s.hit, s.notes)).collect::<Vec<_>>();
        self.chart == o.chart && ((&self.at, self.player) == (&o.at, o.player) || (self.replay != o.replay && near() && hits(self) == hits(o)))
    }
    /// Notes hit, in percent, to a tenth. Rounded down: only every note is 100.
    pub fn accuracy(&self) -> String {
        let (notes, hit) = (u64::from(self.notes()), u64::from(self.notes() - self.missed()));
        let tenths = (hit * 1000).checked_div(notes).unwrap_or(0);
        if tenths % 10 == 0 { format!("{}", tenths / 10) } else { format!("{}.{}", tenths / 10, tenths % 10) }
    }
    /// When it was played (seconds since 1970).
    pub fn time(&self) -> Option<i64> {
        chrono::DateTime::parse_from_rfc3339(&self.at).ok().map(|t| t.timestamp())
    }
    pub fn when(&self) -> String {
        when(&self.at).unwrap_or_else(|| self.at.clone())
    }
}

/// A time as the game and its server write it, in this computer's time.
pub fn when(at: &str) -> Option<String> {
    let t = chrono::DateTime::parse_from_rfc3339(at).ok()?;
    Some(t.with_timezone(&chrono::Local).format("%b %-d, %Y %H:%M").to_string())
}

/// Every play kept, by chart, newest first.
pub type Plays = HashMap<String, Vec<Play>>;

/// The plays in a results file: one for each person who played on this computer. None when it
/// isn't laid out as expected (half written, say).
fn parse(bytes: &[u8]) -> Option<Vec<Play>> {
    #[derive(Deserialize)]
    struct File {
        checksum: String,
        score_timestamp: String,
        playback_speed: u32,
        #[serde(default)]
        game_mode: String,
        players: Vec<Player>,
        #[serde(default)]
        fst_missed: Vec<Missed>,
    }
    /// What FST adds: each player's missed notes. Nothing says which player it was but the counts.
    #[derive(Deserialize)]
    struct Missed {
        notes: u32,
        hit: u32,
        ticks: Vec<i64>,
        #[serde(default)]
        sp: Option<Vec<(i64, i64)>>,
        #[serde(default)]
        squeezed_in: Option<Vec<i64>>,
        #[serde(default)]
        squeezed_out: Option<Vec<i64>>,
    }
    #[derive(Deserialize)]
    struct Player {
        instrument: String,
        difficulty: String,
        #[serde(default)]
        profile_name: String,
        #[serde(default)]
        remote_network_player: bool,
        #[serde(default)]
        is_bot: bool,
        #[serde(default)]
        score: Option<i64>,
        #[serde(default)]
        stars: u8,
        #[serde(default)]
        is_fc: bool,
        #[serde(default)]
        is_pfc: bool,
        #[serde(default)]
        controller_type: String,
        #[serde(default)]
        modifiers: Vec<String>,
        #[serde(flatten)]
        numbers: Numbers,
        #[serde(default)]
        section_stats: Vec<Stat>,
    }
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct Numbers {
        note_score: i64,
        sustain_score: i64,
        combo_score: i64,
        sp_score: i64,
        solo_bonus_total: i64,
        clean_play_bonus: i64,
        max_streak: u32,
        excess_hits: u32,
        sp_phrases_earned: u32,
        sp_phrases_total: u32,
        squeezed_notes: u32,
        frets_ghosted: u32,
        accent_notes_hit: u32,
        accent_notes_total: u32,
        ghost_notes_hit: u32,
        ghost_notes_total: u32,
        /// When in the song it was failed; -1 if it wasn't.
        failed_in_run_time: Option<f64>,
    }
    impl Numbers {
        fn detail(self, controller: &str, instrument: &str, modifiers: Vec<String>) -> Detail {
            Detail {
                notes: self.note_score,
                sustains: self.sustain_score,
                combo: self.combo_score,
                sp: self.sp_score,
                solo: self.solo_bonus_total,
                clean: self.clean_play_bonus,
                phrases: (self.sp_phrases_earned, self.sp_phrases_total),
                streak: self.max_streak,
                excess: self.excess_hits,
                ghost_inputs: Some(self.frets_ghosted),
                squeezes: Some(self.squeezed_notes),
                ghosts: (self.ghost_notes_hit, self.ghost_notes_total),
                accents: (self.accent_notes_hit, self.accent_notes_total),
                controller: match controller {
                    "Guitar" if instrument.to_lowercase().contains("ghl") => "6Fret".into(),
                    "Guitar" => "5Fret".into(),
                    c => c.into(),
                },
                modifiers: modifiers.into_iter().filter(|m| m != "None").map(|m| crate::optimal::modifier(&m)).collect(),
                failed: self.failed_in_run_time.is_some_and(|t| t >= 0.0),
            }
        }
    }
    #[derive(Deserialize)]
    struct Stat {
        section_name: String,
        notes_hit: u32,
        notes_count: u32,
    }
    let f: File = serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes)).ok()?;
    // Practice repeats parts of a song: not a play of it.
    if f.game_mode.to_lowercase().contains("practice") {
        return Some(Vec::new());
    }
    // None when two players with the same counts missed different notes.
    let missed = |sections: &[Stat]| {
        let sum = |n: fn(&Stat) -> u32| sections.iter().map(n).sum::<u32>();
        let counts = (sum(|s| s.notes_count), sum(|s| s.notes_hit));
        let mut like = f.fst_missed.iter().filter(|m| (m.notes, m.hit) == counts).map(|m| &m.ticks);
        let first = like.next()?;
        like.all(|t| t == first).then(|| first.clone())
    };
    // Only of a song played alone.
    let alone = f.players.len() == 1;
    let (sp, squeezed) = match f.fst_missed.as_slice() {
        [one] if alone => (one.sp.clone(), one.squeezed_in.clone().zip(one.squeezed_out.clone()).map(|(into, out)| Squeezed { into, out })),
        _ => (None, None),
    };
    let plays = f.players.into_iter().enumerate().filter(|(_, p)| !p.remote_network_player && !p.is_bot);
    Some(
        plays
            .map(|(player, p)| Play {
                chart: f.checksum.to_uppercase(),
                at: f.score_timestamp.clone(),
                player,
                // (Names can be coloured letter by letter.)
                who: crate::api::strip_tags(&p.profile_name).trim().to_string(),
                replay: false,
                difficulty: p.difficulty,
                speed: f.playback_speed,
                missed_ticks: missed(&p.section_stats),
                sp: sp.clone(),
                squeezed: squeezed.clone(),
                alone,
                sections: p.section_stats.into_iter().map(|s| Section { name: s.section_name, hit: s.notes_hit, notes: s.notes_count }).collect(),
                outcome: p.score.map(|score| Outcome { score, stars: p.stars, fc: p.is_fc || p.is_pfc, pfc: p.is_pfc, detail: Some(p.numbers.detail(&p.controller_type, &p.instrument, p.modifiers)) }),
                instrument: p.instrument,
            })
            .filter(|p| p.notes() > 0)
            .collect(),
    )
}

/// The plays kept, one to a line (a line that can't be read, cut short by a crash say, is
/// passed over). A play that's there again, with more known about it, replaces the first.
fn kept(file: &Path) -> Vec<Play> {
    let bytes = std::fs::read(file).unwrap_or_default();
    let mut at: HashMap<(String, String, usize), usize> = HashMap::new();
    let mut plays: Vec<Play> = Vec::new();
    for p in bytes.split(|c| *c == b'\n').filter_map(|l| serde_json::from_slice::<Play>(l).ok()) {
        match at.entry((p.chart.clone(), p.at.clone(), p.player)) {
            Entry::Occupied(e) if p.outcome.is_some() || p.missed_ticks.is_some() || p.sp.is_some() || p.squeezed.is_some() || p.alone => plays[*e.get()] = p,
            Entry::Occupied(_) => {}
            Entry::Vacant(e) => {
                e.insert(plays.len());
                plays.push(p);
            }
        }
    }
    plays
}

/// The plays in FST's history: a results file to a line. Lines that aren't one are passed over.
pub(crate) fn history(bytes: &[u8]) -> Vec<Play> {
    bytes.split(|c| *c == b'\n').filter_map(parse).flatten().collect()
}

/// Adds plays to the end of the kept ones, each on a line of its own.
fn keep(file: &Path, plays: &[Play]) -> std::io::Result<()> {
    if let Some(d) = file.parent() {
        std::fs::create_dir_all(d)?;
    }
    let mut out = Vec::new();
    for p in plays {
        out.push(b'\n');
        serde_json::to_writer(&mut out, p)?;
    }
    std::fs::OpenOptions::new().create(true).append(true).open(file)?.write_all(&out)
}

/// By chart, newest first. (Two copies of Truss open at once keep a play twice.)
fn by_chart(plays: &[Play]) -> Plays {
    let mut seen = HashSet::new();
    let mut all = Plays::new();
    for p in plays.iter().filter(|p| seen.insert((&p.chart, &p.at, p.player))) {
        all.entry(p.chart.clone()).or_default().push(p.clone());
    }
    for v in all.values_mut() {
        v.sort_by(|a, b| b.at.cmp(&a.at).then(a.player.cmp(&b.player)));
    }
    all
}

/// The plays kept, and the file they're in.
#[derive(Default)]
struct Store {
    file: Option<PathBuf>,
    plays: Vec<Play>,
}

impl Store {
    fn open(file: Option<PathBuf>) -> Self {
        Store { plays: file.as_deref().map(kept).unwrap_or_default(), file }
    }

    /// Keeps the plays that aren't kept yet, and the scores, missed notes and Star Power of those kept
    /// without them. Whether there were some.
    fn add(&mut self, found: Vec<Play>) -> bool {
        // How much is known about a play: nothing, its score, or all of it.
        let known = |p: &Play| p.outcome.as_ref().map_or(0, |o| 1 + u8::from(o.detail.is_some()));
        let mut new = Vec::new();
        for p in found {
            match self.plays.iter_mut().find(|h| h.same(&p)) {
                Some(h) => {
                    let (score, notes) = (known(&p) > known(h), p.missed_ticks.is_some() && h.missed_ticks.is_none());
                    if score {
                        h.outcome = p.outcome;
                    }
                    if notes {
                        h.missed_ticks = p.missed_ticks;
                    }
                    let sp = p.sp.is_some() && h.sp.is_none();
                    if sp {
                        h.sp = p.sp;
                    }
                    let squeezed = p.squeezed.is_some() && h.squeezed.is_none();
                    if squeezed {
                        h.squeezed = p.squeezed;
                    }
                    let alone = p.alone && !h.alone;
                    h.alone |= p.alone;
                    if score || notes || sp || squeezed || alone {
                        new.push(h.clone());
                    }
                }
                None => {
                    self.plays.push(p.clone());
                    new.push(p);
                }
            }
        }
        if new.is_empty() {
            return false;
        }
        if let Some(Err(e)) = self.file.as_ref().map(|f| keep(f, &new)) {
            log::warn!("couldn't keep a play's sections: {e}");
        }
        true
    }
}

/// Truss's own store: the watch and the replays both add to it.
static STORE: LazyLock<Arc<Mutex<Store>>> =
    LazyLock::new(|| Arc::new(Mutex::new(Store::open(crate::settings::data_dir().map(|d| d.join("section-plays.jsonl"))))));

fn locked(s: &Mutex<Store>) -> MutexGuard<'_, Store> {
    s.lock().unwrap_or_else(|e| e.into_inner())
}

/// Keeps plays found elsewhere. All of them, when some were new.
pub fn add(found: Vec<Play>) -> Option<Arc<Plays>> {
    let mut s = locked(&STORE);
    s.add(found).then(|| Arc::new(by_chart(&s.plays)))
}

/// What the watch has seen so far.
struct Watch {
    store: Arc<Mutex<Store>>,
    folders: Vec<PathBuf>,
    looks: u32,
    seen: HashMap<PathBuf, (u64, Option<std::time::SystemTime>)>,
}

impl Watch {
    /// Keeps any new plays. Whether there were some.
    fn look(&mut self) -> bool {
        if self.looks.is_multiple_of(FOLDERS_EVERY) {
            self.folders = crate::game_time::player_folders();
        }
        self.looks = self.looks.wrapping_add(1);
        let mut new = Vec::new();
        let files = |d: &PathBuf| [(d.join(crate::fst::FOLDER).join("FST.plays"), true), (d.join("FST.plays"), true), (d.join("scorestats.json"), false)];
        for (p, many) in self.folders.iter().flat_map(files) {
            let Ok(m) = std::fs::metadata(&p) else { continue };
            let stamp = (m.len(), m.modified().ok());
            if self.seen.get(&p) == Some(&stamp) || m.len() > if many { LARGEST_HISTORY } else { LARGEST } {
                continue;
            }
            // Read again next time if the game is still writing it.
            let Some(found) = std::fs::read(&p).ok().and_then(|b| if many { Some(history(&b)) } else { parse(&b) }) else { continue };
            self.seen.insert(p, stamp);
            new.extend(found);
        }
        !new.is_empty() && locked(&self.store).add(new)
    }
}

/// The plays kept, then again after each new one.
pub fn watch() -> impl futures::Stream<Item = Arc<Plays>> {
    iced::stream::channel(4, async move |mut tx: futures::channel::mpsc::Sender<Arc<Plays>>| {
        use futures::SinkExt;
        let mut w = Watch { store: STORE.clone(), folders: Vec::new(), looks: 0, seen: HashMap::new() };
        let mut first = true;
        loop {
            let Ok((back, plays)) = tokio::task::spawn_blocking(move || {
                let changed = w.look() || first;
                let plays = changed.then(|| Arc::new(by_chart(&locked(&w.store).plays)));
                (w, plays)
            })
            .await
            else {
                return;
            };
            (w, first) = (back, false);
            if let Some(p) = plays
                && tx.send(p).await.is_err()
            {
                return;
            }
            tokio::time::sleep(LOOK).await;
        }
    })
}

/// How the open chart's sections are shown.
#[derive(Default)]
pub struct View {
    worst_first: bool,
    /// The picked play (`Play::at` and player), or the average (None in it). None: the latest.
    pick: Option<Option<(String, usize)>>,
}

#[derive(Debug, Clone)]
pub enum Msg {
    WorstFirst(bool),
    Pick(Choice),
}

impl View {
    pub fn update(&mut self, m: Msg) {
        match m {
            Msg::WorstFirst(w) => self.worst_first = w,
            Msg::Pick(c) => self.pick = Some(c.key),
        }
    }
    /// Another chart was opened.
    pub fn reset(&mut self) {
        self.pick = None;
    }
}

/// An entry of the play picker.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    key: Option<(String, usize)>,
    label: String,
}

impl std::fmt::Display for Choice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

/// Where a chart's sections start: name and ms, in order.
pub type Starts = Vec<(String, f64)>;

/// When each of a play's sections starts, matched by name in the order of the song (the game
/// leaves out sections with no notes).
fn starts_of(names: &[&str], chart: &[(String, f64)]) -> Vec<Option<f64>> {
    let plain = |s: &str| crate::api::strip_tags(s).trim().replace('_', " ").to_lowercase();
    let chart: Vec<(String, f64)> = chart.iter().map(|(n, ms)| (plain(n), *ms)).collect();
    let mut from = 0;
    names
        .iter()
        .map(|n| {
            let n = plain(n);
            let at = from + chart[from..].iter().position(|(c, _)| *c == n)?;
            from = at + 1;
            Some(chart[at].1)
        })
        .collect()
}

/// A section to show: its name, notes, and how many were missed (on average, over some plays).
type Line = (String, u32, f32);

/// The average misses in each section over the plays like the latest one, and how many that is.
fn average(plays: &[Play]) -> Option<(usize, Vec<Line>)> {
    let last = plays.first()?;
    let like: Vec<&Play> = plays.iter().filter(|p| p.like(last)).collect();
    let mean = |i: usize| like.iter().map(|p| p.sections[i].missed() as f32).sum::<f32>() / like.len() as f32;
    Some((like.len(), last.sections.iter().enumerate().map(|(i, s)| (s.name.clone(), s.notes, mean(i))).collect()))
}

/// Misses as shown: whole, or to a tenth when averaged.
fn count(n: f32) -> String {
    if n.fract().abs() < 0.05 || n >= 100.0 { format!("{n:.0}") } else { format!("{n:.1}") }
}

impl App {
    /// The "Missed notes" tab of the open library chart. None until a play of it is kept.
    pub fn sections_view(&self, chart: Option<&String>, starts: &[(String, f64)]) -> Option<Element<'_, Message>> {
        let plays = self.section_plays.get(chart?)?;
        let last = plays.first()?;
        let v = &self.sections_view;
        let (averaged, mean) = average(plays)?;
        let names: HashSet<&str> = plays.iter().map(|p| p.who.as_str()).filter(|w| !w.is_empty()).collect();
        let several = plays.iter().any(|p| !p.like(last));
        let mut choices: Vec<Choice> = Vec::new();
        if averaged > 1 {
            choices.push(Choice { key: None, label: format!("Average of {averaged} plays") });
        }
        choices.extend(plays.iter().map(|p| {
            // What was played, when that isn't the same every time.
            let mut label = p.when();
            if several {
                label += &format!("  ·  {} {}", p.difficulty, p.instrument);
                if p.speed != 100 {
                    label += &format!(" {}%", p.speed);
                }
            }
            if names.len() > 1 && !p.who.is_empty() {
                label += &format!("  ·  {}", p.who);
            }
            Choice { key: Some((p.at.clone(), p.player)), label }
        }));
        let key = v.pick.clone().unwrap_or_else(|| Some((last.at.clone(), last.player)));
        let picked = plays.iter().find(|p| key.as_ref().is_some_and(|(at, n)| p.at == *at && p.player == *n));
        let lines: Vec<Line> = match (&key, picked) {
            (None, _) => mean,
            (_, p) => p.unwrap_or(last).sections.iter().map(|s| (s.name.clone(), s.notes, s.missed() as f32)).collect(),
        };
        let now = choices.iter().find(|c| c.key == key).cloned();
        let (missed, notes) = lines.iter().fold((0.0, 0), |(m, n), l| (m + l.2, n + l.1));
        debug_assert!(picked.is_none_or(|p| p.missed() as f32 == missed));
        let names: Vec<&str> = lines.iter().map(|l| l.0.as_str()).collect();
        let mut lines: Vec<(Option<f64>, Line)> = starts_of(&names, starts).into_iter().zip(lines.clone()).collect();
        if v.worst_first {
            lines.sort_by(|a, b| b.1.2.total_cmp(&a.1.2));
        }

        let muted = style::muted_text;
        let total = format!("{} of {}", count(missed), crate::leaderboard_ui::thousands(i64::from(notes)));
        let top = row![
            pick_list(choices, now, |c| Message::Sections(Msg::Pick(c))).text_size(13).padding([4, 8]).width(Length::Fill).style(style::quiet_pick_list),
            text(total).size(12).style(muted),
            style::tab("In order", !v.worst_first, 12, Message::Sections(Msg::WorstFirst(false))),
            style::tab("Most missed", v.worst_first, 12, Message::Sections(Msg::WorstFirst(true))),
        ]
        .spacing(10)
        .align_y(Alignment::Center);

        const BAR: f32 = 140.0;
        let rows = lines.into_iter().map(|(start, (name, notes, missed))| {
            let clean = missed <= 0.0;
            let share = if notes > 0 { (missed / notes as f32).clamp(0.0, 1.0) } else { 0.0 };
            // At least a sliver, so one miss in a long section still shows.
            let filled = if clean { 0.0 } else { (share * BAR).max(2.0) };
            let bar = container(container(space()).width(filled).height(5).style(|t: &Theme| container::background(style::accent(t))))
                .width(BAR)
                .height(5)
                .style(|t: &Theme| container::background(style::hairline(t)));
            let quiet = move |t: &Theme| if clean { style::muted_text(t) } else { text::Style::default() };
            let start = start.map(|ms| crate::api::clock(ms as i64)).unwrap_or_default();
            row![
                text(start).size(12).style(muted).width(36),
                container(text(crate::api::strip_tags(&name)).size(12).wrapping(text::Wrapping::None).style(quiet)).width(Length::Fill).clip(true),
                bar,
                text(count(missed)).size(12).style(quiet).width(34).align_x(Alignment::End),
                text(format!("/ {notes}")).size(12).style(muted).width(44),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into()
        });
        Some(column![top, column(rows).spacing(6)].spacing(10).into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn results(at: &str, hits: [u32; 2], more: &str) -> Vec<u8> {
        format!(
            r#"{{"checksum":"ab12","score_timestamp":"{at}","playback_speed":100,"game_mode":"Quickplay","players":[
            {{"instrument":"Guitar","difficulty":"Expert","section_stats":[
              {{"section_name":"Intro","notes_hit":{},"notes_count":10}},{{"section_name":"<b>Solo</b>","notes_hit":{},"notes_count":20}}]}}{more}]}}"#,
            hits[0], hits[1]
        )
        .into_bytes()
    }

    #[test]
    fn reads_the_games_results() {
        let friend = r#",{"instrument":"Bass","difficulty":"Hard","remote_network_player":true,"section_stats":[{"section_name":"Intro","notes_hit":1,"notes_count":1}]}"#;
        let p = parse(&results("2026-12-22T07:30:19.9786376Z", [10, 13], friend)).unwrap();
        assert_eq!(p.len(), 1, "only the plays made here");
        assert_eq!((p[0].chart.as_str(), p[0].missed(), p[0].notes()), ("AB12", 7, 30));
        assert!(p[0].when().contains("2026"));
        // Cut short, as while the game writes it.
        let whole = results("x", [1, 1], "");
        assert!(parse(&whole[..whole.len() / 2]).is_none());
        let practice = String::from_utf8(whole).unwrap().replace("Quickplay", "Practice");
        assert_eq!(parse(practice.as_bytes()), Some(Vec::new()));
    }

    #[test]
    fn activations_are_kept_for_songs_played_alone() {
        let player = r#"{"instrument":"Guitar","difficulty":"Expert","section_stats":[{"section_name":"One","notes_hit":60,"notes_count":60}]}"#;
        let read = |players: &[&str], fst: &str| {
            let line = format!(r#"{{"checksum":"ab","score_timestamp":"x","playback_speed":100,"players":[{}],"fst_missed":[{fst}]}}"#, players.join(","));
            parse(line.as_bytes()).unwrap().into_iter().map(|p| (p.alone, p.sp)).collect::<Vec<_>>()
        };
        let fst = r#"{"notes":60,"hit":60,"ticks":[],"sp":[[1920,4992],[5760,7296]]}"#;
        assert_eq!(read(&[player], fst), [(true, Some(vec![(1920, 4992), (5760, 7296)]))]);
        assert_eq!(read(&[player], &fst.replace("[1920,4992],[5760,7296]", "")), [(true, Some(vec![]))], "never used");
        // From an FST before it was kept, and with someone else in the song.
        assert_eq!(read(&[player], r#"{"notes":60,"hit":60,"ticks":[]}"#), [(true, None)]);
        assert_eq!(read(&[player, player], fst), [(false, None), (false, None)]);
        // The squeezed notes come with it.
        let marked = fst.replace("}", r#","squeezed_in":[1919],"squeezed_out":[7300,7301]}"#);
        let line = format!(r#"{{"checksum":"ab","score_timestamp":"x","playback_speed":100,"players":[{player}],"fst_missed":[{marked}]}}"#);
        let p = parse(line.as_bytes()).unwrap();
        assert_eq!(p[0].squeezed, Some(Squeezed { into: vec![1919], out: vec![7300, 7301] }));
        assert_eq!(serde_json::from_str::<Play>(&serde_json::to_string(&p[0]).unwrap()).unwrap(), p[0]);
    }

    #[test]
    fn sections_are_placed_in_order() {
        let chart = [("Intro", 0.0), ("<b>Solo_A</b>", 5.0), ("Rest", 7.0), ("Solo A", 9.0)].map(|(n, t)| (n.to_string(), t));
        assert_eq!(starts_of(&["Intro", "solo a", "Solo A", "Gone"], &chart), [Some(0.0), Some(5.0), Some(9.0), None]);
    }

    #[test]
    fn keeps_each_play_once() {
        let dir = crate::test_dir().join("sections");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("kept.jsonl");
        let new = |file: &Path| Watch { store: Arc::new(Mutex::new(Store::open(Some(file.into())))), folders: vec![dir.clone()], looks: 1, seen: HashMap::new() };
        let mut w = new(&file);
        assert!(!w.look(), "no results yet");
        std::fs::write(dir.join("scorestats.json"), results("2026-12-01T10:00:00Z", [10, 14], "")).unwrap();
        assert!(w.look());
        assert!(!w.look(), "nothing changed");
        std::fs::write(dir.join("scorestats.json"), results("2026-12-02T10:00:00Z", [9, 19], "   ")).unwrap();
        assert!(w.look());
        // Truss started again, after a line was cut short: both plays, once each.
        std::fs::OpenOptions::new().append(true).open(&file).unwrap().write_all(b"\n{\"chart\":\"AB").unwrap();
        let mut w = new(&file);
        assert!(!w.look(), "the last play is already kept");
        // Its replay is the same play; one from another day isn't.
        let mut replay = locked(&w.store).plays[1].clone();
        (replay.at, replay.replay) = ("2026-12-02T10:01:30Z".into(), true);
        assert!(!locked(&w.store).add(vec![replay.clone()]));
        // Nor is the song played again right after with the same misses.
        let again = Play { replay: false, ..replay.clone() };
        assert!(locked(&w.store).add(vec![again]));
        locked(&w.store).plays.pop();
        replay.at = "2026-11-02T10:00:00Z".into();
        assert!(locked(&w.store).add(vec![replay]));
        let all = by_chart(&locked(&w.store).plays);
        let plays = &all["AB12"][..2];
        assert_eq!(plays.iter().map(Play::missed).collect::<Vec<_>>(), [2, 6], "newest first");
        let (n, mean) = average(plays).unwrap();
        assert_eq!((n, mean[0].2, mean[1].2), (2, 0.5, 3.5));
        assert_eq!((count(mean[1].2), count(6.0)), ("3.5".into(), "6".into()));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn adds_scores_to_plays_kept_without_one() {
        let dir = crate::test_dir().join("sections-scores");
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("kept.jsonl");
        let old = parse(&results("2026-12-01T10:00:00Z", [10, 19], "")).unwrap();
        assert_eq!((old[0].outcome.as_ref(), old[0].accuracy().as_str()), (None, "96.6"));
        assert!(Store::open(Some(file.clone())).add(old));
        let more = String::from_utf8(results("2026-12-01T10:00:00Z", [10, 19], "")).unwrap().replace(
            r#""Expert","#,
            r#""Expert","score":4321,"stars":5,"is_fc":false,"controller_type":"Guitar","modifiers":["None","BrutalMode"],"note_score":3000,"clean_play_bonus":21,"max_streak":17,"squeezed_notes":2,"failed_in_run_time":-1,"#,
        );
        let more = parse(more.as_bytes()).unwrap();
        let mut s = Store::open(Some(file.clone()));
        assert!(s.add(more.clone()) && !s.add(more.clone()));
        let s = Store::open(Some(file));
        assert_eq!(s.plays, more, "one play, with its score");
        let o = s.plays[0].outcome.as_ref().unwrap();
        assert_eq!((o.score, o.stars, o.fc, o.pfc), (4321, 5, false, false));
        let d = o.detail.as_ref().unwrap();
        assert_eq!((d.notes, d.clean, d.streak, d.squeezes, d.failed), (3000, 21, 17, Some(2), false));
        assert_eq!((d.controller.as_str(), d.modifiers.as_slice()), ("5Fret", &["brutalMode".to_string()][..]));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn reads_the_plays_fst_kept() {
        let dir = crate::test_dir().join("sections-fst");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let line = |at: &str| String::from_utf8(results(at, [10, 14], "")).unwrap().replace('\n', "").replace(r#""Expert","#, r#""Expert","profile_name":"<color=#25159E>n</color>ick","#);
        let (a, b) = (line("2026-12-01T10:00:00Z"), line("2026-12-02T10:00:00Z"));
        std::fs::write(dir.join("FST.plays"), format!("{a}\nnot a play\n{b}\n{}", &a[..40])).unwrap();
        std::fs::write(dir.join("scorestats.json"), &b).unwrap();
        let mut w = Watch { store: Arc::default(), folders: vec![dir.clone()], looks: 1, seen: HashMap::new() };
        assert!(w.look());
        assert_eq!(locked(&w.store).plays.iter().map(|p| (p.at.as_str(), p.who.as_str())).collect::<Vec<_>>(), [("2026-12-01T10:00:00Z", "nick"), ("2026-12-02T10:00:00Z", "nick")]);
        assert!(!w.look());
        // FST moves them into its own folder: the same plays aren't new, the next one is.
        let own = dir.join(crate::fst::FOLDER);
        std::fs::create_dir_all(&own).unwrap();
        std::fs::rename(dir.join("FST.plays"), own.join("FST.plays")).unwrap();
        assert!(!w.look());
        std::fs::write(own.join("FST.plays"), format!("{a}\n{b}\n{}\n", line("2026-12-03T10:00:00Z"))).unwrap();
        assert!(w.look());
        assert_eq!(locked(&w.store).plays.len(), 3);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn takes_the_missed_notes_fst_adds() {
        let friend = r#",{"instrument":"Bass","difficulty":"Hard","section_stats":[{"section_name":"Intro","notes_hit":1,"notes_count":2}]}"#;
        let with = |missed: &str| {
            let mut line = String::from_utf8(results("2026-12-24T07:30:19Z", [10, 18], friend)).unwrap();
            line.truncate(line.len() - 1);
            parse((line + r#","fst_missed":["# + missed + "]}").as_bytes()).unwrap()
        };
        // By their counts, whichever order they come in.
        let p = with(r#"{"notes":2,"hit":1,"ticks":[96]},{"notes":30,"hit":28,"ticks":[768,960]}"#);
        assert_eq!((p[0].missed_ticks.as_deref(), p[1].missed_ticks.as_deref()), (Some(&[768, 960][..]), Some(&[96][..])));
        // Nobody's, or either of two.
        assert_eq!(with(r#"{"notes":30,"hit":27,"ticks":[1,2,3]}"#)[0].missed_ticks, None);
        assert_eq!(with(r#"{"notes":30,"hit":28,"ticks":[1,2]},{"notes":30,"hit":28,"ticks":[1,3]}"#)[0].missed_ticks, None);
        // A play kept without them gets them, for good.
        let dir = crate::test_dir().join("sections-missed");
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("kept.jsonl");
        let mut s = Store::open(Some(file.clone()));
        assert!(s.add(with("")[..1].to_vec()));
        let known = with(r#"{"notes":30,"hit":28,"ticks":[768,960]}"#)[..1].to_vec();
        assert!(s.add(known.clone()) && !s.add(known.clone()));
        assert_eq!(Store::open(Some(file)).plays, known);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Reads this computer's own results file.
    #[test]
    #[ignore]
    fn reads_the_last_play() {
        for d in crate::game_time::player_folders() {
            if let Ok(b) = std::fs::read(d.join("scorestats.json")) {
                for p in parse(&b).expect("readable") {
                    eprintln!("{} {} {}: {} of {} missed in {} sections", p.chart, p.when(), p.instrument, p.missed(), p.notes(), p.sections.len());
                }
            }
        }
    }
}
