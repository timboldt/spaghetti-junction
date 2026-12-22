//! Geometry rules of the output format, checked on the finished picture.

use crate::geom::{heading_diff, line_angle, segment_hit, V};
use crate::Junction;
use std::f64::consts::PI;

/// Problems found, in words; empty when the picture meets every rule.
pub fn check(j: &Junction) -> Vec<String> {
    let mut out = Vec::new();
    let g = &j.graph;
    let deg = PI / 180.0;
    for (i, e) in g.edges.iter().enumerate() {
        let pts = &j.points[i];
        for w in pts.windows(2) {
            let d = w[0].dist(w[1]);
            if !(5.0..=20.0).contains(&d) {
                out.push(format!("edge {i}: point spacing {d:.2}"));
                break;
            }
        }
        for (node, p) in [(e.from, pts[0]), (e.to, pts[pts.len() - 1])] {
            if p.dist(j.node_pos[node]) > 40.0 {
                out.push(format!("edge {i}: ends far from node {node}"));
            }
        }
        // Radius of the circle through each three consecutive points.
        let span = 1;
        for k in span..pts.len().saturating_sub(span) {
            let (a, b, c) = (pts[k - span], pts[k], pts[k + span]);
            let cross = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
            if cross.abs() > 1e-9 {
                let r = a.dist(b) * b.dist(c) * a.dist(c) / (2.0 * cross.abs());
                if r < 150.0 {
                    out.push(format!("edge {i}: radius {r:.0} ft"));
                    break;
                }
            }
        }
    }
    let head = |a: V, b: V| b.sub(a).angle();
    for (i, a) in g.edges.iter().enumerate() {
        for (k, b) in g.edges.iter().enumerate() {
            if a.to == b.from {
                let p = &j.points[i];
                let q = &j.points[k];
                let d = heading_diff(head(p[p.len() - 2], p[p.len() - 1]), head(q[0], q[1]));
                if d > 10.0 * deg {
                    out.push(format!("edges {i},{k}: heading break {:.1} deg", d / deg));
                }
            }
        }
    }

    // Crossing angles and clearance between paths.
    let cell = 60.0;
    let key = |p: V| (((p.x + 600.0) / cell) as usize, ((p.y + 600.0) / cell) as usize);
    let n = ((j.size + 1200.0) / cell) as usize + 3;
    let mut grid: Vec<Vec<(usize, usize)>> = vec![Vec::new(); n * n];
    for (i, pts) in j.points.iter().enumerate() {
        for (k, &p) in pts.iter().enumerate() {
            let (x, y) = key(p);
            grid[y.min(n - 2).max(1) * n + x.min(n - 2).max(1)].push((i, k));
        }
    }
    let seg_head = |i: usize, k: usize| {
        let pts = &j.points[i];
        let k = k.min(pts.len() - 2);
        head(pts[k], pts[k + 1])
    };
    for (i, pts) in j.points.iter().enumerate() {
        let ei = &g.edges[i];
        for (k, &p) in pts.iter().enumerate() {
            let (x, y) = key(p);
            let (x, y) = (x.min(n - 2).max(1), y.min(n - 2).max(1));
            for cy in y - 1..=y + 1 {
                for cx in x - 1..=x + 1 {
                    for &(o, m) in &grid[cy * n + cx] {
                        if o <= i {
                            continue;
                        }
                        let q = j.points[o][m];
                        if k + 1 < pts.len() && m + 1 < j.points[o].len() {
                            let (a, b, c, d) = (p, pts[k + 1], q, j.points[o][m + 1]);
                            if let Some((t, u)) = segment_hit(a, b, c, d) {
                                let angle = line_angle(head(a, b), head(c, d));
                                let touching_ends = (t < 1e-6 || t > 1.0 - 1e-6) && (u < 1e-6 || u > 1.0 - 1e-6);
                                if angle < 20.0 * deg && !touching_ends {
                                    out.push(format!("edges {i},{o}: cross at {:.1} deg", angle / deg));
                                }
                            }
                        }
                        if p.dist(q) < 12.0 {
                            let eo = &g.edges[o];
                            let shared_near = [ei.from, ei.to].iter().any(|&node| {
                                (node == eo.from || node == eo.to) && j.node_pos[node].dist(p) <= 400.0
                            });
                            if !shared_near && line_angle(seg_head(i, k), seg_head(o, m)) < 20.0 * deg {
                                out.push(format!("edges {i},{o}: within 12 ft at ({:.0},{:.0})", p.x, p.y));
                            }
                        }
                    }
                }
            }
        }
    }
    out.truncate(20);
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn sample_seeds_meet_every_rule() {
        for (roads, seed) in [(3, 1), (3, 123), (4, 1), (4, 2), (5, 1), (6, 1), (8, 1)] {
            let j = crate::generate(roads, seed).unwrap_or_else(|e| panic!("{roads}/{seed}: {e}"));
            assert!(crate::graph::validate(&j.graph).is_empty(), "{roads}/{seed}");
            assert!(super::check(&j).is_empty(), "{roads}/{seed}: {:?}", super::check(&j));
        }
    }
}
