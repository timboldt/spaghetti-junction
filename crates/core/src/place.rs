//! Where the roads enter the page, and which of them pair up into through freeways.

use crate::curve::{wrap, Curve, Pose};
use crate::network::cross;
use crate::rng::Rng;
use std::f64::consts::TAU;

/// Median centerline to the middle of each two-lane carriageway.
pub const CARRIAGEWAY_OFFSET: f64 = 31.0;
/// How far apart we would like freeway crossings to be.
const APART: f64 = 1100.0;

#[derive(Clone, Debug)]
pub struct Road {
    /// On the page edge, heading into the page, on the median between the carriageways.
    pub pose: Pose,
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub page: f64,
    /// From 0, spread over the page, to 1, a tangle in the middle. Less than was asked for
    /// above 8 roads.
    pub density: f64,
    pub roads: Vec<Road>,
    /// Through freeways: (road, road, median centerline from the first to the second).
    pub trunks: Vec<(usize, usize, Curve)>,
}

/// How much smaller the page is at full density. Curves keep their size, so less page
/// means more tangle.
const SHRINK: f64 = 0.25;

pub fn plan(n: usize, seed: u64, density: f64) -> Plan {
    // The biggest interchanges are nearly full already.
    let density = density * (1.0 - 0.2 * n.saturating_sub(8) as f64);
    let page = match n {
        ..=3 => 3200.0,
        4..=8 => 3700.0 + 740.0 * (n - 4) as f64,
        _ => 6660.0 + 960.0 * (n - 8) as f64,
    } * (1.0 - SHRINK * density);
    let mut rng = Rng::new(seed, 1);
    let mut best: Option<(f64, Vec<f64>, Vec<(usize, usize)>)> = None;
    // Redraw the bearings until the freeways are gentle and nobody is squeezed in.
    for _ in 0..200 {
        let angles = bearings(n, &mut rng);
        let (worst, pairs) = pair_up(&angles);
        if best.as_ref().is_none_or(|b| worst < b.0) {
            best = Some((worst, angles, pairs));
        }
        if best.as_ref().unwrap().0 < 0.55 {
            break;
        }
    }
    let (_, angles, pairs) = best.unwrap();

    let c = page / 2.0;
    // Shift the freeways apart, so that they cross in several places and not all in one.
    let tries = if pairs.len() > 2 { 200 } else { 1 };
    let mut best: Option<(f64, Plan)> = None;
    for _ in 0..tries {
        let mut aim = vec![(0.0, 0.0); n];
        if pairs.len() > 2 {
            for &(a, b) in &pairs {
                let across = angles[a] + wrap(angles[b] - angles[a]) / 2.0;
                let shift = rng.range(-0.17, 0.17) * page;
                let at = (shift * across.cos() + rng.range(-160.0, 160.0), shift * across.sin() + rng.range(-160.0, 160.0));
                (aim[a], aim[b]) = (at, at);
            }
        } else {
            // Near the middle, not exactly at it.
            aim.iter_mut().for_each(|t| *t = (rng.range(-160.0, 160.0), rng.range(-160.0, 160.0)));
        }
        let place = |(&a, t): (&f64, &(f64, f64))| {
            let far = c / a.cos().abs().max(a.sin().abs());
            let (x, y) = (c + far * a.cos(), c + far * a.sin());
            Road { pose: Pose { x, y, th: (c + t.1 - y).atan2(c + t.0 - x) } }
        };
        let roads: Vec<Road> = angles.iter().zip(&aim).map(place).collect();
        let trunks: Vec<_> = pairs.iter().map(|&(a, b)| (a, b, freeway(roads[a].pose, roads[b].pose.reversed()))).collect();
        let merit = spread(&trunks, page);
        if best.as_ref().is_none_or(|b| merit > b.0) {
            best = Some((merit, Plan { page, density, roads, trunks }));
        }
        if merit >= 1.0 {
            break;
        }
    }
    best.unwrap().1
}

/// How well the freeways cross: apart from each other, near the middle and not too slanted.
/// 1 is all we ask for; below 0 is unusable.
fn spread(trunks: &[(usize, usize, Curve)], page: f64) -> f64 {
    let mut at: Vec<Pose> = Vec::new();
    let mut merit: f64 = 1.0;
    for (i, a) in trunks.iter().enumerate() {
        merit = merit.min(a.2.min_radius() / 1500.0);
        for b in &trunks[..i] {
            let hits = cross(&a.2, &b.2);
            if hits.len() != 1 {
                return -1.0;
            }
            let p = hits[0].3;
            let near = at.iter().map(|q| q.dist(p)).fold(APART, f64::min);
            let off = (p.x - page / 2.0).hypot(p.y - page / 2.0) / page;
            // Slant matters most: a long shallow bridge is ugly and blocks everything near it.
            merit = merit.min((hits[0].2 - 0.3) / 0.35).min(0.4 + 0.6 * near / APART).min(1.0 - 3.0 * (off - 0.25));
            at.push(p);
        }
    }
    merit
}

/// Sorted bearings with uneven gaps, none smaller than a floor.
fn bearings(n: usize, rng: &mut Rng) -> Vec<f64> {
    let even = TAU / n as f64;
    let floor = match n {
        3 => 1.25,
        4 => 1.05,
        5..=8 => even * 0.68,
        _ => even * 0.88,
    };
    let w: Vec<f64> = (0..n).map(|_| rng.unit().powf(1.3) + 0.02).collect();
    let total: f64 = w.iter().sum();
    let spare = TAU - floor * n as f64;
    let mut a = rng.range(0.0, TAU);
    let mut out: Vec<f64> = w
        .iter()
        .map(|w| {
            a += floor + spare * w / total;
            a.rem_euclid(TAU)
        })
        .collect();
    out.sort_by(f64::total_cmp);
    out
}

/// Match roads so each pair is as nearly opposite as possible. Returns the worst bend (in
/// radians from straight) and the pairs; with an odd count one road is left over.
fn pair_up(angles: &[f64]) -> (f64, Vec<(usize, usize)>) {
    fn go(a: &[f64], left: &mut Vec<usize>, pairs: &mut Vec<(usize, usize)>, cost: f64, best: &mut (f64, Vec<(usize, usize)>)) {
        if cost >= best.0 {
            return;
        }
        if left.len() < 2 {
            *best = (cost, pairs.clone());
            return;
        }
        if left.len() % 2 == 1 {
            for i in 0..left.len() {
                let mut rest = left.clone();
                rest.remove(i);
                go(a, &mut rest, pairs, cost, best);
            }
            return;
        }
        let first = left[0];
        for i in 1..left.len() {
            let mut rest = left.clone();
            let other = rest.remove(i);
            rest.remove(0);
            pairs.push((first, other));
            let bend = std::f64::consts::PI - wrap(a[other] - a[first]).abs();
            go(a, &mut rest, pairs, cost + bend * bend, best);
            pairs.pop();
        }
    }
    let mut best = (f64::INFINITY, Vec::new());
    go(angles, &mut (0..angles.len()).collect(), &mut Vec::new(), 0.0, &mut best);
    let worst = best.1.iter().map(|&(p, q)| std::f64::consts::PI - wrap(angles[q] - angles[p]).abs()).fold(0.0, f64::max);
    (worst, best.1)
}

/// A gentle curve between two poses, straight at both ends.
fn freeway(a: Pose, b: Pose) -> Curve {
    let d = a.dist(b);
    let v = d * 1.02;
    let raw: Vec<(f64, f64)> = (0..=800)
        .map(|i| {
            let t = i as f64 / 800.0;
            let (t3, t4, t5) = (t.powi(3), t.powi(4), t.powi(5));
            let h1 = 10.0 * t3 - 15.0 * t4 + 6.0 * t5;
            let (g0, g1) = (t - 6.0 * t3 + 8.0 * t4 - 3.0 * t5, -4.0 * t3 + 7.0 * t4 - 3.0 * t5);
            let f = |p: f64, q: f64, u: f64, w: f64| p + (q - p) * h1 + v * (u * g0 + w * g1);
            (f(a.x, b.x, a.th.cos(), b.th.cos()), f(a.y, b.y, a.th.sin(), b.th.sin()))
        })
        .collect();
    Curve::from_points(&raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn freeways_are_gentle_and_every_road_is_used() {
        for n in 3..=12 {
            for seed in 0..30 {
                let p = plan(n, seed / 2, (seed % 2) as f64);
                assert_eq!(p.roads.len(), n);
                assert_eq!(p.trunks.len(), n / 2);
                for (a, b, c) in &p.trunks {
                    assert!(c.min_radius() > 900.0, "n={n} seed={seed} {a}-{b} radius {}", c.min_radius());
                }
                for (i, a) in p.trunks.iter().enumerate() {
                    for b in &p.trunks[..i] {
                        let x = cross(&a.2, &b.2);
                        assert!(x.len() == 1 && x[0].2 > 0.45, "n={n} seed={seed}: {x:?}");
                    }
                }
            }
        }
    }
}
