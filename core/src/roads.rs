//! Road placement and the through freeways (build step 2).

use crate::geom::{heading_at, resample, segment_hit, line_angle, Pose, V};
use crate::rng::Rng;
use std::f64::consts::{PI, TAU};

pub const LANE: f64 = 12.0;
pub const FREEWAY_LANES: usize = 3;
/// Distance from a road's centerline to each carriageway's driven centerline.
pub const CARRIAGE_OFFSET: f64 = 37.0;
/// Sample spacing along every path, feet.
pub const STEP: f64 = 10.0;

pub struct Road {
    /// Where the road centerline meets the page edge.
    pub anchor: V,
    /// Heading into the page.
    pub heading: f64,
}

impl Road {
    pub fn entry(&self) -> Pose {
        let p = self.anchor.add(V::right(self.heading).mul(CARRIAGE_OFFSET));
        Pose { p, h: self.heading }
    }
    pub fn exit(&self) -> Pose {
        let h = self.heading + PI;
        Pose { p: self.anchor.add(V::right(h).mul(CARRIAGE_OFFSET)), h }
    }
}

pub struct Layout {
    pub size: f64,
    pub roads: Vec<Road>,
    /// Road pairs joined by a through freeway.
    pub through: Vec<(usize, usize)>,
    /// Road that ends in a T or Y, when the count is odd.
    pub stem: Option<usize>,
    /// Carriageways as (from road, to road, samples, arc index separating exits from entrances).
    pub carriageways: Vec<(usize, usize, Vec<V>, usize)>,
    pub center: V,
}

fn bezier(p: [V; 4], t: f64) -> V {
    let u = 1.0 - t;
    p[0].mul(u * u * u).add(p[1].mul(3.0 * u * u * t)).add(p[2].mul(3.0 * u * t * t)).add(p[3].mul(t * t * t))
}

/// Smallest radius of curvature along a sampled path.
pub fn min_radius(pts: &[V]) -> f64 {
    let mut min = f64::INFINITY;
    for i in 1..pts.len().saturating_sub(1) {
        let (a, b) = (pts[i].sub(pts[i - 1]), pts[i + 1].sub(pts[i]));
        let turn = crate::geom::heading_diff(a.angle(), b.angle());
        if turn > 1e-9 {
            min = min.min(0.5 * (a.len() + b.len()) / turn);
        }
    }
    min
}

/// Place `n` roads (3 or 4) and lay the freeways. Retries until the geometry is gentle.
pub fn layout(n: usize, rng: &mut Rng) -> Layout {
    let size = if n == 3 { 5400.0 } else { 6000.0 };
    let center = V::new(size / 2.0, size / 2.0);
    loop {
        let base = rng.range(0.0, TAU);
        let jitter = if n == 3 { 0.42 } else { 0.27 };
        let focus = center.add(V::new(rng.range(-200.0, 200.0), rng.range(-200.0, 200.0)));
        let roads: Vec<Road> = (0..n)
            .map(|k| {
                let phi = base + TAU * k as f64 / n as f64 + rng.range(-jitter, jitter);
                let d = V::dir(phi);
                let half = size / 2.0 + 60.0;
                let t = half / d.x.abs().max(d.y.abs());
                let anchor = center.add(d.mul(t));
                Road { anchor, heading: focus.sub(anchor).angle() }
            })
            .collect();

        let (through, stem) = if n == 4 {
            (vec![(0, 2), (1, 3)], None)
        } else {
            // Pair the two most nearly opposite roads.
            let opposite = |a: usize, b: usize| crate::geom::heading_diff(roads[a].heading, roads[b].heading);
            let (a, b, c) = [(0, 1, 2), (1, 2, 0), (2, 0, 1)]
                .into_iter()
                .max_by(|x, y| opposite(x.0, x.1).total_cmp(&opposite(y.0, y.1)))
                .expect("three pairs");
            (vec![(a, b)], Some(c))
        };

        let mut lines = Vec::new();
        for &(a, b) in &through {
            let (p0, p3) = (roads[a].anchor, roads[b].anchor);
            let reach = 0.4 * p0.dist(p3);
            let ctrl = [p0, p0.add(V::dir(roads[a].heading).mul(reach)), p3.add(V::dir(roads[b].heading).mul(reach)), p3];
            let dense: Vec<V> = (0..=2000).map(|i| bezier(ctrl, f64::from(i) / 2000.0)).collect();
            lines.push(resample(&dense, STEP));
        }
        if lines.iter().any(|l| min_radius(l) < 1500.0) {
            continue;
        }

        let mut meet = focus;
        if lines.len() == 2 {
            let mut found = None;
            for (i, a) in lines[0].windows(2).enumerate() {
                for (j, b) in lines[1].windows(2).enumerate() {
                    if segment_hit(a[0], a[1], b[0], b[1]).is_some() {
                        found = Some((i, j));
                    }
                }
            }
            let Some((i, j)) = found else { continue };
            if line_angle(heading_at(&lines[0], i), heading_at(&lines[1], j)) < 0.9 {
                continue;
            }
            meet = lines[0][i];
        }
        if let Some(c) = stem {
            // The stem needs enough room before it reaches the freeway.
            let near = lines[0]
                .iter()
                .min_by(|p, q| p.dist(focus).total_cmp(&q.dist(focus)))
                .copied()
                .expect("freeway has samples");
            meet = near;
            if roads[c].anchor.dist(near) < 2200.0 {
                continue;
            }
        }

        let mut carriageways = Vec::new();
        for (line, &(a, b)) in lines.iter().zip(&through) {
            for (from, to, rev) in [(a, b, false), (b, a, true)] {
                let mut c: Vec<V> = line.clone();
                if rev {
                    c.reverse();
                }
                let off: Vec<V> = (0..c.len())
                    .map(|i| c[i].add(V::right(heading_at(&c, i)).mul(CARRIAGE_OFFSET)))
                    .collect();
                let off = resample(&off, STEP);
                let split = (0..off.len())
                    .min_by(|&i, &j| off[i].dist(meet).total_cmp(&off[j].dist(meet)))
                    .expect("carriageway has samples");
                carriageways.push((from, to, off, split));
            }
        }
        return Layout { size, roads, through, stem, carriageways, center: meet };
    }
}
