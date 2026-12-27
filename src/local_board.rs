//! The "Local scores" tab of an open library chart: every run of it Truss can find, best first,
//! each with its card. The server lists all the runs you've submitted, not just the best; the
//! kept plays (`sections`) add those that weren't, and the game's own best scores
//! (`local_scores`) what was played before either.

use crate::players::score_card::{NO_POINTS, UNKNOWN};
use crate::scores::Best;
use crate::sections::Play;
use crate::{App, Message, style};
use iced::widget::{button, column, container, row, text};
use iced::{Alignment, Border, Element, Length, Task, Theme};
use open_chl_api::Score;
use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// An instrument and difficulty, as the leaderboards name them ("guitar", "expert").
pub type Part = (String, String);

/// Your submitted runs of songs with a name, and when they were asked for.
pub struct Runs {
    asked: Instant,
    /// None while they load.
    found: Option<Result<Arc<Vec<Score>>, String>>,
}

/// They're asked for again when a chart is opened this long after.
const FRESH: Duration = Duration::from_secs(600);
/// Pages of 50 read for one name, at most (short names match many songs).
const PAGES: u32 = 4;

/// Every run an account has submitted on songs with this name.
async fn fetch(account: u64, name: String) -> Result<Vec<Score>, String> {
    let q = open_chl_api::AccountScoresQuery { search: Some(name), ..Default::default() };
    crate::leaderboard::ch_api().account_scores_all(account, &q, PAGES).await
}

fn part(instrument: &str, difficulty: &str) -> Part {
    let key = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    (key(instrument), key(difficulty))
}

fn part_of(s: &Score) -> Part {
    part(&s.instrument, &s.difficulty)
}

fn minutes_apart(a: &str, b: &str) -> Option<i64> {
    let t = |s| chrono::DateTime::parse_from_rfc3339(s).ok();
    Some((t(a)? - t(b)?).num_minutes().abs())
}

/// A number for a run the server gave none (theirs are far smaller).
fn own_id(s: &Score) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    (&s.created_at, &s.instrument, &s.difficulty, s.speed, s.total_score, &s.username).hash(&mut h);
    h.finish() | 1 << 63
}

/// A kept play as the server would list it. None when its score wasn't kept.
fn from_play(p: &Play) -> Option<Score> {
    let o = p.outcome.as_ref()?;
    let (instrument, difficulty) = part(&p.instrument, &p.difficulty);
    let mut s = Score {
        created_at: p.at.clone(),
        username: p.who.clone(),
        speed: p.speed,
        total_score: o.score,
        stars: o.stars,
        is_fc: o.fc,
        is_pfc: o.pfc,
        accuracy: Some(p.accuracy()),
        notes_hit: p.notes() - p.missed(),
        note_count: p.notes(),
        ..unknown(instrument, difficulty)
    };
    if let Some(d) = &o.detail {
        s.solo_score = d.solo;
        s.note_score = d.notes;
        s.sustain_score = d.sustains;
        s.combo_score = d.combo;
        s.sp_score = d.sp;
        s.ghost_score = d.clean;
        (s.sp_phrases_hit, s.sp_phrase_count) = d.phrases;
        s.max_combo = d.streak;
        s.excess_hits = d.excess;
        s.ghost_inputs = d.ghost_inputs.unwrap_or(UNKNOWN);
        s.squeezes = d.squeezes.unwrap_or(UNKNOWN);
        (s.ghosts_hit, s.ghost_note_count) = d.ghosts;
        (s.accents_hit, s.accent_note_count) = d.accents;
        s.controller_type = d.controller.clone();
        s.modifiers = d.modifiers.clone();
        s.failed_in_run = d.failed;
    }
    s.score_id = own_id(&s);
    Some(s)
}

/// A run of which only the result is known.
fn unknown(instrument: String, difficulty: String) -> Score {
    Score {
        instrument,
        difficulty,
        solo_score: NO_POINTS,
        note_score: NO_POINTS,
        sustain_score: NO_POINTS,
        combo_score: NO_POINTS,
        sp_score: NO_POINTS,
        ghost_score: NO_POINTS,
        notes_hit: UNKNOWN,
        max_combo: UNKNOWN,
        sp_phrases_hit: UNKNOWN,
        excess_hits: UNKNOWN,
        ghost_inputs: UNKNOWN,
        squeezes: UNKNOWN,
        ghosts_hit: UNKNOWN,
        accents_hit: UNKNOWN,
        ..Default::default()
    }
}

fn from_best(b: &Best) -> Score {
    let (instrument, difficulty) = part(&b.instrument, &b.difficulty);
    let mut s = Score {
        speed: b.speed,
        total_score: b.total_score as i64,
        stars: b.stars,
        is_fc: b.is_fc,
        is_pfc: b.is_pfc,
        accuracy: Some(b.accuracy.clone()),
        ..unknown(instrument, difficulty)
    };
    s.score_id = own_id(&s);
    s
}

/// The runs of a chart, highest score first, each once. `runs` are the server's, `plays` the
/// kept ones, and `bests` the game's own; `online` (your bests on the server) dates those when
/// the runs couldn't be read.
fn all(runs: Vec<Score>, plays: &[Play], bests: &[Best], online: &[Best]) -> Vec<Score> {
    let same = |a: &Score, b: &Score| (part_of(a), a.speed, a.total_score) == (part_of(b), b.speed, b.total_score);
    let mut out = runs;
    for s in plays.iter().filter_map(from_play) {
        // (The server's time is when it arrived, a little later.)
        if !out.iter().any(|o| same(o, &s) && minutes_apart(&o.created_at, &s.created_at).is_none_or(|m| m < 10)) {
            out.push(s);
        }
    }
    // An older copy of the game's file can have the same best again, without the bonus that
    // newer versions add: the higher one is that play.
    let mut bests: Vec<&Best> = bests.iter().collect();
    bests.sort_by_key(|b| std::cmp::Reverse(b.total_score));
    let mut seen = HashSet::new();
    for b in bests {
        let mut s = from_best(b);
        if !seen.insert((part_of(&s), b.speed, b.file_score)) || out.iter().any(|o| same(o, &s)) {
            continue;
        }
        if let Some(web) = online.iter().map(|o| (o, from_best(o))).find(|(_, o)| same(o, &s)).map(|(o, _)| o) {
            s.created_at = web.played_at.clone();
            s.accuracy = Some(web.accuracy.clone()).filter(|a| !a.is_empty()).or(s.accuracy);
            s.score_id = own_id(&s);
        }
        out.push(s);
    }
    out.sort_by_key(|s| std::cmp::Reverse(s.total_score));
    out
}

impl App {
    /// Asks for your runs of the open library chart, if its Local scores are showing.
    pub fn load_runs(&mut self) -> Task<Message> {
        if self.screen != crate::Screen::Library || self.lib_tab != crate::LibTab::Local {
            return Task::none();
        }
        let name = self.lib_details.as_ref().and_then(|d| d.chart.as_ref()?.name.clone()).filter(|n| !n.trim().is_empty());
        let (Some(name), Some(account)) = (name, self.score_account()) else { return Task::none() };
        let key = (account, name.clone());
        if self.my_runs.get(&key).is_some_and(|r| r.asked.elapsed() < FRESH && !matches!(r.found, Some(Err(_)))) {
            return Task::none();
        }
        // What was found before stays until then.
        let found = self.my_runs.remove(&key).and_then(|r| r.found).filter(Result::is_ok);
        self.my_runs.insert(key.clone(), Runs { asked: Instant::now(), found });
        Task::perform(fetch(account, name), move |r| Message::RunsLoaded(key.clone(), r.map(Arc::new)))
    }

    pub fn runs_loaded(&mut self, key: (u64, String), r: Result<Arc<Vec<Score>>, String>) {
        if let Some(runs) = self.my_runs.get_mut(&key)
            && (r.is_ok() || runs.found.is_none())
        {
            runs.found = Some(r);
        }
    }

    pub fn local_board_view<'a>(&'a self, d: &'a crate::LibDetails) -> Element<'a, Message> {
        let muted = style::muted_text;
        let Some(c) = d.chart.as_deref() else { return text("").into() };
        let plays = d.notes_md5.as_ref().and_then(|m| self.section_plays.get(m)).map_or(&[][..], Vec::as_slice);
        let bests = d.hash.as_ref().and_then(|h| self.local_scores.as_ref()?.get(h)).map_or(&[][..], |c| c.best.as_slice());
        let named = |s: &Option<String>| s.clone().unwrap_or_default();
        let key = crate::scores::key(&named(&c.artist), &named(&c.name), &named(&c.charter));
        let online = self.my_scores.as_ref().map(|s| s.of(&key)).unwrap_or_default();
        let runs = self.score_account().and_then(|a| self.my_runs.get(&(a, named(&c.name))));
        // This very chart's (by its notes, or by name while those are being read).
        let tracks = crate::leaderboard::tracks(c, self.computed_hashes(c));
        let hash_of = |s: &Score| s.track_hash.trim_end_matches('=').to_string();
        let ours = |s: &Score| match tracks.is_empty() {
            true => crate::scores::key(&s.artist, &s.name, &s.charter) == key,
            false => tracks.iter().any(|t| t.hashes.contains(&hash_of(s))),
        };
        let submitted = match runs.and_then(|r| r.found.as_ref()) {
            Some(Ok(all)) => all.iter().filter(|s| ours(s)).cloned().collect(),
            _ => Vec::new(),
        };
        let scores = all(submitted, plays, bests, online);

        // The parts played, and which is showing: the one picked, or the last one played.
        let mut parts: Vec<Part> = Vec::new();
        for s in &scores {
            let p = part_of(s);
            if !parts.contains(&p) {
                parts.push(p);
            }
        }
        let last = scores.iter().max_by_key(|s| chrono::DateTime::parse_from_rfc3339(&s.created_at).ok()).map(part_of);
        let Some(now) = self.local_part.clone().filter(|p| parts.contains(p)).or(last) else {
            let what = match runs.map(|r| &r.found) {
                Some(None) => "Loading scores…",
                _ => "No scores yet",
            };
            return text(what).size(12).style(muted).into();
        };
        let mut col = column![].spacing(8);
        if parts.len() > 1 {
            let tabs = parts.iter().map(|p| {
                let label = format!("{} {}", crate::leaderboard::instrument_label(&p.0), crate::leaderboard::difficulty_label(&p.1));
                style::tab(label, *p == now, 12, Message::LocalPart(p.clone()))
            });
            col = col.push(row(tabs).spacing(14).wrap());
        }
        let names: HashSet<String> = scores.iter().map(|s| s.username.clone()).filter(|w| !w.is_empty()).collect();
        let right = Alignment::End;
        let track = tracks.iter().find(|t| (&t.instrument, &t.difficulty) == (&now.0, &now.1)).and_then(|t| t.hashes.first().cloned());
        let rows = scores.into_iter().filter(|s| part_of(s) == now).enumerate().map(|(i, mut s)| {
            let mut what = row![match crate::sections::when(&s.created_at) {
                Some(w) => text(w).size(12),
                None => text("No date").size(12).style(muted),
            }]
            .spacing(8)
            .align_y(Alignment::Center);
            if names.len() > 1 {
                what = what.push(text(s.username.clone()).size(12).style(muted));
            }
            if s.speed != 100 {
                what = what.push(crate::leaderboard_ui::speed_tag(s.speed));
            }
            let accuracy = s.accuracy.as_deref().map(|a| format!("{}%", a.trim_end_matches(".0"))).unwrap_or_default();
            let line = row![
                text(format!("{}.", i + 1)).size(12).width(24).style(muted),
                container(what).width(Length::Fill).clip(true),
                container(crate::leaderboard_ui::combo_badge(s.is_fc, s.is_pfc)).width(34).center_x(34),
                text(format!("★{}", s.stars)).size(12).width(30).align_x(right).style(muted),
                text(accuracy).size(12).width(48).align_x(right).style(muted),
                text(crate::leaderboard_ui::thousands(s.total_score)).size(12).width(72).align_x(right),
            ]
            .spacing(4)
            .align_y(Alignment::Center)
            .padding(iced::Padding { top: 3.0, bottom: 3.0, left: 4.0, right: 10.0 });
            // What the card needs from the chart, for a run that isn't the server's.
            if s.track_hash.is_empty() {
                (s.name, s.artist, s.charter) = (named(&c.name), named(&c.artist), named(&c.charter));
                if s.username.is_empty() {
                    s.username = self.own_name();
                }
                // Without the modifiers it isn't known what the most points are.
                if !s.controller_type.is_empty() {
                    s.track_hash = track.clone().unwrap_or_default();
                }
            }
            button(line)
                .padding(0)
                .style(|t: &Theme, st| button::Style {
                    background: matches!(st, button::Status::Hovered | button::Status::Pressed).then(|| style::fg(t).scale_alpha(0.08).into()),
                    text_color: style::fg(t),
                    border: Border::default().rounded(4),
                    ..Default::default()
                })
                .on_press(Message::OpenScore(Box::new(s)))
                .into()
        });
        col.push(column(rows).spacing(2)).into()
    }

    /// Your name on the server, for runs that don't say whose they were.
    fn own_name(&self) -> String {
        let id = self.score_account();
        self.settings.ch_accounts.iter().find(|a| Some(a.0) == id).map(|a| a.1.clone()).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sections::{Detail, Outcome, Section};

    fn play(at: &str, score: i64, hit: u32) -> Play {
        Play {
            chart: "AB".into(),
            at: at.into(),
            player: 0,
            who: "nick".into(),
            replay: false,
            instrument: "Guitar".into(),
            difficulty: "Expert".into(),
            speed: 100,
            sections: vec![Section { name: "Intro".into(), hit, notes: 1000 }],
            outcome: (score > 0).then_some(Outcome { score, stars: 6, fc: hit == 1000, pfc: false, detail: None }),
            missed_ticks: None,
            sp: None,
            squeezed: None,
            alone: false,
        }
    }

    fn best(instrument: &str, total_score: u64, file_score: u64) -> Best {
        Best { instrument: instrument.into(), difficulty: "expert".into(), speed: 100, total_score, file_score, accuracy: "98".into(), ..Default::default() }
    }

    fn run(at: &str, total_score: i64, is_fc: bool) -> Score {
        Score { score_id: 5, created_at: at.into(), instrument: "guitar".into(), difficulty: "expert".into(), speed: 100, total_score, is_fc, ..Default::default() }
    }

    #[test]
    fn every_run_is_listed_once() {
        // A full combo that scored less than the best, and one played again with the same score.
        let runs = vec![run("2026-12-03T10:00:08Z", 1000, false), run("2026-12-01T10:00:00Z", 950, true)];
        let plays = [play("2026-12-03T10:00:00Z", 1000, 999), play("2026-12-02T10:00:00Z", 950, 1000), play("2026-12-01T09:00:00Z", 0, 5)];
        // The 700 is in the older file too, without its bonus.
        let bests = [best("guitar", 1000, 990), best("guitar", 700, 650), best("guitar", 650, 650), best("bass", 1000, 990)];
        let got = all(runs, &plays, &bests, &[]);
        let short: Vec<_> = got.iter().map(|s| (s.instrument.as_str(), s.total_score, s.is_fc, s.score_id == 5, !s.created_at.is_empty())).collect();
        assert_eq!(
            short,
            [("guitar", 1000, false, true, true), ("bass", 1000, false, false, false), ("guitar", 950, true, true, true), ("guitar", 950, true, false, true), ("guitar", 700, false, false, false)]
        );
        let ids: HashSet<u64> = got.iter().map(|s| s.score_id).collect();
        assert_eq!(ids.len(), 4, "only the server's two share theirs here");
        // Your bests on the server date the ones the game kept.
        let web = [Best { played_at: "2026-12-21T05:17:51.880Z".into(), accuracy: "98.5".into(), ..best("guitar", 700, 0) }];
        let got = all(Vec::new(), &[], &[best("guitar", 700, 690), best("guitar", 650, 650)], &web);
        assert_eq!(got.iter().map(|s| (s.created_at.is_empty(), s.accuracy.as_deref().unwrap())).collect::<Vec<_>>(), [(false, "98.5"), (true, "98")]);
    }

    #[test]
    fn a_play_has_what_its_card_shows() {
        let mut p = play("2026-12-03T10:00:00Z", 1000, 999);
        let s = from_play(&p).unwrap();
        assert_eq!((s.notes_hit, s.note_count, s.max_combo, s.note_score), (999, 1000, UNKNOWN, NO_POINTS));
        p.outcome.as_mut().unwrap().detail = Some(Detail { notes: 500, streak: 700, phrases: (3, 4), squeezes: Some(2), controller: "5Fret".into(), ..Default::default() });
        let s = from_play(&p).unwrap();
        assert_eq!((s.note_score, s.max_combo, s.sp_phrases_hit, s.sp_phrase_count, s.squeezes, s.ghost_inputs), (500, 700, 3, 4, 2, UNKNOWN));
        assert_eq!((s.accuracy.as_deref(), s.controller_type.as_str(), s.username.as_str()), (Some("99.9"), "5Fret", "nick"));
    }
}
