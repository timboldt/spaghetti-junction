//! Growth: add one movement at a time as a ramp that leaves an existing carriageway of its
//! origin's diverge tree and joins one of its destination's merge tree. Because a ramp can
//! only leave pavement that carries traffic from the same origin (and before any merge),
//! and only join pavement that carries traffic to the same destination (after any
//! diverge), every trip makes all its splits before all its merges: no weaving.
//!
//! Each ramp is found by a hybrid A* search over position and heading whose moves are
//! arcs of bounded curvature, with Dubins "shots" that connect a search state exactly to
//! the start of an acceleration lane.

use crate::geom::*;
use crate::graph::Side;
use crate::layout::{side_of_turn, STUB_LANES};
use crate::network::*;
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};
use std::time::Instant;

pub const DEP_TAPER: f64 = 180.0;
pub const ARR_TAPER: f64 = 220.0;
pub const RAMP_LANES: u8 = 1;

const STEP: f64 = 40.0;
const SAMPLE: f64 = 8.0;
const CURVS: [f64; 7] = [0.0, 1.0 / 1000.0, -1.0 / 1000.0, 1.0 / 480.0, -1.0 / 480.0, 1.0 / 230.0, -1.0 / 230.0];
const SHOT_RADII: [f64; 3] = [240.0, 480.0, 950.0];
const LEFT_PENALTY: f64 = 900.0;
/// Within this distance of its own diverge/merge a ramp may run close beside its parent.
const RELAX_R: f64 = 370.0;
/// No crossings this close to a diverge or merge (keeps bridges off tapers and gores).
const NODE_CLEAR: f64 = 230.0;
const MARGIN: f64 = 120.0;
/// Gap between lane edges of roads that do not meet (room for both shoulders).
const CLEAR_GAP: f64 = 18.0;
/// Half the length of an indexed segment (they are bucketed by midpoint).
const SEG_REACH: f64 = 6.0;
/// Shallowest crossing the search will build (the hard rule is 20 degrees).
const MIN_CROSS: f64 = 35.0 * std::f64::consts::PI / 180.0;
/// Curvature cost: length * W_CURV * (k * R_REF)^2, so tight curves cost extra.
const W_CURV: f64 = 0.35;
const R_REF: f64 = 400.0;
/// Cost per unit change of curvature (discourages wiggles).
const W_DK: f64 = 15000.0;
/// Cost per radian of turning, so a ramp never turns more than it has to.
const W_TURN: f64 = 220.0;
const NODE_GAP: f64 = 220.0;
/// On through carriageways exits belong before the center and entrances after it, so
/// one ramp's merge does not cut off the room every later exit needs (and vice versa).
const W_CENTER: f64 = 1.5;
const CENTER_SLACK: f64 = 250.0;
const END_GAP: f64 = 500.0;
const CAND_STEP: f64 = 50.0;
const MAX_EXPANSIONS: usize = 40000;
const FIRST_FIND_LIMIT: usize = 20000;
const STALL_LIMIT: usize = MAX_EXPANSIONS;
const SHOTS_PER_EXPANSION: usize = 2;
const H_WEIGHT: f64 = 1.8;
/// Stop once no open state can beat the best ramp by this weighted estimate.
const H_STOP: f64 = 1.3;

#[derive(Clone, Debug)]
struct Dep {
    edge: usize,
    s: f64,
    side: Side,
    free: bool,
    node_pos: P,
    prefix: Vec<P>,
    start: Pose,
    cost0: f64,
    gap: f64,
}

#[derive(Clone, Debug)]
struct Arr {
    edge: usize,
    t: f64,
    side: Side,
    free: bool,
    node_pos: P,
    suffix: Vec<P>,
    goal: Pose,
    cost0: f64,
    gap: f64,
}

struct Seg {
    edge: usize,
    a: P,
    b: P,
    th: f64,
    w: f64,
    /// a / b is the first / last point of its edge.
    a_end: bool,
    b_end: bool,
}

/// Dense uniform grid of short segments, each bucketed by its midpoint.
struct DenseGrid {
    cell: f64,
    n: usize,
    cells: Vec<Vec<u32>>,
}

impl DenseGrid {
    fn new(size: f64, cell: f64) -> Self {
        let n = (size / cell).ceil() as usize + 1;
        DenseGrid { cell, n, cells: vec![Vec::new(); n * n] }
    }
    fn idx(&self, v: f64) -> usize {
        ((v / self.cell).floor().max(0.0) as usize).min(self.n - 1)
    }
    fn insert(&mut self, i: u32, mid: P) {
        let (x, y) = (self.idx(mid.x), self.idx(mid.y));
        self.cells[y * self.n + x].push(i);
    }
    /// Visit segments whose midpoint lies within the box around a..b grown by r.
    #[inline]
    fn visit(&self, a: P, b: P, r: f64, mut f: impl FnMut(usize) -> bool) -> bool {
        let (x0, x1) = (self.idx(a.x.min(b.x) - r), self.idx(a.x.max(b.x) + r));
        let (y0, y1) = (self.idx(a.y.min(b.y) - r), self.idx(a.y.max(b.y) + r));
        for y in y0..=y1 {
            for x in x0..=x1 {
                for &i in &self.cells[y * self.n + x] {
                    if !f(i as usize) {
                        return false;
                    }
                }
            }
        }
        true
    }
}

/// Static view of the network for one search.
struct World {
    size: f64,
    ramp_w: f64,
    grid: DenseGrid,
    segs: Vec<Seg>,
    junctions: Vec<P>,
    /// Points where two existing edges cross.
    crossings: Vec<P>,
}

impl World {
    fn new(net: &Network, ramp_w: f64) -> World {
        let mut grid = DenseGrid::new(net.size, 40.0);
        let mut segs = Vec::new();
        for e in net.alive_edges() {
            let ed = &net.edges[e];
            let pts = resample(&ed.pts, 10.0);
            let last = pts.len() - 2;
            for (k, w) in pts.windows(2).enumerate() {
                grid.insert(segs.len() as u32, (w[0] + w[1]) * 0.5);
                segs.push(Seg { edge: e, a: w[0], b: w[1], th: (w[1] - w[0]).angle(), w: ed.width(), a_end: k == 0, b_end: k == last });
            }
        }
        let junctions = net
            .nodes
            .iter()
            .filter(|n| matches!(n.kind, NKind::Diverge(_) | NKind::Merge(_)))
            .map(|n| n.pos)
            .collect();
        let mut crossings = Vec::new();
        for (i, sg) in segs.iter().enumerate() {
            grid.visit(sg.a, sg.b, SEG_REACH, |j| {
                let o = &segs[j];
                if j > i && o.edge != sg.edge {
                    if let Some((t, _)) = seg_intersect(sg.a, sg.b, o.a, o.b) {
                        crossings.push(sg.a + (sg.b - sg.a) * t);
                    }
                }
                true
            });
        }
        World { size: net.size, ramp_w, grid, segs, junctions, crossings }
    }

    /// May a new diverge or merge go here (away from existing bridges)?
    fn node_site_ok(&self, at: P) -> bool {
        self.crossings.iter().all(|c| c.dist(at) >= NODE_CLEAR)
    }

    /// Cost of driving along `pts` (first point is the start, already paid for), or None
    /// if it collides. `exempt` lists (edge, node position) pairs the ramp may hug.
    fn eval(&self, pts: &[P], exempt: &[(usize, P, bool)], budget: f64) -> Option<f64> {
        let extra: Vec<P> = exempt.iter().filter(|x| !x.2).map(|x| x.1).collect();
        let mut cost = 0.0;
        let lo = MARGIN;
        let hi = self.size - MARGIN;
        for k in 1..pts.len() {
            let (q0, q) = (pts[k - 1], pts[k]);
            if q.x < lo || q.y < lo || q.x > hi || q.y > hi {
                return None;
            }
            let th = (q - q0).angle();
            let len = q0.dist(q);
            let mut bonus = false;
            let mut ok = true;
            self.grid.visit(q, q, 64.0 + SEG_REACH, |si| {
                let sg = &self.segs[si];
                let (d, t) = seg_dist(q, sg.a, sg.b);
                if d > 64.0 {
                    return true;
                }
                let relaxed = exempt.iter().find(|&&(e, c, _)| e == sg.edge && q.dist(c) < RELAX_R);
                if let Some(&(_, _, free)) = relaxed {
                    if d < 13.0 && !free {
                        ok = false;
                    }
                    return ok;
                }
                let need = (self.ramp_w + sg.w) / 2.0 + CLEAR_GAP;
                let ang = line_angle(th, sg.th);
                if d < need {
                    if ang < MIN_CROSS {
                        ok = false;
                    }
                    // Steep is fine only for a real crossing, never for grazing an edge's tip.
                    if d < 14.0 && ((sg.a_end && t <= 0.0) || (sg.b_end && t >= 1.0)) {
                        ok = false;
                    }
                } else if d < need + 30.0 && ang < 12f64.to_radians() {
                    bonus = true;
                }
                ok
            });
            if !ok {
                return None;
            }
            let mut extra_cost = 0.0;
            self.grid.visit(q0, q, SEG_REACH, |si| {
                let sg = &self.segs[si];
                if let Some((t, _)) = seg_intersect(q0, q, sg.a, sg.b) {
                    if let Some(&(_, _, free)) = exempt.iter().find(|&&(e, c, _)| e == sg.edge && q.dist(c) < RELAX_R) {
                        if !free {
                            ok = false;
                        }
                        return ok;
                    }
                    let ang = line_angle(th, sg.th);
                    if ang < MIN_CROSS {
                        ok = false;
                        return false;
                    }
                    let at = q0 + (q - q0) * t;
                    let mut near = f64::INFINITY;
                    for &j in self.junctions.iter().chain(extra.iter()) {
                        near = near.min(j.dist(at));
                    }
                    if near < NODE_CLEAR {
                        ok = false;
                        return false;
                    }
                    if near < 450.0 {
                        extra_cost += 200.0;
                    }
                    extra_cost += 150.0 + 900.0 * ang.cos().powi(2);
                }
                true
            });
            if !ok {
                return None;
            }
            cost += extra_cost;
            cost += len * if bonus { 0.8 } else { 1.0 };
            if cost > budget {
                return None;
            }
        }
        Some(cost)
    }
}

fn curv_cost(k: f64, len: f64) -> f64 {
    len * (W_CURV * (k * R_REF).powi(2) + W_TURN * k.abs())
}

/// Edges a new trip from road `i` may leave: reachable from its source through diverges only.
fn out_tree(net: &Network, i: usize) -> Vec<usize> {
    let src = net.nodes.iter().position(|n| n.kind == NKind::Source(i)).unwrap();
    let mut stack = net.out_edges(src);
    let mut out = Vec::new();
    while let Some(e) = stack.pop() {
        out.push(e);
        let to = net.edges[e].to;
        if let NKind::Diverge(_) = net.nodes[to].kind {
            stack.extend(net.out_edges(to));
        }
    }
    out.sort();
    out
}

/// Edges a new trip to road `j` may join: reachable backwards from its sink through merges only.
fn in_tree(net: &Network, j: usize) -> Vec<usize> {
    let snk = net.nodes.iter().position(|n| n.kind == NKind::Sink(j)).unwrap();
    let mut stack = net.in_edges(snk);
    let mut out = Vec::new();
    while let Some(e) = stack.pop() {
        out.push(e);
        let from = net.edges[e].from;
        if let NKind::Merge(_) = net.nodes[from].kind {
            stack.extend(net.in_edges(from));
        }
    }
    out.sort();
    out
}

fn end_gap(kind: NKind) -> f64 {
    match kind {
        NKind::Source(_) | NKind::Sink(_) => END_GAP,
        _ => NODE_GAP,
    }
}

fn departures(net: &Network, world: &World, i: usize, ramp_w: f64) -> Vec<Dep> {
    let mut deps = Vec::new();
    for e in out_tree(net, i) {
        let ed = &net.edges[e];
        if net.nodes[ed.to].kind == NKind::FreeEnd {
            let n = ed.pts.len();
            let start = Pose { pos: ed.pts[n - 1], th: (ed.pts[n - 1] - ed.pts[n - 2]).angle() };
            deps.push(Dep { edge: e, s: ed.len(), side: Side::R, free: true, node_pos: start.pos, prefix: vec![start.pos], start, cost0: 0.0, gap: 0.0 });
            continue;
        }
        let cum = cum_len(&ed.pts);
        let total = *cum.last().unwrap();
        let s0 = end_gap(net.nodes[ed.from].kind);
        let s1 = total - DEP_TAPER - end_gap(net.nodes[ed.to].kind);
        let mut s = s0;
        while s <= s1 {
            for side in [Side::R, Side::L] {
                let o = ed.width() / 2.0 + ramp_w / 2.0 + 2.0;
                let base = sub_poly(&ed.pts, &cum, s, s + DEP_TAPER);
                let prefix = offset(&resample(&base, 5.0), side.sign() * o);
                let node_pos = pose_at(&ed.pts, &cum, s).pos;
                if !world.node_site_ok(node_pos) {
                    continue;
                }
                let th = pose_at(&ed.pts, &cum, s + DEP_TAPER).th;
                let start = Pose { pos: *prefix.last().unwrap(), th };
                let Some(c) = world.eval(&prefix, &[(e, node_pos, false)], f64::INFINITY) else { continue };
                let late = ed.s_center.map_or(0.0, |sc| (ed.s0 + s - sc + CENTER_SLACK).max(0.0));
                let cost0 = c + late * W_CENTER + if side == Side::L { LEFT_PENALTY } else { 0.0 };
                deps.push(Dep { edge: e, s, side, free: false, node_pos, prefix, start, cost0, gap: o - ed.width() / 2.0 });
            }
            s += CAND_STEP;
        }
    }
    deps
}

fn arrivals(net: &Network, world: &World, j: usize, ramp_w: f64) -> Vec<Arr> {
    let mut arrs = Vec::new();
    for f in in_tree(net, j) {
        let ed = &net.edges[f];
        if net.nodes[ed.from].kind == NKind::FreeEnd {
            let goal = Pose { pos: ed.pts[0], th: (ed.pts[1] - ed.pts[0]).angle() };
            arrs.push(Arr { edge: f, t: 0.0, side: Side::R, free: true, node_pos: goal.pos, suffix: vec![goal.pos], goal, cost0: 0.0, gap: 0.0 });
            continue;
        }
        let cum = cum_len(&ed.pts);
        let total = *cum.last().unwrap();
        let t0 = end_gap(net.nodes[ed.from].kind) + ARR_TAPER;
        let t1 = total - end_gap(net.nodes[ed.to].kind);
        let mut t = t0;
        while t <= t1 {
            for side in [Side::R, Side::L] {
                let o = ed.width() / 2.0 + ramp_w / 2.0 + 2.0;
                let base = sub_poly(&ed.pts, &cum, t - ARR_TAPER, t);
                let suffix = offset(&resample(&base, 5.0), side.sign() * o);
                let node_pos = pose_at(&ed.pts, &cum, t).pos;
                if !world.node_site_ok(node_pos) {
                    continue;
                }
                let th = pose_at(&ed.pts, &cum, t - ARR_TAPER).th;
                let goal = Pose { pos: suffix[0], th };
                let Some(c) = world.eval(&suffix, &[(f, node_pos, false)], f64::INFINITY) else { continue };
                let early = ed.s_center.map_or(0.0, |sc| (sc - (ed.s0 + t) + CENTER_SLACK).max(0.0));
                let cost0 = c + early * W_CENTER + if side == Side::L { LEFT_PENALTY } else { 0.0 };
                arrs.push(Arr { edge: f, t, side, free: false, node_pos, suffix, goal, cost0, gap: o - ed.width() / 2.0 });
            }
            t += CAND_STEP;
        }
    }
    arrs
}

#[derive(Clone, Copy)]
struct ANode {
    pose: Pose,
    k: f64,
    g: f64,
    parent: u32,
    dep: u32,
}

#[derive(PartialEq)]
struct Open {
    f: f64,
    n: u32,
}
impl Eq for Open {}
impl PartialOrd for Open {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Open {
    fn cmp(&self, o: &Self) -> Ordering {
        // Min-heap on f, ties broken by insertion order.
        o.f.partial_cmp(&self.f).unwrap_or(Ordering::Equal).then_with(|| o.n.cmp(&self.n))
    }
}

struct Found {
    cost: f64,
    node: u32,
    arr: usize,
    shot: Dubins,
}

fn key(p: Pose) -> u64 {
    let x = (p.pos.x / 40.0).floor() as i64 & 0xffff;
    let y = (p.pos.y / 40.0).floor() as i64 & 0xffff;
    let h = ((mod2pi(p.th) / TAU * 48.0).round() as i64).rem_euclid(48);
    ((x as u64) << 24) | ((y as u64) << 8) | h as u64
}

/// The result of routing one movement.
pub struct Ramp {
    pub pts: Vec<P>,
    pub cost: f64,
    dep: Dep,
    arr: Arr,
}

/// Search for the cheapest ramp for movement (i, j).
fn search(net: &Network, i: usize, j: usize, deadline: Instant) -> Option<Ramp> {
    let stub_free = |kind: NKind, road: usize| {
        net.alive_edges().any(|e| {
            let ed = &net.edges[e];
            ed.kind == EdgeKind::Stub
                && match kind {
                    NKind::Source(_) => net.nodes[ed.from].kind == NKind::Source(road) && net.nodes[ed.to].kind == NKind::FreeEnd,
                    _ => net.nodes[ed.to].kind == NKind::Sink(road) && net.nodes[ed.from].kind == NKind::FreeEnd,
                }
        })
    };
    let lanes = if stub_free(NKind::Source(i), i) || stub_free(NKind::Sink(j), j) { STUB_LANES } else { RAMP_LANES };
    let ramp_w = LANE * lanes as f64;
    let world = World::new(net, ramp_w);
    let deps = departures(net, &world, i, ramp_w);
    let arrs = arrivals(net, &world, j, ramp_w);
    if std::env::var_os("SJ_LOG2").is_some() {
        let mut by: std::collections::BTreeMap<(usize, &str), Vec<i64>> = Default::default();
        for a in &arrs {
            by.entry((a.edge, a.side.as_str())).or_default().push(a.t as i64);
        }
        for ((e, sd), ts) in by {
            eprintln!("      arr edge {e} ({:?}, len {:.0}, movs {:?}) side {sd}: {:?}", net.edges[e].kind, net.edges[e].len(), net.edges[e].movs, ts);
        }
        let mut by: std::collections::BTreeMap<(usize, &str), Vec<i64>> = Default::default();
        for d in &deps {
            by.entry((d.edge, d.side.as_str())).or_default().push(d.s as i64);
        }
        for ((e, sd), ts) in by {
            eprintln!("      dep edge {e} ({:?}, len {:.0}, movs {:?}) side {sd}: {:?}", net.edges[e].kind, net.edges[e].len(), net.edges[e].movs, ts);
        }
    }
    if deps.is_empty() || arrs.is_empty() {
        return None;
    }

    // Lower-bound-ish cost to go: discounted distance plus the turning still required.
    let h = |q: Pose| -> f64 {
        let mut best = f64::INFINITY;
        for a in &arrs {
            best = best.min(a.goal.pos.dist(q.pos) * 0.8 + a.cost0 + W_TURN * wrap(a.goal.th - q.th).abs());
        }
        best
    };

    let mut nodes: Vec<ANode> = Vec::new();
    let mut open = BinaryHeap::new();
    let mut best_g: HashMap<u64, f64> = HashMap::new();
    for (di, d) in deps.iter().enumerate() {
        let n = ANode { pose: d.start, k: 0.0, g: d.cost0, parent: u32::MAX, dep: di as u32 };
        let kk = key(n.pose);
        if best_g.get(&kk).is_some_and(|&g| g <= n.g) {
            continue;
        }
        best_g.insert(kk, n.g);
        open.push(Open { f: n.g + H_WEIGHT * h(n.pose), n: nodes.len() as u32 });
        nodes.push(n);
    }

    let mut found: Option<Found> = None;
    let mut expansions = 0;
    let mut last_improvement = 0;
    let mut pts = Vec::with_capacity(256);
    let mut goal_order: Vec<(f64, usize)> = Vec::with_capacity(arrs.len());
    let mut shots: Vec<(f64, usize, Dubins)> = Vec::new();
    while let Some(Open { n: ni, .. }) = open.pop() {
        let node = nodes[ni as usize];
        if best_g.get(&key(node.pose)).is_some_and(|&g| g < node.g) {
            continue;
        }
        let best_cost = found.as_ref().map_or(f64::INFINITY, |f| f.cost);
        if node.g + H_STOP * h(node.pose) >= best_cost {
            break;
        }
        expansions += 1;
        if expansions > MAX_EXPANSIONS || (expansions % 256 == 0 && Instant::now() > deadline) {
            break;
        }
        // Give up early when nothing turns up, and stop polishing when nothing improves.
        match found {
            None if expansions > FIRST_FIND_LIMIT => break,
            Some(_) if expansions - last_improvement > STALL_LIMIT => break,
            _ => {}
        }
        let dep = &deps[node.dep as usize];

        // Dubins shots to the nearest goals.
        goal_order.clear();
        for (ai, a) in arrs.iter().enumerate() {
            goal_order.push((a.goal.pos.dist(node.pose.pos) + a.cost0, ai));
        }
        let take = 5.min(goal_order.len());
        goal_order.select_nth_unstable_by(take - 1, |a, b| a.partial_cmp(b).unwrap());
        goal_order[..take].sort_by(|a, b| a.partial_cmp(b).unwrap());
        shots.clear();
        let best_cost = found.as_ref().map_or(f64::INFINITY, |f| f.cost);
        for &(_, ai) in &goal_order[..take] {
            let arr = &arrs[ai];
            for r in SHOT_RADII {
                for w in dubins_all(node.pose, arr.goal, r) {
                    let turn: f64 = (0..3).filter(|&s| w.kinds[s] != 0).map(|s| w.lens[s] / r).sum();
                    if turn > 1.75 * std::f64::consts::PI {
                        continue;
                    }
                    let mut c = node.g + arr.cost0 + w.length();
                    let mut prev_k = node.k;
                    for s in 0..3 {
                        if w.lens[s] > 1e-6 {
                            let k = w.kinds[s] as f64 / r;
                            c += curv_cost(k, w.lens[s]) + W_DK * (k - prev_k).abs();
                            prev_k = k;
                        }
                    }
                    c += W_DK * prev_k.abs();
                    if c < best_cost {
                        shots.push((c, ai, w));
                    }
                }
            }
        }
        shots.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        for &(c, ai, w) in shots.iter().take(SHOTS_PER_EXPANSION) {
            let best_cost = found.as_ref().map_or(f64::INFINITY, |f| f.cost);
            if c >= best_cost {
                break;
            }
            let arr = &arrs[ai];
            pts.clear();
            pts.push(node.pose.pos);
            w.sample(node.pose, SAMPLE, &mut pts);
            let budget = best_cost - (c - w.length());
            let Some(ec) = world.eval(&pts, &[(dep.edge, dep.node_pos, dep.free), (arr.edge, arr.node_pos, arr.free)], budget) else { continue };
            // eval counts length (with discounts) and crossings; swap out the plain length.
            let c = c + ec - w.length();
            if c < best_cost {
                // The whole ramp must not cross or graze itself.
                let mut full: Vec<P> = Vec::new();
                let mut cur = ni;
                while cur != u32::MAX {
                    full.push(nodes[cur as usize].pose.pos);
                    cur = nodes[cur as usize].parent;
                }
                full.reverse();
                let mut all = dep.prefix.clone();
                all.extend_from_slice(&full);
                all.extend_from_slice(&pts[1..]);
                all.extend_from_slice(&arr.suffix[1..]);
                if self_conflict(&dedup(&all)) {
                    continue;
                }
                found = Some(Found { cost: c, node: ni, arr: ai, shot: w });
                last_improvement = expansions;
            }
        }

        // Drivable arc moves.
        for &k in &CURVS {
            pts.clear();
            pts.push(node.pose.pos);
            let pose = sample_arc(node.pose, k, STEP, SAMPLE, &mut pts);
            let Some(ec) = world.eval(&pts, &[(dep.edge, dep.node_pos, dep.free)], f64::INFINITY) else { continue };
            let g = node.g + ec + curv_cost(k, STEP) + W_DK * (k - node.k).abs();
            let kk = key(pose);
            if best_g.get(&kk).is_some_and(|&bg| bg <= g) {
                continue;
            }
            best_g.insert(kk, g);
            open.push(Open { f: g + H_WEIGHT * h(pose), n: nodes.len() as u32 });
            nodes.push(ANode { pose, k, g, parent: ni, dep: node.dep });
        }
    }

    if std::env::var_os("SJ_LOG").is_some() {
        eprintln!("    search {i}->{j}: {} deps, {} arrs, {expansions} expansions, open {}, found {:?}", deps.len(), arrs.len(), open.len(), found.as_ref().map(|f| f.cost as i64));
    }
    let f = found?;
    // Reconstruct.
    let mut chain = Vec::new();
    let mut cur = f.node;
    while cur != u32::MAX {
        chain.push(cur);
        cur = nodes[cur as usize].parent;
    }
    chain.reverse();
    let dep = deps[nodes[f.node as usize].dep as usize].clone();
    let arr = arrs[f.arr].clone();
    // Shortcut pass: replace runs of search steps with single gentle Dubins curves wherever
    // that is drivable, collision-free and cheaper.
    let exempt = [(dep.edge, dep.node_pos, dep.free), (arr.edge, arr.node_pos, arr.free)];
    let mut way: Vec<Pose> = chain.iter().map(|&c| nodes[c as usize].pose).collect();
    way.push(arr.goal);
    let n = way.len() - 1;
    let orig_cost = |i: usize| -> f64 {
        if i + 1 < chain.len() {
            nodes[chain[i + 1] as usize].g - nodes[chain[i] as usize].g
        } else {
            f.cost - nodes[f.node as usize].g - arr.cost0
        }
    };
    #[derive(Clone, Copy)]
    enum Conn {
        Orig,
        Shot(Dubins),
    }
    let mut dp = vec![0.0f64; n + 1];
    let mut choice = vec![(0usize, Conn::Orig); n + 1];
    let mut buf = Vec::new();
    for j in 1..=n {
        dp[j] = dp[j - 1] + orig_cost(j - 1);
        choice[j] = (j - 1, Conn::Orig);
        for i in j.saturating_sub(40)..j {
            for r in [2400.0, 1500.0, 950.0, 600.0, 400.0] {
                for w in dubins_all(way[i], way[j], r) {
                    let turn: f64 = (0..3).filter(|&s| w.kinds[s] != 0).map(|s| w.lens[s] / r).sum();
                    if turn > 1.75 * std::f64::consts::PI {
                        continue;
                    }
                    let mut lb = 0.0;
                    let mut prev_k = 0.0;
                    for sg in 0..3 {
                        if w.lens[sg] > 1e-6 {
                            let k = w.kinds[sg] as f64 / r;
                            lb += curv_cost(k, w.lens[sg]) + if sg > 0 { W_DK * (k - prev_k).abs() } else { 0.0 };
                            prev_k = k;
                        }
                    }
                    if dp[i] + lb + w.length() * 0.8 >= dp[j] {
                        continue;
                    }
                    buf.clear();
                    buf.push(way[i].pos);
                    w.sample(way[i], SAMPLE, &mut buf);
                    let Some(ec) = world.eval(&buf, &exempt, dp[j] - dp[i] - lb) else { continue };
                    if dp[i] + lb + ec < dp[j] {
                        dp[j] = dp[i] + lb + ec;
                        choice[j] = (i, Conn::Shot(w));
                    }
                }
            }
        }
    }
    let mut conns = Vec::new();
    let mut j = n;
    while j > 0 {
        conns.push((choice[j].0, j, choice[j].1));
        j = choice[j].0;
    }
    conns.reverse();
    let build = |conns: &[(usize, usize, Conn)]| -> Vec<P> {
        let mut out = dep.prefix.clone();
        for &(i, j, c) in conns {
            match c {
                Conn::Shot(w) => {
                    w.sample(way[i], SAMPLE, &mut out);
                }
                Conn::Orig if j < chain.len() => {
                    let b = nodes[chain[j] as usize];
                    sample_arc(way[i], b.k, STEP, SAMPLE, &mut out);
                }
                Conn::Orig => {
                    f.shot.sample(way[i], SAMPLE, &mut out);
                }
            }
        }
        out.extend_from_slice(&arr.suffix[1..]);
        out
    };
    let mut out = build(&conns);
    let mut smoothed = true;
    if self_conflict(&dedup(&out)) {
        let orig: Vec<(usize, usize, Conn)> = (0..n).map(|i| (i, i + 1, Conn::Orig)).collect();
        out = build(&orig);
        smoothed = false;
    }
    if self_conflict(&dedup(&out)) {
        return None;
    }
    let cost = if smoothed { f.cost - ((0..n).map(&orig_cost).sum::<f64>() - dp[n]) } else { f.cost };
    let pts = resample(&dedup(&out), 5.0);
    Some(Ramp { pts, cost, dep, arr })
}

/// Does a path cross itself or come back within 14 ft of itself?
fn self_conflict(pts: &[P]) -> bool {
    let r = resample(pts, 10.0);
    let n = r.len();
    for i in 0..n.saturating_sub(1) {
        for j in (i + 7)..n.saturating_sub(1) {
            let (a, b, c, d) = (r[i], r[i + 1], r[j], r[j + 1]);
            if a.dist(c) > 40.0 {
                continue;
            }
            if seg_intersect(a, b, c, d).is_some()
                || seg_dist(a, c, d).0 < 14.0
                || seg_dist(c, a, b).0 < 14.0
            {
                return true;
            }
        }
    }
    false
}

fn dedup(pts: &[P]) -> Vec<P> {
    let mut v: Vec<P> = Vec::with_capacity(pts.len());
    for &q in pts {
        if v.last().is_none_or(|l: &P| l.dist(q) > 1e-6) {
            v.push(q);
        }
    }
    v
}

fn opposite(s: Side) -> Side {
    match s {
        Side::L => Side::R,
        Side::R => Side::L,
    }
}

/// Insert a found ramp for movement m into the network.
fn apply(net: &mut Network, m: (usize, usize), ramp: Ramp) {
    let Ramp { pts, dep, arr, .. } = ramp;
    let group = net.new_group();
    let lanes = if dep.free || arr.free { STUB_LANES } else { RAMP_LANES };
    let mut edge = NEdge {
        from: 0,
        to: 0,
        pts,
        lanes,
        kind: EdgeKind::Ramp,
        movs: vec![m],
        branch_from: false,
        branch_to: false,
        group,
        alive: true,
        taper_start: None,
        taper_end: None,
        s0: 0.0,
        s_center: None,
    };
    if dep.free {
        let stub = &mut net.edges[dep.edge];
        stub.alive = false;
        let mut v = stub.pts.clone();
        v.extend_from_slice(&edge.pts[1..]);
        edge.pts = v;
        edge.from = stub.from;
    } else {
        let (node, _, _) = net.split_edge(dep.edge, dep.s, NKind::Diverge(dep.side));
        edge.from = node;
        edge.branch_from = true;
        edge.taper_start = Some(Taper { parent_side: opposite(dep.side), len: DEP_TAPER, gap: dep.gap });
    }
    if arr.free {
        let stub = &mut net.edges[arr.edge];
        stub.alive = false;
        edge.pts.extend_from_slice(&stub.pts[1..]);
        edge.to = stub.to;
    } else {
        let (node, _, _) = net.split_edge(arr.edge, arr.t, NKind::Merge(arr.side));
        edge.to = node;
        edge.branch_to = true;
        edge.taper_end = Some(Taper { parent_side: opposite(arr.side), len: ARR_TAPER, gap: arr.gap });
    }
    let (from, to) = (edge.from, edge.to);
    net.add_edge(edge);
    // Upstream through diverges to the source, downstream through merges to the sink.
    let mut n = from;
    while let NKind::Diverge(_) = net.nodes[n].kind {
        let e = net.in_edges(n)[0];
        add_mov(&mut net.edges[e], m);
        n = net.edges[e].from;
    }
    let mut n = to;
    while let NKind::Merge(_) = net.nodes[n].kind {
        let e = net.out_edges(n)[0];
        add_mov(&mut net.edges[e], m);
        n = net.edges[e].to;
    }
}

fn add_mov(e: &mut NEdge, m: (usize, usize)) {
    if !e.movs.contains(&m) {
        e.movs.push(m);
        e.movs.sort();
    }
}

/// Alternative growth orders, tried when the default one leaves a ramp with a long detour.
pub fn order_variants(net: &Network) -> Vec<Vec<(usize, usize)>> {
    let base = pending_movements(net);
    let right = |m: &(usize, usize)| side_of_turn(&net.roads[m.0], &net.roads[m.1]) == Side::R;
    let lefts: Vec<_> = base.iter().copied().filter(|m| !right(m)).collect();
    let rights: Vec<_> = base.iter().copied().filter(|m| right(m)).collect();
    let mut rev = lefts.clone();
    rev.reverse();
    rev.extend(rights.iter().copied());
    let mut inter = Vec::new();
    for k in 0..lefts.len().max(rights.len()) {
        inter.extend(lefts.get(k).copied());
        inter.extend(rights.get(k).copied());
    }
    vec![rev, inter]
}

/// Movements still to be routed, in the default growth order: left turns first (they need
/// the most room), then right turns (short, and able to share the left-turn ramps), each
/// from the sharpest to the gentlest.
pub fn pending_movements(net: &Network) -> Vec<(usize, usize)> {
    let n = net.roads.len();
    let mut v = Vec::new();
    for i in 0..n {
        for j in 0..n {
            if i == j || net.pairs.iter().any(|&(a, b)| (a, b) == (i, j) || (b, a) == (i, j)) {
                continue;
            }
            let (ri, rj) = (&net.roads[i], &net.roads[j]);
            let turn = wrap((-rj.dir).angle() - ri.dir.angle());
            let right = side_of_turn(ri, rj) == Side::R;
            let class = match std::env::var("SJ_MODE").as_deref() {
                Ok("rights") => if right { 0 } else { 1 },
                Ok("mixed") => 0,
                _ => if right { 1 } else { 0 },
            };
            v.push(((class, -(turn.abs() * 1000.0) as i64), (i, j)));
        }
    }
    v.sort();
    v.into_iter().map(|(_, m)| m).collect()
}

/// Edges on movement m's path, in travel order.
fn path_of(net: &Network, m: (usize, usize)) -> Option<Vec<usize>> {
    let mut n = net.nodes.iter().position(|x| x.kind == NKind::Source(m.0))?;
    let mut path = Vec::new();
    loop {
        let e = net.out_edges(n).into_iter().find(|&e| net.edges[e].movs.contains(&m))?;
        path.push(e);
        n = net.edges[e].to;
        if net.nodes[n].kind == NKind::Sink(m.1) {
            return Some(path);
        }
        if path.len() > net.edges.len() {
            return None;
        }
    }
}

/// Edges carrying only movement m (the pavement that tearing m out would remove).
fn exclusive_edges(net: &Network, m: (usize, usize)) -> Vec<usize> {
    path_of(net, m).unwrap_or_default().into_iter().filter(|&e| net.edges[e].movs == [m]).collect()
}

/// Tear out movement m: drop it from its path, delete pavement nobody uses any more and
/// heal the diverges and merges that are left with one way in and one way out.
/// Refuses (returns false) for through traffic and for the first ramp of a stub road.
pub fn remove_movement(net: &mut Network, m: (usize, usize)) -> bool {
    let Some(path) = path_of(net, m) else { return false };
    for &e in &path {
        let ed = &net.edges[e];
        if ed.movs == [m] && (ed.kind != EdgeKind::Ramp || matches!(net.nodes[ed.from].kind, NKind::Source(_)) || matches!(net.nodes[ed.to].kind, NKind::Sink(_))) {
            return false;
        }
        // Healing only works when the removed pavement is the branch: the survivor must be
        // the continuing carriageway, which lines up end to end with the edge before it.
        if ed.movs == [m]
            && ((matches!(net.nodes[ed.from].kind, NKind::Diverge(_)) && !ed.branch_from)
                || (matches!(net.nodes[ed.to].kind, NKind::Merge(_)) && !ed.branch_to))
        {
            return false;
        }
    }
    let mut touched = Vec::new();
    for &e in &path {
        let ed = &mut net.edges[e];
        ed.movs.retain(|&x| x != m);
        if ed.movs.is_empty() {
            ed.alive = false;
            touched.push(ed.from);
            touched.push(ed.to);
        }
    }
    for n in touched {
        if !matches!(net.nodes[n].kind, NKind::Diverge(_) | NKind::Merge(_)) {
            continue;
        }
        let ins = net.in_edges(n);
        let outs = net.out_edges(n);
        if ins.len() == 1 && outs.len() == 1 {
            let (a, b) = (ins[0], outs[0]);
            let bed = net.edges[b].clone();
            let aed = &mut net.edges[a];
            aed.pts.extend_from_slice(&bed.pts[1..]);
            aed.to = bed.to;
            aed.branch_to = bed.branch_to;
            aed.taper_end = bed.taper_end;
            net.edges[b].alive = false;
        }
    }
    true
}

pub struct GrowResult {
    pub net: Network,
    pub failed: Option<(usize, usize)>,
    pub log: Vec<String>,
    /// Sum of the search costs of the ramps as finally built.
    pub cost: f64,
    /// Worst ramp cost relative to what a typical ramp of its kind costs (>1 = detour).
    pub worst: f64,
}

fn try_route(net: &mut Network, m: (usize, usize), deadline: Instant, log: &mut Vec<String>, costs: &mut Vec<((usize, usize), f64)>) -> bool {
    let t0 = Instant::now();
    match search(net, m.0, m.1, deadline) {
        Some(r) => {
            log.push(format!("{}->{} cost {:.0} in {:.2}s", m.0, m.1, r.cost, t0.elapsed().as_secs_f64()));
            costs.retain(|c| c.0 != m);
            costs.push((m, r.cost));
            apply(net, m, r);
            true
        }
        None => {
            log.push(format!("{}->{} no route ({:.2}s)", m.0, m.1, t0.elapsed().as_secs_f64()));
            false
        }
    }
}

/// Routed movements whose own pavement lies closest to where `m` would like to go.
fn blockers(net: &Network, base: &Network, m: (usize, usize), routed: &[(usize, usize)], deadline: Instant) -> Vec<(usize, usize)> {
    let Some(ideal) = search(base, m.0, m.1, deadline) else { return Vec::new() };
    let pts = resample(&ideal.pts, 20.0);
    let mut scored = Vec::new();
    for &v in routed {
        let mut score = 0usize;
        for e in exclusive_edges(net, v) {
            let ed = &net.edges[e];
            let ep = resample(&ed.pts, 20.0);
            for q in &pts {
                if ep.iter().any(|r| r.dist(*q) < 70.0) {
                    score += 1;
                }
            }
            for n in [ed.from, ed.to] {
                let at = net.nodes[n].pos;
                if pts.iter().any(|q| q.dist(at) < 250.0) {
                    score += 5;
                }
            }
        }
        if score > 0 {
            scored.push((std::cmp::Reverse(score), v));
        }
    }
    scored.sort();
    scored.into_iter().map(|(_, v)| v).collect()
}

pub const MAX_RIPUPS: usize = 6;

/// Route every pending movement in `order`. When one finds no route, tear out a ramp that
/// blocks it, route it, and route the torn-out ramp again.
pub fn grow(mut net: Network, order: &[(usize, usize)], deadline: Instant, ripups: usize) -> GrowResult {
    let base = net.clone();
    let mut log = Vec::new();
    let mut routed: Vec<(usize, usize)> = Vec::new();
    let mut costs = Vec::new();
    for &m in order {
        if try_route(&mut net, m, deadline, &mut log, &mut costs) {
            routed.push(m);
            continue;
        }
        let mut fixed = false;
        for v in blockers(&net, &base, m, &routed, deadline).into_iter().take(ripups) {
            if Instant::now() > deadline {
                break;
            }
            let mut trial = net.clone();
            if !remove_movement(&mut trial, v) {
                continue;
            }
            log.push(format!("  tear out {}->{} for {}->{}", v.0, v.1, m.0, m.1));
            let mut tc = costs.clone();
            if try_route(&mut trial, m, deadline, &mut log, &mut tc) && try_route(&mut trial, v, deadline, &mut log, &mut tc) {
                net = trial;
                costs = tc;
                routed.push(m);
                fixed = true;
                break;
            }
        }
        if !fixed {
            return GrowResult { net, failed: Some(m), log, cost: f64::INFINITY, worst: f64::INFINITY };
        }
    }
    let cost = costs.iter().map(|c| c.1).sum();
    let worst = costs.iter().map(|&(m, c)| {
        let right = side_of_turn(&net.roads[m.0], &net.roads[m.1]) == Side::R;
        c / if right { 3500.0 } else { 9000.0 }
    }).fold(0.0, f64::max);
    GrowResult { net, failed: None, log, cost, worst }
}
