//! The "Local scores" tab of an open library chart: the plays of it made on this computer, best
//! first. The ones with a date are Truss's kept plays (`sections`); the game's own best scores
//! (`local_scores`) fill in what was played before those.

use crate::scores::Best;
use crate::sections::Play;
use crate::{App, Message, style};
use iced::widget::{column, container, row, text};
use iced::{Alignment, Element, Length};
use std::collections::HashSet;

/// An instrument and difficulty, as the leaderboards name them ("guitar", "expert").
pub type Part = (String, String);

#[derive(Debug, Clone, PartialEq)]
struct Line {
    part: Part,
    /// When it was played, and by whom, if that's known.
    when: Option<String>,
    who: String,
    speed: u32,
    score: i64,
    stars: u8,
    fc: bool,
    pfc: bool,
    accuracy: String,
}

fn part(instrument: &str, difficulty: &str) -> Part {
    let key = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    (key(instrument), key(difficulty))
}

/// The scores on this computer, highest first. `plays` are newest first.
fn lines(plays: &[Play], bests: &[Best]) -> Vec<Line> {
    let mut out: Vec<Line> = plays
        .iter()
        .filter_map(|p| {
            let o = p.outcome.as_ref()?;
            Some(Line {
                part: part(&p.instrument, &p.difficulty),
                when: Some(p.when()),
                who: p.who.clone(),
                speed: p.speed,
                score: o.score,
                stars: o.stars,
                fc: o.fc,
                pfc: o.pfc,
                accuracy: p.accuracy(),
            })
        })
        .collect();
    // An older copy of the game's file can have the same best again, without the bonus that
    // newer versions add: the higher one is that play.
    let mut bests: Vec<&Best> = bests.iter().collect();
    bests.sort_by_key(|b| std::cmp::Reverse(b.total_score));
    let mut seen = HashSet::new();
    for b in bests {
        let part = part(&b.instrument, &b.difficulty);
        let score = b.total_score as i64;
        let dated = out.iter().any(|l| l.part == part && l.speed == b.speed && l.score == score);
        if seen.insert((part.clone(), b.speed, b.file_score)) && !dated {
            out.push(Line {
                part,
                when: None,
                who: String::new(),
                speed: b.speed,
                score,
                stars: b.stars,
                fc: b.is_fc,
                pfc: b.is_pfc,
                accuracy: b.accuracy.clone(),
            });
        }
    }
    out.sort_by_key(|l| std::cmp::Reverse(l.score));
    out
}

impl App {
    pub fn local_board_view<'a>(&'a self, d: &'a crate::LibDetails) -> Element<'a, Message> {
        let muted = style::muted_text;
        let plays = d.notes_md5.as_ref().and_then(|m| self.section_plays.get(m)).map_or(&[][..], Vec::as_slice);
        let bests = d.hash.as_ref().and_then(|h| self.local_scores.as_ref()?.get(h)).map_or(&[][..], |c| c.best.as_slice());
        let lines = lines(plays, bests);
        // The parts played, and which is showing: the one picked, or the last one played.
        let mut parts: Vec<&Part> = Vec::new();
        for l in &lines {
            if !parts.contains(&&l.part) {
                parts.push(&l.part);
            }
        }
        let last = plays.iter().find(|p| p.outcome.is_some()).map(|p| part(&p.instrument, &p.difficulty));
        let Some(now) = self.local_part.as_ref().filter(|p| parts.contains(p)).or(last.as_ref()).or(parts.first().copied()).cloned() else {
            return text("No scores on this computer yet").size(12).style(muted).into();
        };
        let mut col = column![].spacing(8);
        if parts.len() > 1 {
            let tabs = parts.iter().map(|p| {
                let label = format!("{} {}", crate::leaderboard::instrument_label(&p.0), crate::leaderboard::difficulty_label(&p.1));
                style::tab(label, **p == now, 12, Message::LocalPart((*p).clone()))
            });
            col = col.push(row(tabs).spacing(14).wrap());
        }
        let names: HashSet<&str> = lines.iter().map(|l| l.who.as_str()).filter(|w| !w.is_empty()).collect();
        let right = Alignment::End;
        let rows = lines.iter().filter(|l| l.part == now).enumerate().map(|(i, l)| {
            let mut what = row![text(l.when.clone().unwrap_or_else(|| "—".into())).size(12)].spacing(8).align_y(Alignment::Center);
            if names.len() > 1 {
                what = what.push(text(l.who.clone()).size(12).style(muted));
            }
            if l.speed != 100 {
                what = what.push(text(format!("{}%", l.speed)).size(11).style(muted));
            }
            row![
                text(format!("{}.", i + 1)).size(12).width(24).style(muted),
                container(what).width(Length::Fill).clip(true),
                container(crate::leaderboard_ui::combo_badge(l.fc, l.pfc)).width(34).center_x(34),
                text(format!("★{}", l.stars)).size(12).width(30).align_x(right).style(muted),
                text(format!("{}%", l.accuracy)).size(12).width(48).align_x(right).style(muted),
                text(crate::leaderboard_ui::thousands(l.score)).size(12).width(72).align_x(right),
            ]
            .spacing(4)
            .align_y(Alignment::Center)
            .padding(iced::Padding { top: 3.0, bottom: 3.0, left: 4.0, right: 10.0 })
            .into()
        });
        col.push(column(rows).spacing(2)).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sections::{Outcome, Section};

    #[test]
    fn a_best_score_is_listed_once() {
        let play = |at: &str, score, hit| Play {
            chart: "AB".into(),
            at: at.into(),
            player: 0,
            who: "nick".into(),
            replay: false,
            instrument: "Guitar".into(),
            difficulty: "Expert".into(),
            speed: 100,
            sections: vec![Section { name: "Intro".into(), hit, notes: 1000 }],
            outcome: (score > 0).then_some(Outcome { score, stars: 6, fc: false, pfc: false }),
        };
        let best = |instrument: &str, total_score, file_score| Best {
            instrument: instrument.into(),
            difficulty: "expert".into(),
            speed: 100,
            total_score,
            file_score,
            accuracy: "98".into(),
            ..Default::default()
        };
        // Newest first, one of them without a score.
        let plays = [play("2026-12-03T10:00:00Z", 900, 989), play("2026-12-02T10:00:00Z", 0, 5), play("2026-12-01T10:00:00Z", 1000, 999)];
        // The 1,000 is a play's; the 700 is in the older file too, without its bonus.
        let bests = [best("guitar", 1000, 990), best("guitar", 700, 650), best("guitar", 650, 650), best("bass", 1000, 990)];
        let got = lines(&plays, &bests);
        let short: Vec<_> = got.iter().map(|l| (l.part.0.as_str(), l.score, l.when.is_some(), l.accuracy.as_str())).collect();
        assert_eq!(short, [("guitar", 1000, true, "99.9"), ("bass", 1000, false, "98"), ("guitar", 900, true, "98.9"), ("guitar", 700, false, "98")]);
        assert!(lines(&[], &[]).is_empty());
    }
}
