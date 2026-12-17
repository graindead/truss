// Ported from CHOpt 1.13.2 (https://github.com/GenericMadScientist/CHOpt)
// Copyright (C) 2020-2026 Raymond Wright. Rust port for Truss.
// Licensed under the GNU General Public License v3.0 or later.

//! CHOpt 1.13.2's search. It tries the same activations as the graph search does, but depth
//! first from the start, and passes over a few rare paths the newer one finds. Kept as it was,
//! so the results are the same as that release's.

use super::{Optimiser, Vertex};
use crate::chopt::processed::{ActValidity, ActivationCandidate, Path, ProtoActivation};
use crate::chopt::sp::SpBar;
use crate::chopt::time::SpPosition;
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

/// The search goes a few calls deeper for every activation, and a marathon chart has hundreds.
const STACK: usize = 256 << 20;

/// A state, in order of point then beat.
#[derive(Debug, Clone, Copy)]
struct Key(usize, f64);

impl Key {
    fn of(v: &Vertex) -> Self {
        Key(v.point, v.position.beat + 0.0) // -0 and 0 are the same beat
    }
}
impl Ord for Key {
    fn cmp(&self, o: &Self) -> Ordering {
        self.0.cmp(&o.0).then(self.1.total_cmp(&o.1))
    }
}
impl PartialOrd for Key {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl PartialEq for Key {
    fn eq(&self, o: &Self) -> bool {
        self.cmp(o).is_eq()
    }
}
impl Eq for Key {}

/// What one `Act` counts as towards the most a search may keep (see `MOST_KEPT`).
const ACT: isize = 3;

/// An activation, and the state it leaves things in.
type Act = (ProtoActivation, Vertex);

/// The best that can be done from a state: the points it adds, and the first activations (all
/// equally good) of the paths that get there.
struct Best {
    acts: Vec<Act>,
    score: i32,
}

#[derive(Default)]
struct Cache {
    paths: BTreeMap<Key, Rc<Best>>,
    full_sp_paths: HashMap<usize, Rc<Best>>,
}

/// The activation ends already reached: everything from `start` up to `min_absent`, and `others`.
struct Reached {
    start: usize,
    min_absent: usize,
    others: HashSet<usize>,
}

impl Reached {
    fn from(start: usize) -> Self {
        Reached { start, min_absent: start, others: HashSet::new() }
    }
    fn contains(&self, p: usize) -> bool {
        p >= self.start && (p < self.min_absent || self.others.contains(&p))
    }
    fn add(&mut self, p: usize) {
        if p != self.min_absent {
            self.others.insert(p);
            return;
        }
        self.min_absent += 1;
        while self.others.remove(&self.min_absent) {
            self.min_absent += 1;
        }
    }
}

impl Optimiser<'_> {
    /// The best path, or `None` if cancelled or given up on.
    pub(super) fn old_optimal_path(&self, root: Vertex) -> Option<Path> {
        std::thread::scope(|s| {
            let search = move || {
                super::lower_priority();
                self.search(root)
            };
            std::thread::Builder::new().name("pathing".into()).stack_size(STACK).spawn_scoped(s, search).ok()?.join().ok()?
        })
    }

    fn search(&self, root: Vertex) -> Option<Path> {
        let mut cache = Cache::default();
        let mut path = Path { activations: Vec::new(), score_boost: self.best_from(root, &mut cache)? };
        let mut from = root;
        while from.point != self.n() {
            let Some(best) = cache.paths.get(&Key::of(&from)).filter(|b| !b.acts.is_empty()) else { break };
            let (i, sqz) = self.easiest(best.acts.iter().map(|a| a.0), from);
            let (act, to) = best.acts[i];
            path.activations.push(self.activation(act, from, sqz, to));
            from = to;
        }
        Some(path)
    }

    fn best_from(&self, v: Vertex, cache: &mut Cache) -> Option<i32> {
        if v.point == self.n() {
            return Some(0);
        }
        if let Some(b) = cache.paths.get(&Key::of(&v)) {
            return Some(b.score);
        }
        if self.stopped() {
            return None;
        }
        let best = self.find_best(v, cache)?;
        let score = best.score;
        cache.paths.insert(Key::of(&v), best);
        Some(score)
    }

    /// The best from `point` on with a full bar.
    fn best_with_full_sp(&self, point: usize, cache: &mut Cache) -> Option<Rc<Best>> {
        if let Some(b) = cache.full_sp_paths.get(&point) {
            return Some(b.clone());
        }
        let position = self.song.points.get(point - 1).hit_window_start;
        let best = self.find_best(Vertex { point, position, is_max_sp_vertex: true }, cache)?;
        cache.full_sp_paths.insert(point, best.clone());
        Some(best)
    }

    /// Partway through a sustain, the best is often the same as it was a tick earlier and never
    /// better, so that's tried first.
    fn same_as_previous(&self, v: &Vertex, cache: &Cache) -> Option<Rc<Best>> {
        let pts = &self.song.points;
        if v.is_max_sp_vertex || !pts.get(v.point).is_hold_point || (v.point != 0 && !pts.get(v.point - 1).is_hold_point) {
            return None;
        }
        let (key, previous) = cache.paths.range(..Key::of(v)).next_back()?;
        if v.point - key.0 > 1 {
            return None;
        }
        let still_works = |(act, to): &&Act| {
            let earliest = pts.get(act.act_start.saturating_sub(1)).hit_window_start;
            let (sp_bar, starting_pos) = self.song.total_available_sp_with_earliest_pos(v.position.beat, v.point, act.act_start, earliest);
            let cand = ActivationCandidate { act_start: act.act_start, act_end: act.act_end, earliest_activation_point: starting_pos, sp_bar };
            let result = self.song.is_candidate_valid(&cand, 1.0, SpPosition::NEG_INF);
            result.validity == ActValidity::Success && result.ending_position.beat <= to.position.beat
        };
        let acts: Vec<Act> = previous.acts.iter().filter(still_works).copied().collect();
        self.keep(ACT * acts.len() as isize);
        (!acts.is_empty()).then(|| Rc::new(Best { acts, score: previous.score }))
    }

    fn find_best(&self, v: Vertex, cache: &mut Cache) -> Option<Rc<Best>> {
        if let Some(b) = self.same_as_previous(&v, cache) {
            return Some(b);
        }
        let song = self.song;
        let mut reached = Reached::from(v.point);
        let mut lower_bound_set = false;
        let mut best = Best { acts: Vec::new(), score: 0 };
        for p in v.point..self.n() {
            let mut bar = SpBar::new(1.0, 1.0, song.values);
            let mut starting_pos = if p == 0 { SpPosition::NEG_INF } else { song.points.get(p - 1).hit_window_start };
            if !v.is_max_sp_vertex {
                (bar, starting_pos) = song.total_available_sp_with_earliest_pos(v.position.beat, v.point, p, starting_pos);
            }
            if !bar.full_enough_to_activate() {
                continue;
            }
            if p != v.point && bar.min == 1.0 && song.points.get(p - 1).is_sp_granting_note {
                let full = self.best_with_full_sp(p, cache)?;
                match full.score.cmp(&best.score) {
                    Ordering::Greater => return Some(full),
                    Ordering::Equal => {
                        self.keep(ACT * full.acts.len() as isize);
                        best.acts.extend_from_slice(&full.acts);
                    }
                    Ordering::Less => {}
                }
                break;
            }
            // Skip ends too early for even the earliest activation.
            if !lower_bound_set {
                reached = Reached::from(self.first_possible_end(p, starting_pos, &bar));
                lower_bound_set = true;
            }
            self.add_acts_from(p, starting_pos, bar, &mut reached, cache, &mut best)?;
        }
        Some(Rc::new(best))
    }

    fn add_acts_from(&self, p: usize, starting_pos: SpPosition, bar: SpBar, reached: &mut Reached, cache: &mut Cache, best: &mut Best) -> Option<()> {
        let pts = &self.song.points;
        let mut q = reached.min_absent;
        while q < self.n() {
            if reached.contains(q) {
                q += 1;
                continue;
            }
            let cand = ActivationCandidate { act_start: p, act_end: q, earliest_activation_point: starting_pos, sp_bar: bar };
            let result = self.song.is_candidate_valid(&cand, 1.0, SpPosition::NEG_INF);
            match result.validity {
                ActValidity::InsufficientSp => {
                    if !pts.get(q).is_hold_point {
                        break;
                    }
                    q = pts.next_non_hold_point(q);
                    continue;
                }
                ActValidity::SurplusSp => reached.add(q),
                ActValidity::Success => {
                    reached.add(q);
                    let to = Vertex { point: pts.first_after_current_phrase(q), position: result.ending_position, is_max_sp_vertex: false };
                    let to = self.advance_graph_vertex(to);
                    let score = pts.range_score(p, q + 1) + self.best_from(to, cache)?;
                    if score > best.score {
                        best.score = score;
                        best.acts.clear();
                    }
                    if score == best.score {
                        best.acts.push((ProtoActivation { act_start: p, act_end: q }, to));
                        if !self.keep(ACT) {
                            return None;
                        }
                    }
                }
            }
            q += 1;
        }
        Some(())
    }
}
