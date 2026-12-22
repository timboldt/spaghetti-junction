//! The growing road network: strands of pavement that branch off and join one another.
//!
//! A strand is one continuous carriageway or ramp. Splits and merges are recorded as events
//! along it, so adding a ramp never disturbs geometry that is already there.

use crate::curve::{Curve, Pose};
use crate::graph::Side;
use crate::place::{Plan, CARRIAGEWAY_OFFSET};

pub const LANE: f64 = 12.0;
/// Half the pavement width of a one-lane ramp.
pub const RAMP_PAVED: f64 = 10.0;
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
}

impl Network {
    /// Through freeways only.
    pub fn new(plan: Plan) -> Network {
        let mut strands = Vec::new();
        for (a, b, axis) in &plan.trunks {
            for (from, to, line) in [(*a, *b, axis.clone()), (*b, *a, axis.reversed())] {
                strands.push(Strand {
                    curve: line.parallel(CARRIAGEWAY_OFFSET),
                    lanes: 2,
                    start: End::Road(from),
                    end: End::Road(to),
                    events: vec![],
                    origin: from,
                    dest: to,
                });
            }
        }
        Network { plan, strands }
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
        self.strands.push(strand);
    }
}
