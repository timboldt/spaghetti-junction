//! Where the roads enter the page, and which of them pair up into through freeways.

use crate::curve::{wrap, Curve, Pose};
use crate::rng::Rng;
use std::f64::consts::TAU;

/// Median centerline to the middle of each two-lane carriageway.
pub const CARRIAGEWAY_OFFSET: f64 = 31.0;

#[derive(Clone, Debug)]
pub struct Road {
    /// On the page edge, heading into the page, on the median between the carriageways.
    pub pose: Pose,
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub page: f64,
    pub roads: Vec<Road>,
    /// Through freeways: (road, road, median centerline from the first to the second).
    pub trunks: Vec<(usize, usize, Curve)>,
}

pub fn plan(n: usize, seed: u64) -> Plan {
    let page = if n < 4 { 3200.0 } else { 3700.0 + 450.0 * (n - 4) as f64 };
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
    let roads: Vec<Road> = angles
        .iter()
        .map(|&a| {
            // Aim near the middle, not exactly at it, so freeways don't all meet at a point.
            let (tx, ty) = (c + rng.range(-160.0, 160.0), c + rng.range(-160.0, 160.0));
            let t = c / a.cos().abs().max(a.sin().abs());
            let (x, y) = (c + t * a.cos(), c + t * a.sin());
            Road { pose: Pose { x, y, th: (ty - y).atan2(tx - x) } }
        })
        .collect();
    let trunks = pairs.into_iter().map(|(a, b)| (a, b, freeway(roads[a].pose, roads[b].pose.reversed()))).collect();
    Plan { page, roads, trunks }
}

/// Sorted bearings with uneven gaps, none smaller than a floor.
fn bearings(n: usize, rng: &mut Rng) -> Vec<f64> {
    let even = TAU / n as f64;
    let floor = match n {
        3 => 1.25,
        4 => 1.05,
        _ => even * 0.6,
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
        for n in 3..=8 {
            for seed in 0..200 {
                let p = plan(n, seed);
                assert_eq!(p.roads.len(), n);
                assert_eq!(p.trunks.len(), n / 2);
                for (a, b, c) in &p.trunks {
                    assert!(c.min_radius() > 900.0, "n={n} seed={seed} {a}-{b} radius {}", c.min_radius());
                }
            }
        }
    }
}
