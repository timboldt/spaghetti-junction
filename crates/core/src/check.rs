//! Independent check of the finished geometry against the rules in PLAN.md. It looks only at
//! the nodes and points that go into the JSON, never at how they were made.

use crate::curve::{line_angle, wrap};
use crate::graph::NodeId;
use crate::layout::Layout;
use crate::validator::validate;

type P = (f64, f64);

pub const MIN_RADIUS: f64 = 150.0;
pub const MIN_CROSSING: f64 = 20.0;
pub const MIN_GAP: f64 = 12.0;
const SHARED: f64 = 400.0;
pub const MAX_GRADE: f64 = 0.065;
/// Road surface to road surface at a bridge.
pub const MIN_CLEAR: f64 = 20.0;

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub problems: Vec<String>,
    pub min_radius: f64,
    /// Shallowest crossing, in degrees.
    pub min_crossing: f64,
    pub crossings: usize,
    /// Steepest slope, in feet per foot.
    pub max_grade: f64,
    /// Highest road, and tightest fit under a bridge.
    pub top: f64,
    pub min_clear: f64,
}

fn dist(a: P, b: P) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn heading(a: P, b: P) -> f64 {
    (b.1 - a.1).atan2(b.0 - a.0)
}

/// Where segments ab and cd meet, if they do.
fn meet(a: P, b: P, c: P, d: P) -> Option<P> {
    let (r, s) = ((b.0 - a.0, b.1 - a.1), (d.0 - c.0, d.1 - c.1));
    let den = r.0 * s.1 - r.1 * s.0;
    if den.abs() < 1e-12 {
        return None;
    }
    let t = ((c.0 - a.0) * s.1 - (c.1 - a.1) * s.0) / den;
    let u = ((c.0 - a.0) * r.1 - (c.1 - a.1) * r.0) / den;
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then_some((a.0 + t * r.0, a.1 + t * r.1))
}

fn to_segment(p: P, a: P, b: P) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    dist(p, (a.0 + t * dx, a.1 + t * dy))
}

pub fn check(l: &Layout) -> Report {
    let mut r = Report { min_radius: f64::INFINITY, min_crossing: 90.0, min_clear: f64::INFINITY, ..Default::default() };
    r.problems.extend(validate(&l.graph).iter().map(|v| format!("{v:?}")));

    for (i, (e, p)) in l.graph.edges.iter().zip(&l.points).enumerate() {
        if p.len() < 3 {
            r.problems.push(format!("edge {i} is too short"));
            continue;
        }
        if let Some(w) = p.windows(2).find(|w| !(5.0..=20.0).contains(&dist(w[0], w[1]))) {
            r.problems.push(format!("edge {i} has points {:.2} ft apart", dist(w[0], w[1])));
        }
        for w in p.windows(3) {
            let turn = wrap(heading(w[1], w[2]) - heading(w[0], w[1])).abs();
            r.min_radius = r.min_radius.min((dist(w[0], w[1]) + dist(w[1], w[2])) / 2.0 / turn.max(1e-9));
        }
        for (w, z) in p.windows(2).zip(l.heights[i].windows(2)) {
            r.max_grade = r.max_grade.max((z[1] - z[0]).abs() / dist(w[0], w[1]));
            r.top = r.top.max(z[0].max(z[1]));
        }
        if l.heights[i].iter().any(|z| *z < 0.0) {
            r.problems.push(format!("edge {i} goes underground"));
        }
        for (node, end) in [(e.from, p[0]), (e.to, p[p.len() - 1])] {
            if dist(l.node_at[node], end) > 40.0 {
                r.problems.push(format!("edge {i} ends {:.0} ft from node {node}", dist(l.node_at[node], end)));
            }
        }
    }
    if r.min_radius < MIN_RADIUS {
        r.problems.push(format!("curve radius {:.0} ft", r.min_radius));
    }

    // Headings where edges join.
    let (out, inn) = l.graph.adjacency();
    for n in 0..l.graph.nodes.len() {
        for &a in &inn[n] {
            for &b in &out[n] {
                let (p, q) = (&l.points[a], &l.points[b]);
                let turn = wrap(heading(p[p.len() - 2], p[p.len() - 1]) - heading(q[0], q[1])).abs().to_degrees();
                let step = (l.heights[a][p.len() - 1] - l.heights[b][0]).abs();
                if step > 0.5 {
                    r.problems.push(format!("edges {a} and {b} join with a {step:.1} ft step"));
                }
                if turn > 10.0 {
                    r.problems.push(format!("edges {a} and {b} join at {turn:.1} degrees"));
                }
            }
        }
    }

    for a in 0..l.points.len() {
        for b in a..l.points.len() {
            check_pair(l, a, b, &mut r);
        }
    }
    if r.max_grade > MAX_GRADE {
        r.problems.push(format!("slope of {:.1}%", 100.0 * r.max_grade));
    }
    if r.min_clear < MIN_CLEAR {
        r.problems.push(format!("only {:.1} ft under a bridge", r.min_clear));
    }
    if r.min_crossing < MIN_CROSSING {
        r.problems.push(format!("crossing at {:.1} degrees", r.min_crossing));
    }
    r
}

fn check_pair(l: &Layout, a: usize, b: usize, r: &mut Report) {
    let (p, q) = (&l.points[a], &l.points[b]);
    let (ea, eb) = (l.graph.edges[a], l.graph.edges[b]);
    let shared: Vec<NodeId> = [ea.from, ea.to].into_iter().filter(|n| [eb.from, eb.to].contains(n)).collect();
    let near_shared = |x: P| shared.iter().any(|&n| dist(l.node_at[n], x) < SHARED);
    // Points of q near each point of p, skipping ahead by how far away it is.
    let mut hits: Vec<P> = Vec::new();
    let mut close: Vec<(P, f64)> = Vec::new();
    for i in 0..p.len() - 1 {
        let mut j = if a == b { i + 30 } else { 0 };
        while j + 1 < q.len() {
            let d = dist(p[i], q[j]);
            if d > 60.0 {
                j += ((d - 40.0) / 20.0) as usize;
                continue;
            }
            if let Some(x) = meet(p[i], p[i + 1], q[j], q[j + 1]) {
                let angle = line_angle(heading(p[i], p[i + 1]), heading(q[j], q[j + 1])).to_degrees();
                // Consecutive edges touch end to start; that's a joint, not a crossing.
                let joint = shared.iter().any(|&n| dist(l.node_at[n], x) < 1.0);
                if !joint {
                    let (y, z) = (&l.heights[a], &l.heights[b]);
                    r.min_clear = r.min_clear.min(((y[i] + y[i + 1] - z[j] - z[j + 1]) / 2.0).abs());
                    r.crossings += 1;
                    r.min_crossing = r.min_crossing.min(angle);
                    hits.push(x);
                }
            }
            let gap = to_segment(p[i], q[j], q[j + 1]);
            if gap < MIN_GAP && !near_shared(p[i]) {
                close.push((p[i], gap));
            }
            j += 1;
        }
    }
    if a == b && !hits.is_empty() {
        r.problems.push(format!("edge {a} crosses itself"));
    }
    if let Some((x, gap)) = close.iter().find(|(x, _)| !hits.iter().any(|h| dist(*h, *x) < 45.0)) {
        r.problems.push(format!("edges {a} and {b} run {gap:.1} ft apart at ({:.0}, {:.0})", x.0, x.1));
    }
}
