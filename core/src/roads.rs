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

/// The two carriageways of each through freeway, split into exits and entrances at `meet`.
fn carriageways(lines: &[Vec<V>], through: &[(usize, usize)], meet: V) -> Vec<(usize, usize, Vec<V>, usize)> {
    let mut out = Vec::new();
    for (line, &(a, b)) in lines.iter().zip(through) {
        for (from, to, rev) in [(a, b, false), (b, a, true)] {
            let mut c: Vec<V> = line.clone();
            if rev {
                c.reverse();
            }
            let off: Vec<V> = (0..c.len()).map(|i| c[i].add(V::right(heading_at(&c, i)).mul(CARRIAGE_OFFSET))).collect();
            let off = resample(&off, STEP);
            let split = (0..off.len())
                .min_by(|&i, &j| off[i].dist(meet).total_cmp(&off[j].dist(meet)))
                .expect("carriageway has samples");
            out.push((from, to, off, split));
        }
    }
    out
}

fn page_size(n: usize) -> f64 {
    match n {
        5 => 10_000.0,
        6 => 11_000.0,
        7 => 13_000.0,
        8 => 14_000.0,
        9 | 10 => 17_000.0,
        _ => 20_000.0,
    }
}

/// Five roads and up. Each freeway passes to one side of the middle, so that they cross one
/// another at separate places and don't pile into a knot.
fn spread_layout(n: usize, rng: &mut Rng) -> Layout {
    let size = page_size(n);
    let center = V::new(size / 2.0, size / 2.0);
    let pairs = n / 2;
    let odd = n % 2 == 1;
    let half = size / 2.0 + 60.0;
    // Where the line from `p` along `d` leaves the page.
    let leave = |p: V, d: V| {
        let t = |p: f64, d: f64| if d.abs() < 1e-9 { f64::INFINITY } else { (center.x + half * d.signum() - p) / d };
        p.add(d.mul(t(p.x, d.x).min(t(p.y, d.y))))
    };
    let apart = if pairs >= 5 { 0.055 } else { 0.085 } * size;
    for round in 0.. {
        // Ask less of a layout that is proving hard to find.
        let slack = (1.0 - (round / 600) as f64 * 0.1).max(0.2);
        let base = rng.range(0.0, PI);
        let sector = PI / (pairs as f64 + if odd { 0.5 } else { 0.0 });
        let side = if rng.int(2) == 0 { 1.0 } else { -1.0 };
        let mut lines = Vec::new();
        for i in 0..pairs {
            let phi = base + sector * i as f64 + rng.range(-0.16, 0.16) * sector;
            let d = V::dir(phi);
            // Mostly a pinwheel: every freeway keeps the middle on the same hand.
            let flip = if rng.int(4) == 0 { -side } else { side };
            // Six freeways only fit if they all pass close to the middle.
            let off = flip * rng.range(0.05, if pairs >= 5 { 0.1 } else { 0.14 }) * size;
            let mid = center.add(V::right(phi).mul(off));
            let (p0, p3) = (leave(mid, d.mul(-1.0)), leave(mid, d));
            let reach = 0.36 * p0.dist(p3);
            let chord = p3.sub(p0).angle();
            let (h0, h3) = (chord + rng.range(-0.13, 0.13), chord + rng.range(-0.13, 0.13));
            let ctrl = [p0, p0.add(V::dir(h0).mul(reach)), p3.sub(V::dir(h3).mul(reach)), p3];
            let dense: Vec<V> = (0..=3000).map(|i| bezier(ctrl, f64::from(i) / 3000.0)).collect();
            lines.push((resample(&dense, STEP), p0, h0, p3, h3));
        }
        if lines.iter().any(|l| min_radius(&l.0) < 2000.0) {
            continue;
        }
        let mut crossings: Vec<V> = Vec::new();
        let mut good = true;
        'pairs: for a in 0..pairs {
            for b in a + 1..pairs {
                let (p, q) = (&lines[a].0, &lines[b].0);
                let mut hit = None;
                for i in 0..p.len() - 1 {
                    for j in (0..q.len() - 1).filter(|&j| (p[i].x - q[j].x).abs() < 30.0) {
                        if segment_hit(p[i], p[i + 1], q[j], q[j + 1]).is_some() {
                            hit = Some((p[i], line_angle(heading_at(p, i), heading_at(q, j))));
                        }
                    }
                }
                let Some((at, angle)) = hit else {
                    good = false;
                    break 'pairs;
                };
                if angle < 0.42 * sector.min(0.9) / 0.9 + 0.2
                    || at.dist(center) > 0.26 * size / f64::max(slack, 0.65)
                    || crossings.iter().any(|c| c.dist(at) < apart * slack)
                {
                    good = false;
                    break 'pairs;
                }
                crossings.push(at);
            }
        }
        if !good {
            continue;
        }

        // Number the roads in order around the page.
        let mut ends: Vec<(f64, V, f64, usize)> = Vec::new();
        for (i, l) in lines.iter().enumerate() {
            ends.push((l.1.sub(center).angle(), l.1, l.2, i));
            ends.push((l.3.sub(center).angle(), l.3, l.4 + PI, i));
        }
        if odd {
            // The stem comes in through the widest gap.
            let mut angles: Vec<f64> = ends.iter().map(|e| e.0).collect();
            angles.sort_by(f64::total_cmp);
            let gap = |k: usize| (angles[(k + 1) % angles.len()] - angles[k]).rem_euclid(TAU);
            let k = (0..angles.len()).max_by(|&a, &b| gap(a).total_cmp(&gap(b))).expect("roads");
            let phi = angles[k] + gap(k) * rng.range(0.4, 0.6);
            let anchor = leave(center, V::dir(phi));
            ends.push((anchor.sub(center).angle(), anchor, center.sub(anchor).angle(), usize::MAX));
        }
        ends.sort_by(|a, b| a.0.total_cmp(&b.0));
        let near = |i: usize| (i + 1..ends.len()).any(|j| ends[i].1.dist(ends[j].1) < 0.09 * size * slack.max(0.8));
        if (0..ends.len()).any(near) {
            continue;
        }
        let roads: Vec<Road> = ends.iter().map(|e| Road { anchor: e.1, heading: e.2 }).collect();
        let mut through = Vec::new();
        for (i, l) in lines.iter().enumerate() {
            let a = ends.iter().position(|e| e.3 == i && e.1 == l.1).expect("start");
            let b = ends.iter().position(|e| e.3 == i && e.1 == l.3).expect("finish");
            through.push((a, b));
        }
        let stem = ends.iter().position(|e| e.3 == usize::MAX);
        let meet = crossings.iter().fold(V::default(), |s, &c| s.add(c)).mul(1.0 / crossings.len() as f64);
        let points: Vec<Vec<V>> = lines.into_iter().map(|l| l.0).collect();
        let carriageways = carriageways(&points, &through, meet);
        return Layout { size, roads, through, stem, carriageways, center: meet };
    }
    unreachable!("the loop only ends by returning")
}

/// Place `n` roads and lay the freeways. Retries until the geometry is gentle.
pub fn layout(n: usize, rng: &mut Rng) -> Layout {
    if n > 4 {
        return spread_layout(n, rng);
    }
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

        let carriageways = carriageways(&lines, &through, meet);
        return Layout { size, roads, through, stem, carriageways, center: meet };
    }
}
