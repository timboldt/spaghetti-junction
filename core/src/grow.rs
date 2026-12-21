//! Ramp growth: each remaining movement is added as one ramp that leaves an existing road
//! carrying only traffic from the same origin and joins an existing road carrying only traffic
//! for the same destination. Ramps are found by enumerating Dubins paths (drivable by
//! construction) between sampled states on those roads, cheapest first, and keeping the first
//! that clears every geometric rule.

use crate::dubins::*;
use crate::geom::*;
use crate::graph::*;
use crate::net::*;
use std::time::Instant;

#[derive(Clone, Debug)]
pub struct Params {
    pub clear: f64,
    pub min_angle_deg: f64,
    pub share: f64,
    pub salt: u64,
    pub noise: f64,
    pub max_evals: usize,
}

impl Default for Params {
    fn default() -> Self {
        Params { clear: 30.0, min_angle_deg: 30.0, share: 300.0, salt: 0, noise: 0.0, max_evals: 2000 }
    }
}

const RADII: [f64; 6] = [170.0, 220.0, 300.0, 420.0, 600.0, 900.0];
const SAMPLE: f64 = 40.0;
const NODE_GAP: f64 = 180.0;
const SPINE_GAP: f64 = 300.0;

#[derive(Clone, Copy, Debug)]
pub enum Anch {
    Bare(usize),
    On(usize, f64),
}

#[derive(Clone, Copy, Debug)]
pub struct St {
    pub a: Anch,
    pub pose: Pose,
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub cost: f64,
    pub path: Path,
    pub start: St,
    pub end: St,
    pub s_side: Option<Side>,
    pub e_side: Option<Side>,
}

struct Grid {
    cell: f64,
    x0: f64,
    y0: f64,
    nx: i64,
    ny: i64,
    cells: Vec<Vec<(u32, u32)>>,
}

impl Grid {
    fn build(net: &Net) -> Grid {
        let cell = 40.0;
        let ext = net.half + 400.0;
        let nx = ((2.0 * ext / cell) as i64) + 2;
        let mut g = Grid { cell, x0: -ext, y0: -ext, nx, ny: nx, cells: vec![Vec::new(); (nx * nx) as usize] };
        for (ei, e) in net.edges.iter().enumerate() {
            for (i, p) in e.dense.iter().enumerate() {
                let (cx, cy) = g.cell_of(*p);
                g.cells[(cy * nx + cx) as usize].push((ei as u32, i as u32));
            }
        }
        g
    }
    fn cell_of(&self, p: V2) -> (i64, i64) {
        (
            (((p.x - self.x0) / self.cell) as i64).clamp(0, self.nx - 1),
            (((p.y - self.y0) / self.cell) as i64).clamp(0, self.ny - 1),
        )
    }
    fn query(&self, p: V2, r: f64, mut f: impl FnMut(usize, usize)) {
        let (cx0, cy0) = self.cell_of(v2(p.x - r, p.y - r));
        let (cx1, cy1) = self.cell_of(v2(p.x + r, p.y + r));
        for cy in cy0..=cy1 {
            for cx in cx0..=cx1 {
                for &(e, i) in &self.cells[(cy * self.nx + cx) as usize] {
                    f(e as usize, i as usize);
                }
            }
        }
    }
}

fn start_states(net: &Net, i: usize) -> Vec<St> {
    let mut v = Vec::new();
    let src = net.source(i);
    if !net.edges.iter().any(|e| e.from == src) {
        v.push(St { a: Anch::Bare(src), pose: Pose { p: net.nodes[src].pos, h: net.roads[i].dir.heading() } });
    }
    for (ei, e) in net.edges.iter().enumerate() {
        if e.single_origin() != Some(i) {
            continue;
        }
        let lo = if net.nodes[e.from].kind == NodeKind::Source { SPINE_GAP } else { NODE_GAP };
        let hi = e.len - NODE_GAP;
        let mut s = lo;
        while s <= hi {
            let ps = e.path.pose_at(s);
            if ps.p.x.abs() < net.half - 100.0 && ps.p.y.abs() < net.half - 100.0 {
                v.push(St { a: Anch::On(ei, s), pose: ps });
            }
            s += SAMPLE;
        }
    }
    v
}

fn end_states(net: &Net, j: usize) -> Vec<St> {
    let mut v = Vec::new();
    let snk = net.sink(j);
    if !net.edges.iter().any(|e| e.to == snk) {
        v.push(St { a: Anch::Bare(snk), pose: Pose { p: net.nodes[snk].pos, h: (-net.roads[j].dir).heading() } });
    }
    for (ei, e) in net.edges.iter().enumerate() {
        if e.single_dest() != Some(j) {
            continue;
        }
        let lo = NODE_GAP;
        let hi = if net.nodes[e.to].kind == NodeKind::Sink { e.len - SPINE_GAP } else { e.len - NODE_GAP };
        let mut s = lo;
        while s <= hi {
            let ps = e.path.pose_at(s);
            if ps.p.x.abs() < net.half - 100.0 && ps.p.y.abs() < net.half - 100.0 {
                v.push(St { a: Anch::On(ei, s), pose: ps });
            }
            s += SAMPLE;
        }
    }
    v
}

struct Cr {
    ei: usize,
    sp: f64,
    te: f64,
    sin: f64,
}

/// Full geometric evaluation of a candidate ramp. Returns total cost and the two side labels.
fn evaluate(
    net: &Net,
    grid: &Grid,
    st: &St,
    en: &St,
    path: &Path,
    base: f64,
    prm: &Params,
) -> Option<(f64, Option<Side>, Option<Side>)> {
    let total = path.len();
    let n = ((total / DENSE_STEP).ceil() as usize).max(1);
    let poses: Vec<Pose> = (0..=n).map(|i| path.pose_at(total * i as f64 / n as f64)).collect();
    let s_of = |k: usize| total * k as f64 / n as f64;
    let lim = net.half - 60.0;
    let bare_s = matches!(st.a, Anch::Bare(_));
    let bare_e = matches!(en.a, Anch::Bare(_));
    for (k, ps) in poses.iter().enumerate() {
        if ps.p.x.abs() > lim || ps.p.y.abs() > lim {
            let s = s_of(k);
            if !((bare_s && s < 150.0) || (bare_e && total - s < 150.0)) {
                return None;
            }
        }
    }
    let se = if let Anch::On(e, t) = st.a { Some((e, t)) } else { None };
    let fe = if let Anch::On(e, t) = en.a { Some((e, t)) } else { None };
    let soft_r = 75.0;
    let rq = soft_r;
    let mut hits: Vec<(usize, usize, usize, f64)> = Vec::new();
    for (k, ps) in poses.iter().enumerate() {
        grid.query(ps.p, rq, |ei, m| {
            let d = ps.p.dist(net.edges[ei].dense[m]);
            if d < rq {
                hits.push((k, ei, m, d));
            }
        });
    }
    // Crossings.
    let mut crossings: Vec<Cr> = Vec::new();
    for &(k, ei, m, d) in &hits {
        if d >= 14.0 || k >= n {
            continue;
        }
        let e = &net.edges[ei];
        if m + 1 >= e.dense.len() {
            continue;
        }
        let (a0, a1) = (poses[k].p, poses[k + 1].p);
        let (b0, b1) = (e.dense[m], e.dense[m + 1]);
        if let Some((_, t, u)) = seg_intersect(a0, a1, b0, b1) {
            let sp = s_of(k) + t * a0.dist(a1);
            let te = e.s_at(m) + u * b0.dist(b1);
            if let Some((e0, t0)) = se {
                if ei == e0 && (te - t0).abs() <= 40.0 && sp <= 40.0 {
                    continue;
                }
            }
            if let Some((f0, t1)) = fe {
                if ei == f0 && (te - t1).abs() <= 40.0 && total - sp <= 40.0 {
                    continue;
                }
            }
            let sin = (a1 - a0).norm().cross((b1 - b0).norm()).abs();
            if !crossings.iter().any(|c| c.ei == ei && (c.sp - sp).abs() < 20.0) {
                crossings.push(Cr { ei, sp, te, sin });
            }
        }
    }
    let min_sin = prm.min_angle_deg.to_radians().sin();
    let mut cost = base;
    for c in &crossings {
        if c.sin < min_sin {
            return None;
        }
        cost += 160.0 + 300.0 * (1.0 - c.sin);
        // Bridges close to junction nodes are awkward to draw and to build.
        if c.sp < 150.0 || total - c.sp < 150.0 {
            cost += 200.0;
        }
        let el = net.edges[c.ei].len;
        if c.te < 110.0 || el - c.te < 110.0 {
            cost += 200.0;
        }
    }
    // Proximity: hard clearance, plus a soft cost for running close to other roads.
    let mut mind = vec![soft_r; n + 1];
    for &(k, ei, m, d) in &hits {
        let s = s_of(k);
        let te = net.edges[ei].s_at(m);
        let mut exempt = false;
        if let Some((e0, t0)) = se {
            if ei == e0 && s <= prm.share && (te - t0).abs() <= prm.share {
                exempt = true;
            }
        }
        if let Some((f0, t1)) = fe {
            if ei == f0 && total - s <= prm.share && (te - t1).abs() <= prm.share {
                exempt = true;
            }
        }
        if !exempt {
            exempt = crossings.iter().any(|c| {
                let rho = (prm.clear + 20.0) / c.sin.max(0.2) + 8.0;
                c.ei == ei && (s - c.sp).abs() <= rho && (te - c.te).abs() <= rho
            });
        }
        if exempt {
            continue;
        }
        if d < prm.clear {
            return None;
        }
        if d < mind[k] {
            mind[k] = d;
        }
    }
    cost += mind.iter().map(|d| (soft_r - d) * 0.2).sum::<f64>();
    // Self clearance (also rejects self crossings).
    let mut i = 0;
    while i <= n {
        let mut j = i + 1;
        while j <= n {
            if s_of(j) - s_of(i) > 220.0 && poses[i].p.dist(poses[j].p) < prm.clear {
                return None;
            }
            j += 2;
        }
        i += 2;
    }
    // Sides.
    let d0 = (total * 0.5).min(100.0);
    let mut s_side = None;
    let mut e_side = None;
    if let Some((e0, t0)) = se {
        let tr = net.edges[e0].path.pose_at(t0 + d0);
        let pp = path.pose_at(d0).p;
        let lat = V2::dir(tr.h).cross(pp - tr.p);
        if lat.abs() < 5.0 {
            return None;
        }
        s_side = Some(if lat > 0.0 { Side::R } else { Side::L });
        if lat < 0.0 {
            cost += 450.0;
        }
    }
    if let Some((f0, t1)) = fe {
        let tr = net.edges[f0].path.pose_at(t1 - d0);
        let pp = path.pose_at(total - d0).p;
        let lat = V2::dir(tr.h).cross(pp - tr.p);
        if lat.abs() < 5.0 {
            return None;
        }
        e_side = Some(if lat > 0.0 { Side::R } else { Side::L });
        if lat < 0.0 {
            cost += 350.0;
        }
    }
    // Crowding: new junction nodes near existing nodes.
    for (anch, pose) in [(st.a, st.pose), (en.a, en.pose)] {
        if let Anch::On(..) = anch {
            for nd in &net.nodes {
                if matches!(nd.kind, NodeKind::Diverge | NodeKind::Merge) && nd.pos.dist(pose.p) < 220.0 {
                    cost += 250.0;
                }
            }
        }
    }
    Some((cost, s_side, e_side))
}

struct Cand {
    cost: f64,
    a: u32,
    b: u32,
    w: Dubins,
}

fn hash01(a: u64, b: u64, c: u64, d: u64) -> f64 {
    let mut z = a
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .wrapping_add(b.wrapping_mul(0xBF58_476D_1CE4_E5B9))
        .wrapping_add(c.wrapping_mul(0x94D0_49BB_1331_11EB))
        .wrapping_add(d.wrapping_mul(0xD6E8_FEB8_6659_FD93));
    z ^= z >> 31;
    z = z.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z ^= z >> 29;
    (z >> 11) as f64 / (1u64 << 53) as f64
}

fn search(net: &Net, grid: &Grid, m: (usize, usize), prm: &Params) -> Option<Plan> {
    let starts = start_states(net, m.0);
    let ends = end_states(net, m.1);
    if starts.is_empty() || ends.is_empty() {
        return None;
    }
    let mut cands: Vec<Cand> = Vec::new();
    let mut tmp = Vec::new();
    for (ai, a) in starts.iter().enumerate() {
        for (bi, b) in ends.iter().enumerate() {
            if let (Anch::On(e1, _), Anch::On(e2, _)) = (a.a, b.a) {
                if e1 == e2 {
                    continue;
                }
            }
            if a.pose.p.dist(b.pose.p) > 5000.0 {
                continue;
            }
            for (ri, &rho) in RADII.iter().enumerate() {
                tmp.clear();
                dubins_all(a.pose, b.pose, rho, &mut tmp);
                for w in tmp.drain(..) {
                    let len = w.length();
                    if len < 150.0 {
                        continue;
                    }
                    if matches!(a.a, Anch::On(..)) && w.first_arc_len() < 25.0 {
                        continue;
                    }
                    if matches!(b.a, Anch::On(..)) && w.last_arc_len() < 25.0 {
                        continue;
                    }
                    let pen_k = 1.0 * (260.0 / rho) * (260.0 / rho);
                    let mut base = len;
                    for q in 0..3 {
                        if w.kind[q] != Move::Straight {
                            base += w.t[q] * rho * pen_k;
                        } else {
                            base += (w.t[q] * rho - 250.0).max(0.0) * 0.7;
                        }
                    }
                    if prm.noise > 0.0 {
                        let h = hash01(prm.salt, ai as u64 * 977 + bi as u64, ri as u64, w.kind[0] as u64 * 9 + w.kind[1] as u64 * 3 + w.kind[2] as u64);
                        base *= 1.0 + prm.noise * (2.0 * h - 1.0);
                    }
                    if base > 7000.0 {
                        continue;
                    }
                    cands.push(Cand { cost: base, a: ai as u32, b: bi as u32, w });
                }
            }
        }
    }
    let t_gen = std::time::Instant::now();
    cands.sort_by(|x, y| x.cost.partial_cmp(&y.cost).unwrap().then(x.a.cmp(&y.a)).then(x.b.cmp(&y.b)));
    let mut best: Option<Plan> = None;
    let mut evals = 0;
    for c in &cands {
        if let Some(b) = &best {
            if c.cost >= b.cost {
                break;
            }
        }
        if evals >= prm.max_evals {
            break;
        }
        evals += 1;
        let (a, b) = (&starts[c.a as usize], &ends[c.b as usize]);
        let path = c.w.to_path(a.pose);
        if let Some((cost, s_side, e_side)) = evaluate(net, grid, a, b, &path, c.cost, prm) {
            if best.as_ref().map_or(true, |p| cost < p.cost) {
                best = Some(Plan { cost, path, start: *a, end: *b, s_side, e_side });
            }
        }
    }
    if std::env::var("JDEBUG").is_ok() {
        eprintln!("search {:?}: starts {} ends {} cands {} evals {} sort+eval {:?} found {}", m, starts.len(), ends.len(), cands.len(), evals, t_gen.elapsed(), best.is_some());
    }
    best
}

fn apply(net: &mut Net, plan: &Plan, m: (usize, usize)) -> Result<(), String> {
    let s_node = match plan.start.a {
        Anch::Bare(n) => n,
        Anch::On(e, t) => net.split_edge(e, t, NodeKind::Diverge, plan.s_side.unwrap()),
    };
    let e_node = match plan.end.a {
        Anch::Bare(n) => n,
        Anch::On(f, t) => net.split_edge(f, t, NodeKind::Merge, plan.e_side.unwrap()),
    };
    let bf = matches!(plan.start.a, Anch::On(..));
    let bt = matches!(plan.end.a, Anch::On(..));
    net.add_edge(s_node, e_node, bf, bt, plan.path.clone(), false);
    net.routed.push(m);
    net.recompute_moves()
}

/// Grow the network until every movement is routed. Cheapest-ramp-first.
pub fn grow(net: &mut Net, prm: &Params, deadline: Option<Instant>) -> Result<(), String> {
    let mut remaining: Vec<(usize, usize)> = Vec::new();
    for i in 0..net.n {
        for j in 0..net.n {
            if i != j && !net.routed.contains(&(i, j)) {
                remaining.push((i, j));
            }
        }
    }
    // Lazy greedy: stored costs are lower-bound-ish estimates from earlier rounds; only a plan
    // computed against the current network (fresh) is ever applied.
    let mut plans: Vec<Option<Plan>> = Vec::new();
    let mut fresh: Vec<bool> = Vec::new();
    let check_time = |deadline: Option<Instant>| -> Result<(), String> {
        if let Some(d) = deadline {
            if Instant::now() > d {
                return Err("time budget exhausted".into());
            }
        }
        Ok(())
    };
    {
        let grid = Grid::build(net);
        for &m in &remaining {
            check_time(deadline)?;
            plans.push(search(net, &grid, m, prm));
            fresh.push(true);
        }
    }
    while !remaining.is_empty() {
        let pick = loop {
            check_time(deadline)?;
            let mut best: Option<usize> = None;
            for (i, p) in plans.iter().enumerate() {
                if let Some(p) = p {
                    if best.map_or(true, |b| p.cost < plans[b].as_ref().unwrap().cost) {
                        best = Some(i);
                    }
                }
            }
            match best {
                Some(i) if fresh[i] => break i,
                Some(i) => {
                    let grid = Grid::build(net);
                    plans[i] = search(net, &grid, remaining[i], prm);
                    fresh[i] = true;
                }
                None => {
                    if fresh.iter().all(|&f| f) {
                        let list: Vec<String> = remaining.iter().map(|m| format!("{}->{}", m.0, m.1)).collect();
                        return Err(format!("no drivable ramp found for movements {}", list.join(", ")));
                    }
                    let grid = Grid::build(net);
                    for i in 0..remaining.len() {
                        if !fresh[i] {
                            plans[i] = search(net, &grid, remaining[i], prm);
                            fresh[i] = true;
                        }
                    }
                }
            }
        };
        let plan = plans.remove(pick).unwrap();
        fresh.remove(pick);
        let m = remaining.remove(pick);
        apply(net, &plan, m)?;
        for f in fresh.iter_mut() {
            *f = false;
        }
    }
    Ok(())
}
