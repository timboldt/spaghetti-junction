//! Growth for five roads and up (build step 4).
//!
//! The same rule as `grow`: a new ramp leaves pavement carrying only its origin and joins
//! pavement carrying only its destination. What differs is the search, an A* over position and
//! heading whose moves are all drivable, so that ramps can thread a crowded interchange. Ramps
//! that box another in are torn out and laid again, and afterwards the worst ones are rerouted.

use crate::geom::{heading_at, heading_diff, line_angle, resample, Csc, Pose, V};
use crate::graph::Movement;
use crate::grow::{self, Attach, ACCEL, DECEL};
use crate::raster::{Raster, Spot};
use crate::rng::Rng;
use crate::roads::{min_radius, Layout, STEP};
use std::collections::BinaryHeap;
use std::f64::consts::{PI, TAU};

/// Length of one search move.
const MOVE: f64 = 160.0;
/// Curvatures a search move may take.
const CURVES: [f64; 9] = [0.0, 1.0 / 1400.0, -1.0 / 1400.0, 1.0 / 700.0, -1.0 / 700.0, 1.0 / 400.0, -1.0 / 400.0, 1.0 / 230.0, -1.0 / 230.0];
/// Extra cost per foot of a curve, as `TIGHTNESS / radius²`.
const TIGHTNESS: f64 = 260_000.0;
/// Cost of a bridge.
const CROSSING: f64 = 520.0;
/// Cost per radian of back-and-forth turning.
const WIGGLE: f64 = 900.0;
/// Extra cost of a search move where three or more headings are already crowded together.
const CROWD: f64 = 0.12;
/// Extra cost per foot of radius beyond 600, per radian turned beyond 1.2.
const SWEEP: f64 = 1.3;
/// Extra cost per radian turned beyond three quarters of a circle.
const LOOPING: f64 = 2500.0;
/// Discount for running beside existing pavement.
const BESIDE: f64 = 0.86;
/// Feet over which a ramp may run close to the road it has just left or is about to join.
const ZONE: f64 = 750.0;
/// Side of a cell of the closed set and the number of heading bins in it.
const CELL: f64 = 70.0;
const HEADS: usize = 40;
/// Cell of the grid of samples, and of the distance-to-goal table.
const BUCKET: f64 = 60.0;
const HCELL: f64 = 250.0;
const GREED: f64 = 1.5;
/// Moves to go on searching after a first route is found, in case a better one is close.
const PATIENCE: usize = 900;

/// A ramp as laid. Attachments name paths by id: freeways first, then one per movement.
#[derive(Clone)]
struct Ramp {
    pts: Vec<V>,
    hdg: Vec<f64>,
    start: Option<Attach>,
    end: Option<Attach>,
    cost: f64,
    /// Order of laying: later pavement goes over earlier.
    seq: usize,
}

#[derive(Clone, Copy)]
struct Leg {
    path: usize,
    from: usize,
    to: usize,
}

struct Port {
    attach: Option<Attach>,
    fixed: Vec<V>,
    pose: Pose,
    cost: f64,
}

/// A search node: where a move ended and how it got there.
struct State {
    pose: Pose,
    curve: usize,
    g: f64,
    turned: f64,
    /// Sign of the last curve taken.
    hand: f64,
    /// Distance driven since leaving the port.
    along: f64,
    parent: u32,
    start: u32,
}

enum Item {
    State(u32),
    /// Marks the cost of the best finished connection.
    Goal,
}

struct Entry {
    f: f64,
    id: u32,
    item: Item,
}

impl PartialEq for Entry {
    fn eq(&self, o: &Self) -> bool {
        self.cmp(o) == std::cmp::Ordering::Equal
    }
}
impl Eq for Entry {}
impl PartialOrd for Entry {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Entry {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        o.f.total_cmp(&self.f).then(o.id.cmp(&self.id))
    }
}

struct Router<'a> {
    layout: &'a Layout,
    movements: Vec<Movement>,
    freeways: usize,
    /// By path id.
    paths: Vec<Option<Ramp>>,
    routes: Vec<Vec<Leg>>,
    raster: Raster,
    grid_n: usize,
    grid: Vec<Vec<(u32, u32)>>,
    /// Closed set, cleared by bumping the generation.
    closed: Vec<(u32, f32)>,
    generation: u32,
    seq: usize,
}

fn turning_cost(c: &Csc) -> f64 {
    // A wide radius is for a gentle bend. Carried far round, it makes a huge loop.
    let arc = |turn: f64, r: f64| turn * r * (1.0 + TIGHTNESS / (r * r)) + (turn - 1.2).max(0.0) * (r - 600.0).max(0.0) * SWEEP;
    arc(c.turn0, c.r0) + arc(c.turn1, c.r1) + c.straight
}

/// Penalty for turning one way and then back: all the turning beyond the net change of heading.
fn wiggle(pts: &[V]) -> f64 {
    let (mut all, mut net, mut last) = (0.0_f64, 0.0_f64, None::<f64>);
    for w in pts.windows(2) {
        let h = w[1].sub(w[0]).angle();
        if let Some(prev) = last {
            let d = (h - prev + PI).rem_euclid(TAU) - PI;
            all += d.abs();
            net += d;
        }
        last = Some(h);
    }
    WIGGLE * (all - f64::abs(net) - 0.35).max(0.0)
}

/// Radius pairs tried when closing on a goal or straightening a ramp.
const SHOTS: [(f64, f64); 7] =
    [(1300.0, 1300.0), (750.0, 750.0), (450.0, 450.0), (280.0, 280.0), (1300.0, 450.0), (450.0, 1300.0), (200.0, 200.0)];

fn curves(a: Pose, b: Pose, max_turn: f64) -> Vec<(f64, Csc)> {
    let mut out = Vec::new();
    for s0 in [1.0, -1.0] {
        for s1 in [1.0, -1.0] {
            for (r0, r1) in SHOTS {
                if let Some(c) = Csc::solve(a, b, s0, s1, r0, r1) {
                    if c.turn0 < max_turn && c.turn1 < max_turn && c.turn0 + c.turn1 < 6.0 {
                        out.push((turning_cost(&c), c));
                    }
                }
            }
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

impl<'a> Router<'a> {
    fn new(layout: &'a Layout) -> Self {
        let n = layout.roads.len();
        let freeways = layout.carriageways.len();
        let mut movements = Vec::new();
        for from in 0..n {
            for to in 0..n {
                if from != to && !layout.carriageways.iter().any(|c| c.0 == from && c.1 == to) {
                    movements.push(Movement { from, to });
                }
            }
        }
        let total = freeways + movements.len();
        let grid_n = (layout.size / BUCKET) as usize + 8;
        let side = (layout.size / CELL) as usize + 2;
        let mut r = Router {
            layout,
            movements,
            freeways,
            paths: vec![None; total],
            routes: vec![Vec::new(); total],
            raster: Raster::new(layout.size),
            grid_n,
            grid: vec![Vec::new(); grid_n * grid_n],
            closed: vec![(0, 0.0); side * side * HEADS],
            generation: 0,
            seq: 0,
        };
        for (id, (_, _, pts, _)) in layout.carriageways.iter().enumerate() {
            r.routes[id] = vec![Leg { path: id, from: 0, to: pts.len() - 1 }];
            r.insert(id, pts.clone(), None, None, 0.0);
        }
        r
    }

    fn movement(&self, id: usize) -> Movement {
        if id < self.freeways {
            let c = &self.layout.carriageways[id];
            Movement { from: c.0, to: c.1 }
        } else {
            self.movements[id - self.freeways]
        }
    }

    fn bucket(&self, v: f64) -> usize {
        ((v / BUCKET) as isize + 4).clamp(1, self.grid_n as isize - 2) as usize
    }

    fn insert(&mut self, id: usize, pts: Vec<V>, start: Option<Attach>, end: Option<Attach>, cost: f64) {
        let hdg: Vec<f64> = (0..pts.len()).map(|i| heading_at(&pts, i)).collect();
        for (i, &p) in pts.iter().enumerate() {
            let k = self.bucket(p.y) * self.grid_n + self.bucket(p.x);
            self.grid[k].push((id as u32, i as u32));
        }
        self.raster.path(&pts, &hdg, id < self.freeways, true);
        for a in [start, end].into_iter().flatten() {
            let at = self.paths[a.path].as_ref().expect("parent is laid").pts[a.idx];
            self.raster.node(at, true);
        }
        self.seq += 1;
        self.paths[id] = Some(Ramp { pts, hdg, start, end, cost, seq: self.seq });
    }

    /// Tear out a ramp and everything that hangs from it. Returns the ids removed.
    fn remove(&mut self, id: usize) -> Vec<usize> {
        let mut gone = vec![id];
        let mut i = 0;
        while i < gone.len() {
            let parent = gone[i];
            for (k, p) in self.paths.iter().enumerate() {
                let Some(p) = p else { continue };
                if [p.start, p.end].iter().flatten().any(|a| a.path == parent) && !gone.contains(&k) {
                    gone.push(k);
                }
            }
            i += 1;
        }
        // Children first, so their nodes can still be located.
        gone.sort_by_key(|&k| std::cmp::Reverse(self.paths[k].as_ref().map_or(0, |p| p.seq)));
        for &k in &gone {
            let Some(r) = self.paths[k].take() else { continue };
            for a in [r.start, r.end].into_iter().flatten() {
                if let Some(parent) = &self.paths[a.path] {
                    self.raster.node(parent.pts[a.idx], false);
                }
            }
            self.raster.path(&r.pts, &r.hdg, false, false);
            for &p in &r.pts {
                let cell = self.bucket(p.y) * self.grid_n + self.bucket(p.x);
                self.grid[cell].retain(|e| e.0 != k as u32);
            }
            self.routes[k].clear();
        }
        gone
    }

    fn near(&self, p: V) -> impl Iterator<Item = (usize, usize)> + '_ {
        let (x, y, n) = (self.bucket(p.x), self.bucket(p.y), self.grid_n);
        (y - 1..=y + 1)
            .flat_map(move |j| (x - 1..=x + 1).map(move |i| j * n + i))
            .flat_map(move |k| self.grid[k].iter().map(|&(a, b)| (a as usize, b as usize)))
    }

    /// Like the raster, but blind to `parent`, which only has to stay 16 ft away.
    fn spot_beside(&self, p: V, h: f64, parent: usize) -> Spot {
        let mut spot = Spot::Open;
        for (pid, j) in self.near(p) {
            let other = self.paths[pid].as_ref().expect("indexed paths are laid");
            let q = other.pts[j];
            let d2 = (p.x - q.x) * (p.x - q.x) + (p.y - q.y) * (p.y - q.y);
            if pid == parent {
                if d2 < 16.0 * 16.0 {
                    return Spot::Blocked;
                }
                continue;
            }
            let clear: f64 = if pid < self.freeways { 46.0 } else { 36.0 };
            if d2 >= clear * clear {
                continue;
            }
            if line_angle(h, other.hdg[j]) < 34.0 * PI / 180.0 {
                return Spot::Blocked;
            }
            spot = Spot::Crossing;
        }
        spot
    }

    /// One sample of a new ramp. `after` and `before` name the roads it may run close to.
    fn spot(&self, p: V, h: f64, after: Option<usize>, before: Option<usize>) -> Spot {
        let size = self.layout.size;
        if p.x < 150.0 || p.y < 150.0 || p.x > size - 150.0 || p.y > size - 150.0 {
            return Spot::Blocked;
        }
        match self.raster.spot(p, h) {
            Spot::Blocked => {
                for parent in [after, before].into_iter().flatten() {
                    let s = self.spot_beside(p, h, parent);
                    if s != Spot::Blocked {
                        return s;
                    }
                }
                Spot::Blocked
            }
            s => s,
        }
    }

    /// Whether every movement over segment `k` of `path` satisfies `ok` (and at least one does).
    fn eligible(&self, path: usize, k: usize, origin: bool, road: usize) -> bool {
        let mut any = false;
        for (id, legs) in self.routes.iter().enumerate() {
            if legs.iter().any(|l| l.path == path && l.from <= k && k < l.to) {
                let m = self.movement(id);
                if (if origin { m.from } else { m.to }) != road {
                    return false;
                }
                any = true;
            }
        }
        any
    }

    fn ports(&self, m: Movement, diverge: bool) -> Vec<Port> {
        let road = if diverge { m.from } else { m.to };
        let layout = self.layout;
        let has_pavement = (0..self.paths.len()).any(|id| {
            !self.routes[id].is_empty() && (if diverge { self.movement(id).from } else { self.movement(id).to }) == road
        });
        let mut out = Vec::new();
        if !has_pavement {
            let r = &layout.roads[road];
            let pose = if diverge { r.entry() } else { r.exit() };
            let reach = r.anchor.dist(layout.center);
            let mut lead = 400.0;
            while lead < reach - 500.0 {
                let away = if diverge { V::dir(pose.h) } else { V::dir(pose.h).mul(-1.0) };
                let n = (lead / STEP) as usize;
                let mut fixed: Vec<V> = (0..=n).map(|i| pose.p.add(away.mul(lead * i as f64 / n as f64))).collect();
                if !diverge {
                    fixed.reverse();
                }
                let clear = fixed.iter().skip(20).rev().skip(20).all(|&p| self.raster.spot(p, pose.h) != Spot::Blocked);
                if clear {
                    out.push(Port { attach: None, fixed, pose: Pose { p: pose.p.add(away.mul(lead)), h: pose.h }, cost: lead * 0.3 });
                }
                lead += 350.0;
            }
            return out;
        }

        // Node positions already on each path.
        let mut taken: Vec<Vec<usize>> = vec![Vec::new(); self.paths.len()];
        for r in self.paths.iter().flatten() {
            for a in [r.start, r.end].into_iter().flatten() {
                taken[a.path].push(a.idx);
            }
        }
        for (pid, path) in self.paths.iter().enumerate() {
            let Some(path) = path else { continue };
            let len = path.pts.len();
            let freeway = pid < self.freeways;
            let split = if freeway { layout.carriageways[pid].3 } else { 0 };
            let margin = if freeway { 60 } else { 42 };
            if len <= 2 * margin {
                continue;
            }
            let mut i = margin;
            while i < len - margin {
                let idx = i;
                i += if freeway { 18 } else { 11 };
                if freeway && (if diverge { idx + 20 > split } else { idx < split + 20 }) {
                    continue;
                }
                if taken[pid].iter().any(|&t| t.abs_diff(idx) < 56) {
                    continue;
                }
                if !self.eligible(pid, idx, diverge, road) || !self.eligible(pid, idx - 1, diverge, road) {
                    continue;
                }
                let at = path.pts[idx];
                if self.near(at).any(|(p, k)| p != pid && self.paths[p].as_ref().is_some_and(|o| o.pts[k].dist(at) < 46.0)) {
                    continue;
                }
                let lane = if diverge { DECEL } else { ACCEL };
                let (lo, hi) = if diverge { (idx, idx + lane) } else { (idx - lane, idx) };
                if hi >= len {
                    continue;
                }
                let aux = if freeway { 24.0 } else { 18.0 };
                for side in [1.0, -1.0] {
                    let fixed: Vec<V> = (lo..=hi).map(|k| path.pts[k].add(V::right(path.hdg[k]).mul(side * aux))).collect();
                    if min_radius(&fixed) < 260.0 {
                        continue;
                    }
                    let edge = if diverge { hi } else { lo };
                    if (lo..=hi).any(|k| self.spot_beside(fixed[k - lo], path.hdg[k], pid) == Spot::Blocked) {
                        continue;
                    }
                    let pose = Pose { p: if diverge { fixed[lane] } else { fixed[0] }, h: path.hdg[edge] };
                    // Exits are few and on the right; sharing one keeps the freeway tidy.
                    let mut cost = lane as f64 * STEP * 0.5;
                    if freeway {
                        cost += 2600.0 + if side < 0.0 { 4500.0 } else { 0.0 };
                    } else if side < 0.0 {
                        cost += 350.0;
                    }
                    cost += 0.5 * (at.dist(layout.center) - 0.28 * layout.size).max(0.0);
                    out.push(Port { attach: Some(Attach { path: pid, idx, side }), fixed, pose, cost });
                }
            }
        }
        out
    }

    /// Drives a curve from `a`, sample by sample. Returns the crossings if it stays legal.
    #[allow(clippy::too_many_arguments)]
    fn drive(&self, c: &Csc, a: Pose, along: f64, after: Option<usize>, before: Option<usize>, buf: &mut Vec<V>) -> Option<usize> {
        buf.clear();
        buf.push(a.p);
        c.sample(a, buf);
        let total = c.length();
        let mut crossings = 0;
        let mut inside = self.raster.spot(a.p, a.h) != Spot::Open;
        // A coarse pass first: most bad curves fail quickly.
        for pass in [6, 2] {
            let mut done = 0.0;
            let mut k = 1;
            while k < buf.len() {
                let d = buf[k].sub(buf[k - 1]);
                done = total * k as f64 / (buf.len() - 1) as f64;
                let after = after.filter(|_| along + done < ZONE);
                let before = before.filter(|_| total - done < ZONE);
                match self.spot(buf[k], d.angle(), after, before) {
                    Spot::Blocked => return None,
                    s if pass == 2 => {
                        if s == Spot::Crossing && !inside {
                            crossings += 1;
                        }
                        inside = s == Spot::Crossing;
                    }
                    _ => {}
                }
                k += pass;
            }
            let _ = done;
        }
        Some(crossings)
    }

    /// Cheapest ramp found from any diverge port to any merge port.
    fn search(&mut self, from: &[Port], to: &[Port], budget: usize) -> Option<(f64, usize, usize, Vec<V>)> {
        let size = self.layout.size;
        // Table of cost-to-go: straight distance to the nearest merge port plus its cost.
        let hn = (size / HCELL) as usize + 1;
        let cheapest = to.iter().map(|p| p.cost).fold(f64::INFINITY, f64::min);
        let mut table = vec![f64::INFINITY; hn * hn];
        for (k, v) in table.iter_mut().enumerate() {
            let c = V::new(((k % hn) as f64 + 0.5) * HCELL, ((k / hn) as f64 + 0.5) * HCELL);
            for p in to {
                *v = v.min(c.dist(p.pose.p) + p.cost - cheapest);
            }
        }
        let h = |p: V| {
            let c = |v: f64| ((v / HCELL) as isize).clamp(0, hn as isize - 1) as usize;
            (table[c(p.y) * hn + c(p.x)] + cheapest) * GREED
        };
        // Merge ports by area, for closing shots.
        let gcell = 800.0;
        let gn = (size / gcell) as usize + 1;
        let mut goals: Vec<Vec<usize>> = vec![Vec::new(); gn * gn];
        let gc = |v: f64| ((v / gcell) as isize).clamp(0, gn as isize - 1) as usize;
        for (i, p) in to.iter().enumerate() {
            goals[gc(p.pose.p.y) * gn + gc(p.pose.p.x)].push(i);
        }

        self.generation += 1;
        let side = (size / CELL) as usize + 2;
        let mut states: Vec<State> = Vec::new();
        let mut open = BinaryHeap::new();
        let mut next_id = 0u32;
        let mut push = |open: &mut BinaryHeap<Entry>, f: f64, item: Item| {
            next_id += 1;
            open.push(Entry { f, id: next_id, item });
        };
        for (i, p) in from.iter().enumerate() {
            states.push(State { pose: p.pose, curve: 0, g: p.cost, turned: 0.0, hand: 0.0, along: 0.0, parent: u32::MAX, start: i as u32 });
            push(&mut open, p.cost + h(p.pose.p), Item::State(i as u32));
        }
        let mut best_goal = f64::INFINITY;
        // The cheapest finished connection, and when the first one turned up.
        let mut best: Option<(u32, u32, Csc)> = None;
        let mut found_at: Option<usize> = None;
        let mut expanded = 0usize;
        let mut buf = Vec::new();
        let mut near_goals: Vec<(f64, usize)> = Vec::new();
        while let Some(entry) = open.pop() {
            let si = match entry.item {
                Item::State(s) => s,
                // Nothing left that could do better.
                Item::Goal => break,
            };
            let hand = states[si as usize].hand;
            let (pose, curve, g, turned, along, start, fresh) = {
                let s = &states[si as usize];
                (s.pose, s.curve, s.g, s.turned, s.along, s.start, s.parent == u32::MAX)
            };
            let after = from[start as usize].attach.map(|a| a.path);
            if !fresh {
                let cx = ((pose.p.x / CELL) as usize).min(side - 1);
                let cy = ((pose.p.y / CELL) as usize).min(side - 1);
                let hb = ((pose.h.rem_euclid(TAU) / TAU * HEADS as f64) as usize).min(HEADS - 1);
                let slot = &mut self.closed[(cy * side + cx) * HEADS + hb];
                if slot.0 == self.generation && slot.1 <= g as f32 {
                    continue;
                }
                *slot = (self.generation, g as f32);
            }
            expanded += 1;
            if expanded > budget || found_at.is_some_and(|at| expanded > at + PATIENCE) {
                break;
            }

            // Closing shot at the merge ports around.
            if expanded % 3 == 1 {
                near_goals.clear();
                let reach: f64 = if expanded < 60 { 4200.0 } else { 2200.0 };
                let span = (reach / gcell).ceil() as usize;
                let (x, y) = (gc(pose.p.x), gc(pose.p.y));
                let ahead = V::dir(pose.h);
                for j in y.saturating_sub(span)..=(y + span).min(gn - 1) {
                    for i in x.saturating_sub(span)..=(x + span).min(gn - 1) {
                        for &k in &goals[j * gn + i] {
                            let p = &to[k];
                            let d = p.pose.p.sub(pose.p);
                            let len = d.len();
                            if len > reach || (len > 700.0 && d.x * ahead.x + d.y * ahead.y < -0.35 * len) {
                                continue;
                            }
                            // Arriving nearly head on can't work.
                            if len < 500.0 && heading_diff(pose.h, p.pose.h) > 2.2 {
                                continue;
                            }
                            let bound = len + p.cost + 600.0 * heading_diff(pose.h, p.pose.h);
                            near_goals.push((bound, k));
                        }
                    }
                }
                near_goals.sort_by(|a, b| a.0.total_cmp(&b.0));
                let before_count = if fresh { 6 } else { 10 };
                for &(_, k) in near_goals.iter().take(before_count) {
                    let p = &to[k];
                    if from[start as usize].attach.zip(p.attach).is_some_and(|(a, b)| a.path == b.path) {
                        continue;
                    }
                    let mut tries = 0;
                    for (cost, c) in curves(pose, p.pose, 4.9) {
                        let total = g + cost + p.cost + LOOPING * (turned.abs() + c.turn0 + c.turn1 - 1.5 * PI).max(0.0);
                        if total >= best_goal {
                            break;
                        }
                        tries += 1;
                        if tries > 5 {
                            break;
                        }
                        let before = p.attach.map(|a| a.path);
                        if let Some(x) = self.drive(&c, pose, along, after, before, &mut buf) {
                            let total = total + CROSSING * x as f64;
                            if total < best_goal {
                                best_goal = total;
                                best = Some((si, k as u32, c));
                                found_at.get_or_insert(expanded);
                                push(&mut open, total, Item::Goal);
                            }
                            break;
                        }
                    }
                }
            }

            for (ci, &k) in CURVES.iter().enumerate() {
                // Ramps don't flick from one hand to the other.
                if !fresh && CURVES[curve] * k < 0.0 && (CURVES[curve].abs() > 0.002 || k.abs() > 0.002) {
                    continue;
                }
                let turn = k * MOVE;
                let swung = turned + turn;
                if swung.abs() > 5.2 {
                    continue;
                }
                let at = |s: f64| {
                    if k == 0.0 {
                        Pose { p: pose.p.add(V::dir(pose.h).mul(s)), h: pose.h }
                    } else {
                        let h = pose.h + k * s;
                        Pose { p: pose.p.add(V::new(h.sin() - pose.h.sin(), pose.h.cos() - h.cos()).mul(1.0 / k)), h }
                    }
                };
                let near = after.filter(|_| along < ZONE);
                let mut ok = true;
                let mut crossings = 0;
                let mut inside = self.raster.spot(pose.p, pose.h) != Spot::Open;
                for q in 1..=8 {
                    let s = at(MOVE * q as f64 / 8.0);
                    let spot = self.spot(s.p, s.h, near, None);
                    if spot == Spot::Blocked {
                        ok = false;
                        break;
                    }
                    if spot == Spot::Crossing && !inside {
                        crossings += 1;
                    }
                    inside = spot == Spot::Crossing;
                }
                if !ok {
                    continue;
                }
                let end = at(MOVE);
                let mut step = MOVE * (1.0 + TIGHTNESS * k * k);
                if self.raster.alongside(end.p, end.h) {
                    step *= BESIDE;
                }
                if ci != curve {
                    step += 60.0;
                }
                step *= 1.0 + CROWD * self.raster.crowding(end.p).saturating_sub(2) as f64;
                if k * hand < 0.0 {
                    step += WIGGLE * 0.35;
                }
                step += CROSSING * crossings as f64 + LOOPING * turn.abs() * f64::from(u8::from(swung.abs() > 1.5 * PI));
                let id = states.len() as u32;
                states.push(State { pose: end, curve: ci, g: g + step, turned: swung, hand: if k == 0.0 { hand } else { k.signum() }, along: along + MOVE, parent: si, start });
                let f = g + step + h(end.p);
                push(&mut open, f, Item::State(id));
            }
        }
        let (s, g, csc) = best?;
        let (pts, cost) = self.assemble(&states, s, &to[g as usize], csc, from);
        if !self.self_clear(&pts) {
            return None;
        }
        Some((cost + wiggle(&pts), states[s as usize].start as usize, g as usize, pts))
    }

    /// Poses along the found route, then straightened: from each pose, jump to the furthest
    /// later one that a single smooth curve reaches as cheaply.
    fn assemble(&self, states: &[State], last: u32, goal: &Port, closing: Csc, from: &[Port]) -> (Vec<V>, f64) {
        let mut chain = vec![last];
        while states[chain[chain.len() - 1] as usize].parent != u32::MAX {
            chain.push(states[chain[chain.len() - 1] as usize].parent);
        }
        chain.reverse();
        let start = &from[states[last as usize].start as usize];
        let after = start.attach.map(|a| a.path);
        let before = goal.attach.map(|a| a.path);

        // Waypoints: every move end, then the merge port.
        let mut poses: Vec<Pose> = chain.iter().map(|&s| states[s as usize].pose).collect();
        poses.push(goal.pose);
        let mut spent: Vec<f64> = chain.iter().map(|&s| states[s as usize].g).collect();
        spent.push(states[last as usize].g + turning_cost(&closing));

        let mut pts = start.fixed.clone();
        let mut buf = Vec::new();
        let (mut i, end) = (0, poses.len() - 1);
        let mut along = 0.0;
        let mut cost = start.cost + goal.cost;
        while i < end {
            let mut chosen: Option<(usize, Csc, f64, usize)> = None;
            let mut j = end;
            while j > i + 1 && chosen.is_none() {
                let old = spent[j] - spent[i];
                for (c_cost, c) in curves(poses[i], poses[j], 4.9) {
                    if c_cost > old * 1.08 + 120.0 {
                        break;
                    }
                    if let Some(x) = self.drive(&c, poses[i], along, after, before.filter(|_| j == end), &mut buf) {
                        chosen = Some((j, c, c_cost, x));
                        break;
                    }
                }
                j -= 1;
            }
            match chosen {
                Some((j, c, c_cost, x)) => {
                    c.sample(poses[i], &mut pts);
                    along += c.length();
                    cost += c_cost + CROSSING * x as f64;
                    i = j;
                }
                None => {
                    // Keep the move as searched.
                    if i + 1 == end {
                        closing.sample(poses[i], &mut pts);
                        cost += turning_cost(&closing);
                    } else {
                        let k = CURVES[states[chain[i + 1] as usize].curve];
                        let pose = poses[i];
                        let n = (MOVE / 5.0) as usize;
                        for q in 1..=n {
                            let s = MOVE * q as f64 / n as f64;
                            pts.push(if k == 0.0 {
                                pose.p.add(V::dir(pose.h).mul(s))
                            } else {
                                let h = pose.h + k * s;
                                pose.p.add(V::new(h.sin() - pose.h.sin(), pose.h.cos() - h.cos()).mul(1.0 / k))
                            });
                        }
                        along += MOVE;
                        cost += spent[i + 1] - spent[i];
                    }
                    i += 1;
                }
            }
        }
        pts.extend_from_slice(&goal.fixed[1..]);
        (resample(&pts, STEP), cost)
    }

    /// A loop may cross itself, but not run alongside itself.
    fn self_clear(&self, pts: &[V]) -> bool {
        for a in (0..pts.len()).step_by(3) {
            for b in a + 16..pts.len() {
                if (pts[a].x - pts[b].x).abs() < 36.0
                    && pts[a].dist(pts[b]) < 36.0
                    && line_angle(heading_at(pts, a), heading_at(pts, b)) < 34.0 * PI / 180.0
                {
                    return false;
                }
            }
        }
        true
    }

    /// Lay the ramp for path `id`.
    fn lay(&mut self, id: usize, budget: usize) -> bool {
        let m = self.movement(id);
        let from = self.ports(m, true);
        let to = self.ports(m, false);
        if from.is_empty() || to.is_empty() {
            return false;
        }
        let found = self.search(&from, &to, budget);
        let Some((cost, i, j, pts)) = found else { return false };
        let (start, end) = (from[i].attach, to[j].attach);
        // Route = the trip to the diverge, the ramp, then the trip on from the merge.
        let mut legs = Vec::new();
        if let Some(a) = start {
            let on = |l: &Leg| l.path == a.path && l.from < a.idx && a.idx <= l.to;
            let r = (0..self.routes.len())
                .find(|&r| self.routes[r].iter().any(on) && self.movement(r).from == m.from)
                .expect("a diverge lies on a route from its origin");
            for l in &self.routes[r] {
                if on(l) {
                    legs.push(Leg { to: a.idx, ..*l });
                    break;
                }
                legs.push(*l);
            }
        }
        legs.push(Leg { path: id, from: 0, to: pts.len() - 1 });
        if let Some(b) = end {
            let on = |l: &Leg| l.path == b.path && l.from <= b.idx && b.idx < l.to;
            let r = (0..self.routes.len())
                .find(|&r| self.routes[r].iter().any(on) && self.movement(r).to == m.to)
                .expect("a merge lies on a route to its destination");
            let at = self.routes[r].iter().position(on).expect("leg present");
            legs.push(Leg { from: b.idx, ..self.routes[r][at] });
            legs.extend_from_slice(&self.routes[r][at + 1..]);
        }
        self.routes[id] = legs;
        self.insert(id, pts, start, end, cost);
        true
    }

    /// Lay everything in `queue`, tearing out neighbours of ramps that don't fit.
    fn settle(&mut self, mut queue: std::collections::VecDeque<usize>, mut rips: usize, rng: &mut Rng) -> Result<(), usize> {
        let mut failures = vec![0u8; self.paths.len()];
        while let Some(id) = queue.pop_front() {
            if self.paths[id].is_some() {
                continue;
            }
            let budget = if failures[id] == 0 { 9000 } else { 20000 };
            if self.lay(id, budget) {
                continue;
            }
            failures[id] += 1;
            if rips == 0 {
                return Err(id);
            }
            rips -= 1;
            // Pavement most likely in the way: ramps sharing an end of this movement.
            let m = self.movement(id);
            let related: Vec<usize> = (self.freeways..self.paths.len())
                .filter(|&k| self.paths[k].is_some())
                .filter(|&k| {
                    let o = self.movement(k);
                    o.from == m.from || o.to == m.to
                })
                .collect();
            let all: Vec<usize> = (self.freeways..self.paths.len()).filter(|&k| self.paths[k].is_some()).collect();
            let mut removed = Vec::new();
            for pool in [&related, &all] {
                if pool.is_empty() {
                    continue;
                }
                for _ in 0..1 + usize::from(failures[id] > 2) {
                    let victim = pool[rng.int(pool.len())];
                    if self.paths[victim].is_some() {
                        removed.extend(self.remove(victim));
                    }
                }
                if failures[id] < 2 {
                    break;
                }
            }
            queue.push_front(id);
            rng.shuffle(&mut removed);
            queue.extend(removed);
        }
        Ok(())
    }

    /// Penalty for a ramp that goes visibly out of its way. It grows with the square of the
    /// excess, so that one balloon loop weighs more than several slightly long ramps.
    fn detour(&self, r: &Ramp) -> f64 {
        let length = (r.pts.len() - 1) as f64 * STEP;
        let chord = r.pts[0].dist(r.pts[r.pts.len() - 1]);
        let excess = (length - 1.2 * chord - 1500.0).max(0.0);
        excess * excess / 1800.0
    }

    /// How much worse a ramp is than the straight line between its ends.
    fn waste(&self, id: usize) -> f64 {
        let r = self.paths[id].as_ref().expect("laid");
        r.cost + self.detour(r) - r.pts[0].dist(r.pts[r.pts.len() - 1])
    }

    fn total_cost(&self) -> f64 {
        let mut total = 0.0;
        for r in self.paths.iter().skip(self.freeways).flatten() {
            let far = r.pts.iter().map(|p| p.dist(self.layout.center)).fold(0.0, f64::max);
            total += r.cost + self.detour(r) + 2.0 * (far - 0.33 * self.layout.size).max(0.0);
        }
        total
    }

    /// Tear out bad ramps and lay them again, keeping only improvements. After a first try
    /// alone, a ramp takes some neighbours with it and goes back in ahead of them.
    fn improve(&mut self, rounds: usize, rng: &mut Rng) {
        let mut tried = vec![0u8; self.paths.len()];
        for _ in 0..rounds {
            let score = |k: usize| self.waste(k) / f64::from(1 + 2 * tried[k]);
            let worst = (self.freeways..self.paths.len()).filter(|&k| tried[k] < 4).max_by(|&a, &b| score(a).total_cmp(&score(b)));
            let Some(id) = worst else { break };
            let attempt = tried[id];
            tried[id] += 1;
            let before = self.total_cost();
            let saved_paths = self.paths.clone();
            let saved_routes = self.routes.clone();
            let m = self.movement(id);
            let mut gone = self.remove(id);
            gone.reverse();
            if attempt > 0 {
                let mut extra = Vec::new();
                for _ in 0..attempt {
                    let related: Vec<usize> = (self.freeways..self.paths.len())
                        .filter(|&k| self.paths[k].is_some())
                        .filter(|&k| self.movement(k).from == m.from || self.movement(k).to == m.to)
                        .collect();
                    if !related.is_empty() {
                        extra.extend(self.remove(related[rng.int(related.len())]));
                    }
                }
                extra.reverse();
                // The culprit goes first, ahead of what hung from it and its neighbours.
                gone.retain(|&k| k != id);
                gone.insert(0, id);
                gone.extend(extra);
            }
            let ok = self.settle(gone.into_iter().collect(), 0, rng).is_ok();
            if !ok || self.total_cost() >= before - 1.0 {
                self.restore(saved_paths, saved_routes);
            }
        }
    }

    fn restore(&mut self, paths: Vec<Option<Ramp>>, routes: Vec<Vec<Leg>>) {
        // Take out what differs, then put the saved ramps back.
        let differs = |a: &Option<Ramp>, b: &Option<Ramp>| a.as_ref().map(|r| r.seq) != b.as_ref().map(|r| r.seq);
        let changed: Vec<usize> = (0..paths.len()).filter(|&k| differs(&self.paths[k], &paths[k])).collect();
        for &k in &changed {
            if self.paths[k].is_some() {
                self.remove(k);
            }
        }
        let mut back: Vec<usize> = (0..paths.len()).filter(|&k| differs(&self.paths[k], &paths[k]) && paths[k].is_some()).collect();
        back.sort_by_key(|&k| paths[k].as_ref().map_or(0, |r| r.seq));
        for k in back {
            let r = paths[k].clone().expect("saved");
            let seq = r.seq;
            self.insert(k, r.pts, r.start, r.end, r.cost);
            if let Some(p) = &mut self.paths[k] {
                p.seq = seq;
            }
            self.seq -= 1;
        }
        self.routes = routes;
    }

    fn finish(mut self) -> grow::Network {
        let cost = self.total_cost();
        let mut order: Vec<usize> = (self.freeways..self.paths.len()).collect();
        order.sort_by_key(|&k| self.paths[k].as_ref().expect("laid").seq);
        let order: Vec<usize> = (0..self.freeways).chain(order).collect();
        let mut place = vec![0; self.paths.len()];
        for (new, &old) in order.iter().enumerate() {
            place[old] = new;
        }
        let paths = order
            .iter()
            .map(|&k| {
                let m = self.movement(k);
                let r = self.paths[k].take().expect("laid");
                let remap = |a: Option<Attach>| a.map(|a| Attach { path: place[a.path], ..a });
                grow::Path {
                    pts: r.pts,
                    hdg: r.hdg,
                    freeway: k < self.freeways,
                    origin: m.from,
                    dest: m.to,
                    start: remap(r.start),
                    end: remap(r.end),
                }
            })
            .collect();
        grow::Network::from_paths(paths, cost)
    }
}

/// Grow one network. Returns it, or the movement that could not be routed.
pub fn grow(layout: &Layout, attempt: usize, rng: &mut Rng) -> Result<grow::Network, Movement> {
    let mut router = Router::new(layout);
    let mut order: Vec<usize> = (router.freeways..router.paths.len()).collect();
    rng.shuffle(&mut order);
    let turn = |m: Movement| {
        let (a, b) = (layout.roads[m.from].heading, layout.roads[m.to].heading + PI);
        (b - a + PI).rem_euclid(TAU) - PI
    };
    match attempt % 4 {
        // Right turns first, widest last; then the long left turns.
        0 => order.sort_by_key(|&k| {
            let t = turn(router.movement(k));
            (t < 0.0, (t.abs() * 2.0) as i32)
        }),
        // Big left turns first, as a stack's flyovers.
        1 => order.sort_by_key(|&k| {
            let t = turn(router.movement(k));
            (t > 0.0, -(t.abs() * 2.0) as i32)
        }),
        // Right turns first, otherwise shuffled.
        2 => order.sort_by_key(|&k| turn(router.movement(k)) < 0.0),
        _ => {}
    }
    let rips = 3 * layout.roads.len() + 10;
    if let Err(id) = router.settle(order.into_iter().collect(), rips, rng) {
        return Err(router.movement(id));
    }
    // Rerouting is dear on a crowded page, and there is a time limit.
    let per_road = match layout.roads.len() {
        0..=8 => 5,
        9 | 10 => 2,
        _ => 1,
    };
    router.improve(per_road * layout.roads.len(), rng);
    Ok(router.finish())
}
