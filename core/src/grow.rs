//! Ramp search and growth (build step 3).
//!
//! Every path is a run of pavement. A new ramp leaves pavement that carries only its origin
//! and joins pavement that carries only its destination, so on every trip all splits come
//! before all merges. A ramp is: a lane beside the parent, an arc-straight-arc path, then a
//! lane beside the road it joins.

use crate::geom::{heading_at, line_angle, resample, Csc, Pose, V};
use crate::graph::Movement;
use crate::rng::Rng;
use crate::roads::{min_radius, Layout, STEP};
use std::f64::consts::PI;

pub const RADII: [f64; 6] = [210.0, 300.0, 430.0, 620.0, 900.0, 1400.0];
/// Cost of turning, in feet of pavement per radian at a one-foot radius.
const TIGHTNESS: f64 = 500_000.0;
/// Extra cost per radian a ramp turns beyond a half circle, which keeps loops rare.
const LOOPING: f64 = 2600.0;
/// Lateral offset of a ramp's auxiliary lane beside a freeway, and beside another ramp.
const FREEWAY_AUX: f64 = 24.0;
const RAMP_AUX: f64 = 18.0;
/// Lengths of the deceleration and acceleration lanes, in samples.
pub const DECEL: usize = 22;
pub const ACCEL: usize = 30;
/// Minimum samples between two nodes on the same pavement.
const NODE_GAP: usize = 65;
/// Over this many samples beside its own diverge or merge, a ramp may run close to the parent.
const ZONE: usize = 75;
/// Shallowest angle at which two paths may come close (the output format requires 20°).
const MIN_CROSS: f64 = 34.0 * PI / 180.0;

#[derive(Clone, Copy, Debug)]
pub struct Attach {
    pub path: usize,
    pub idx: usize,
    /// +1 right, -1 left of the parent's direction of travel.
    pub side: f64,
}

pub struct Path {
    pub pts: Vec<V>,
    pub hdg: Vec<f64>,
    pub freeway: bool,
    pub origin: usize,
    pub dest: usize,
    pub start: Option<Attach>,
    pub end: Option<Attach>,
}

/// Stretch of one path used by a movement, as sample indices.
#[derive(Clone, Copy)]
struct Leg {
    path: usize,
    from: usize,
    to: usize,
}

pub struct Network {
    pub paths: Vec<Path>,
    routes: Vec<(Movement, Vec<Leg>)>,
    pub cost: f64,
}

impl Network {
    /// A network grown elsewhere, ready to be cut into a graph.
    pub(crate) fn from_paths(paths: Vec<Path>, cost: f64) -> Network {
        Network { paths, routes: Vec::new(), cost }
    }
}

/// Where a ramp can start or end.
struct Port {
    attach: Option<Attach>,
    /// Samples before (diverge) or after (merge) the free arc-straight-arc part.
    fixed: Vec<V>,
    pose: Pose,
    penalty: f64,
}

struct Grid {
    cell: f64,
    n: usize,
    cells: Vec<Vec<(u32, u32)>>,
}

impl Grid {
    fn new(size: f64) -> Grid {
        let cell = 44.0;
        let n = (size / cell) as usize + 8;
        Grid { cell, n, cells: vec![Vec::new(); n * n] }
    }
    fn coord(&self, v: f64) -> usize {
        ((v / self.cell) as isize + 4).clamp(1, self.n as isize - 2) as usize
    }
    fn add(&mut self, p: V, path: usize, idx: usize) {
        let k = self.coord(p.y) * self.n + self.coord(p.x);
        self.cells[k].push((path as u32, idx as u32));
    }
    fn near(&self, p: V) -> impl Iterator<Item = (usize, usize)> + '_ {
        let (x, y) = (self.coord(p.x), self.coord(p.y));
        (y - 1..=y + 1)
            .flat_map(move |j| (x - 1..=x + 1).map(move |i| j * self.n + i))
            .flat_map(move |k| self.cells[k].iter().map(|&(a, b)| (a as usize, b as usize)))
    }
}

struct Grower<'a> {
    layout: &'a Layout,
    net: Network,
    grid: Grid,
    nodes: Vec<V>,
}

impl<'a> Grower<'a> {
    fn new(layout: &'a Layout) -> Self {
        let mut g = Grower {
            layout,
            net: Network { paths: Vec::new(), routes: Vec::new(), cost: 0.0 },
            grid: Grid::new(layout.size),
            nodes: Vec::new(),
        };
        for (from, to, pts, _) in &layout.carriageways {
            let id = g.net.paths.len();
            let len = pts.len();
            g.push_path(pts.clone(), true, *from, *to, None, None);
            g.net.routes.push((Movement { from: *from, to: *to }, vec![Leg { path: id, from: 0, to: len - 1 }]));
        }
        g
    }

    fn push_path(&mut self, pts: Vec<V>, freeway: bool, origin: usize, dest: usize, start: Option<Attach>, end: Option<Attach>) {
        let id = self.net.paths.len();
        let hdg = (0..pts.len()).map(|i| heading_at(&pts, i)).collect();
        for (i, &p) in pts.iter().enumerate() {
            self.grid.add(p, id, i);
        }
        self.net.paths.push(Path { pts, hdg, freeway, origin, dest, start, end });
    }

    /// Whether every movement over segment `k` of `path` satisfies `ok` (and at least one does).
    fn carries_only(&self, path: usize, k: usize, ok: impl Fn(Movement) -> bool) -> bool {
        let mut any = false;
        for (m, legs) in &self.net.routes {
            if legs.iter().any(|l| l.path == path && l.from <= k && k < l.to) {
                if !ok(*m) {
                    return false;
                }
                any = true;
            }
        }
        any
    }

    /// Sample indices on `path` already used by nodes.
    fn taken(&self, path: usize) -> Vec<usize> {
        self.net
            .paths
            .iter()
            .flat_map(|p| [p.start, p.end])
            .flatten()
            .filter(|a| a.path == path)
            .map(|a| a.idx)
            .collect()
    }

    /// Diverge (`diverge`) or merge points available to `m`, plus the road's page edge when
    /// it has no pavement yet.
    fn ports(&self, m: Movement, diverge: bool) -> Vec<Port> {
        let road = if diverge { m.from } else { m.to };
        let has_pavement = self.net.routes.iter().any(|(r, _)| if diverge { r.from == road } else { r.to == road });
        let mut out = Vec::new();
        if !has_pavement {
            let r = &self.layout.roads[road];
            let pose = if diverge { r.entry() } else { r.exit() };
            let reach = r.anchor.dist(self.layout.center);
            let mut lead = 300.0;
            while lead < reach - 450.0 {
                let away = if diverge { V::dir(pose.h) } else { V::dir(pose.h).mul(-1.0) };
                let far = pose.p.add(away.mul(lead));
                let n = (lead / 5.0) as usize;
                let mut fixed: Vec<V> = (0..=n).map(|i| pose.p.add(away.mul(lead * i as f64 / n as f64))).collect();
                if !diverge {
                    fixed.reverse();
                }
                out.push(Port { attach: None, fixed, pose: Pose { p: far, h: pose.h }, penalty: 0.0 });
                lead += 250.0;
            }
            return out;
        }

        for (pid, path) in self.net.paths.iter().enumerate() {
            let len = path.pts.len();
            let taken = self.taken(pid);
            let split = if path.freeway { self.layout.carriageways[pid].3 } else { 0 };
            let margin = if path.freeway { 45 } else { ZONE + 5 };
            if len <= 2 * margin {
                continue;
            }
            let mut i = margin;
            while i < len - margin {
                let idx = i;
                i += 14;
                if path.freeway && (diverge != (idx < split)) {
                    continue;
                }
                if path.freeway && idx.abs_diff(split) < 15 {
                    continue;
                }
                if taken.iter().any(|&t| t.abs_diff(idx) < NODE_GAP) {
                    continue;
                }
                let eligible = |k| {
                    self.carries_only(pid, k, |r: Movement| if diverge { r.from == m.from } else { r.to == m.to })
                };
                if !eligible(idx) || !eligible(idx - 1) {
                    continue;
                }
                // Keep nodes clear of bridges.
                let at = path.pts[idx];
                if self.grid.near(at).any(|(p, k)| p != pid && self.net.paths[p].pts[k].dist(at) < 44.0) {
                    continue;
                }
                let lane = if diverge { DECEL } else { ACCEL };
                let range = if diverge { idx..idx + lane + 1 } else { idx - lane..idx + 1 };
                if range.end > len {
                    continue;
                }
                let aux = if path.freeway { FREEWAY_AUX } else { RAMP_AUX };
                for side in [1.0, -1.0] {
                    let fixed: Vec<V> = range
                        .clone()
                        .map(|k| path.pts[k].add(V::right(path.hdg[k]).mul(side * aux)))
                        .collect();
                    if min_radius(&fixed) < 260.0 {
                        continue;
                    }
                    let edge = if diverge { idx + lane } else { idx - lane };
                    let pose = Pose { p: if diverge { fixed[lane] } else { fixed[0] }, h: path.hdg[edge] };
                    // Right-hand exits are the norm; sharing an existing exit keeps the freeway tidy.
                    let penalty = if path.freeway {
                        800.0 + if side < 0.0 { 2600.0 } else { 0.0 }
                    } else {
                        0.0
                    };
                    out.push(Port { attach: Some(Attach { path: pid, idx, side }), fixed, pose, penalty });
                }
            }
        }
        out
    }

    /// Checks a full ramp against the page and all pavement. Returns the number of crossings.
    fn feasible(&self, pts: &[V], from: &Port, to: &Port, turning: f64) -> Option<usize> {
        let size = self.layout.size;
        let m = pts.len();
        if m < 2 * ZONE / 3 {
            return None;
        }
        let mut crossed: Vec<usize> = Vec::new();
        let mut crossings = 0;
        // Coarse pass first: most infeasible candidates fail quickly.
        for pass in [4, 1] {
            let mut k = 0;
            while k < m {
                let p = pts[k];
                let h = heading_at(pts, k);
                let border = if from.attach.is_none() && k < from.fixed.len() / 2
                    || to.attach.is_none() && m - k < to.fixed.len() / 2
                {
                    -100.0
                } else {
                    150.0
                };
                if p.x < border || p.y < border || p.x > size - border || p.y > size - border {
                    return None;
                }
                for (pid, j) in self.grid.near(p) {
                    let other = &self.net.paths[pid];
                    let q = other.pts[j];
                    let d2 = (p.x - q.x) * (p.x - q.x) + (p.y - q.y) * (p.y - q.y);
                    let clear: f64 = if other.freeway { 44.0 } else { 36.0 };
                    if d2 >= clear * clear {
                        continue;
                    }
                    let beside = |a: Option<Attach>, along: usize| {
                        a.is_some_and(|a| a.path == pid && along < ZONE && j.abs_diff(a.idx) < ZONE + 20)
                    };
                    if beside(from.attach, k) || beside(to.attach, m - 1 - k) {
                        if d2 < 16.0 * 16.0 {
                            return None;
                        }
                        continue;
                    }
                    if line_angle(h, other.hdg[j]) < MIN_CROSS {
                        return None;
                    }
                    if self.nodes.iter().any(|n| n.dist(p) < 120.0) {
                        return None;
                    }
                    if pass == 1 && !crossed.contains(&pid) {
                        crossed.push(pid);
                        crossings += 1;
                    }
                }
                k += pass;
            }
        }
        // A loop may cross itself, but not run alongside itself.
        if turning > 3.5 {
            for a in (0..m).step_by(2) {
                for b in a + 16..m {
                    let d = pts[a].dist(pts[b]);
                    if d < 36.0 && line_angle(heading_at(pts, a), heading_at(pts, b)) < MIN_CROSS {
                        return None;
                    }
                }
            }
        }
        Some(crossings)
    }

    /// Extra cost for a ramp that swings far from the middle of the interchange. Lanes that
    /// lead in from the page edge don't count.
    fn sprawl(&self, pts: &[V], from: &Port, to: &Port) -> f64 {
        let skip = |p: &Port| if p.attach.is_none() { p.fixed.len() / 2 } else { 0 };
        let far = pts[skip(from)..pts.len() - skip(to)]
            .iter()
            .map(|p| p.dist(self.layout.center))
            .fold(0.0, f64::max);
        7.0 * (far - 1300.0).max(0.0)
    }

    fn assemble(from: &Port, to: &Port, curves: &[(Csc, Pose)]) -> Vec<V> {
        let mut pts = from.fixed.clone();
        for (c, start) in curves {
            c.sample(*start, &mut pts);
        }
        pts.extend_from_slice(&to.fixed[1..]);
        resample(&pts, STEP)
    }

    fn curve_cost(c: &Csc) -> f64 {
        let turn = c.turn0 + c.turn1;
        c.length() + c.turn0 * TIGHTNESS / c.r0 + c.turn1 * TIGHTNESS / c.r1 + (turn - PI).max(0.0) * LOOPING
    }

    /// Cheapest drivable ramp for `m`, and add it to the network.
    fn add_ramp(&mut self, m: Movement, rng: &mut Rng) -> bool {
        let from = self.ports(m, true);
        let to = self.ports(m, false);
        if from.is_empty() || to.is_empty() {
            return false;
        }
        // (lower bound, diverge port, merge port, curve)
        let mut cands: Vec<(f64, u32, u32, Csc)> = Vec::new();
        let span = |p: &Port| p.fixed.len() as f64 * if p.attach.is_some() { STEP } else { 5.0 };
        for (i, a) in from.iter().enumerate() {
            for (j, b) in to.iter().enumerate() {
                if a.attach.zip(b.attach).is_some_and(|(x, y)| x.path == y.path) {
                    continue;
                }
                let fixed = span(a) + span(b) + a.penalty + b.penalty;
                for s0 in [1.0, -1.0] {
                    for s1 in [1.0, -1.0] {
                        for r0 in RADII {
                            for r1 in RADII {
                                let Some(c) = Csc::solve(a.pose, b.pose, s0, s1, r0, r1) else { continue };
                                if c.turn0 > 5.0 || c.turn1 > 5.0 {
                                    continue;
                                }
                                let cost = fixed + Self::curve_cost(&c);
                                if cost < 17_000.0 {
                                    cands.push((cost, i as u32, j as u32, c));
                                }
                            }
                        }
                    }
                }
            }
        }
        cands.sort_by(|a, b| a.0.total_cmp(&b.0));

        let mut best: Option<(f64, usize, usize, Vec<V>)> = None;
        let mut tried = 0;
        for (bound, i, j, c) in &cands {
            if best.as_ref().is_some_and(|b| *bound >= b.0) {
                break;
            }
            tried += 1;
            if tried > 12_000 && best.is_none() {
                break;
            }
            let (a, b) = (&from[*i as usize], &to[*j as usize]);
            let pts = Self::assemble(a, b, &[(*c, a.pose)]);
            if let Some(x) = self.feasible(&pts, a, b, c.turn0 + c.turn1) {
                let cost = bound + 220.0 * x as f64;
                if best.as_ref().is_none_or(|b| cost < b.0) {
                    best = Some((cost, *i as usize, *j as usize, pts));
                }
            }
        }

        // Nothing direct fits: steer through an intermediate position and heading.
        if best.is_none() {
            let size = self.layout.size;
            for _ in 0..12_000 {
                let (i, j) = (rng.int(from.len()), rng.int(to.len()));
                let (a, b) = (&from[i], &to[j]);
                let via = Pose {
                    p: self.layout.center.add(V::new(rng.range(-0.32, 0.32) * size, rng.range(-0.32, 0.32) * size)),
                    h: rng.range(0.0, 2.0 * PI),
                };
                let (r0, r1) = (RADII[rng.int(5)], RADII[rng.int(5)]);
                let pick = |rng: &mut Rng| if rng.int(2) == 0 { 1.0 } else { -1.0 };
                let (s0, s1, s2) = (pick(rng), pick(rng), pick(rng));
                let Some(c0) = Csc::solve(a.pose, via, s0, s1, r0, r1) else { continue };
                let Some(c1) = Csc::solve(via, b.pose, s1, s2, r1, r0) else { continue };
                let turning = c0.turn0 + c0.turn1 + c1.turn0 + c1.turn1;
                if turning > 7.5 {
                    continue;
                }
                let cost = a.penalty + b.penalty + span(a) + span(b) + Self::curve_cost(&c0) + Self::curve_cost(&c1);
                if cost > 24_000.0 || best.as_ref().is_some_and(|x| cost >= x.0) {
                    continue;
                }
                let pts = Self::assemble(a, b, &[(c0, a.pose), (c1, via)]);
                if let Some(x) = self.feasible(&pts, a, b, turning) {
                    best = Some((cost + 220.0 * x as f64, i, j, pts));
                }
            }
        }

        let Some((cost, i, j, pts)) = best else { return false };
        // Sprawl counts when whole networks are compared, not when a ramp is chosen: squeezing
        // early ramps into the middle only pushes later ones further out.
        let sprawl = self.sprawl(&pts, &from[i], &to[j]);
        let (start, end) = (from[i].attach, to[j].attach);
        let id = self.net.paths.len();

        // Route = the trip to the diverge, the ramp, then the trip on from the merge.
        let mut legs = Vec::new();
        if let Some(a) = start {
            let (_, r) = self
                .net
                .routes
                .iter()
                .find(|(r, l)| r.from == m.from && l.iter().any(|l| l.path == a.path && l.from < a.idx && a.idx <= l.to))
                .expect("a diverge lies on a route from its origin");
            for l in r {
                if l.path == a.path && l.from < a.idx && a.idx <= l.to {
                    legs.push(Leg { to: a.idx, ..*l });
                    break;
                }
                legs.push(*l);
            }
        }
        legs.push(Leg { path: id, from: 0, to: pts.len() - 1 });
        if let Some(b) = end {
            let on = |l: &Leg| l.path == b.path && l.from <= b.idx && b.idx < l.to;
            let (_, r) = self
                .net
                .routes
                .iter()
                .find(|(r, l)| r.to == m.to && l.iter().any(on))
                .expect("a merge lies on a route to its destination");
            let at = r.iter().position(on).expect("leg present");
            legs.push(Leg { from: b.idx, ..r[at] });
            legs.extend_from_slice(&r[at + 1..]);
        }
        self.net.routes.push((m, legs));
        for a in [start, end].into_iter().flatten() {
            self.nodes.push(self.net.paths[a.path].pts[a.idx]);
        }
        self.push_path(pts, false, m.from, m.to, start, end);
        self.net.cost += cost + sprawl;
        true
    }
}

/// Every movement the freeways don't already provide.
fn missing(layout: &Layout) -> Vec<Movement> {
    let n = layout.roads.len();
    let mut out = Vec::new();
    for from in 0..n {
        for to in 0..n {
            if from != to && !layout.carriageways.iter().any(|c| c.0 == from && c.1 == to) {
                out.push(Movement { from, to });
            }
        }
    }
    out
}

/// Add ramps one at a time. The first attempt takes right turns before left turns.
/// Returns the finished network, or the movement that could not be routed.
pub fn grow(layout: &Layout, attempt: usize, rng: &mut Rng) -> Result<Network, Movement> {
    let mut order = missing(layout);
    rng.shuffle(&mut order);
    let turn = |m: &Movement| {
        let (a, b) = (layout.roads[m.from].heading, layout.roads[m.to].heading + PI);
        (b - a + PI).rem_euclid(2.0 * PI) - PI
    };
    if attempt % 3 != 2 {
        order.sort_by_key(|m| (turn(m) < 0.0) != (attempt % 3 == 1));
    }
    let mut g = Grower::new(layout);
    // A movement that fails goes to the front of the queue for one fresh start.
    let mut promoted = 0;
    let mut i = 0;
    while i < order.len() {
        if g.add_ramp(order[i], rng) {
            i += 1;
            continue;
        }
        if promoted == 3 || i == 0 {
            return Err(order[i]);
        }
        promoted += 1;
        let m = order.remove(i);
        order.insert(0, m);
        g = Grower::new(layout);
        i = 0;
    }
    Ok(g.net)
}
