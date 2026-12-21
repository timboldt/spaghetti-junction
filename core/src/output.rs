//! The fixed output form (JSON for the outside scorer) and a checker for its geometric rules.

use crate::geom::*;
use crate::graph::*;
use crate::network::*;
use std::fmt::Write;

pub const OUT_STEP: f64 = 10.0;
pub const MIN_RADIUS: f64 = 150.0;

#[derive(Clone, Debug)]
pub struct OutNode {
    pub id: usize,
    pub kind: NodeKind,
    pub pos: P,
    pub road: Option<usize>,
    pub side: Option<Side>,
}

#[derive(Clone, Debug)]
pub struct OutEdge {
    pub id: usize,
    pub from: usize,
    pub to: usize,
    pub branch_at_from: bool,
    pub branch_at_to: bool,
    pub points: Vec<P>,
}

#[derive(Clone, Debug)]
pub struct Output {
    pub roads: usize,
    pub seed: u64,
    pub nodes: Vec<OutNode>,
    pub edges: Vec<OutEdge>,
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

/// Convert a finished network into the output form. Fails if a loose end is left.
pub fn to_output(net: &Network, seed: u64) -> Result<Output, String> {
    let mut map = vec![usize::MAX; net.nodes.len()];
    let mut nodes = Vec::new();
    let mut used = vec![false; net.nodes.len()];
    for e in net.alive_edges() {
        used[net.edges[e].from] = true;
        used[net.edges[e].to] = true;
    }
    for (i, n) in net.nodes.iter().enumerate() {
        if !used[i] {
            continue;
        }
        let (kind, road, side) = match n.kind {
            NKind::Source(r) => (NodeKind::Source, Some(r), None),
            NKind::Sink(r) => (NodeKind::Sink, Some(r), None),
            NKind::Diverge(s) => (NodeKind::Diverge, None, Some(s)),
            NKind::Merge(s) => (NodeKind::Merge, None, Some(s)),
            NKind::FreeEnd => return Err("a road stub was never connected".into()),
        };
        map[i] = nodes.len();
        nodes.push(OutNode { id: nodes.len(), kind, pos: p(round3(n.pos.x), round3(n.pos.y)), road, side });
    }
    let mut edges = Vec::new();
    for e in net.alive_edges() {
        let ed = &net.edges[e];
        let points = resample(&ed.pts, OUT_STEP).into_iter().map(|q| p(round3(q.x), round3(q.y))).collect();
        edges.push(OutEdge {
            id: edges.len(),
            from: map[ed.from],
            to: map[ed.to],
            branch_at_from: ed.branch_from,
            branch_at_to: ed.branch_to,
            points,
        });
    }
    Ok(Output { roads: net.roads.len(), seed, nodes, edges })
}

impl Output {
    pub fn graph(&self) -> InterchangeGraph {
        InterchangeGraph {
            nodes: self.nodes.iter().map(|n| GNode { id: n.id, kind: n.kind, road: n.road, side: n.side }).collect(),
            edges: self
                .edges
                .iter()
                .map(|e| GEdge { id: e.id, from: e.from, to: e.to, branch_at_from: e.branch_at_from, branch_at_to: e.branch_at_to })
                .collect(),
            movements: all_movements(self.roads),
        }
    }

    pub fn to_json(&self) -> String {
        let mut s = String::new();
        write!(s, "{{\"version\":1,\"roads\":{},\"seed\":{},\"nodes\":[", self.roads, self.seed).unwrap();
        for (i, n) in self.nodes.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            write!(s, "\n{{\"id\":{},\"kind\":\"{}\",\"x\":{},\"y\":{},\"road\":", n.id, n.kind.as_str(), fmt3(n.pos.x), fmt3(n.pos.y)).unwrap();
            match n.road {
                Some(r) => write!(s, "{r}").unwrap(),
                None => s.push_str("null"),
            }
            s.push_str(",\"side\":");
            match n.side {
                Some(sd) => write!(s, "\"{}\"", sd.as_str()).unwrap(),
                None => s.push_str("null"),
            }
            s.push('}');
        }
        s.push_str("],\"edges\":[");
        for (i, e) in self.edges.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            write!(
                s,
                "\n{{\"id\":{},\"from\":{},\"to\":{},\"branch_at_from\":{},\"branch_at_to\":{},\"points\":[",
                e.id, e.from, e.to, e.branch_at_from, e.branch_at_to
            )
            .unwrap();
            for (k, q) in e.points.iter().enumerate() {
                if k > 0 {
                    s.push(',');
                }
                write!(s, "[{},{}]", fmt3(q.x), fmt3(q.y)).unwrap();
            }
            s.push_str("]}");
        }
        s.push_str("]}\n");
        s
    }

    /// Check the geometric rules of the output format. Returns human-readable problems.
    pub fn check_geometry(&self) -> Vec<String> {
        let mut probs = Vec::new();
        let nodes = &self.nodes;
        for e in &self.edges {
            let pts = &e.points;
            if pts.len() < 2 {
                probs.push(format!("edge {} has fewer than 2 points", e.id));
                continue;
            }
            for (k, w) in pts.windows(2).enumerate() {
                let d = w[0].dist(w[1]);
                if !(5.0..=20.0).contains(&d) {
                    probs.push(format!("edge {} points {k}-{} are {d:.2} ft apart", e.id, k + 1));
                    break;
                }
            }
            let d0 = pts[0].dist(nodes[e.from].pos);
            let d1 = pts.last().unwrap().dist(nodes[e.to].pos);
            if d0 > 40.0 || d1 > 40.0 {
                probs.push(format!("edge {} ends are {d0:.1}/{d1:.1} ft from its nodes", e.id));
            }
            'outer: for i in 0..pts.len().saturating_sub(1) {
                for j in (i + 7)..pts.len().saturating_sub(1) {
                    let (a, b, c, d) = (pts[i], pts[i + 1], pts[j], pts[j + 1]);
                    if a.dist(c) < 40.0 && (seg_intersect(a, b, c, d).is_some() || seg_dist(a, c, d).0 < 12.0) {
                        probs.push(format!("edge {} crosses or grazes itself near ({:.0},{:.0})", e.id, a.x, a.y));
                        break 'outer;
                    }
                }
            }
            for (k, w) in pts.windows(3).enumerate() {
                let kappa = curvature3(w[0], w[1], w[2]).abs();
                if kappa > 1.0 / MIN_RADIUS {
                    probs.push(format!("edge {} radius {:.0} ft at point {}", e.id, 1.0 / kappa, k + 1));
                    break;
                }
            }
        }
        // Headings at nodes.
        let start_heading = |e: &OutEdge| (e.points[1] - e.points[0]).angle();
        let end_heading = |e: &OutEdge| {
            let n = e.points.len();
            (e.points[n - 1] - e.points[n - 2]).angle()
        };
        for n in nodes {
            let mut hs = Vec::new();
            for e in &self.edges {
                if e.points.len() < 2 {
                    continue;
                }
                if e.to == n.id {
                    hs.push(end_heading(e));
                }
                if e.from == n.id {
                    hs.push(start_heading(e));
                }
            }
            for i in 0..hs.len() {
                for j in i + 1..hs.len() {
                    let d = wrap(hs[i] - hs[j]).abs().to_degrees();
                    if d > 10.0 {
                        probs.push(format!("node {} headings differ by {d:.1} deg", n.id));
                    }
                }
            }
        }
        // Crossings and clearance between different edges.
        let mut grid = SegGrid::new(50.0);
        for e in &self.edges {
            for (k, w) in e.points.windows(2).enumerate() {
                grid.insert(e.id, k, w[0], w[1]);
            }
        }
        let shares = |a: &OutEdge, b: &OutEdge| -> Vec<usize> {
            let mut v = Vec::new();
            for x in [a.from, a.to] {
                if x == b.from || x == b.to {
                    v.push(x);
                }
            }
            v
        };
        let mut crossings: Vec<(usize, usize, P, f64)> = Vec::new();
        for a in &self.edges {
            for (k, w) in a.points.windows(2).enumerate() {
                for &(bid, bk) in grid.query(w[0], w[1], 0.0).iter() {
                    if bid <= a.id {
                        continue;
                    }
                    let b = &self.edges[bid];
                    let (c, d) = (b.points[bk], b.points[bk + 1]);
                    if let Some((t, _)) = seg_intersect(w[0], w[1], c, d) {
                        let at = w[0] + (w[1] - w[0]) * t;
                        let ang = line_angle((w[1] - w[0]).angle(), (d - c).angle());
                        let shared = shares(a, b);
                        if shared.iter().any(|&n| nodes[n].pos.dist(at) <= 400.0) {
                            continue;
                        }
                        if ang.to_degrees() < 20.0 {
                            probs.push(format!("edges {} and {} cross at {:.1} deg", a.id, b.id, ang.to_degrees()));
                        }
                        crossings.push((a.id, b.id, at, ang));
                    }
                    let _ = k;
                }
            }
        }
        let mut reported = std::collections::BTreeSet::new();
        for a in &self.edges {
            for &q in &a.points {
                for &(bid, bk) in grid.query(q, q, 12.0).iter() {
                    if bid == a.id || reported.contains(&(a.id.min(bid), a.id.max(bid))) {
                        continue;
                    }
                    let b = &self.edges[bid];
                    let (dd, _) = seg_dist(q, b.points[bk], b.points[bk + 1]);
                    if dd >= 12.0 {
                        continue;
                    }
                    if shares(a, b).iter().any(|&n| nodes[n].pos.dist(q) <= 400.0) {
                        continue;
                    }
                    let near_cross = crossings.iter().any(|&(x, y, at, ang)| {
                        ((x == a.id && y == bid) || (y == a.id && x == bid)) && at.dist(q) <= 12.0 / ang.sin().max(0.2) + 10.0
                    });
                    if near_cross {
                        continue;
                    }
                    reported.insert((a.id.min(bid), a.id.max(bid)));
                    probs.push(format!("edges {} and {} run {dd:.1} ft apart near ({:.0},{:.0})", a.id, bid, q.x, q.y));
                }
            }
        }
        probs
    }
}

fn fmt3(v: f64) -> String {
    let s = format!("{:.3}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    if s == "-0" {
        "0".into()
    } else {
        s
    }
}

/// Uniform-grid index of line segments tagged (edge, segment index).
pub struct SegGrid {
    cell: f64,
    map: std::collections::HashMap<(i32, i32), Vec<(usize, usize)>>,
}

impl SegGrid {
    pub fn new(cell: f64) -> Self {
        SegGrid { cell, map: Default::default() }
    }
    fn key(&self, q: P) -> (i32, i32) {
        ((q.x / self.cell).floor() as i32, (q.y / self.cell).floor() as i32)
    }
    pub fn insert(&mut self, e: usize, k: usize, a: P, b: P) {
        let (x0, y0) = self.key(p(a.x.min(b.x), a.y.min(b.y)));
        let (x1, y1) = self.key(p(a.x.max(b.x), a.y.max(b.y)));
        for x in x0..=x1 {
            for y in y0..=y1 {
                self.map.entry((x, y)).or_default().push((e, k));
            }
        }
    }
    /// Segments whose cells touch the box around a..b grown by r. Sorted, deduplicated.
    pub fn query(&self, a: P, b: P, r: f64) -> Vec<(usize, usize)> {
        let (x0, y0) = self.key(p(a.x.min(b.x) - r, a.y.min(b.y) - r));
        let (x1, y1) = self.key(p(a.x.max(b.x) + r, a.y.max(b.y) + r));
        let mut out = Vec::new();
        for x in x0..=x1 {
            for y in y0..=y1 {
                if let Some(v) = self.map.get(&(x, y)) {
                    out.extend_from_slice(v);
                }
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }
}
