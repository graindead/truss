//! The "Leaderboard" section in the chart details: the top 50 Clone Hero scores for the
//! picked instrument and difficulty (see leaderboard.rs).

use crate::api::Chart;
use crate::leaderboard::{self, Hashes, Track};
use crate::players::score_card::{self, Optimal};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use crate::{App, Message, style};
use open_chl_api::Score;
use iced::widget::{button, column, container, pick_list, row, scrollable, text};
use iced::{Alignment, Border, Color, Element, Length, Task, Theme};

/// A picker entry: API key shown by its label.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Opt {
    key: String,
    label: String,
}

impl std::fmt::Display for Opt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

/// Keeps a board that was read. If reading it again failed, its old scores stay, with why.
pub fn keep_board(
    boards: &mut HashMap<leaderboard::Which, Result<leaderboard::Board, String>>,
    refreshes: &mut HashMap<leaderboard::Which, Option<String>>,
    which: leaderboard::Which,
    result: Result<leaderboard::Board, String>,
) {
    match (result, boards.get(&which)) {
        (Err(e), Some(Ok(_))) => {
            refreshes.insert(which, Some(e));
        }
        (result, _) => {
            refreshes.remove(&which);
            boards.insert(which, result);
        }
    }
}

/// 1234567 → "1,234,567"
pub(crate) fn thousands(n: i64) -> String {
    let s = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    if n < 0 { format!("-{out}") } else { out }
}

fn muted(t: &Theme) -> text::Style {
    text::Style {
        color: Some(style::muted(t)),
    }
}

/// A run's speed ("125%") in a frame, for one that isn't at normal speed.
pub fn speed_tag<'a>(speed: u32) -> Element<'a, Message> {
    container(text(format!("{speed}%")).size(10))
        .padding([0, 4])
        .style(|t: &Theme| container::Style {
            text_color: Some(style::accent(t)),
            border: Border { color: style::accent(t).scale_alpha(0.6), width: 1.0, radius: 3.0.into() },
            ..Default::default()
        })
        .into()
}

/// "FC" or "PFC" in a gold frame, or nothing.
pub fn combo_badge<'a>(fc: bool, pfc: bool) -> Element<'a, Message> {
    if !fc && !pfc {
        return iced::widget::space().into();
    }
    container(text(if pfc { "PFC" } else { "FC" }).size(10))
        .padding([0, 4])
        .style(|t: &Theme| {
            let gold = Color::from_rgb8(0xe0, 0xb0, 0x40);
            container::Style {
                text_color: Some(gold),
                border: Border { color: gold.scale_alpha(0.6), width: 1.0, radius: 3.0.into() },
                background: Some(style::bg(t).into()),
                ..Default::default()
            }
        })
        .into()
}

/// A loaded picture's pixels.
fn pixels(h: &iced::widget::image::Handle) -> Option<image::RgbaImage> {
    use iced::widget::image::Handle;
    match h {
        Handle::Path(_, p) => Some(image::open(p).ok()?.to_rgba8()),
        Handle::Bytes(_, b) => Some(image::load_from_memory(b).ok()?.to_rgba8()),
        Handle::Rgba { width, height, pixels, .. } => image::RgbaImage::from_raw(*width, *height, pixels.to_vec()),
    }
}

/// A leaderboard score's card, over the page.
pub struct ScoreCard {
    pub score: open_chl_api::Score,
    /// The picture, to save and to show, once it's drawn (None in it: it couldn't be).
    picture: Option<Option<(Arc<score_card::Picture>, iced::widget::image::Handle)>>,
    /// How many times it's been drawn, and which of those is showing.
    drawing: u32,
    drawn: u32,
    /// The cover on it.
    cover: Option<iced::advanced::image::Id>,
    /// The most points the chart can give.
    optimal: Optimal,
    /// The chart, when it was looked for (a card that isn't opened from its chart's leaderboard).
    chart: Option<Option<FoundChart>>,
    /// Stops working it out.
    cancel: Arc<AtomicBool>,
    /// What the last copy or save did.
    pub note: Option<Result<String, String>>,
}

/// A score's chart, found for its card.
#[derive(Debug, Clone, Default)]
pub struct FoundChart {
    art: Option<iced::widget::image::Handle>,
    /// Your library's copy, or Encore's.
    source: Option<leaderboard::Source>,
}

/// The library chart among these that a score was made on (by its notes), with its details and
/// cover.
pub async fn local_copy(candidates: Vec<Arc<crate::library::LocalChart>>, track_hash: String) -> Option<(Arc<Chart>, Option<iced::widget::image::Handle>)> {
    for c in candidates {
        let Ok(hashes) = leaderboard::compute(leaderboard::Source::Local(c.path.clone())).await else { continue };
        if hashes.tracks.iter().any(|(_, _, h)| *h == track_hash) {
            return tokio::task::spawn_blocking(move || {
                let (chart, art) = crate::library::details(&c);
                (Arc::new(chart), art.map(iced::widget::image::Handle::from_bytes))
            })
            .await
            .ok();
        }
    }
    None
}

/// Encore's chart for a score. The leaderboard's hashes aren't Encore's, so it's matched by
/// name and charter.
pub async fn encore_chart(s: Score) -> Option<Arc<Chart>> {
    let (name, charter) = (crate::strip_tags(&s.name), crate::strip_tags(&s.charter));
    let found = crate::api::search(name.clone(), crate::api::Common::new(1, None, None, None)).await.ok()?;
    let same = |a: &Option<String>, b: &str| crate::strip_tags(a.as_deref().unwrap_or("")).eq_ignore_ascii_case(b);
    found.data.into_iter().find(|c| same(&c.name, &name) && same(&c.charter, &charter))
}

/// A score's chart: your library's copy, else Encore's.
async fn find_chart(s: Score, candidates: Vec<Arc<crate::library::LocalChart>>, thumb_px: u32) -> FoundChart {
    let mut found = FoundChart::default();
    if let Some((c, art)) = local_copy(candidates, s.track_hash.clone()).await {
        found = FoundChart { art, source: crate::library::local_path(&c).map(leaderboard::Source::Local) };
    }
    if (found.art.is_none() || found.source.is_none())
        && let Some(c) = encore_chart(s).await
    {
        if found.art.is_none()
            && let Some(md5) = c.album_art_md5.clone()
        {
            found.art = crate::api::fetch_album_art(md5, thumb_px).await.ok().map(|(_, full)| iced::widget::image::Handle::from_bytes(full));
        }
        found.source = found.source.or_else(|| leaderboard::source(&c)).filter(leaderboard::Source::is_cheap);
    }
    found
}

impl Drop for ScoreCard {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl ScoreCard {
    /// Works out the most points its chart can give, if that isn't known yet.
    fn find_optimal(&self, sources: Vec<leaderboard::Source>) -> Task<Message> {
        match crate::optimal::key(&self.score) {
            Some(k) if self.optimal == Optimal::Working => {
                Task::perform(crate::optimal::find(self.score.clone(), sources, self.cancel.clone()), move |o| Message::OptimalFound(k.clone(), o))
            }
            _ => Task::none(),
        }
    }

    /// The `n`th drawing is ready (not always in order: an older one is passed over).
    pub fn drawn(&mut self, n: u32, p: Option<Arc<score_card::Picture>>) {
        if n < self.drawn {
            return;
        }
        self.drawn = n;
        self.picture = Some(p.map(|p| {
            let handle = iced::widget::image::Handle::from_rgba(p.0, p.1, p.2.clone());
            (p, handle)
        }));
    }
}

impl App {
    /// The leaderboard to show for a chart: the one last picked if the chart has it, else the
    /// instrument/difficulty you search with, else lead guitar on Expert, else the first.
    fn board_track(&self, c: &Chart) -> Option<Track> {
        let tracks = leaderboard::tracks(c, self.computed_hashes(c));
        let same_inst = |want: &str, t: &Track| {
            t.instrument == want || (want == "drums" && t.instrument == "prodrums") || (want == "prodrums" && t.instrument == "drums")
        };
        let mut wants: Vec<(String, Option<String>)> = Vec::new();
        if let Some((i, d)) = &self.board_pick {
            wants.push((i.clone(), Some(d.clone())));
            wants.push((i.clone(), None));
        }
        if let Some(i) = &self.settings.instrument {
            wants.push((i.clone(), self.settings.difficulty.clone()));
            wants.push((i.clone(), None));
        }
        wants.push(("guitar".into(), Some("expert".into())));
        for (i, d) in &wants {
            // Exact instrument key first, then its drums/pro drums twin.
            let exact = tracks.iter().find(|t| t.instrument == *i && d.as_ref().is_none_or(|d| t.difficulty == *d));
            let twin = || tracks.iter().find(|t| same_inst(i, t) && d.as_ref().is_none_or(|d| t.difficulty == *d));
            if let Some(t) = exact.or_else(twin) {
                return Some(t.clone());
            }
        }
        tracks.into_iter().next()
    }

    /// The hashes Truss worked out for a chart, if it has.
    pub fn computed_hashes(&self, c: &Chart) -> Option<&crate::trackhash::Computed> {
        match self.hashes.get(&c.md5) {
            Some(Hashes::Done(Ok(cp))) => Some(cp),
            _ => None,
        }
    }

    /// Reads the selected chart's notes to work out its leaderboard hashes.
    pub fn find_scores(&mut self, md5: String) -> Task<Message> {
        let Some(c) = self.current_chart().filter(|c| c.md5 == md5) else { return Task::none() };
        let Some(src) = self.chart_source(c) else { return Task::none() };
        self.hashes.insert(md5.clone(), Hashes::Working);
        Task::perform(leaderboard::compute(src), move |r| Message::HashesFound(md5.clone(), r))
    }

    /// The Fretwork rating of a chart's instrument (Expert), and the text shown on hover.
    pub fn fretwork_tip(&self, c: &Chart, instrument: &str) -> (Option<crate::fretwork::Rating>, String) {
        if !matches!(instrument, "guitar" | "guitarcoop" | "rhythm" | "bass" | "keys" | "drums") {
            return (None, "Fretwork doesn't rate this instrument.".into());
        }
        match self.hashes.get(&c.md5) {
            Some(Hashes::Done(Ok(cp))) => match cp.ratings.iter().find(|(i, _)| i == instrument) {
                Some((_, r)) => (
                    Some(*r),
                    format!("Fretwork tier {} \u{b7} {} on the 0\u{2013}6 scale \u{b7} score {:.1}", r.tier, r.remap, r.d),
                ),
                None => (None, "Fretwork: this chart has no Expert notes for it.".into()),
            },
            Some(Hashes::Done(Err(_))) => (None, "Fretwork: couldn't read this chart.".into()),
            Some(Hashes::Working) => (None, "Fretwork: reading the chart\u{2026}".into()),
            None if c.notes_data.is_none() => {
                (None, "Fretwork: open Leaderboard below and click Find scores to read this chart.".into())
            }
            None => (None, "Fretwork: not rated yet.".into()),
        }
    }

    /// Reads the selected chart's notes (for leaderboard hashes and Fretwork tiers) where that's
    /// cheap, then fetches its leaderboard if the section is open and it isn't loaded.
    pub fn load_board(&mut self) -> Task<Message> {
        let Some(c) = self.current_chart() else { return Task::none() };
        // Encore's listed hashes are often in an old layout, so read the chart first (just its
        // header and notes). RhythmVerse charts wait for "Find scores".
        match self.hashes.get(&c.md5) {
            None if self.chart_source(c).is_some_and(|s| s.is_cheap()) => {
                let md5 = c.md5.clone();
                return self.find_scores(md5);
            }
            Some(Hashes::Working) => return Task::none(),
            _ => {}
        }
        // The Library shows it in a tab; Browse in a section that can be closed.
        let showing = if self.screen == crate::Screen::Library { self.lib_tab == crate::LibTab::Leaderboard } else { self.settings.show_leaderboard };
        if !showing {
            return Task::none();
        }
        let Some(track) = self.board_track(c) else { return Task::none() };
        let which = (track, self.settings.hide_sped_up);
        match self.boards.get(&which) {
            Some(Ok(_)) => return Task::none(),
            // Failed before: try again.
            Some(Err(_)) => {
                self.boards.remove(&which);
            }
            None => {}
        }
        Task::perform(leaderboard::top(which.clone()), move |r| Message::LeaderboardLoaded(which.clone(), r))
    }

    /// Reads a leaderboard again, unless that's under way. Its scores stay until then.
    pub fn refresh_board(&mut self, which: leaderboard::Which) -> Task<Message> {
        if !self.boards.contains_key(&which) || matches!(self.board_refreshes.get(&which), Some(None)) {
            return Task::none();
        }
        self.board_refreshes.insert(which.clone(), None);
        Task::perform(leaderboard::top(which.clone()), move |r| Message::LeaderboardLoaded(which.clone(), r))
    }

    /// Above every leaderboard: whether sped up runs are left out, and Refresh.
    pub fn board_options(&self, which: leaderboard::Which) -> Element<'_, Message> {
        let sped_up = iced::widget::checkbox(self.settings.hide_sped_up)
            .label("Hide sped up runs")
            .size(14)
            .spacing(6)
            .text_size(12)
            .style(style::visible_checkbox)
            .on_toggle(Message::HideSpedUp);
        let state = self.board_refreshes.get(&which);
        let busy = matches!(state, Some(None));
        let ready = !busy && self.boards.contains_key(&which);
        let refresh = button(text(if busy { "Refreshing…" } else { "Refresh" }).size(12))
            .padding([3, 10])
            .style(style::secondary)
            .on_press_maybe(ready.then_some(Message::RefreshLeaderboard(which)));
        let failed = state.cloned().flatten().map(|e| text(format!("Couldn't refresh: {e}")).size(12).style(muted));
        column![row![container(sped_up).width(Length::Fill), refresh].spacing(8).align_y(Alignment::Center)].push(failed).spacing(6).into()
    }

    pub fn leaderboard_section(&self, c: &Chart) -> Element<'_, Message> {
        let open = self.settings.show_leaderboard;
        let header = button(text(format!("{} Leaderboard", if open { "▾" } else { "▸" })).size(13))
            .padding([4, 0])
            .style(button::text)
            .on_press(Message::ToggleLeaderboard);
        if !open {
            return header.into();
        }
        column![header, self.leaderboard_body(c, true)].spacing(8).into()
    }

    /// A chart's leaderboard and its pickers; the scores in a scrolling box, or (not `boxed`)
    /// all of them.
    pub fn leaderboard_body(&self, c: &Chart, boxed: bool) -> Element<'_, Message> {
        let mut col = column![].spacing(8);

        let state = self.hashes.get(&c.md5);
        if matches!(state, Some(Hashes::Working)) {
            let what = if c.notes_data.is_some() { "Loading scores…" } else { "Reading the chart to find its leaderboards…" };
            return col.push(text(what).size(12).style(muted)).into();
        }
        let tracks = leaderboard::tracks(c, self.computed_hashes(c));
        let Some(current) = self.board_track(c) else {
            let source = self.chart_source(c);
            let find = |label: &'static str| {
                button(text(label).size(12)).padding([3, 10]).style(style::secondary).on_press(Message::FindScores(c.md5.clone()))
            };
            return match state {
                Some(Hashes::Done(Err(e))) => col
                    .push(text(format!("Couldn't read this chart: {e}")).size(12).style(muted))
                    .push(find("Try again")),
                None if source.is_some() => col
                    .push(
                        text("RhythmVerse doesn't list what leaderboards need, so Truss reads it from the chart's notes. That means fetching its files (often just a few hundred KB, but some hosts only offer the whole song).")
                            .size(12)
                            .style(muted),
                    )
                    .push(find("Find scores")),
                _ => col.push(text("This chart has no tracks Clone Hero keeps scores for.").size(12).style(muted)),
            }
            .into();
        };

        // Instrument and difficulty pickers, from the tracks this chart has.
        let mut insts: Vec<Opt> = Vec::new();
        for t in &tracks {
            if !insts.iter().any(|o| o.key == t.instrument) {
                insts.push(Opt { key: t.instrument.clone(), label: leaderboard::instrument_label(&t.instrument) });
            }
        }
        let diffs: Vec<Opt> = tracks
            .iter()
            .filter(|t| t.instrument == current.instrument)
            .map(|t| Opt { key: t.difficulty.clone(), label: leaderboard::difficulty_label(&t.difficulty) })
            .collect();
        let cur_inst = insts.iter().find(|o| o.key == current.instrument).cloned();
        let cur_diff = diffs.iter().find(|o| o.key == current.difficulty).cloned();
        let diff_now = current.difficulty.clone();
        let inst_now = current.instrument.clone();
        let picker_style = style::quiet_pick_list;
        col = col.push(
            row![
                pick_list(insts, cur_inst, move |o: Opt| Message::PickLeaderboard(o.key, diff_now.clone()))
                    .text_size(13)
                    .padding([4, 8])
                    .width(Length::Fill)
                    .style(picker_style),
                pick_list(diffs, cur_diff, move |o: Opt| Message::PickLeaderboard(inst_now.clone(), o.key))
                    .text_size(13)
                    .padding([4, 8])
                    .width(Length::Fixed(100.0))
                    .style(picker_style),
            ]
            .spacing(6),
        );

        let which = (current, self.settings.hide_sped_up);
        let board = self.boards.get(&which);
        col = col.push(self.board_options(which));

        let board = match board {
            None => return col.push(text("Loading scores…").size(12).style(muted)).into(),
            Some(Err(e)) => return col.push(text(e.clone()).size(12).style(muted)).into(),
            Some(Ok(b)) => b,
        };
        if board.scores.is_empty() {
            let none = if self.settings.hide_sped_up { "No scores at normal speed yet." } else { "No scores yet for this chart version." };
            return col.push(text(none).size(12).style(muted)).into();
        }

        col.push(self.board_body(board, None, boxed)).into()
    }

    /// A board's scores (in a scrolling panel if `boxed`), under how many there are and the website's link. `me`'s row is highlighted.
    /// Clicking a score opens its card.
    pub fn board_body<'a>(&'a self, board: &'a leaderboard::Board, me: Option<u64>, boxed: bool) -> Element<'a, Message> {
        let mut list = column![].spacing(2);
        for s in &board.scores {
            let badge = combo_badge(s.is_fc, s.is_pfc);
            let mut who = row![text(s.username.clone()).size(12).wrapping(text::Wrapping::None)]
                .spacing(6)
                .align_y(Alignment::Center);
            if s.speed != 100 && s.speed > 0 {
                who = who.push(speed_tag(s.speed));
            }
            if !s.modifiers.is_empty() {
                who = who.push(text(s.modifiers.join(", ")).size(10).style(muted).wrapping(text::Wrapping::None));
            }
            let acc = s.accuracy.as_deref().map(|a| format!("{}%", a.trim_end_matches(".0"))).unwrap_or_default();
            let mine = me.is_some_and(|id| id == s.account_id);
            list = list.push(button(
                row![
                    text(s.placement.map(|p| format!("{p}.")).unwrap_or_default()).size(12).width(24).style(muted),
                    container(who).width(Length::Fill).clip(true),
                    container(badge).width(30).center_x(30),
                    text(acc).size(12).width(44).align_x(iced::alignment::Horizontal::Right).style(muted),
                    text(thousands(s.total_score)).size(12).width(64).align_x(iced::alignment::Horizontal::Right),
                ]
                .spacing(4)
                .align_y(Alignment::Center)
                .padding(iced::Padding { top: 3.0, bottom: 3.0, left: 4.0, right: 10.0 }),
            )
            .padding(0)
            // Your own row, tinted.
            .style(move |t: &Theme, st| button::Style {
                background: if matches!(st, button::Status::Hovered | button::Status::Pressed) {
                    Some(style::fg(t).scale_alpha(0.08).into())
                } else {
                    mine.then(|| style::accent(t).scale_alpha(0.14).into())
                },
                text_color: style::fg(t),
                border: Border::default().rounded(4),
                ..Default::default()
            })
            .on_press_with(move || Message::OpenScore(Box::new(s.clone()))));
        }
        let list_panel = if boxed {
            container(scrollable(list).spacing(4).height(Length::Shrink)).max_height(300).padding(4).style(style::panel)
        } else {
            container(list)
        };

        // The player count covers every modifier, the list only runs without.
        let players = format!(
            "Top {} · {} {} on all modes",
            board.scores.len(),
            thousands(board.players as i64),
            if board.players == 1 { "player" } else { "players" }
        );
        let mut about = row![text(players).size(11).style(muted).width(Length::Fill)].align_y(Alignment::Center);
        if let Some(page) = &board.page {
            about = about.push(
                button(text("View on website ↗").size(11)).padding([2, 6]).style(style::subtle).on_press(Message::OpenUrl(page.clone())),
            );
        }
        column![about, list_panel].spacing(6).into()
    }

    /// Shows a score's card, and works out the chart's optimal score for it.
    pub fn open_score(&mut self, score: Score) -> Task<Message> {
        let sources = self.score_sources();
        self.show_score(score, Some(sources))
    }

    /// Shows the card of a score from a player's stats, and looks for its chart.
    pub fn open_players_score(&mut self, score: Score) -> Task<Message> {
        let id = score.score_id;
        let candidates = self.named_like(&score);
        let find = Task::perform(find_chart(score.clone(), candidates, self.thumb_px()), move |f| Message::ScoreChart(id, f));
        let show = self.show_score(score, None);
        Task::batch([show, find])
    }

    /// The library's charts with a score's song name (a few at most).
    pub fn named_like(&self, s: &Score) -> Vec<Arc<crate::library::LocalChart>> {
        let name = crate::strip_tags(&s.name);
        self.catalog.iter().filter(|c| crate::strip_tags(&c.name).eq_ignore_ascii_case(&name)).take(8).cloned().collect()
    }

    /// The open card's place on its leaderboard was looked up.
    pub fn score_place(&mut self, id: u64, place: Option<u32>) -> Task<Message> {
        match self.score_card.as_mut().filter(|c| c.score.score_id == id && place.is_some()) {
            Some(card) => {
                card.score.placement = place;
                self.draw_score()
            }
            None => Task::none(),
        }
    }

    /// The open card's chart was looked for: its cover, and the best score on it.
    pub fn score_chart(&mut self, id: u64, found: FoundChart) -> Task<Message> {
        let Some(card) = self.score_card.as_mut().filter(|c| c.score.score_id == id) else { return Task::none() };
        let sources = found.source.clone().into_iter().collect();
        card.chart = Some(Some(found));
        let find = card.find_optimal(sources);
        Task::batch([self.draw_score(), find])
    }

    /// Opens a score's card. `sources`: where to read its chart, or None while that's looked for.
    fn show_score(&mut self, mut score: Score, sources: Option<Vec<leaderboard::Source>>) -> Task<Message> {
        score.placement = None;
        let key = crate::optimal::key(&score);
        let optimal = match &key {
            Some(k) => self.optimal_scores.get(k).map_or(Optimal::Working, |o| Optimal::Found(*o)),
            None => Optimal::Unknown,
        };
        let chart = sources.is_none().then_some(None);
        let card = ScoreCard { score, picture: None, drawing: 0, drawn: 0, cover: None, optimal, chart, cancel: Arc::default(), note: None };
        let find = sources.map_or_else(Task::none, |s| card.find_optimal(s));
        // The place at the run's speed and modifiers: a leaderboard's list has every speed. (Runs that were never
        // submitted have no player number.)
        let s = &card.score;
        let place = if s.account_id > 0 && !s.track_hash.is_empty() {
            let id = s.score_id;
            Task::perform(crate::players::place_of(s.clone()), move |p| Message::ScorePlace(id, p))
        } else {
            Task::none()
        };
        self.score_card = Some(card);
        Task::batch([self.draw_score(), find, place])
    }

    /// Where to read the chart whose leaderboard is showing.
    fn score_sources(&self) -> Vec<leaderboard::Source> {
        let charts: Vec<&Chart> = if self.screen == crate::Screen::Watched {
            let local = self.watch_local.as_ref().map(|(_, c, _)| &**c);
            local.into_iter().chain(self.watch_chart.as_ref().and_then(|(_, c)| c.as_deref())).collect()
        } else {
            self.current_chart().into_iter().collect()
        };
        charts.into_iter().filter_map(|c| self.chart_source(c)).filter(leaderboard::Source::is_cheap).collect()
    }

    /// The cover of the chart whose leaderboard is showing, as far as it's loaded.
    fn score_cover(&self) -> Option<iced::widget::image::Handle> {
        let encore = |c: &Chart| match c.album_art_md5.as_ref().and_then(|m| self.art.get(m)) {
            Some(crate::Art::Ready { thumb, full }) => Some(full.as_ref().unwrap_or(thumb).clone()),
            _ => None,
        };
        if let Some(found) = self.score_card.as_ref().and_then(|c| c.chart.as_ref()) {
            return found.as_ref()?.art.clone();
        }
        match self.screen {
            crate::Screen::Library => self.lib_details.as_ref()?.art.clone(),
            crate::Screen::Watched => {
                // (Your copy may still be the last song's.)
                let (key, found) = self.watch_chart.as_ref()?;
                let own = self.watch_local.as_ref().filter(|(k, ..)| k == key).and_then(|(_, _, art)| art.clone());
                own.or_else(|| encore(found.as_deref()?))
            }
            _ => encore(self.current_chart()?),
        }
    }

    /// Keeps an optimal score, and adds it to the open card if it's that part's.
    pub fn optimal_found(&mut self, key: crate::optimal::Key, optimal: Option<i64>) -> Task<Message> {
        if let Some(o) = optimal {
            self.optimal_scores.insert(key.clone(), o);
        }
        let Some(card) = self.score_card.as_mut().filter(|c| crate::optimal::key(&c.score).as_ref() == Some(&key)) else { return Task::none() };
        card.optimal = optimal.map_or(Optimal::Unknown, Optimal::Found);
        self.draw_score()
    }

    /// Draws the open card again if its chart's cover has arrived since (or a sharper one).
    pub fn cover_loaded(&mut self) -> Task<Message> {
        let cover = self.score_cover().map(|c| c.id());
        if self.score_card.as_ref().is_some_and(|c| cover.is_some() && c.cover != cover) { self.draw_score() } else { Task::none() }
    }

    /// Draws the open card in the background, in the theme's colours.
    fn draw_score(&mut self) -> Task<Message> {
        let colors = crate::players::card_png::Colors::from_theme(&self.theme);
        let cover = self.score_cover();
        let Some(card) = &mut self.score_card else { return Task::none() };
        card.cover = cover.as_ref().map(|c| c.id());
        card.drawing += 1;
        let (id, n, s, o) = (card.score.score_id, card.drawing, card.score.clone(), card.optimal);
        let draw = move || {
            let art = score_card::Art {
                cover: cover.and_then(|c| pixels(&c)),
                crown: score_card::crown(&s, o).and_then(crate::ch_sprites::crown),
            };
            score_card::draw(&s, o, &art, colors).map(Arc::new)
        };
        Task::perform(async move { tokio::task::spawn_blocking(draw).await.ok().flatten() }, move |p| Message::ScoreDrawn(id, n, p))
    }

    pub fn save_score(&mut self) -> Task<Message> {
        let Some(card) = &mut self.score_card else { return Task::none() };
        let Some(Some((picture, _))) = &card.picture else { return Task::none() };
        card.note = None;
        let (id, picture, name) = (card.score.score_id, picture.clone(), score_card::file_name(&card.score));
        Task::perform(
            async move {
                let file = rfd::AsyncFileDialog::new().set_title("Save score card").set_file_name(name).add_filter("PNG image", &["png"]).save_file().await?;
                let path = file.path().to_path_buf();
                let p = path.clone();
                let saved = tokio::task::spawn_blocking(move || score_card::save(Arc::unwrap_or_clone(picture), &p)).await;
                let saved = saved.map_err(|e| e.to_string()).and_then(|r| r);
                Some(saved.map(|()| format!("Saved to {}", path.display())).map_err(|e| format!("Couldn't save it: {e}")))
            },
            move |r| Message::ScoreNote(id, r),
        )
    }

    /// Copies the open card's picture.
    pub fn copy_score(&mut self) -> Task<Message> {
        let Some(card) = &mut self.score_card else { return Task::none() };
        let Some(Some((picture, _))) = &card.picture else { return Task::none() };
        card.note = None;
        let (id, picture) = (card.score.score_id, picture.clone());
        Task::perform(
            async move {
                let r = tokio::task::spawn_blocking(move || score_card::copy(&picture)).await.map_err(|e| e.to_string()).and_then(|r| r);
                r.map(|()| "Copied".to_string()).map_err(|e| format!("Couldn't copy it: {e}"))
            },
            move |r| Message::ScoreNote(id, Some(r)),
        )
    }

    /// The open score's card over the dimmed page. Clicking beside it closes it, as Esc does.
    pub fn view_score(&self) -> Option<Element<'_, Message>> {
        let card = self.score_card.as_ref()?;
        // As wide as fits, with the buttons below.
        let width = (self.win.width - 80.0).min((self.win.height - 170.0) * score_card::W / score_card::H).clamp(320.0, 1100.0);
        let height = width * score_card::H / score_card::W;
        let picture: Element<'_, Message> = match &card.picture {
            Some(Some((_, handle))) => {
                let img = iced::widget::image(handle.clone()).width(width).height(height).filter_method(iced::widget::image::FilterMethod::Linear);
                iced::widget::mouse_area(img).on_right_press(Message::CopyScore).into()
            }
            Some(None) => iced::widget::center(text("Couldn't draw this score's card.").size(13)).width(width).height(height).into(),
            None => iced::widget::space().width(width).height(height).into(),
        };
        let note = match &card.note {
            Some(Ok(n)) => text(n).style(text::success),
            Some(Err(e)) => text(e).style(text::danger),
            None => text(""),
        };
        let ready = matches!(card.picture, Some(Some(_)));
        let buttons = row![
            note.size(12).width(Length::Fill),
        ]
        .push(crate::players::stats::link(&card.score).map(|u| button(text("Leaderboard page ↗").size(13)).padding([6, 14]).style(style::secondary).on_press(Message::OpenUrl(u))))
        .extend([
            button(text("Copy").size(13)).padding([6, 14]).style(style::secondary).on_press_maybe(ready.then_some(Message::CopyScore)).into(),
            button(text("Save as PNG").size(13)).padding([6, 14]).on_press_maybe(ready.then_some(Message::SaveScore)).into(),
            button(text("Close").size(13)).padding([6, 14]).style(style::secondary).on_press(Message::CloseScore).into(),
        ])
        .spacing(8)
        .align_y(Alignment::Center);
        let panel = container(column![picture, buttons].spacing(10).width(width)).padding(10).style(style::panel_solid);
        Some(iced::widget::opaque(
            iced::widget::mouse_area(
                container(iced::widget::opaque(panel))
                    .center(Length::Fill)
                    .style(|_: &Theme| container::Style { background: Some(Color::from_rgba8(0, 0, 0, 0.6).into()), ..Default::default() }),
            )
            .on_press(Message::CloseScore),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_refresh_keeps_the_scores() {
        let which = (Track { instrument: "guitar".into(), difficulty: "expert".into(), hashes: vec!["h".into()] }, false);
        let (mut boards, mut refreshes) = (HashMap::new(), HashMap::new());
        let board = |players| leaderboard::Board { players, ..Default::default() };
        // Nothing to keep yet: the reason takes the scores' place, until it works.
        keep_board(&mut boards, &mut refreshes, which.clone(), Err("offline".into()));
        assert!(boards[&which].is_err() && refreshes.is_empty());
        refreshes.insert(which.clone(), None);
        keep_board(&mut boards, &mut refreshes, which.clone(), Ok(board(1)));
        assert_eq!((boards[&which].as_ref().unwrap().players, refreshes.len()), (1, 0));
        refreshes.insert(which.clone(), None);
        keep_board(&mut boards, &mut refreshes, which.clone(), Err("offline".into()));
        assert_eq!((boards[&which].as_ref().unwrap().players, refreshes[&which].as_deref()), (1, Some("offline")));
        keep_board(&mut boards, &mut refreshes, which.clone(), Ok(board(2)));
        assert_eq!((boards[&which].as_ref().unwrap().players, refreshes.len()), (2, 0));
    }

    #[test]
    fn thousands() {
        assert_eq!(super::thousands(426378), "426,378");
        assert_eq!(super::thousands(1_000), "1,000");
        assert_eq!(super::thousands(999), "999");
        assert_eq!(super::thousands(0), "0");
    }
}
