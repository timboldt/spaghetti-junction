//! The growing road network: strands of pavement that branch off and join one another.
//!
//! A strand is one continuous carriageway or ramp. Splits and merges are recorded as events
//! along it, so adding a ramp never disturbs geometry that is already there.

use crate::curve::{line_angle, Curve, Pose};
use crate::graph::Side;
use crate::place::{Plan, CARRIAGEWAY_OFFSET};

pub const LANE: f64 = 12.0;
/// Half the pavement width of a one-lane ramp.
pub const RAMP_PAVED: f64 = 13.0;
/// A branch eases away from its parent over this length ...
pub const PEEL: f64 = 240.0;
/// ... reaching this radius (relative to the parent) at the end of it.
pub const PEEL_RADIUS: f64 = 700.0;

/// Extra lateral distance and heading change `t` feet into a peel.
pub fn peel(t: f64) -> (f64, f64) {
    let c = 1.0 / (PEEL * PEEL_RADIUS);
    (t.powi(3) * c / 6.0, (t * t * c / 2.0).atan())
}

#[derive(Clone, Copy, Debug)]
pub enum End {
    /// The page edge, at this road.
    Road(usize),
    /// Attached to another strand.
    Join { strand: usize, s: f64, side: Side },
}

#[derive(Clone, Copy, Debug)]
pub struct Event {
    pub s: f64,
    pub merge: bool,
    pub side: Side,
    pub child: usize,
}

#[derive(Clone, Debug)]
pub struct Strand {
    pub curve: Curve,
    pub lanes: usize,
    pub start: End,
    pub end: End,
    /// Sorted by station.
    pub events: Vec<Event>,
    pub origin: usize,
    pub dest: usize,
    /// What it cost when it was laid.
    pub cost: f64,
    /// Distance already driven from the page edge to the start of this strand ...
    pub before: f64,
    /// ... and still to drive from its end.
    pub after: f64,
}

/// Two strands crossing, how far along each, and where. While the network grows, `upper` is
/// just the later one; `set_over` puts the one that really goes over there.
#[derive(Clone, Copy, Debug)]
pub struct Crossing {
    pub upper: usize,
    pub lower: usize,
    pub s_upper: f64,
    pub s_lower: f64,
    pub angle: f64,
    pub x: f64,
    pub y: f64,
}

/// Every crossing of two curves, as (station on a, station on b, angle, place).
pub fn cross(a: &Curve, b: &Curve) -> Vec<(f64, f64, f64, Pose)> {
    const EVERY: usize = 3;
    let pick = |c: &Curve| -> Vec<Pose> {
        let last = c.pts.len() - 1;
        (0..last).step_by(EVERY).chain([last]).map(|i| c.pts[i]).collect()
    };
    let (p, q) = (pick(a), pick(b));
    let side = |a: Pose, b: Pose, c: Pose| (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x) > 0.0;
    let hop = EVERY as f64 * b.ds;
    let mut out = Vec::new();
    for i in 0..p.len() - 1 {
        let mut j = 0;
        while j + 1 < q.len() {
            let d = p[i].dist(q[j]);
            if d > 3.0 * hop {
                j += ((d - 2.0 * hop) / hop) as usize;
                continue;
            }
            let (a0, a1, b0, b1) = (p[i], p[i + 1], q[j], q[j + 1]);
            if side(a0, a1, b0) != side(a0, a1, b1) && side(b0, b1, a0) != side(b0, b1, a1) {
                let mid = |i: usize, c: &Curve| ((i as f64 + 0.5) * EVERY as f64 * c.ds).min(c.len);
                out.push((mid(i, a), mid(j, b), line_angle(a0.th, b0.th), a0));
            }
            j += 1;
        }
    }
    out
}

impl Strand {
    /// Half the width of the traffic lanes.
    pub fn half_lanes(&self) -> f64 {
        self.lanes as f64 * LANE / 2.0
    }

    /// Half the width of the pavement, shoulders included.
    pub fn half_paved(&self) -> f64 {
        if self.lanes > 1 {
            self.half_lanes() + 6.0
        } else {
            RAMP_PAVED
        }
    }

    /// Centerline distance from this strand to a ramp running in the lane beside it.
    pub fn branch_offset(&self) -> f64 {
        self.half_lanes() + LANE / 2.0
    }

    pub fn taper(&self) -> f64 {
        if self.lanes > 1 {
            260.0
        } else {
            150.0
        }
    }

    /// Where the extra lane beside this strand starts and ends for an event. A minor road
    /// is two lanes wide all the way from the page edge to its first split.
    pub fn aux_range(&self, i: usize) -> (f64, f64) {
        let e = self.events[i];
        if e.merge {
            let last = self.events.iter().rposition(|x| x.merge) == Some(i);
            let full = self.lanes == 1 && last && matches!(self.end, End::Road(_));
            (e.s, if full { self.curve.len } else { e.s + self.taper() })
        } else {
            let first = self.events.iter().position(|x| !x.merge) == Some(i);
            let full = self.lanes == 1 && first && matches!(self.start, End::Road(_));
            (if full { 0.0 } else { e.s - self.taper() }, e.s)
        }
    }

    pub fn first_merge(&self) -> f64 {
        self.events.iter().find(|e| e.merge).map_or(self.curve.len, |e| e.s)
    }

    pub fn last_diverge(&self) -> f64 {
        self.events.iter().rev().find(|e| !e.merge).map_or(0.0, |e| e.s)
    }
}

#[derive(Clone, Debug)]
pub struct Network {
    pub plan: Plan,
    pub strands: Vec<Strand>,
    pub crossings: Vec<Crossing>,
}

impl Network {
    /// Through freeways only.
    pub fn new(plan: Plan) -> Network {
        let mut net = Network { plan: plan.clone(), strands: vec![], crossings: vec![] };
        for (a, b, axis) in &plan.trunks {
            for (from, to, line) in [(*a, *b, axis.clone()), (*b, *a, axis.reversed())] {
                net.add(Strand {
                    curve: line.parallel(CARRIAGEWAY_OFFSET),
                    lanes: 2,
                    start: End::Road(from),
                    end: End::Road(to),
                    events: vec![],
                    origin: from,
                    dest: to,
                    cost: 0.0,
                    before: 0.0,
                    after: 0.0,
                });
            }
        }
        net
    }

    /// Where road `r`'s traffic enters the page.
    pub fn entry(&self, r: usize) -> Pose {
        self.plan.roads[r].pose.offset(CARRIAGEWAY_OFFSET)
    }

    /// Where traffic leaves on road `r`, heading outward.
    pub fn exit(&self, r: usize) -> Pose {
        self.plan.roads[r].pose.reversed().offset(CARRIAGEWAY_OFFSET)
    }

    pub fn has_origin(&self, r: usize) -> bool {
        self.strands.iter().any(|s| matches!(s.start, End::Road(x) if x == r))
    }

    pub fn has_dest(&self, r: usize) -> bool {
        self.strands.iter().any(|s| matches!(s.end, End::Road(x) if x == r))
    }

    pub fn add(&mut self, strand: Strand) {
        let child = self.strands.len();
        for (end, merge) in [(strand.start, false), (strand.end, true)] {
            if let End::Join { strand: p, s, side } = end {
                let events = &mut self.strands[p].events;
                events.push(Event { s, merge, side, child });
                events.sort_by(|a, b| a.s.total_cmp(&b.s));
            }
        }
        for (lower, other) in self.strands.iter().enumerate() {
            for (s_upper, s_lower, angle, p) in cross(&strand.curve, &other.curve) {
                self.crossings.push(Crossing { upper: child, lower, s_upper, s_lower, angle, x: p.x, y: p.y });
            }
        }
        self.strands.push(strand);
    }

    /// The network as it was when only the first `count` strands had been laid.
    pub fn first(&self, count: usize) -> Network {
        let mut net = self.clone();
        net.strands.truncate(count);
        net.strands.iter_mut().for_each(|s| s.events.retain(|e| e.child < count));
        net.crossings.retain(|c| c.upper.max(c.lower) < count);
        net
    }

    /// Swap the crossings where the later strand goes under.
    pub fn set_over(&mut self, over: &[bool]) {
        for (c, _) in self.crossings.iter_mut().zip(over).filter(|(_, over)| !**over) {
            (c.upper, c.lower, c.s_upper, c.s_lower) = (c.lower, c.upper, c.s_lower, c.s_upper);
        }
    }

    /// Trip length over straight-line distance, for the trip each ramp was built for.
    pub fn detours(&self) -> Vec<f64> {
        let ramps = self.strands.iter().filter(|s| s.lanes == 1);
        ramps.map(|s| (s.before + s.curve.len + s.after) / self.entry(s.origin).dist(self.exit(s.dest))).collect()
    }

    /// How often ramps change from bending one way to bending the other.
    pub fn wobbles(&self) -> usize {
        let count = |s: &Strand| {
            let (mut n, mut lean, mut run) = (0, 0.0, 0.0f64);
            for w in s.curve.pts.windows(2) {
                let turn = crate::curve::wrap(w[1].th - w[0].th);
                run = if run * turn < 0.0 { turn } else { run + turn };
                if run.abs() > 0.08 && run.signum() != lean {
                    n += 1;
                    lean = run.signum();
                }
            }
            n as usize - 1
        };
        self.strands.iter().filter(|s| s.lanes == 1).map(count).sum()
    }

    /// The strands `i` is attached to.
    pub fn parents(&self, i: usize) -> impl Iterator<Item = usize> {
        let st = &self.strands[i];
        [st.start, st.end].into_iter().filter_map(|e| if let End::Join { strand, .. } = e { Some(strand) } else { None })
    }

    /// Mark everything that hangs off the marked strands. A strand always comes after the
    /// ones it is attached to.
    pub fn spread(&self, gone: &mut [bool]) {
        for i in 0..self.strands.len() {
            gone[i] = gone[i] || self.parents(i).any(|p| gone[p]);
        }
    }

    /// Tear out strands and all that hangs off them. Returns what was lost.
    pub fn remove(&mut self, which: &[usize]) -> Vec<Strand> {
        let mut gone = vec![false; self.strands.len()];
        for &w in which {
            gone[w] = true;
        }
        self.spread(&mut gone);
        let mut next = 0;
        let new: Vec<usize> = gone.iter().map(|g| if *g { usize::MAX } else { next += 1; next - 1 }).collect();
        let mut lost = Vec::new();
        for (i, mut st) in std::mem::take(&mut self.strands).into_iter().enumerate() {
            if gone[i] {
                lost.push(st);
                continue;
            }
            for e in [&mut st.start, &mut st.end] {
                if let End::Join { strand, .. } = e {
                    *strand = new[*strand];
                }
            }
            st.events.retain(|e| !gone[e.child]);
            for e in &mut st.events {
                e.child = new[e.child];
            }
            self.strands.push(st);
        }
        self.crossings.retain(|c| !gone[c.upper] && !gone[c.lower]);
        for c in &mut self.crossings {
            (c.upper, c.lower) = (new[c.upper], new[c.lower]);
        }
        lost
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::place::plan;

    fn ramp(net: &Network, start: End, end: End, y: f64) -> Strand {
        let raw: Vec<(f64, f64)> = (0..200).map(|i| (i as f64 * 10.0, y)).collect();
        let curve = Curve::from_points(&raw);
        let (origin, dest) = (net.strands[0].origin, net.strands[2].dest);
        Strand { curve, lanes: 1, start, end, events: vec![], origin, dest, cost: 1.0, before: 0.0, after: 0.0 }
    }

    #[test]
    fn removing_a_ramp_takes_its_branches_and_nothing_else() {
        let mut net = Network::new(plan(4, 1, 0.0));
        let side = Side::R;
        let before = net.crossings.len();
        let join = |strand, s| End::Join { strand, s, side };
        for (from, y) in [(0, 500.0), (4, 900.0), (0, 1300.0)] {
            let r = ramp(&net, join(from, 600.0 + y), join(2, 2500.0 + y / 10.0), y);
            net.add(r);
        }
        assert_eq!(net.strands.len(), 7);
        let lost = net.remove(&[4]);
        assert_eq!((lost.len(), net.strands.len()), (2, 5));
        // The survivor moved from place 6 to 4, and its parents know.
        assert!(net.strands[0].events.iter().chain(&net.strands[2].events).all(|e| e.child == 4));
        assert_eq!((net.strands[0].events.len(), net.strands[2].events.len()), (1, 1));
        assert!(net.crossings.iter().all(|c| c.upper < 5 && c.lower < c.upper));
        net.remove(&[4]);
        assert_eq!(net.crossings.len(), before);
    }

    #[test]
    fn finds_every_crossing_once() {
        let line = |a: (f64, f64), b: (f64, f64)| {
            Curve::from_points(&(0..=100).map(|i| i as f64 / 100.0).map(|t| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)).collect::<Vec<_>>())
        };
        let hits = cross(&line((0.0, 0.0), (1000.0, 0.0)), &line((300.0, -400.0), (300.0, 500.0)));
        assert_eq!(hits.len(), 1);
        assert!((hits[0].0 - 300.0).abs() < 20.0 && (hits[0].1 - 400.0).abs() < 20.0);
        assert!((hits[0].2 - std::f64::consts::FRAC_PI_2).abs() < 1e-6);
    }
}
