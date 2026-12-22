//! Which road goes over which, and how high every road is.
//!
//! Heights are pinned at key points: crossings, splits and merges. Between two of them a road
//! may climb or fall only so fast, at a crossing the upper road must clear the lower one, and
//! a ramp keeps to its parent's height until the two have parted. Each rule says that one
//! height is at least another plus something, so the lowest heights that satisfy a set of
//! rules are found by raising whatever is too low until nothing is.

use crate::network::{Crossing, End, Network, PEEL};
use crate::rng::Rng;
use std::collections::VecDeque;

/// Steepest climb, in feet per foot.
const GRADE: f64 = 0.06;
/// Freeways climb more gently, by this factor.
const FREEWAY: f64 = 0.8;
/// Road surface to road surface at a bridge. Smoothing then uses up to 2 ft of it.
const CLEAR: f64 = 23.5;
/// Highest road allowed.
const TOP: f64 = 115.0;
/// A ramp and its parent have parted this far from the joint.
const PARTED: f64 = 200.0;

/// Key points of all strands, with points that must share a height merged into one node.
struct Frame {
    /// Per strand: (station, node), in order.
    on: Vec<Vec<(f64, usize)>>,
    /// Per node: neighbors along a road, and the most their heights may differ.
    next: Vec<Vec<(usize, f64)>>,
    /// Per crossing: the node on each of its strands.
    cross: Vec<(usize, usize)>,
}

const SAME: f64 = 0.01;

impl Frame {
    fn new(net: &Network) -> Frame {
        let mut at: Vec<Vec<f64>> = net.strands.iter().map(|s| vec![0.0, s.curve.len]).collect();
        for c in &net.crossings {
            at[c.upper].push(c.s_upper);
            at[c.lower].push(c.s_lower);
        }
        // (child, child station of the joint, parent, parent station of it, direction away from it)
        let mut ties = Vec::new();
        for (i, st) in net.strands.iter().enumerate() {
            for (end, own, way) in [(st.start, 0.0, 1.0), (st.end, st.curve.len, -1.0)] {
                if let End::Join { strand, s, .. } = end {
                    ties.push((i, own, strand, s, way));
                    at[i].push(own + way * PEEL);
                }
            }
        }
        // Beside each other, a ramp and its parent have the same key points.
        let has = |v: &[f64], s: f64| v.iter().any(|x| (x - s).abs() < SAME);
        loop {
            let mut grew = false;
            for &(i, own, p, s, way) in &ties {
                for (a, a0, b, b0) in [(i, own, p, s), (p, s, i, own)] {
                    for x in at[a].clone() {
                        let t = (x - a0) * way;
                        if (-SAME..=PEEL + SAME).contains(&t) && !has(&at[b], b0 + way * t) {
                            at[b].push(b0 + way * t);
                            grew = true;
                        }
                    }
                }
            }
            if !grew {
                break;
            }
        }
        let mut ids = 0;
        let mut on: Vec<Vec<(f64, usize)>> = Vec::new();
        for v in &mut at {
            v.sort_by(f64::total_cmp);
            v.dedup_by(|a, b| (*a - *b).abs() < SAME);
            on.push(v.iter().map(|s| { ids += 1; (*s, ids - 1) }).collect());
        }
        let find = |on: &[Vec<(f64, usize)>], i: usize, s: f64| on[i].iter().min_by(|a, b| (a.0 - s).abs().total_cmp(&(b.0 - s).abs())).unwrap().1;
        let mut same: Vec<usize> = (0..ids).collect();
        fn root(same: &[usize], mut i: usize) -> usize {
            while same[i] != i {
                i = same[i];
            }
            i
        }
        for &(i, own, p, s, way) in &ties {
            for &(x, n) in &on[i] {
                let t = (x - own) * way;
                if t <= PEEL + SAME {
                    let (a, b) = (root(&same, n), root(&same, find(&on, p, s + way * t)));
                    same[a.max(b)] = a.min(b);
                }
            }
        }
        for v in &mut on {
            v.iter_mut().for_each(|k| k.1 = root(&same, k.1));
        }
        let mut next = vec![Vec::new(); ids];
        for (v, st) in on.iter().zip(&net.strands) {
            for w in v.windows(2) {
                let climb = (w[1].0 - w[0].0) * if st.lanes > 1 { GRADE * FREEWAY } else { GRADE };
                next[w[0].1].push((w[1].1, climb));
                next[w[1].1].push((w[0].1, climb));
            }
        }
        let cross = net.crossings.iter().map(|c| (find(&on, c.upper, c.s_upper), find(&on, c.lower, c.s_lower))).collect();
        Frame { on, next, cross }
    }
}

/// Heights in progress. Rules are added one at a time and only ever raise things.
struct Stack<'a> {
    frame: &'a Frame,
    z: Vec<f64>,
    /// Per node: the nodes that must clear it.
    above: Vec<Vec<usize>>,
    undo: Vec<(usize, f64)>,
    queue: VecDeque<usize>,
    steps: u64,
}

impl Stack<'_> {
    /// Raise `hi` over `lo` and everything else as needed. None, with nothing changed, if
    /// that can't be done below the height limit. Otherwise the total raise.
    fn lift(&mut self, hi: usize, lo: usize) -> Option<f64> {
        self.undo.clear();
        self.queue.clear();
        self.above[lo].push(hi);
        self.queue.push_back(lo);
        let mut total = 0.0;
        while let Some(i) = self.queue.pop_front() {
            self.steps += 1;
            let z = self.z[i];
            let roads = self.frame.next[i].iter().map(|&(j, climb)| (j, z - climb));
            let decks = self.above[i].iter().map(|&j| (j, z + CLEAR));
            for (j, least) in roads.chain(decks) {
                if self.z[j] < least - 1e-6 {
                    // If raising `hi` raises `lo` in turn, that would never end.
                    if j == lo || least > TOP {
                        self.back(lo);
                        return None;
                    }
                    total += least - self.z[j];
                    self.undo.push((j, self.z[j]));
                    self.z[j] = least;
                    self.queue.push_back(j);
                }
            }
        }
        Some(total)
    }

    /// Take back the last `lift`.
    fn back(&mut self, lo: usize) {
        while let Some((i, z)) = self.undo.pop() {
            self.z[i] = z;
        }
        self.above[lo].pop();
    }
}

/// Which road goes over at each crossing, and heights at the key points.
#[derive(Clone, Debug)]
pub struct Choice {
    /// Per strand: (station, height), in order.
    pub at: Vec<Vec<(f64, f64)>>,
    /// Per crossing: does the strand listed as `upper` really go over?
    pub over: Vec<bool>,
    /// Crossings that no choice could satisfy.
    pub failed: Vec<usize>,
    /// Work done, in the same units as the ramp search.
    pub work: u64,
}

/// Choose over and under for every crossing. Crossings that can't be fitted in go to the
/// front of the line for the next try, since the first ones have the most freedom.
pub fn choose(net: &Network, seed: u64, tries: usize) -> Choice {
    let frame = Frame::new(net);
    let n = net.crossings.len();
    let mut rng = Rng::new(seed, 7);
    let mut rank: Vec<f64> = net.crossings.iter().map(|c| first_guess(net, c) + rng.unit()).collect();
    let mut best: Option<Choice> = None;
    let mut work = 0;
    for _ in 0..tries {
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by(|a, b| rank[*b].total_cmp(&rank[*a]));
        let nodes = frame.next.len();
        let mut st = Stack { frame: &frame, z: vec![0.0; nodes], above: vec![vec![]; nodes], undo: vec![], queue: VecDeque::new(), steps: 0 };
        let (mut over, mut failed) = (vec![true; n], Vec::new());
        for &c in &order {
            let (a, b) = frame.cross[c];
            let up = st.lift(a, b);
            if up.is_some() {
                st.back(b);
            }
            let down = st.lift(b, a);
            match (up, down) {
                (None, None) => failed.push(c),
                (Some(_), None) => { st.lift(a, b); }
                (None, Some(_)) => over[c] = false,
                (Some(u), Some(d)) if u < d => {
                    st.back(a);
                    st.lift(a, b);
                }
                _ => over[c] = false,
            }
        }
        if best.as_ref().is_none_or(|b| failed.len() < b.failed.len()) {
            let at = frame.on.iter().map(|v| v.iter().map(|&(s, i)| (s, st.z[i])).collect()).collect();
            best = Some(Choice { at, over, failed: failed.clone(), work: 0 });
        }
        work += n as u64 + st.steps / 16;
        if failed.is_empty() {
            break;
        }
        let top = rank.iter().copied().fold(0.0, f64::max);
        failed.iter().for_each(|&c| rank[c] = top + rng.unit());
    }
    Choice { work, ..best.unwrap() }
}

/// Freeways crossing freeways are settled first.
fn first_guess(net: &Network, c: &Crossing) -> f64 {
    (net.strands[c.upper].lanes + net.strands[c.lower].lanes) as f64
}

/// Finished road heights, every `STEP` feet or so along each strand.
#[derive(Clone, Debug)]
pub struct Heights {
    strands: Vec<Profile>,
}

#[derive(Clone, Debug)]
struct Profile {
    z: Vec<f64>,
    ds: f64,
    /// (own station of a joint, parent, its station there, direction away from the joint)
    ties: Vec<(f64, usize, f64, f64)>,
}

const STEP: f64 = 10.0;
const ROUNDS: usize = 8;

impl Heights {
    /// Turn chosen heights into smooth slopes by averaging along each road. That can't make
    /// anything steeper; it only shaves a little off the tops.
    pub fn new(net: &Network, choice: &Choice) -> Heights {
        let mut h = Heights { strands: Vec::new() };
        for (st, at) in net.strands.iter().zip(&choice.at) {
            let n = (st.curve.len / STEP).ceil().max(4.0);
            let ds = st.curve.len / n;
            let mut k = 0;
            let z = (0..=n as usize)
                .map(|i| {
                    let s = i as f64 * ds;
                    while k + 2 < at.len() && at[k + 1].0 < s {
                        k += 1;
                    }
                    let t = ((s - at[k].0) / (at[k + 1].0 - at[k].0)).clamp(0.0, 1.0);
                    at[k].1 + (at[k + 1].1 - at[k].1) * t
                })
                .collect();
            let mut ties = Vec::new();
            for (end, own, way) in [(st.start, 0.0, 1.0), (st.end, st.curve.len, -1.0)] {
                if let End::Join { strand, s, .. } = end {
                    ties.push((own, strand, s, way));
                }
            }
            h.strands.push(Profile { z, ds, ties });
        }
        for i in 0..h.strands.len() {
            h.follow(i);
        }
        for _ in 0..ROUNDS {
            for i in 0..h.strands.len() {
                let z = &h.strands[i].z;
                let last = z.len() - 1;
                h.strands[i].z = (0..=last).map(|k| 0.5 * z[k] + 0.25 * (z[k.max(1) - 1] + z[(k + 1).min(last)])).collect();
                h.follow(i);
            }
        }
        h
    }

    pub fn at(&self, strand: usize, s: f64) -> f64 {
        let p = &self.strands[strand];
        let u = (s / p.ds).clamp(0.0, (p.z.len() - 1) as f64);
        let i = (u as usize).min(p.z.len() - 2);
        p.z[i] + (p.z[i + 1] - p.z[i]) * (u - i as f64)
    }

    /// Beside its parent a ramp has its parent's height.
    fn follow(&mut self, i: usize) {
        for (own, parent, s, way) in self.strands[i].ties.clone() {
            for k in 0..self.strands[i].z.len() {
                let t = (k as f64 * self.strands[i].ds - own) * way;
                if t <= PARTED {
                    self.strands[i].z[k] = self.at(parent, s + way * t);
                }
            }
        }
    }

    /// Steepest climb or fall anywhere.
    pub fn steepest(&self) -> f64 {
        self.strands.iter().flat_map(|p| p.z.windows(2).map(|w| (w[1] - w[0]).abs() / p.ds)).fold(0.0, f64::max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::place::plan;

    #[test]
    fn freeways_clear_each_other_on_gentle_slopes() {
        for seed in 0..10 {
            let mut net = Network::new(plan(8, seed, 0.5));
            let choice = choose(&net, seed, 20);
            assert!(choice.failed.is_empty(), "seed {seed}");
            let h = Heights::new(&net, &choice);
            net.set_over(&choice.over);
            assert!(!net.crossings.is_empty());
            for c in &net.crossings {
                let gap = h.at(c.upper, c.s_upper) - h.at(c.lower, c.s_lower);
                assert!(gap > 21.0, "seed {seed}: {gap}");
            }
            assert!(h.steepest() <= GRADE * FREEWAY + 1e-9);
        }
    }
}
