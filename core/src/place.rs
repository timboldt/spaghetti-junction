//! Road placement and the through freeways.

use crate::audit::*;
use crate::dubins::*;
use crate::geom::*;
use crate::net::*;
use crate::rng::Rng;
use std::f64::consts::PI;

pub struct Layout {
    pub half: f64,
    pub roads: Vec<Road>,
    pub pairs: Vec<(usize, usize)>,
}

pub fn half_for(n: usize) -> f64 {
    650.0 + 100.0 * n as f64
}

pub fn road_offset(n: usize) -> f64 {
    6.0 * lanes_for(n - 1, true) as f64 + 14.0
}

pub fn make_layout(n: usize, seed: u64, attempt: u64) -> Layout {
    let mut rng = Rng::derive(seed, 1000 + attempt);
    let half = half_for(n);
    let mut gaps = Vec::new();
    if n == 3 {
        let g0 = rng.range(150.0, 188.0).to_radians();
        let rest = 2.0 * PI - g0;
        let f = rng.range(0.38, 0.62);
        gaps = vec![g0, rest * f, rest * (1.0 - f)];
    } else {
        let mean = 2.0 * PI / n as f64;
        for _ in 0..n {
            gaps.push(mean * (1.0 + 0.30 * rng.range(-1.0, 1.0)));
        }
        let total: f64 = gaps.iter().sum();
        for g in gaps.iter_mut() {
            *g *= 2.0 * PI / total;
        }
    }
    let mut phi = rng.range(0.0, 2.0 * PI);
    let off = road_offset(n);
    let mut roads = Vec::new();
    let mut angles = Vec::new();
    for k in 0..n {
        angles.push(phi);
        let (c, s) = (phi.cos(), phi.sin());
        let t = half / c.abs().max(s.abs());
        let anchor = v2(c * t, s * t);
        let target = v2(rng.range(-0.1, 0.1) * half, rng.range(-0.1, 0.1) * half);
        let h = (target - anchor).heading() + rng.range(-5.0, 5.0).to_radians();
        roads.push(Road { anchor, dir: V2::dir(h), off });
        phi += gaps[k];
    }
    Layout { half, roads, pairs: pair_roads(&angles) }
}

/// Pair roughly opposite roads; an odd road out stays unpaired.
pub fn pair_roads(angles: &[f64]) -> Vec<(usize, usize)> {
    let n = angles.len();
    let mut cand = Vec::new();
    for i in 0..n {
        for j in i + 1..n {
            let sep = wrap_pi(angles[j] - angles[i]).abs();
            cand.push(((PI - sep).abs(), i, j));
        }
    }
    cand.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let mut used = vec![false; n];
    let mut pairs = Vec::new();
    for (_, i, j) in cand {
        if !used[i] && !used[j] {
            used[i] = true;
            used[j] = true;
            pairs.push((i, j));
        }
    }
    pairs
}

/// Lay the through freeways (two one-way carriageways per pair). Returns false if they don't fit.
pub fn build_spines(net: &mut Net, pairs: &[(usize, usize)]) -> bool {
    for &(a, b) in pairs {
        let (ra, rb) = (net.roads[a].clone(), net.roads[b].clone());
        let pa = Pose { p: ra.anchor, h: ra.dir.heading() };
        let pb = Pose { p: rb.anchor, h: (-rb.dir).heading() };
        let chord = pa.p.dist(pb.p);
        let mut best: Option<Path> = None;
        for rho in [1600.0, 1200.0, 900.0, 700.0] {
            if let Some(w) = dubins_shortest(pa, pb, rho) {
                let path = w.to_path(pa);
                if path.len() > chord * 1.25 + 200.0 {
                    continue;
                }
                if path.min_radius() - ra.off < 500.0 {
                    continue;
                }
                let inside = path.sample(20.0).iter().all(|p| p.p.x.abs() <= net.half + 1.0 && p.p.y.abs() <= net.half + 1.0);
                if !inside {
                    continue;
                }
                best = Some(path);
                break;
            }
        }
        let center = match best {
            Some(c) => c,
            None => return false,
        };
        let ab = match center.offset(ra.off) {
            Some(p) => p,
            None => return false,
        };
        let ba = match center.reversed().offset(ra.off) {
            Some(p) => p,
            None => return false,
        };
        net.add_edge(net.source(a), net.sink(b), false, false, ab, true);
        net.add_edge(net.source(b), net.sink(a), false, false, ba, true);
        net.routed.push((a, b));
        net.routed.push((b, a));
    }
    if net.recompute_moves().is_err() {
        return false;
    }
    let aedges: Vec<AEdge> = net.edges.iter().map(|e| AEdge { from: e.from, to: e.to, pts: &e.dense }).collect();
    audit(&aedges, 40.0, 300.0, 40.0, DENSE_STEP).is_empty()
}
