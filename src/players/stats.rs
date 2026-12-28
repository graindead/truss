//! Turns a player's best runs into the numbers the page shows (ported from Truss Stats).
//!
//! Everything here is about the best-scoring run per chart, not every attempt, and the page says
//! so. Comparisons against Fretwork ratings use only normal-speed, unmodified Expert runs that
//! matched a rating; nothing unmatched is treated as easy.

use super::fetch::Player;
use super::ratings::{INSTRUMENTS, Match, Miss, Ratings, is_hidden, rated_instrument, strip_tags};
use open_chl_api::Score;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};

/// Runs each side of a comparison of recent form needs before it's made.
pub const MIN_GROUP: usize = 15;
const NEAR_FC: u32 = 5;
/// Modifiers that don't make the notes easier: a run with these can still be a "hardest FC".
const NOT_EASIER: [&str; 6] = ["mirrorMode", "lightsOut", "precisionMode", "brutalMode", "deadlyDynamics", "noFretGhosting"];

struct Run<'a> {
    s: &'a Score,
    /// Accuracy in percent: the server's, or worked out from the notes.
    acc: Option<f64>,
    rating: Option<Match>,
    /// How hard the run was, at the speed it was played: Fretwork's score, its tier, and the
    /// share of rated charts on the instrument that are easier.
    d: f64,
    tier: u32,
    pct: f64,
}

impl Run<'_> {
    /// Played as charted: comparable with the rating.
    fn plain(&self) -> bool {
        self.s.speed == 100 && self.s.modifiers.is_empty() && !self.s.failed_in_run
    }

    /// At least as hard as charted.
    fn at_least(&self) -> bool {
        self.s.speed >= 100 && !self.s.failed_in_run && self.s.modifiers.iter().all(|m| NOT_EASIER.contains(&m.as_str()))
    }

    fn missed(&self) -> u32 {
        self.s.note_count.saturating_sub(self.s.notes_hit)
    }

    fn row(&self) -> Value {
        let s = self.s;
        let text = shown_name;
        json!({
            "name": text(&s.name), "artist": text(&s.artist), "charter": text(&s.charter),
            "instrument": s.instrument, "difficulty": s.difficulty,
            "accuracy": self.acc, "missed": self.missed(), "notes": s.note_count, "excess": s.excess_hits,
            "speed": s.speed, "modifiers": s.modifiers, "stars": s.stars, "score": s.total_score, "fc": s.is_fc,
            "time": (s.duration > 0).then(|| run_ms(s)),
            "failed": s.failed_in_run, "date": s.created_at.get(..10).unwrap_or(""),
            "tier": self.rating.map(|_| self.tier), "d": self.rating.map(|_| self.d),
            // The chart's own tier, when it was played at another speed.
            "chartTier": self.rating.filter(|_| s.speed != 100).map(|m| m.rating.tier),
            "harderThan": self.rating.map(|_| self.pct), "byHash": self.rating.map(|m| m.by_hash),
            "url": link(s), "id": s.score_id,
        })
    }
}

/// The song's leaderboard page, when every part of the address is well formed.
pub fn link(s: &Score) -> Option<String> {
    let hash_ok = s.song_hash.len() == 43 && s.song_hash.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    (hash_ok && open_chl_api::INSTRUMENTS.contains(&s.instrument.as_str()) && open_chl_api::DIFFICULTIES.contains(&s.difficulty.as_str()))
        .then(|| open_chl_api::site::song_page(&s.song_hash, &s.instrument, &s.difficulty, s.speed, "score"))
}

/// How long a run took (ms): the server gives the song's length at normal speed.
pub(super) fn run_ms(s: &Score) -> u64 {
    s.duration * 100 / u64::from(s.speed.max(1))
}

/// A song's name, artist or charter as shown: no tags, and nothing when it's hidden.
pub(super) fn shown_name(t: &str) -> String {
    if is_hidden(t) { String::new() } else { strip_tags(t) }
}

pub fn accuracy(s: &Score) -> Option<f64> {
    s.accuracy
        .as_deref()
        .and_then(|a| a.parse::<f64>().ok())
        .filter(|a| a.is_finite())
        .or_else(|| (s.note_count > 0).then(|| 100.0 * f64::from(s.notes_hit) / f64::from(s.note_count)))
        .map(|a| a.clamp(0.0, 100.0))
}

pub fn mean(v: &[f64]) -> Option<f64> {
    (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
}

/// Simple and note-weighted averages, full combos and the rest for a set of runs.
fn summary<'a, 'b: 'a>(runs: impl Iterator<Item = &'a Run<'b>>) -> Value {
    let runs: Vec<&Run> = runs.collect();
    let accs: Vec<f64> = runs.iter().filter_map(|r| r.acc).collect();
    let (hit, notes) = runs
        .iter()
        .filter(|r| r.s.note_count > 0)
        .fold((0u64, 0u64), |(h, n), r| (h + u64::from(r.s.notes_hit.min(r.s.note_count)), n + u64::from(r.s.note_count)));
    let fcs = runs.iter().filter(|r| r.s.is_fc).count();
    json!({
        "charts": runs.len(), "withAccuracy": accs.len(), "simple": mean(&accs),
        "weighted": (notes > 0).then(|| 100.0 * hit as f64 / notes as f64),
        "fcs": fcs, "fcRate": (!runs.is_empty()).then(|| 100.0 * fcs as f64 / runs.len() as f64),
        // Charts full-comboed before, whose best-scoring run isn't itself one.
        "earlierFcs": runs.iter().filter(|r| !r.s.is_fc && r.s.has_previous_fc).count(),
    })
}

/// The accuracy expected at difficulty `x`, from the player's own other runs `(x, accuracy)`:
/// a kernel-weighted average that leaves run `skip` out.
pub fn expected(points: &[(f64, f64)], x: f64, width: f64, skip: usize) -> Option<f64> {
    let (mut sum, mut weight) = (0.0, 0.0);
    for (i, (px, acc)) in points.iter().enumerate() {
        if i != skip {
            let w = (-0.5 * ((px - x) / width).powi(2)).exp();
            sum += w * acc;
            weight += w;
        }
    }
    // Fewer than about five comparable runs: nothing to expect.
    (weight >= 5.0).then(|| sum / weight)
}

/// Per instrument: accuracy by Fretwork tier, comfort zone and wall.
fn tiers(runs: &[Run]) -> Value {
    let mut out: Vec<Value> = Vec::new();
    for inst in 0..INSTRUMENTS.len() as u8 {
        let mut by: BTreeMap<u8, Vec<&Run>> = BTreeMap::new();
        for r in runs.iter().filter(|r| r.plain() && r.acc.is_some()) {
            if let Some(m) = r.rating.filter(|m| m.rating.instrument == inst) {
                by.entry(m.rating.tier).or_default().push(r);
            }
        }
        if by.is_empty() {
            continue;
        }
        let avg = |v: &Vec<&Run>| mean(&v.iter().filter_map(|r| r.acc).collect::<Vec<_>>()).unwrap_or(0.0);
        let comfort = by.iter().rfind(|(_, v)| v.len() >= 5 && avg(v) >= 95.0).map(|(t, _)| *t);
        let wall = by.iter().find(|(t, v)| v.len() >= 5 && avg(v) < 90.0 && comfort.is_none_or(|c| **t > c)).map(|(t, _)| *t);
        let fc = by.iter().rfind(|(_, v)| v.len() >= 5 && v.iter().filter(|r| r.s.is_fc).count() * 4 >= v.len()).map(|(t, _)| *t);
        out.push(json!({
            "instrument": INSTRUMENTS[inst as usize], "comfort": comfort, "wall": wall, "fcZone": fc,
            "tiers": by.iter().map(|(t, v)| json!({
                "tier": t, "count": v.len(), "accuracy": avg(v), "fcs": v.iter().filter(|r| r.s.is_fc).count(),
            })).collect::<Vec<_>>(),
        }));
    }
    out.sort_by_key(|v| std::cmp::Reverse(v["tiers"].as_array().unwrap().iter().map(|t| t["count"].as_u64().unwrap()).sum::<u64>()));
    json!(out)
}

/// When the standing best runs were set: accuracy and difficulty by month, and the newest
/// against the ones before.
fn form(runs: &[Run]) -> Value {
    let mut months: BTreeMap<String, Vec<&Run>> = BTreeMap::new();
    let mut plain: Vec<(&Run, f64)> = Vec::new();
    for r in runs.iter().filter(|r| r.s.created_at.len() >= 10) {
        if let Some(a) = r.acc {
            months.entry(r.s.created_at[..].chars().take(7).collect()).or_default().push(r);
            if r.plain() && r.rating.is_some() {
                plain.push((r, a));
            }
        }
    }
    // Difficulty-adjusted: against the player's own runs at the same difficulty.
    plain.sort_by(|a, b| b.0.s.created_at.cmp(&a.0.s.created_at));
    let xy: Vec<(f64, f64)> = plain.iter().map(|(r, a)| (r.pct, *a)).collect();
    let diffs: Vec<Option<f64>> = plain.iter().enumerate().map(|(i, (r, a))| expected(&xy, r.pct, 7.0, i).map(|e| a - e)).collect();
    let recent: Vec<f64> = diffs.iter().take(30).flatten().copied().collect();
    let before: Vec<f64> = diffs.iter().skip(30).flatten().copied().collect();
    let change = (recent.len() >= MIN_GROUP && before.len() >= MIN_GROUP).then(|| {
        let (r, b) = (mean(&recent).unwrap(), mean(&before).unwrap());
        let var = |v: &[f64], m: f64| v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (v.len() - 1) as f64 / v.len() as f64;
        let se = (var(&recent, r) + var(&before, b)).sqrt();
        json!({ "change": r - b, "recent": recent.len(), "before": before.len(), "clear": (r - b).abs() > 2.0 * se })
    });
    json!({
        "months": months.iter().map(|(m, v)| json!({
            "month": m, "count": v.len(), "accuracy": mean(&v.iter().filter_map(|r| r.acc).collect::<Vec<_>>()),
            "fcs": v.iter().filter(|r| r.s.is_fc).count(),
        })).collect::<Vec<_>>(),
        "recent": change,
    })
}

/// Truss Rating per instrument (see skill.rs), best instrument first, with each one's top runs.
fn skill(runs: &[Run]) -> Value {
    let mut by: BTreeMap<&str, Vec<(f64, &Run)>> = BTreeMap::new();
    for r in runs.iter().filter(|r| r.at_least()) {
        if let (Some(m), Some(acc)) = (r.rating, r.acc) {
            let drums = INSTRUMENTS.get(m.rating.instrument as usize) == Some(&"drums");
            // Sped up past the cap, the chart counts as played at the cap.
            let d = crate::fretwork::d_at_speed_for(m.rating.d, r.s.speed.min(super::skill::SPEED_CAP), f64::from(m.rating.length_ms));
            let p = super::skill::points(super::skill::Play {
                // Plus how much harder or easier its notes make it (v12; 0 for charts without one).
                level: crate::fretwork::level_for(drums, d) + m.rating.shift,
                notes: r.s.note_count,
                // A full combo has none, whatever the counts say.
                misses: if r.s.is_fc { 0 } else { r.missed() + r.s.excess_hits },
                accuracy: acc,
                precision: r.s.modifiers.iter().any(|m| m == "precisionMode"),
            });
            by.entry(&r.s.instrument).or_default().push((p, r));
        }
    }
    let mut instruments: Vec<(f64, Value)> = by
        .into_iter()
        .map(|(i, mut v)| {
            v.sort_by(|a, b| b.0.total_cmp(&a.0));
            let total = super::skill::total(v.iter().map(|(p, _)| *p));
            let top: Vec<Value> = v
                .iter()
                .take(10)
                .map(|(p, r)| {
                    let mut row = r.row();
                    row["points"] = json!(p);
                    row
                })
                .collect();
            (total, json!({ "instrument": i, "total": total, "runs": v.len(), "top": top }))
        })
        .collect();
    instruments.sort_by(|a, b| b.0.total_cmp(&a.0));
    let best = instruments.first().filter(|(t, _)| *t > 0.0);
    json!({
        "version": super::skill::VERSION,
        "best": best.map(|(t, _)| *t), "bestInstrument": best.map(|(_, v)| v["instrument"].clone()),
        "instruments": instruments.into_iter().map(|(_, v)| v).collect::<Vec<_>>(),
    })
}

/// A run with its rating (if it matched one), its difficulty worked out at the speed played.
fn run_of<'a>(s: &'a Score, rating: Option<Match>, ratings: &Ratings) -> Run<'a> {
    let (d, tier, pct) = match rating {
        Some(m) if s.speed != 100 => {
            let d = crate::fretwork::d_at_speed_for(m.rating.d, s.speed, f64::from(m.rating.length_ms));
            let drums = INSTRUMENTS.get(m.rating.instrument as usize) == Some(&"drums");
            (d, crate::fretwork::tier_for(drums, d), ratings.percentile_of(m.rating.instrument, d))
        }
        Some(m) => (m.rating.d, u32::from(m.rating.tier), ratings.percentile(&m.rating)),
        None => (0.0, 0, 0.0),
    };
    Run { s, acc: accuracy(s), rating, d, tier, pct }
}

/// The page's rows for the player's runs that `keep` picks, hardest first (unrated ones last,
/// newest first among them).
pub fn rows_for(p: &Player, ratings: &Ratings, keep: impl Fn(&Score) -> bool) -> Vec<Value> {
    let mut runs: Vec<Run> = p.scores.iter().filter(|s| keep(s)).map(|s| run_of(s, ratings.find(s).ok(), ratings)).collect();
    runs.sort_by(|a, b| b.pct.total_cmp(&a.pct).then(b.d.total_cmp(&a.d)).then(b.s.created_at.cmp(&a.s.created_at)));
    runs.iter().map(Run::row).collect()
}

pub fn build(p: &Player, ratings: &Ratings) -> Value {
    let mut misses: HashMap<Miss, u32> = HashMap::new();
    let (mut by_hash, mut by_name, mut local) = (0, 0, 0);
    let runs: Vec<Run> = p
        .scores
        .iter()
        .map(|s| {
            let rating = match ratings.find(s) {
                Ok(m) => {
                    if m.local {
                        local += 1
                    } else if m.by_hash {
                        by_hash += 1
                    } else {
                        by_name += 1
                    }
                    Some(m)
                }
                Err(e) => {
                    *misses.entry(e).or_default() += 1;
                    None
                }
            };
            run_of(s, rating, ratings)
        })
        .collect();
    let miss = |m: Miss| misses.get(&m).copied().unwrap_or(0);
    let ratable = runs.len() as u32 - miss(Miss::NotExpert) - miss(Miss::Instrument);

    // Hardest first, at the speed played; instruments are ranked by their own difficulty scale.
    let hardest = |v: &mut Vec<&Run>| v.sort_by(|a, b| b.pct.total_cmp(&a.pct).then(b.d.total_cmp(&a.d)));
    let top = |v: Vec<&Run>, n: usize| v.into_iter().take(n).map(|r| r.row()).collect::<Vec<_>>();

    let mut fcs: Vec<&Run> = runs.iter().filter(|r| r.s.is_fc && r.rating.is_some() && r.at_least()).collect();
    hardest(&mut fcs);
    // How many of each tier (at the speed played), easiest first.
    let mut fc_tiers: BTreeMap<u32, u32> = BTreeMap::new();
    for r in &fcs {
        *fc_tiers.entry(r.tier).or_default() += 1;
    }
    let fcs_unrated = runs.iter().filter(|r| r.s.is_fc && r.rating.is_none()).count();
    let mut passes: Vec<&Run> = runs.iter().filter(|r| r.rating.is_some() && r.at_least() && r.acc.is_some_and(|a| a >= 80.0)).collect();
    hardest(&mut passes);
    let mut near: Vec<&Run> = runs
        .iter()
        .filter(|r| {
            !r.s.is_fc && !r.s.has_previous_fc && !r.s.failed_in_run && r.s.note_count > 0 && r.s.notes_hit > 0 && r.missed() + r.s.excess_hits <= NEAR_FC
        })
        .collect();
    near.sort_by(|a, b| (a.missed() + a.s.excess_hits).cmp(&(b.missed() + b.s.excess_hits)).then(b.pct.total_cmp(&a.pct)));
    let near_count = near.len();
    let mut longest: Vec<&Run> = runs.iter().filter(|r| r.s.is_fc && r.at_least()).collect();
    longest.sort_by_key(|r| std::cmp::Reverse(r.s.note_count));

    let mut by_board: BTreeMap<(String, String), Vec<&Run>> = BTreeMap::new();
    for r in &runs {
        by_board.entry((r.s.instrument.clone(), r.s.difficulty.clone())).or_default().push(r);
    }
    let mut boards: Vec<Value> = by_board
        .iter()
        .map(|((i, d), v)| {
            let mut j = summary(v.iter().copied());
            j["instrument"] = json!(i);
            j["difficulty"] = json!(d);
            j
        })
        .collect();
    boards.sort_by_key(|b| std::cmp::Reverse(b["charts"].as_u64()));

    let mut mods: BTreeMap<&str, u32> = BTreeMap::new();
    for m in runs.iter().flat_map(|r| &r.s.modifiers) {
        *mods.entry(m).or_default() += 1;
    }
    let count = |f: &dyn Fn(&Run) -> bool| runs.iter().filter(|r| f(r)).count();

    let mut overall = summary(runs.iter());
    overall["expert"] = summary(runs.iter().filter(|r| r.s.difficulty == "expert"));

    let pr = &p.profile;
    json!({
        "player": {
            "id": pr.account_id, "username": strip_tags(&pr.username), "since": pr.created_at.get(..10).unwrap_or(""),
            "avatar": pr.profile_picture_url.as_deref().is_some_and(super::fetch::avatar_allowed),
            "page": open_chl_api::site::player_page(pr.account_id),
            "submissions": pr.submission_count, "stats": pr.stats, "ranks": pr.ranks,
            "topArtists": pr.top_artists.iter().filter(|a| !is_hidden(&a.artist) && !a.artist.is_empty()).take(5)
                .map(|a| json!({ "artist": strip_tags(&a.artist), "plays": a.plays })).collect::<Vec<_>>(),
            "instruments": pr.top_instruments,
        },
        "fetchedAt": p.fetched_at, "truncated": p.truncated,
        "match": {
            "charts": runs.len(), "ratable": ratable, "matched": by_hash + by_name + local, "byHash": by_hash, "byName": by_name, "local": local,
            "notExpert": miss(Miss::NotExpert), "instrument": miss(Miss::Instrument), "hidden": miss(Miss::Hidden),
            "ambiguous": miss(Miss::Ambiguous), "notFound": miss(Miss::NotFound),
            "compared": count(&|r| r.plain() && r.rating.is_some() && r.acc.is_some()),
        },
        "overall": overall, "boards": boards,
        "speeds": { "normal": count(&|r| r.s.speed == 100), "faster": count(&|r| r.s.speed > 100), "slower": count(&|r| r.s.speed < 100),
            "failed": count(&|r| r.s.failed_in_run), "modified": count(&|r| !r.s.modifiers.is_empty()), "modifiers": mods },
        // The hardest at normal speed and the hardest sped up, for the card to switch between.
        "hardestFcNormal": fcs.iter().find(|r| r.s.speed == 100).map(|r| r.row()),
        "hardestFcFaster": fcs.iter().find(|r| r.s.speed > 100).map(|r| r.row()),
        "hardestFcs": top(fcs, 10), "fcsUnrated": fcs_unrated,
        "fcTiers": fc_tiers.into_iter().collect::<Vec<_>>(),
        "bestPasses": top(passes, 10),
        "nearFcs": top(near, 10), "nearFcCount": near_count, "nearFcLimit": NEAR_FC,
        "longestFcs": top(longest, 5), "mostPlayed": most_played(p),
        "tiers": tiers(&runs), "form": form(&runs), "skill": skill(&runs),
        "ratedInstrument": pr.top_instruments.first().and_then(|i| rated_instrument(&i.instrument)).is_some(),
    })
}

/// The songs the server lists as a player's most played (15 of them), longest played first:
/// each one's length is in their scores.
fn most_played(p: &super::fetch::Player) -> Vec<Value> {
    let by_song: HashMap<&str, &Score> = p.scores.iter().map(|s| (s.song_hash.as_str(), s)).collect();
    let mut songs: Vec<(Option<u64>, Value)> = p
        .profile
        .most_played
        .iter()
        .map(|m| {
            let s = by_song.get(m.song_hash.as_str());
            let ms = s.filter(|s| s.duration > 0).map(|s| s.duration * m.plays);
            let url = s.and_then(|s| link(s));
            (ms, super::plays::row(&shown_name(&m.name), &shown_name(&m.artist), &shown_name(&m.charter), url.as_deref(), m.plays, ms))
        })
        .collect();
    songs.sort_by_key(|s| std::cmp::Reverse(s.0));
    songs.into_iter().map(|s| s.1).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::ratings::{Rating, chart_key};

    fn score(name: &str, hit: u32, notes: u32) -> Score {
        Score {
            name: name.into(),
            artist: "A".into(),
            charter: "C".into(),
            genre: "Rock".into(),
            duration: 200_000,
            instrument: "guitar".into(),
            difficulty: "expert".into(),
            speed: 100,
            notes_hit: hit,
            note_count: notes,
            is_fc: hit == notes,
            created_at: "2026-11-01T00:00:00.000Z".into(),
            ..Default::default()
        }
    }

    fn rating(name: &str, d: f64, movement: f64) -> Rating {
        Rating {
            hash: [0; 9],
            key: chart_key(name, "A", "C").unwrap(),
            length_ms: 200_000,
            instrument: 0,
            tier: (d / 3.0) as u8,
            d,
            movement,
            spread: 0.2,
            rhythmverse: false,
            shift: 0.0,
        }
    }

    fn player(scores: Vec<Score>) -> Player {
        Player { scores, ..Default::default() }
    }

    #[test]
    fn accuracy_sources() {
        let mut s = score("x", 95, 100);
        assert_eq!(accuracy(&s), Some(95.0));
        s.accuracy = Some("94.7".into());
        assert_eq!(accuracy(&s), Some(94.7));
        s.accuracy = Some("NaN".into());
        assert_eq!(accuracy(&s), Some(95.0));
        s.accuracy = None;
        s.note_count = 0;
        assert_eq!(accuracy(&s), None);
    }

    #[test]
    fn averages() {
        let mut none = score("c", 0, 0);
        none.is_fc = false;
        let v = build(&player(vec![score("a", 100, 100), score("b", 800, 1000), none]), &Ratings::default());
        let o = &v["overall"];
        assert_eq!(o["simple"], 90.0); // the run with no accuracy counts in neither
        assert!((o["weighted"].as_f64().unwrap() - 100.0 * 900.0 / 1100.0).abs() < 1e-9);
        assert_eq!((o["charts"].as_u64(), o["withAccuracy"].as_u64(), o["fcs"].as_u64()), (Some(3), Some(2), Some(1)));
    }

    #[test]
    fn longest_fcs_say_how_long_they_took() {
        let run = |name: &str, notes, speed, ms| Score { speed, duration: ms, ..score(name, notes, notes) };
        let v = build(&player(vec![run("plain", 300, 100, 245_000), run("fast", 200, 125, 250_000), run("unknown", 100, 100, 0)]), &Ratings::default());
        let times: Vec<_> = v["longestFcs"].as_array().unwrap().iter().map(|r| r["time"].as_u64()).collect();
        assert_eq!(times, [Some(245_000), Some(200_000), None]);
        assert_eq!(crate::api::clock(245_000), "4:05");
    }

    #[test]
    fn hardest_fcs_are_honest() {
        let rs = Ratings::new(vec![rating("easy", 5.0, 1.0), rating("hard", 30.0, 1.0), rating("slow", 50.0, 1.0), rating("mod", 60.0, 1.0)]);
        let mut slow = score("slow", 10, 10);
        slow.speed = 80;
        let mut modded = score("mod", 10, 10);
        modded.modifiers = vec!["allTaps".into()];
        let mut fast = score("hard", 10, 10);
        fast.speed = 125;
        let v = build(&player(vec![score("easy", 10, 10), slow, modded, fast, score("unrated", 10, 10)]), &rs);
        let names: Vec<_> = v["hardestFcs"].as_array().unwrap().iter().map(|r| r["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["hard", "easy"]);
        assert_eq!(v["hardestFcs"][0]["speed"], 125);
        assert_eq!(v["fcsUnrated"], 1);
        assert_eq!((v["match"]["matched"].as_u64(), v["match"]["notFound"].as_u64()), (Some(4), Some(1)));
        // Only the plain run is compared with its rating.
        assert_eq!(v["match"]["compared"], 1);
    }

    #[test]
    fn sped_up_fcs_count_as_harder() {
        // 12 at 150% is about 16.0: harder than 14.5 at normal speed, and its tier goes up too.
        let rs = Ratings::new(vec![rating("five", 12.0, 1.0), rating("six", 14.5, 1.0), rating("other", 20.0, 1.0)]);
        let mut fast = score("five", 10, 10);
        fast.speed = 150;
        let v = build(&player(vec![score("six", 10, 10), fast]), &rs);
        let f = &v["hardestFcs"];
        assert_eq!((f[0]["name"].as_str(), f[1]["name"].as_str()), (Some("five"), Some("six")));
        let d = crate::fretwork::d_at_speed(12.0, 150);
        assert!((f[0]["d"].as_f64().unwrap() - d).abs() < 1e-9);
        assert_eq!(f[0]["tier"], crate::fretwork::tier_for(false, d));
        assert_eq!(f[0]["chartTier"], 4); // the test ratings' own tier: d / 3
        // Harder than both other charts now, where at normal speed it was the easiest.
        assert!((f[0]["harderThan"].as_f64().unwrap() - 100.0 * 2.0 / 3.0).abs() < 1e-9);
        assert!(f[1]["chartTier"].is_null());
        // The card's box: the hardest at 100% even though the sped-up one is harder, then a click
        // for the sped-up one.
        let name = |o: bool| super::super::view::hardest_fc(&v, o);
        assert_eq!((name(false).0.unwrap()["name"].as_str(), name(false).1), (Some("six"), "HARDEST FC AT 100%"));
        assert_eq!((name(true).0.unwrap()["name"].as_str(), name(true).1), (Some("five"), "HARDEST SPED-UP FC"));
        // A saved card has both.
        let both = super::super::view::both_fcs(&v).unwrap().map(|f| f["name"].as_str().unwrap());
        assert_eq!(both, ["six", "five"]);
        // Only one speed: nothing to switch to.
        let v = build(&player(vec![score("six", 10, 10)]), &rs);
        let one = super::super::view::hardest_fc(&v, true);
        assert_eq!((one.0.unwrap()["name"].as_str(), one.1), (Some("six"), "HARDEST FC"));
        assert_eq!(super::super::view::hardest_fc(&v, false).1, "HARDEST FC");
        assert_eq!(super::super::view::both_fcs(&v), None);
    }

    #[test]
    fn skill_counts_honest_runs_per_instrument() {
        let rs = Ratings::new(vec![rating("hard", 30.0, 1.0), rating("easy", 8.0, 1.0), rating("mod", 60.0, 1.0)]);
        let mut modded = score("mod", 10, 10);
        modded.modifiers = vec!["allTaps".into()];
        let mut slow = score("hard", 10, 10);
        slow.speed = 50;
        let v = build(&player(vec![score("hard", 98, 100), score("easy", 10, 10), modded, score("unrated", 10, 10)]), &rs);
        let k = &v["skill"];
        assert_eq!(k["bestInstrument"], "guitar");
        let g = &k["instruments"][0];
        assert_eq!(g["runs"], 2); // not the modded run, not the unrated one
        let pts: Vec<f64> = g["top"].as_array().unwrap().iter().map(|r| r["points"].as_f64().unwrap()).collect();
        assert!((k["best"].as_f64().unwrap() - super::super::skill::total(pts.clone())).abs() < 1e-9);
        assert!(pts.windows(2).all(|w| w[0] >= w[1]));
        // Slower than charted counts for nothing.
        let v = build(&player(vec![slow]), &rs);
        assert!(v["skill"]["best"].is_null());
    }

    /// Not a check: prints the Truss Rating of kept players, to judge the formula by.
    /// `TRUSS_PP_STUDY=<folder of player .json> cargo test --profile quick pp_study -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn pp_study() {
        let dir = std::env::var("TRUSS_PP_STUDY").expect("TRUSS_PP_STUDY");
        let rs = Ratings::bundled();
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let Ok(p) = serde_json::from_slice::<Player>(&std::fs::read(e.path()).unwrap()) else { continue };
            let v = build(&p, &rs);
            let rank = v["player"]["ranks"]["totalScore"].as_u64().unwrap_or(0);
            println!("
== {} (score rank #{rank}, {} scores)", v["player"]["username"], p.scores.len());
            for i in v["skill"]["instruments"].as_array().unwrap() {
                println!("  {:<10} {:>8.0} TR from {} runs", i["instrument"].as_str().unwrap(), i["total"].as_f64().unwrap(), i["runs"]);
            }
            if let Some(i) = v["skill"]["instruments"].get(0) {
                for r in i["top"].as_array().unwrap().iter().take(6) {
                    println!(
                        "    {:>7.1}  tier {:>2}  d {:>5.1}  {:>6.2}%  miss {:>3}  notes {:>5}  sp {:>3}  {}",
                        r["points"].as_f64().unwrap(), r["tier"], r["d"].as_f64().unwrap_or(0.0), r["accuracy"].as_f64().unwrap_or(0.0),
                        r["missed"], r["notes"], r["speed"], r["name"].as_str().unwrap()
                    );
                }
            }
        }
    }

    #[test]
    fn extreme_speed_counts_as_the_cap() {
        let rs = Ratings::new(vec![rating("tiny", 5.0, 1.0), rating("song", 5.0, 1.0)]);
        let at = |speed: u32| {
            let mut s = score("song", 300, 300);
            s.speed = speed;
            build(&player(vec![s]), &rs)["skill"]["best"].as_f64().unwrap()
        };
        assert!(at(5000) == at(super::super::skill::SPEED_CAP) && at(200) < at(300));
    }

    #[test]
    fn near_fcs() {
        let mut over = score("over", 99, 100);
        over.excess_hits = 9;
        let mut done = score("done", 99, 100);
        done.has_previous_fc = true;
        let v = build(&player(vec![score("two", 98, 100), score("one", 99, 100), over, done, score("far", 80, 100)]), &Ratings::default());
        let names: Vec<_> = v["nearFcs"].as_array().unwrap().iter().map(|r| r["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["one", "two"]);
        assert_eq!(v["overall"]["earlierFcs"], 1);
    }

    #[test]
    fn baseline_leaves_the_run_out() {
        let p: Vec<(f64, f64)> = (0..10).map(|i| (1.0, if i == 0 { 0.0 } else { 90.0 })).collect();
        assert_eq!(expected(&p, 1.0, 0.1, 0), Some(90.0));
        assert_eq!(expected(&p, 9.0, 0.1, 0), None);
    }

    #[test]
    fn too_few_runs_says_so() {
        let v = build(&player(vec![score("a", 9, 10)]), &Ratings::new(vec![rating("a", 5.0, 1.0)]));
        assert!(v["form"]["recent"].is_null());
        build(&Player::default(), &Ratings::default()); // nothing at all
    }
}
