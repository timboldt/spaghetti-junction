//! Find one ramp: a best-first search over position and heading.
//!
//! Every move is an arc or a straight, so whatever comes out can be driven. The search
//! starts from every legal exit and may finish at every legal entrance at once. From each
//! state it also tries "shots": arc-straight-arc curves that land exactly on an entrance.
//! Those give the long clean curves; the step-by-step moves bend around obstacles.

use crate::curve::{line_angle, smooth, turn, wrap, Curve, Pose, DS};
use crate::graph::Side;
use crate::network::*;
use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::f64::consts::{PI, TAU};

/// Per-attempt preferences, so different seeds favor different shapes.
#[derive(Clone, Debug)]
pub struct Taste {
    /// Strength of the preference for big radii over short ones.
    pub gentle: f64,
    /// Cost of each road crossed.
    pub crossing: f64,
    /// Cost of putting another exit or entrance on a freeway rather than on a ramp.
    pub freeway_node: f64,
    /// Cost per radian turned beyond a U-turn.
    pub loopiness: f64,
    /// Fixed cost of a loop, so loops stay the exception.
    pub loop_ramp: f64,
    /// Extra cost of a bridge for each other bridge close by, relative to `crossing`.
    pub knot: f64,
    /// Cost of changing from a left bend to a right one, or back.
    pub wobble: f64,
    /// Cost per foot of the trip on roads that already exist.
    pub drive: f64,
    /// Extra cost per foot for a ramp far from the middle of the page.
    pub pull: f64,
}

/// Extra cost per foot at `p`: nothing near the middle, rising toward the edge.
pub fn outlying(page: f64, pull: f64, p: Pose) -> f64 {
    let off = (p.x / page - 0.5).hypot(p.y / page - 0.5);
    pull * ((off - 0.12) / 0.2).clamp(0.0, 1.5)
}

pub const KNOT: f64 = 130.0;

const RADII: [f64; 6] = [215.0, 280.0, 380.0, 540.0, 800.0, 1300.0];
const TIGHTEST: f64 = 215.0;
const MOVES: [f64; 9] =
    [0.0, 1.0 / 1100.0, -1.0 / 1100.0, 1.0 / 520.0, -1.0 / 520.0, 1.0 / 320.0, -1.0 / 320.0, 1.0 / 215.0, -1.0 / 215.0];
const STEP: f64 = 90.0;
const PROBE: f64 = 15.0;
const CELL: f64 = 62.0;
const FINE: f64 = 21.0;

/// Give up after this many states ...
const MAX_POPS: usize = 9000;
const MAX_PROBES: u64 = 700_000;
/// ... or this many after finding a first answer.
const POLISH: usize = 400;
/// Lean toward the goal: slightly less thorough, much faster.
const WEIGHT: f64 = 1.25;
/// The same for the rough map, which already counts nearly everything.
const VIEW: f64 = 1.1;
/// Expected cost per radian of turning still to do.
const BEND: f64 = 200.0;
const BORDER: f64 = 110.0;
/// Within this distance of its own split or merge a ramp may be close to its parent.
const GORE: f64 = 480.0;
const NO_STRAND: usize = usize::MAX;

#[derive(Clone, Copy)]
struct Sample {
    p: Pose,
    next: Pose,
    /// Unit vector along the road.
    dir: (f64, f64),
    s: f64,
    strand: usize,
    half: f64,
    /// Beside or just past a split or merge.
    busy: bool,
    /// So close to a split or merge that nothing may cross here.
    node: bool,
}

/// No bridge within this distance of a split or merge, along the road.
const NODE_CLEAR: f64 = 110.0;

/// How strict to be. The search keeps a margin that smoothing may then use up.
#[derive(Clone, Copy)]
struct Limits {
    gap: f64,
    /// Sine of the shallowest crossing allowed.
    slant: f64,
    own: f64,
}
const SEARCH: Limits = Limits { gap: 10.0, slant: 0.613, own: 1.5 };
const FINAL: Limits = Limits { gap: 6.0, slant: 0.531, own: 3.0 };

/// The part of the ramp being probed: how far along, and what it is attached to.
#[derive(Clone, Copy)]
struct Tie {
    strand: usize,
    s: f64,
    offset: f64,
}

struct Field<'a> {
    net: &'a Network,
    taste: &'a Taste,
    cols: usize,
    cells: Vec<Vec<Sample>>,
    /// Finer squares with any road close enough to matter.
    near: Vec<bool>,
    fine: usize,
    /// What it costs to tear out each strand, if that is allowed at all.
    rip: Option<Vec<f64>>,
    /// `above[a][b]`: strand a is attached to b, perhaps through others. Includes a itself.
    above: Vec<Vec<bool>>,
    /// Strands in the way, noted while `noting` is set.
    hits: RefCell<Vec<usize>>,
    noting: Cell<bool>,
    probes: Cell<u64>,
}

impl<'a> Field<'a> {
    fn new(net: &'a Network, taste: &'a Taste, from: usize, to: usize, rip: Option<Vec<f64>>) -> Self {
        let cols = (net.plan.page / CELL).ceil() as usize + 2;
        let fine = (net.plan.page / FINE).ceil() as usize + 2;
        let mut f = Field { net, taste, cols, cells: vec![Vec::new(); cols * cols], near: vec![false; fine * fine], fine, rip, above: Vec::new(), hits: RefCell::default(), noting: Cell::new(false), probes: Cell::new(0) };
        if f.rip.is_some() {
            for i in 0..net.strands.len() {
                let mut row = vec![false; net.strands.len()];
                for p in net.parents(i) {
                    for (r, a) in row.iter_mut().zip(&f.above[p]) {
                        *r |= a;
                    }
                }
                row[i] = true;
                f.above.push(row);
            }
        }
        for (i, st) in net.strands.iter().enumerate() {
            let zones: Vec<(f64, f64)> = (0..st.events.len())
                .map(|e| {
                    let (a, b) = st.aux_range(e);
                    if st.events[e].merge { (a - PEEL, b) } else { (a, b + PEEL) }
                })
                .collect();
            let n = (st.curve.len / 15.0).ceil();
            let at = |k: f64| st.curve.len * k / n;
            for k in 0..n as usize {
                let s = at(k as f64);
                let busy = zones.iter().any(|z| s >= z.0 && s <= z.1);
                f.push(Sample {
                    p: st.curve.at(s),
                    next: st.curve.at(at(k as f64 + 1.0)),
                    dir: (0.0, 0.0),
                    s,
                    strand: i,
                    half: st.half_paved(),
                    busy,
                    node: st.events.iter().any(|e| (e.s - s).abs() < NODE_CLEAR),
                });
            }
        }
        // Keep the way clear for roads that aren't connected yet.
        for r in 0..net.plan.roads.len() {
            let mut stub = |p: Pose| {
                for k in 0..40 {
                    let at = |k: i32| p.drive(0.0, k as f64 * 15.0);
                    f.push(Sample { p: at(k), next: at(k + 1), dir: (0.0, 0.0), s: 0.0, strand: NO_STRAND, half: RAMP_PAVED, busy: true, node: false });
                }
            };
            if !net.has_origin(r) && r != from {
                stub(net.entry(r));
            }
            if !net.has_dest(r) && r != to {
                stub(net.exit(r).drive(0.0, -600.0));
            }
        }
        f
    }

    /// Count work done, in units of about one probe.
    fn charge(&self, work: u64) {
        self.probes.set(self.probes.get() + work);
    }

    /// The price of tearing out `strand`, which is in the way of a ramp tied to `a` and `b`.
    fn tear(&self, strand: usize, a: Tie, b: Tie) -> Option<f64> {
        let rip = self.rip.as_ref()?;
        if strand >= rip.len() || self.net.strands[strand].lanes > 1 {
            return None;
        }
        for t in [a, b] {
            if t.strand < rip.len() && self.above[t.strand][strand] {
                return None;
            }
        }
        if self.noting.get() && !self.hits.borrow().contains(&strand) {
            self.hits.borrow_mut().push(strand);
        }
        Some(rip[strand])
    }

    /// The price of a bridge at `p`: more on a slant, and more where others are close by.
    fn bridge(&self, p: Pose, angle: f64) -> f64 {
        let near = self.net.crossings.iter().filter(|c| (c.x - p.x).abs() < KNOT && (c.y - p.y).abs() < KNOT).count();
        self.taste.crossing * (1.0 + 2.0 * angle.cos().powi(2) + self.taste.knot * near.min(8) as f64)
    }

    /// Does another road cross `strand` close to station `s`?
    fn crossed_near(&self, strand: usize, s: f64) -> Vec<usize> {
        let near = |c: &&Crossing| c.upper == strand && (c.s_upper - s).abs() < NODE_CLEAR || c.lower == strand && (c.s_lower - s).abs() < NODE_CLEAR;
        self.net.crossings.iter().filter(near).map(|c| if c.upper == strand { c.lower } else { c.upper }).collect()
    }

    fn cell(&self, p: Pose) -> (usize, usize) {
        let c = |v: f64| ((v / CELL).floor() + 1.0).clamp(0.0, self.cols as f64 - 1.0) as usize;
        (c(p.x), c(p.y))
    }

    fn square(&self, p: Pose) -> (usize, usize) {
        let c = |v: f64| ((v / FINE) + 1.0).clamp(0.0, self.fine as f64 - 1.0) as usize;
        (c(p.x), c(p.y))
    }

    fn push(&mut self, mut s: Sample) {
        s.dir = (s.p.th.cos(), s.p.th.sin());
        let (x, y) = self.cell(s.p);
        self.cells[y * self.cols + x].push(s);
        let reach = (CELL / FINE) as usize + 1;
        let (x, y) = self.square(s.p);
        for y in y.saturating_sub(reach)..(y + reach + 1).min(self.fine) {
            self.near[y * self.fine + x.saturating_sub(reach)..y * self.fine + (x + reach + 1).min(self.fine)].fill(true);
        }
    }

    /// Cost of driving from `a` to `b` (a short hop), beyond its length; None if it isn't
    /// allowed. `gone` and `left` are distances from the ramp's start and to its end.
    #[allow(clippy::too_many_arguments)]
    fn probe(&self, a: Pose, b: Pose, gone: f64, left: f64, start: Tie, end: Tie, lim: Limits) -> Option<f64> {
        self.charge(1);
        let page = self.net.plan.page;
        let inside = |v: f64| v > BORDER && v < page - BORDER;
        let stub = (start.strand == NO_STRAND && gone < 600.0) || (end.strand == NO_STRAND && left < 600.0);
        if !(inside(b.x) && inside(b.y)) && !stub {
            return None;
        }
        let (x, y) = self.square(b);
        let base = a.dist(b) * outlying(page, self.taste.pull, b);
        if !self.near[y * self.fine + x] {
            return Some(base);
        }
        let (cx, cy) = self.cell(b);
        let mut cost = base;
        let mut nearest = f64::INFINITY;
        let hop = a.dist(b);
        let (sin, cos) = b.th.sin_cos();
        for y in cy.saturating_sub(1)..(cy + 2).min(self.cols) {
            for x in cx.saturating_sub(1)..(cx + 2).min(self.cols) {
                for q in &self.cells[y * self.cols + x] {
                    let (dx, dy) = (q.p.x - b.x, q.p.y - b.y);
                    let d = dx * dx + dy * dy;
                    if d > CELL * CELL {
                        continue;
                    }
                    let d = d.sqrt();
                    let mut own = false;
                    for (tie, dist) in [(start, gone), (end, left)] {
                        if q.strand == tie.strand && tie.strand != NO_STRAND && dist < GORE && (q.s - tie.s).abs() < 700.0 {
                            own = true;
                            if d < tie.offset - lim.own {
                                return None;
                            }
                        }
                    }
                    if own {
                        continue;
                    }
                    let shallow = (q.dir.0 * sin - q.dir.1 * cos).abs() < lim.slant;
                    let need = RAMP_PAVED + q.half + lim.gap + if q.busy { 6.0 } else { 0.0 };
                    if shallow {
                        if d < need {
                            cost += 0.12 * self.tear(q.strand, start, end)?;
                            continue;
                        }
                        nearest = nearest.min(d - need);
                    }
                    if d < 32.0 && segments_cross(a, b, q.p, q.next) {
                        if shallow || q.node || gone.min(left) < NODE_CLEAR {
                            cost += self.tear(q.strand, start, end)?;
                            continue;
                        }
                        cost += self.bridge(b, line_angle(q.p.th, b.th));
                        if q.busy {
                            cost += 500.0;
                        }
                        // Leave room to climb.
                        let climb = gone.min(left);
                        if climb < 420.0 {
                            cost += (420.0 - climb) * 2.0;
                        }
                    }
                }
            }
        }
        if nearest < 8.0 {
            cost += hop * 0.25;
        } else if nearest < 60.0 {
            cost -= hop * 0.12; // tidy bundles of parallel ramps
        }
        Some(cost)
    }

    /// `probe` along a whole path. Gives up once the cost passes `most`.
    #[allow(clippy::too_many_arguments)]
    fn probe_path(&self, p: &[Pose], gone: f64, left: f64, start: Tie, end: Tie, lim: Limits, most: f64) -> Option<f64> {
        let mut acc = vec![0.0; p.len()];
        for i in 1..p.len() {
            acc[i] = acc[i - 1] + p[i - 1].dist(p[i]);
        }
        let total = acc[p.len() - 1];
        // Most bad paths are bad for a long way, so look here and there first.
        if p.len() > 20 && !self.noting.get() {
            let mut cost = 0.0;
            for i in (8..p.len()).step_by(8) {
                cost += self.probe(p[i - 1], p[i], gone + acc[i], left + total - acc[i], start, end, lim)?;
                if cost > most + 100.0 {
                    return None;
                }
            }
        }
        let mut cost = 0.0;
        for i in 1..p.len() {
            cost += self.probe(p[i - 1], p[i], gone + acc[i], left + total - acc[i], start, end, lim)?;
            if cost > most {
                return None;
            }
        }
        Some(cost)
    }
}

fn segments_cross(a: Pose, b: Pose, c: Pose, d: Pose) -> bool {
    let side = |p: Pose, q: Pose, r: Pose| (q.x - p.x) * (r.y - p.y) - (q.y - p.y) * (r.x - p.x);
    (side(a, b, c) > 0.0) != (side(a, b, d) > 0.0) && (side(c, d, a) > 0.0) != (side(c, d, b) > 0.0)
}

/// A place where the ramp can start or finish, with the fixed piece of ramp that belongs
/// to it. `pose` is where the free part begins or ends.
#[derive(Clone)]
struct Port {
    end: End,
    tie: Tie,
    pose: Pose,
    k: f64,
    /// In travel order.
    fixed: Vec<Pose>,
    cost: f64,
    /// Driving between here and the page edge on roads that already exist.
    drive: f64,
    /// Strands that must go to make room.
    rips: Vec<usize>,
}

impl Port {
    fn reach(&self) -> f64 {
        (self.fixed.len() - 1) as f64 * DS
    }
}

/// Every legal exit for traffic from `road` (or entrance for traffic to it).
fn ports(f: &Field, road: usize, merge: bool) -> Vec<Port> {
    let net = f.net;
    let free = Tie { strand: NO_STRAND, s: 0.0, offset: 0.0 };
    if !(if merge { net.has_dest(road) } else { net.has_origin(road) }) {
        const STUB: f64 = 420.0;
        let from = if merge { net.exit(road).drive(0.0, -STUB) } else { net.entry(road) };
        let fixed: Vec<Pose> = (0..=(STUB / DS) as usize).map(|i| from.drive(0.0, i as f64 * DS)).collect();
        let pose = if merge { fixed[0] } else { fixed[fixed.len() - 1] };
        return vec![Port { end: End::Road(road), tie: free, pose, k: 0.0, fixed, cost: 0.0, drive: 0.0, rips: vec![] }];
    }
    let mut out = Vec::new();
    for (i, st) in net.strands.iter().enumerate() {
        if (if merge { st.dest } else { st.origin }) != road {
            continue;
        }
        let len = st.curve.len;
        let trunk = st.lanes > 1;
        // Splits must stay upstream of every merge, and the other way round.
        let (mut lo, mut hi) = if f.rip.is_some() {
            (0.0, len)
        } else if merge {
            (st.last_diverge(), len)
        } else {
            (0.0, st.first_merge())
        };
        lo = lo.max(if matches!(st.start, End::Road(_)) { 420.0 } else { 300.0 });
        hi = hi.min(len - if matches!(st.end, End::Road(_)) { 420.0 } else { 300.0 });
        let clear = if trunk { 500.0 } else { 400.0 };
        let mut s = lo;
        while s <= hi {
            let here = s;
            s += 50.0;
            let wrong = |e: &&Event| (e.s - here).abs() < clear || e.merge != merge && (e.s < here) == e.merge;
            let rips: Vec<usize> = st.events.iter().filter(wrong).map(|e| e.child).collect();
            if !rips.is_empty() && f.rip.is_none() {
                continue;
            }
            // Clear of the pieces where this strand itself peels off or joins.
            let before = if merge { PEEL } else { st.taper() };
            let after = if merge { st.taper() } else { PEEL };
            if matches!(st.start, End::Join { .. }) && here < before + 120.0
                || matches!(st.end, End::Join { .. }) && len - here < after + 120.0
            {
                continue;
            }
            for side in [Side::R, Side::L] {
                if let Some(p) = port(f, i, here, side, merge, &rips) {
                    out.push(p);
                }
            }
        }
    }
    out
}

fn port(f: &Field, strand: usize, s: f64, side: Side, merge: bool, rips: &[usize]) -> Option<Port> {
    let st = &f.net.strands[strand];
    let mut rips = rips.to_vec();
    rips.extend(f.crossed_near(strand, s));
    rips.sort();
    rips.dedup();
    let (o, sg) = (st.branch_offset(), side.sign());
    let n = (PEEL / DS) as usize;
    let fixed: Vec<Pose> = (0..=n)
        .map(|i| {
            let t = i as f64 * DS;
            let (u, station) = if merge { (PEEL - t, s - PEEL + t) } else { (t, s + t) };
            let (lat, turn) = peel(u);
            let mut p = st.curve.at(station).offset(sg * (o + lat));
            p.th += sg * if merge { -turn } else { turn };
            p
        })
        .collect();
    let tie = Tie { strand, s, offset: o };
    let none = Tie { strand: NO_STRAND - 1, s: 0.0, offset: 0.0 };
    // The added lane needs room as well as the ramp.
    let (a, b) = if merge { (s, s + st.taper()) } else { (s - st.taper(), s) };
    let lane: Vec<Pose> = st.curve.span(a.max(0.0), b.min(st.curve.len), PROBE).iter().map(|p| p.offset(sg * o)).collect();
    let coarse: Vec<Pose> = fixed.iter().step_by(3).copied().collect();
    let (gone, left, from, to) = if merge { (1e6, 0.0, none, tie) } else { (0.0, 1e6, tie, none) };
    let mut cost = 0.0;
    for &r in &rips {
        cost += f.tear(r, from, to)?;
    }
    cost += f.probe_path(&coarse, gone, left, from, to, SEARCH, f64::INFINITY)?;
    for w in lane.windows(2) {
        // A road may pass under the added lane, but not right at the split.
        let away = NODE_CLEAR + 1.0;
        cost += f.probe(w[0], w[1], gone.max(away), left.max(away), from, to, SEARCH)?;
    }
    // Bridges right at a split or merge are ugly even when the parent does the crossing.
    if st.lanes > 1 {
        cost += f.taste.freeway_node;
    }
    if side == Side::L {
        cost += if st.lanes > 1 { 2500.0 } else { 60.0 };
    }
    let drive = if merge { st.after + st.curve.len - s } else { st.before + s };
    cost += f.taste.drive * drive;
    let end = if merge { 0 } else { n };
    let k = st.curve.curvature(s) + sg / PEEL_RADIUS;
    Some(Port { end: End::Join { strand, s, side }, tie, pose: fixed[end], k, fixed, cost, drive, rips })
}

/// Within 0.005 radians, which is plenty for a guess.
fn quick_atan2(y: f64, x: f64) -> f64 {
    let (a, b) = (x.abs().max(y.abs()), x.abs().min(y.abs()));
    if a < 1e-9 {
        return 0.0;
    }
    let t = b / a;
    let r = t * (PI / 4.0 + 0.273 * (1.0 - t));
    let r = if y.abs() > x.abs() { PI / 2.0 - r } else { r };
    let r = if x < 0.0 { PI - r } else { r };
    if y < 0.0 { -r } else { r }
}

/// A rough map of the cost still to come from anywhere on the page, bridges included. It
/// ignores headings and tight spots, but tells the search which way round is promising.
struct Outlook {
    size: usize,
    cost: Vec<f64>,
    /// Which way to go.
    dir: Vec<f64>,
}
const BLOCK: f64 = 50.0;

impl Outlook {
    fn new(net: &Network, taste: &Taste, goals: &[Port]) -> Outlook {
        let size = (net.plan.page / BLOCK).ceil() as usize + 1;
        let block = |p: Pose| {
            let c = |v: f64| (v / BLOCK).clamp(0.0, size as f64 - 1.0) as usize;
            c(p.y) * size + c(p.x)
        };
        // Which strands pass through each block.
        let mut on = vec![[0u64; 3]; size * size];
        for (i, st) in net.strands.iter().enumerate() {
            for p in st.curve.pts.iter().step_by(4) {
                on[block(*p)][(i / 64).min(2)] |= 1 << (i % 64);
            }
        }
        let mut o = Outlook { size, cost: vec![f64::INFINITY; size * size], dir: vec![0.0; size * size] };
        let mut next = vec![usize::MAX; size * size];
        let mut open = BinaryHeap::new();
        for g in goals {
            let b = block(g.pose);
            if g.cost < o.cost[b] {
                o.cost[b] = g.cost;
                open.push(Entry(g.cost, b));
            }
        }
        while let Some(Entry(c, b)) = open.pop() {
            if c > o.cost[b] {
                continue;
            }
            let mut to = b;
            for _ in 0..4 {
                if next[to] != usize::MAX {
                    to = next[to];
                }
            }
            let (x, y) = ((b % size) as i64, (b / size) as i64);
            o.dir[b] = ((to / size) as f64 - y as f64).atan2((to % size) as f64 - x as f64);
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)] {
                let (u, v) = (x + dx, y + dy);
                if u < 2 || v < 2 || u + 2 >= size as i64 || v + 2 >= size as i64 {
                    continue;
                }
                let a = v as usize * size + u as usize;
                // Driving from a to b: a bridge for every road in b that isn't also in a.
                let bridges: u32 = on[a].iter().zip(&on[b]).map(|(p, q)| (q & !p).count_ones()).sum();
                let hop = BLOCK * if dx != 0 && dy != 0 { 1.4 } else { 1.0 };
                let cost = c + hop + 1.2 * taste.crossing * bridges as f64;
                if cost < o.cost[a] {
                    o.cost[a] = cost;
                    next[a] = b;
                    open.push(Entry(cost, a));
                }
            }
        }
        // Reaching a goal means driving up beside its own strand, which isn't a bridge.
        o.cost.iter_mut().for_each(|c| *c = (*c - taste.crossing).max(0.0));
        o
    }

    fn at(&self, p: Pose) -> f64 {
        let c = |v: f64| (v / BLOCK).clamp(0.0, self.size as f64 - 1.0) as usize;
        let b = c(p.y) * self.size + c(p.x);
        self.cost[b] * VIEW + BEND * wrap(self.dir[b] - p.th).abs()
    }
}

struct Node {
    pose: Pose,
    k: f64,
    g: f64,
    gone: f64,
    parent: usize,
    port: usize,
    turned: f64,
    /// Which way it last turned: 1 right, -1 left.
    lean: f64,
    depth: u32,
}

#[derive(PartialEq)]
struct Entry(f64, usize);
impl Eq for Entry {}
impl Ord for Entry {
    fn cmp(&self, o: &Self) -> Ordering {
        o.0.total_cmp(&self.0).then(o.1.cmp(&self.1))
    }
}
impl PartialOrd for Entry {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

#[derive(Clone, Copy)]
struct Shot {
    cost: f64,
    goal: usize,
    segs: [(f64, f64); 3],
}

struct Pricer<'a>(&'a Taste);
impl Pricer<'_> {
    fn arc(&self, k: f64, len: f64) -> f64 {
        len * (1.0 + self.0.gentle * (TIGHTEST * k).powi(2))
    }
    /// One arc through `turn` radians. Loops are expected to be slow and tight.
    fn sweep(&self, k: f64, turn: f64) -> f64 {
        let len = turn / k.abs();
        if turn > 3.4 { self.0.loop_ramp + len * (1.8 + 0.25 * self.0.gentle * (TIGHTEST * k).powi(2)) } else { self.arc(k, len) }
    }
    /// Changing the wheel angle; going straight from left to right costs double.
    fn steer(&self, k0: f64, k1: f64) -> f64 {
        let d = (k1 - k0).abs();
        if d < 1e-6 { 0.0 } else { 25.0 + d * TIGHTEST * 90.0 }
    }
}

/// The finished ramp and what it cost.
pub struct Found {
    pub strand: Strand,
    /// Strands it runs into, to be torn out. Empty unless that was allowed.
    pub rips: Vec<usize>,
}

/// The cheapest ramp found from one road to another. With `rip` (a price per strand) it may
/// also go where other ramps are in the way. Ignores anything that costs more than `limit`. Adds the work done to `work`.
pub fn find_ramp(net: &Network, taste: &Taste, from: usize, to: usize, rip: Option<Vec<f64>>, limit: f64, work: &mut u64) -> Option<Found> {
    let field = Field::new(net, taste, from, to, rip);
    let found = search(&field, from, to, limit);
    *work += field.probes.get();
    found
}

fn search(field: &Field, from: usize, to: usize, mut limit: f64) -> Option<Found> {
    let (net, taste) = (field.net, field.taste);
    let starts = ports(field, from, false);
    let goals = ports(field, to, true);
    let price = Pricer(taste);
    if starts.is_empty() || goals.is_empty() {
        return None;
    }

    let size = (net.plan.page / 60.0).ceil() as usize + 1;
    let mut seen = vec![f32::INFINITY; size * size * 36 * 5];
    let key = |p: Pose, k: f64| {
        let c = |v: f64| ((v / 60.0) as usize).min(size - 1);
        let h = (turn(p.th) / TAU * 36.0) as usize % 36;
        let b = ((k * TIGHTEST * 2.0).round() + 2.0).clamp(0.0, 4.0) as usize;
        (((c(p.y) * size + c(p.x)) * 36) + h) * 5 + b
    };
    // Distance left, plus something for the turning that is bound to be needed.
    let ahead = |p: Pose, g: &Port| {
        let toward = quick_atan2(g.pose.y - p.y, g.pose.x - p.x);
        p.dist(g.pose) + BEND * (wrap(toward - p.th).abs() + wrap(g.pose.th - toward).abs())
    };
    let outlook = Outlook::new(net, taste, &goals);
    field.charge(10_000);
    let guess = |p: Pose| {
        outlook.at(p).max(goals.iter().fold(f64::INFINITY, |least, g| {
            if WEIGHT * p.dist(g.pose) + g.cost >= least { least } else { least.min(WEIGHT * ahead(p, g) + g.cost) }
        }))
    };

    let mut nodes: Vec<Node> = Vec::new();
    let mut open = BinaryHeap::new();
    for (i, s) in starts.iter().enumerate() {
        open.push(Entry(s.cost + guess(s.pose), i));
        nodes.push(Node { pose: s.pose, k: s.k, g: s.cost, gone: s.reach(), parent: NO_STRAND, port: i, turned: 0.0, lean: s.k.signum(), depth: 0 });
    }
    let mut best: Vec<(f64, usize, Shot)> = Vec::new();
    let mut shots: Vec<Shot> = Vec::new();
    let mut near: Vec<(f64, usize)> = Vec::new();
    let mut pops = 0;
    let mut stop_at = MAX_POPS;
    while let Some(Entry(f, i)) = open.pop() {
        pops += 1;
        if f >= limit || pops > stop_at || field.probes.get() > MAX_PROBES {
            break;
        }
        let Node { pose, k, g, gone, port, turned, lean, parent, depth } = nodes[i];
        let first = parent == NO_STRAND;
        if !first && g as f32 > seen[key(pose, k)] + 0.01 {
            continue;
        }

        shots.clear();
        // Shooting again from further along the same curve rarely finds anything new.
        let aim = first || nodes[parent].k != k || depth % 3 == 0;
        near.clear();
        if aim {
            near.extend(goals.iter().enumerate().map(|(gi, goal)| (g + goal.cost + ahead(pose, goal), gi)));
            near.retain(|n| n.0 < limit);
            near.sort_by(|a, b| a.0.total_cmp(&b.0));
        }
        let most = if first { 60 } else { 12 };
        // Only the cheapest few will be tried, so don't look at goals that can't be among them.
        let mut cut = limit;
        for &(least, gi) in near.iter().take(most) {
            if least >= cut {
                break;
            }
            let goal = &goals[gi];
            field.charge(8);
            fan(pose, k, turned, lean, goal, gi, g + goal.cost, &price, taste, cut, first, &mut shots);
            if shots.len() > most {
                shots.select_nth_unstable_by(most - 1, |a, b| a.cost.total_cmp(&b.cost));
                shots.truncate(most);
                cut = shots[most - 1].cost;
            }
        }
        shots.sort_by(|a, b| a.cost.total_cmp(&b.cost));
        for shot in &shots {
            if shot.cost >= limit {
                break;
            }
            let goal = &goals[shot.goal];
            let path = trace(pose, &shot.segs, PROBE);
            if let Some(extra) = field.probe_path(&path, gone, goal.reach(), starts[port].tie, goal.tie, SEARCH, limit - shot.cost + 200.0) {
                if shot.cost + extra < limit && !tangled(&chain(&nodes, i, &starts, shot, goal, 25.0)) {
                    limit = shot.cost + extra;
                    best.push((limit, i, *shot));
                    stop_at = stop_at.min(pops + POLISH);
                }
            }
        }

        for &nk in &MOVES {
            // One notch at a time from hard left to hard right.
            if nk * k < 0.0 && (nk - k).abs() * TIGHTEST > 1.1 {
                continue;
            }
            let turned = turned + nk * STEP;
            if turned.abs() > 5.2 {
                continue;
            }
            let mut ng = g + price.arc(nk, STEP) + price.steer(k, nk);
            let lean = if nk == 0.0 { lean } else { nk.signum() };
            if lean != nodes[i].lean {
                ng += taste.wobble;
            }
            if turned.abs() > PI {
                ng += (taste.loopiness + taste.loop_ramp) * (nk * STEP).abs();
            }
            let end = pose.drive(nk, STEP);
            if ng >= limit || ng as f32 >= seen[key(end, nk)] {
                continue;
            }
            let path = trace(pose, &[(nk, STEP)], PROBE);
            let Some(extra) = field.probe_path(&path, gone, 1e6, starts[port].tie, Tie { strand: NO_STRAND - 1, s: 0.0, offset: 0.0 }, SEARCH, limit - ng + 200.0) else {
                continue;
            };
            ng += extra;
            let slot = &mut seen[key(end, nk)];
            if ng as f32 >= *slot {
                continue;
            }
            *slot = ng as f32;
            let f = ng + guess(end);
            if f < limit {
                open.push(Entry(f, nodes.len()));
                nodes.push(Node { pose: end, k: nk, g: ng, gone: gone + STEP, parent: i, port, turned, lean, depth: depth + 1 });
            }
        }
    }

    // Best first; a path that can't be smoothed within limits falls back to the next.
    for (cost, node, shot) in best.into_iter().rev().take(6) {
        let (start, goal) = (&starts[nodes[node].port], &goals[shot.goal]);
        let raw = chain(&nodes, node, &starts, &shot, goal, DS);
        let raw = Curve::from_points(&raw.iter().map(|p| (p.x, p.y)).collect::<Vec<_>>());
        let pts: Vec<(f64, f64)> = raw.pts.iter().map(|p| (p.x, p.y)).collect();
        // The longer the easing the better it flows, as far as there is room.
        for reach in [150.0, 100.0, 68.0, 45.0, 32.0, 22.0, 12.0] {
            let curve = Curve::from_points(&smooth(&pts, reach));
            if curve.min_radius() < 172.0 || crosses_itself(&curve) {
                continue;
            }
            let probe = curve.span(0.0, curve.len, 10.0);
            field.hits.borrow_mut().clear();
            field.noting.set(true);
            let fits = field.probe_path(&probe, 0.0, 0.0, start.tie, goal.tie, FINAL, f64::INFINITY).is_some();
            // Anything torn out must not be holding up this very ramp.
            let safe = start.rips.iter().chain(&goal.rips).all(|&r| field.tear(r, start.tie, goal.tie).is_some());
            field.noting.set(false);
            let greedy = reach > 50.0 && field.hits.borrow().len() > start.rips.len() + goal.rips.len();
            if !fits || !safe || greedy {
                continue;
            }
            let rips = field.hits.borrow().clone();
            let strand = Strand { curve, lanes: 1, start: start.end, end: goal.end, events: vec![], origin: from, dest: to, cost, before: start.drive, after: goal.drive };
            return Some(Found { strand, rips });
        }
    }
    None
}

/// All arc-straight-arc curves from a pose to a goal, over a set of radii.
#[allow(clippy::too_many_arguments)]
fn fan(p: Pose, k: f64, turned: f64, lean: f64, goal: &Port, gi: usize, base: f64, price: &Pricer, taste: &Taste, limit: f64, all: bool, out: &mut Vec<Shot>) {
    let q = goal.pose;
    let step = if all { 1 } else { 2 };
    for r1 in RADII.iter().step_by(step) {
        for s1 in [1.0, -1.0] {
            let c1 = p.offset(s1 * r1);
            for r2 in RADII.iter().step_by(step) {
                for s2 in [1.0, -1.0] {
                    let c2 = q.offset(s2 * r2);
                    let (dx, dy) = (c2.x - c1.x, c2.y - c1.y);
                    let d = (dx * dx + dy * dy).sqrt();
                    let across = s2 * r2 - s1 * r1;
                    if d <= across.abs() + 1.0 {
                        continue;
                    }
                    let len = (d * d - across * across).sqrt();
                    if base + len >= limit {
                        continue;
                    }
                    let th = (dy * len - dx * across).atan2(dx * len + dy * across);
                    let t1 = turn(s1 * (th - p.th));
                    let t2 = turn(s2 * (q.th - th));
                    if t1 > 5.2 || t2 > 5.2 {
                        continue;
                    }
                    let (k1, k2) = (s1 / r1, s2 / r2);
                    let mut cost = base + price.sweep(k1, t1) + len + price.sweep(k2, t2);
                    cost += price.steer(k, k1) + price.steer(k1, 0.0) + price.steer(0.0, k2) + price.steer(k2, goal.k);
                    // Count how often it changes from left to right or back.
                    let real = |t: f64, r: f64| t * r > 20.0;
                    let mut lean = lean;
                    for (s, t, r) in [(s1, t1, *r1), (s2, t2, *r2)] {
                        if real(t, r) && s != lean {
                            cost += taste.wobble;
                            lean = s;
                        }
                    }
                    if goal.k * lean < 0.0 {
                        cost += taste.wobble;
                    }
                    // A straight too short to notice between opposite curves is a wiggle.
                    if len < 150.0 && s1 != s2 {
                        cost += (150.0 - len) * 2.0;
                    }
                    let total = turned + s1 * t1 + s2 * t2;
                    let peak = total.abs().max((turned + s1 * t1).abs());
                    cost += taste.loopiness * (peak - turned.abs().max(PI)).max(0.0);
                    if cost < limit {
                        out.push(Shot { cost, goal: gi, segs: [(k1, t1 * r1), (0.0, len), (k2, t2 * r2)] });
                    }
                }
            }
        }
    }
}

/// The whole ramp as points: fixed start, the moves up to `node`, the shot, fixed end.
fn chain(nodes: &[Node], node: usize, starts: &[Port], shot: &Shot, goal: &Port, step: f64) -> Vec<Pose> {
    let mut ks = Vec::new();
    let mut n = node;
    while nodes[n].parent != NO_STRAND {
        ks.push((nodes[n].k, STEP));
        n = nodes[n].parent;
    }
    ks.reverse();
    ks.extend(shot.segs);
    let start = &starts[nodes[n].port];
    let every = (step / DS) as usize;
    let mut raw: Vec<Pose> = start.fixed.iter().step_by(every).copied().collect();
    raw.extend(&trace(start.pose, &ks, step)[1..]);
    raw.extend(goal.fixed[1..].iter().step_by(every));
    raw
}

fn trace(mut p: Pose, segs: &[(f64, f64)], step: f64) -> Vec<Pose> {
    let mut out = vec![p];
    for &(k, len) in segs {
        if len < 0.01 {
            continue;
        }
        let n = (len / step).ceil() as usize;
        for i in 1..=n {
            out.push(p.drive(k, len * i as f64 / n as f64));
        }
        p = out[out.len() - 1];
    }
    out
}

fn crosses_itself(c: &Curve) -> bool {
    tangled(&c.span(0.0, c.len, 25.0))
}

/// Does a path sampled about every 25 ft cross itself, or nearly?
fn tangled(p: &[Pose]) -> bool {
    (0..p.len()).any(|i| {
        let mut j = i + 12;
        while j < p.len() {
            let d = p[i].dist(p[j]);
            if d < 70.0 && wrap(p[i].th - p[j].th).abs() < 2.6 || d < 34.0 {
                return true;
            }
            j += ((d - 70.0) / 26.0).max(1.0) as usize;
        }
        false
    })
}
