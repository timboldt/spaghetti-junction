//! Road placement around the page, pairing into through freeways, and the initial
//! network: through carriageways with medians, plus stubs for any road left unpaired.

use crate::geom::*;
use crate::graph::Side;
use crate::network::*;
use crate::rng::Rng;

pub const TRUNK_LANES: u8 = 3;
pub const STUB_LANES: u8 = 2;
pub const TRUNK_MEDIAN: f64 = 44.0;
pub const STUB_MEDIAN: f64 = 30.0;
const LABELS: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ";

pub fn page_size(n: usize) -> f64 {
    let scale = (n as f64 / 4.0).max(1.0).powf(0.6);
    (3400.0 * scale / 100.0).round() * 100.0
}

/// Place `n` roads around the page edge with uneven gaps, each aimed roughly at the center.
pub fn place_roads(n: usize, seed: u64, size: f64) -> Vec<Road> {
    let mut rng = Rng::new(seed);
    // Every gap gets a guaranteed floor share so neighbours have room for their ramps;
    // the rest is split unevenly, so some roads cluster and others stand apart.
    let floor = if n <= 4 { 0.62 } else { 0.5 };
    let weights: Vec<f64> = (0..n).map(|_| 0.15 + rng.next_f64().powf(1.4)).collect();
    let wsum: f64 = weights.iter().sum();
    let gaps: Vec<f64> = weights.iter().map(|w| floor + (1.0 - floor) * n as f64 * w / wsum).collect();
    let total: f64 = gaps.iter().sum();
    let mut phi = rng.range(0.0, TAU);
    let c = p(size / 2.0, size / 2.0);
    let mut roads = Vec::with_capacity(n);
    for (k, gap) in gaps.iter().enumerate() {
        let anchor = ray_to_square(c, phi, size);
        let jitter = rng.range(-0.1, 0.1);
        let inward = (c - anchor).norm();
        let d = dir(inward.angle() + jitter);
        roads.push(Road { index: k, anchor, dir: d, label: LABELS[k % LABELS.len()] as char });
        phi += gap / total * TAU;
    }
    roads
}

fn ray_to_square(c: P, phi: f64, size: f64) -> P {
    let d = dir(phi);
    let tx = if d.x.abs() < 1e-12 { f64::INFINITY } else if d.x > 0.0 { (size - c.x) / d.x } else { -c.x / d.x };
    let ty = if d.y.abs() < 1e-12 { f64::INFINITY } else if d.y > 0.0 { (size - c.y) / d.y } else { -c.y / d.y };
    c + d * tx.min(ty)
}

/// Greedily pair the most nearly opposite roads into through freeways.
pub fn pair_roads(roads: &[Road]) -> (Vec<(usize, usize)>, Vec<usize>) {
    let mut free: Vec<usize> = (0..roads.len()).collect();
    let mut pairs = Vec::new();
    while free.len() >= 2 {
        let mut best = (f64::INFINITY, 0, 0);
        for i in 0..free.len() {
            for j in i + 1..free.len() {
                let d = roads[free[i]].dir.dot(roads[free[j]].dir);
                if d < best.0 {
                    best = (d, i, j);
                }
            }
        }
        // Roads that are not at least somewhat opposite should not be one freeway.
        if best.0 > -0.25 {
            break;
        }
        let (a, b) = (free[best.1], free[best.2]);
        pairs.push((a.min(b), a.max(b)));
        free.retain(|&x| x != a && x != b);
    }
    pairs.sort();
    (pairs, free)
}

/// Centerline axis of the freeway from road a's anchor to road b's anchor: a cubic whose
/// control points sit near the page center, so the freeway passes through the middle.
/// Arm length and how far each end leans toward the chord are searched for the gentlest
/// curve (radius >= 2000 ft if possible). Returns the axis and the two entry directions.
pub fn freeway_axis(a: &Road, b: &Road, center: P) -> (Vec<P>, P, P) {
    let chord = (b.anchor - a.anchor).norm();
    let mut best: Option<(f64, Vec<P>, P, P)> = None;
    for blend in [0.0, 0.25, 0.5, 0.75, 1.0] {
        let da = (a.dir * (1.0 - blend) + chord * blend).norm();
        let db = (b.dir * (1.0 - blend) - chord * blend).norm();
        for step in 0..14 {
            let f = 0.9 - 0.05 * step as f64;
            let ka = a.anchor.dist(center) * f;
            let kb = b.anchor.dist(center) * f;
            let raw = cubic_bezier(a.anchor, a.anchor + da * ka, b.anchor + db * kb, b.anchor, 2000);
            let pts = resample(&raw, 5.0);
            let kmax = pts.windows(9).step_by(2).map(|w| curvature3(w[0], w[4], w[8]).abs()).fold(0.0, f64::max);
            if best.as_ref().is_none_or(|b| kmax < b.0) {
                best = Some((kmax, pts, da, db));
            }
        }
        if best.as_ref().unwrap().0 <= 1.0 / 2000.0 {
            break;
        }
    }
    let (_, pts, da, db) = best.unwrap();
    (pts, da, db)
}

/// Build the initial network: through carriageways and stubs.
pub fn initial_network(n: usize, seed: u64) -> Network {
    let size = page_size(n);
    let roads = place_roads(n, seed, size);
    let (pairs, odd) = pair_roads(&roads);
    let mut net = Network { size, roads, nodes: Vec::new(), edges: Vec::new(), next_group: 0, pairs: pairs.clone(), odd: odd.clone() };
    let half = (TRUNK_MEDIAN + LANE * TRUNK_LANES as f64) / 2.0;
    for &(a, b) in &pairs {
        let (axis, da, db) = freeway_axis(&net.roads[a], &net.roads[b], p(size / 2.0, size / 2.0));
        net.roads[a].dir = da;
        net.roads[b].dir = db;
        let group = net.new_group();
        for (from, to, pts) in [(a, b, offset(&axis, half)), (b, a, {
            let mut v = offset(&axis, -half);
            v.reverse();
            v
        })] {
            let s = net.add_node(NKind::Source(from), pts[0]);
            let t = net.add_node(NKind::Sink(to), *pts.last().unwrap());
            let c = p(size / 2.0, size / 2.0);
            let cum = cum_len(&pts);
            let ic = (0..pts.len()).min_by(|&i, &j| pts[i].dist(c).partial_cmp(&pts[j].dist(c)).unwrap()).unwrap();
            let s_center = Some(cum[ic]);
            net.add_edge(NEdge {
                from: s,
                to: t,
                pts,
                lanes: TRUNK_LANES,
                kind: EdgeKind::Trunk,
                movs: vec![(from, to)],
                branch_from: false,
                branch_to: false,
                group,
                alive: true,
                taper_start: None,
                taper_end: None,
                s0: 0.0,
                s_center,
            });
        }
    }
    let half_s = (STUB_MEDIAN + LANE * STUB_LANES as f64) / 2.0;
    for &c in &odd {
        let road = net.roads[c].clone();
        let len = stub_length(&net, &road);
        let axis = resample(&[road.anchor, road.anchor + road.dir * len], 5.0);
        let group = net.new_group();
        let src_pts = offset(&axis, half_s);
        let mut sink_pts = offset(&axis, -half_s);
        sink_pts.reverse();
        let s = net.add_node(NKind::Source(c), src_pts[0]);
        let f = net.add_node(NKind::FreeEnd, *src_pts.last().unwrap());
        let f2 = net.add_node(NKind::FreeEnd, sink_pts[0]);
        let t = net.add_node(NKind::Sink(c), *sink_pts.last().unwrap());
        for (from, to, pts) in [(s, f, src_pts), (f2, t, sink_pts)] {
            net.add_edge(NEdge {
                from,
                to,
                pts,
                lanes: STUB_LANES,
                kind: EdgeKind::Stub,
                movs: vec![],
                branch_from: false,
                branch_to: false,
                group,
                alive: true,
                taper_start: None,
                taper_end: None,
                s0: 0.0,
                s_center: None,
            });
        }
    }
    net
}

/// How far a stub runs in before it must split: leave room for the junction.
fn stub_length(net: &Network, road: &Road) -> f64 {
    let mut hit = net.size * 0.5;
    for e in &net.edges {
        for w in e.pts.windows(2) {
            if let Some((t, _)) = seg_intersect(road.anchor, road.anchor + road.dir * net.size, w[0], w[1]) {
                hit = hit.min(t * net.size);
            }
        }
    }
    (hit - 1100.0).clamp(450.0, 1400.0)
}

pub fn side_of_turn(from: &Road, to: &Road) -> Side {
    // Positive cross product of inbound and outbound headings is a right turn (y down).
    if from.dir.cross(-to.dir) >= 0.0 {
        Side::R
    } else {
        Side::L
    }
}
