//! Draw a network as an aerial-map SVG.
//!
//! Shadows fall on the ground first, longer the higher the road. All pavement goes down next, so
//! splits and merges join without seams, with concrete edges wherever a road is up on a deck.
//! Then each bridge is a short stretch of the upper road drawn again on top, lowest first.

use crate::curve::Pose;
use crate::heights::Heights;
use crate::network::*;
use crate::rng::Rng;
use std::collections::HashMap;
use std::fmt::Write;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorMode {
    /// Plain asphalt, like an aerial photo.
    Asphalt,
    /// Each ramp tinted by the road it leads to.
    Route,
}

const GRASS: &str = "#7f9c5e";
const VERGE: &str = "#93ad6e";
const SHOULDER: &str = "#74777a";
const ASPHALT: &str = "#4b4e53";
const CONCRETE: &str = "#dcd9cf";
const RAIL: &str = "#8f8d85";
const SHADE: &str = "#1c2417";
const WHITE: &str = "#f4f4ee";
const YELLOW: &str = "#efc75a";
const ROUTES: [&str; 12] = [
    "#b5533c", "#2f6f9f", "#5b8a3a", "#8a5aa0", "#b8862b", "#2b8a86", "#a84a72", "#5a62b0", "#7a6a3a", "#3f7f5f",
    "#9a5f4a", "#4f6f8f",
];
/// Overlap between an added lane and the ramp that continues it, to hide the joint.
const SEAM: f64 = 18.0;
/// Where the solid lines of a ramp and its parent part, measured from the split.
const NOSE: f64 = 165.0;
/// Roads higher than this stand on a deck, not on a bank of earth.
const DECK: f64 = 13.0;
/// Width of a deck's concrete edge.
const EDGE: f64 = 4.5;
/// Shadow offset per foot of height.
const SUN: (f64, f64) = (0.42, 0.57);
/// Extra half-width of the lane on a ramp by itself.
const ROOMY: f64 = 2.0;

pub fn svg(net: &Network, tall: &Heights, seed: u64, color: ColorMode) -> String {
    let mut o = open(net);
    ground(net, seed, &mut o);
    roads(net, tall, color, &mut o);
    o.push_str("</svg>\n");
    o
}

/// Only the landscape, leaving room for all the roads.
pub fn ground_svg(net: &Network, seed: u64) -> String {
    let mut o = open(net);
    ground(net, seed, &mut o);
    o.push_str("</svg>\n");
    o
}

/// Only the roads, to lay over `ground_svg`.
pub fn roads_svg(net: &Network, tall: &Heights, color: ColorMode) -> String {
    let mut o = open(net);
    roads(net, tall, color, &mut o);
    o.push_str("</svg>\n");
    o
}

fn open(net: &Network) -> String {
    let page = net.plan.page;
    format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {page} {page}\" width=\"1400\" height=\"1400\">\n")
}

fn ground(net: &Network, seed: u64, o: &mut String) {
    let page = net.plan.page;
    writeln!(o, "<rect width=\"{page}\" height=\"{page}\" fill=\"{GRASS}\"/>").unwrap();
    scenery(net, seed, o);
}

fn roads(net: &Network, tall: &Heights, color: ColorMode, o: &mut String) {
    o.push_str("<g fill=\"none\" stroke-linejoin=\"round\">\n");
    let whole: Vec<(usize, f64, f64)> = (0..net.strands.len()).map(|i| (i, 0.0, net.strands[i].curve.len)).collect();
    for &(i, a, b) in &whole {
        ribbon(net, i, a, b, 13.0, VERGE, o);
    }
    o.push_str("<g opacity=\"0.4\">\n");
    for &(i, a, b) in &whole {
        shadow(net, tall, i, a, b, o);
    }
    o.push_str("</g>\n");
    let decks: Vec<(usize, f64, f64)> = whole.iter().flat_map(|w| decks(net, tall, w.0)).collect();
    for &(i, a, b) in &decks {
        ribbon(net, i, a, b, EDGE, CONCRETE, o);
    }
    for &(i, a, b) in &whole {
        ribbon(net, i, a, b, 0.0, SHOULDER, o);
    }
    for &(i, a, b) in &whole {
        lanes(net, i, a, b, color, o);
    }
    for &(i, a, b) in &whole {
        markings(net, i, a, b, o);
    }

    let mut bridges: Vec<(f64, usize, f64, f64, f64)> = (0..net.strands.len()).flat_map(|i| spans(net, tall, i)).collect();
    bridges.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, i, a, b, drop) in bridges {
        let (dx, dy) = (SUN.0 * drop, SUN.1 * drop);
        // Keep the shadow off the road that casts it.
        let th = net.strands[i].curve.at((a + b) / 2.0).th;
        let along = (dx * th.cos() + dy * th.sin()).clamp(-0.3 * (b - a), 0.3 * (b - a));
        write!(o, "<g opacity=\"0.42\" transform=\"translate({dx:.0} {dy:.0})\">").unwrap();
        ribbon(net, i, a + 11.0 + (-along).max(0.0), b - 11.0 - along.max(0.0), EDGE, SHADE, o);
        o.push_str("</g>\n");
        ribbon(net, i, a, b, EDGE + 1.0, RAIL, o);
        ribbon(net, i, a, b, EDGE, CONCRETE, o);
        ribbon(net, i, a, b, 0.0, SHOULDER, o);
        lanes(net, i, a, b, color, o);
        markings(net, i, a, b, o);
    }
    o.push_str("</g>\n");
}

/// Stretches of strand `i` to draw again over what they cross: (height, strand, from, to, drop
/// to the nearest road below).
fn spans(net: &Network, tall: &Heights, i: usize) -> Vec<(f64, usize, f64, f64, f64)> {
    let st = &net.strands[i];
    let mut w: Vec<(f64, usize, f64, f64, f64)> = net
        .crossings
        .iter()
        .filter(|c| c.upper == i)
        .map(|c| {
            let reach = (net.strands[c.lower].half_paved() + 14.0) / c.angle.sin() + st.half_paved() / c.angle.tan();
            let z = tall.at(i, c.s_upper);
            (z, i, (c.s_upper - reach).max(0.0), (c.s_upper + reach).min(st.curve.len), z - tall.at(c.lower, c.s_lower))
        })
        .collect();
    w.sort_by(|a, b| a.2.total_cmp(&b.2));
    let mut out: Vec<(f64, usize, f64, f64, f64)> = Vec::new();
    for v in w {
        match out.last_mut() {
            Some(l) if v.2 < l.3 + 40.0 => *l = (l.0.max(v.0), i, l.2, l.3.max(v.3), l.4.min(v.4)),
            _ => out.push(v),
        }
    }
    out
}

/// Stretches of strand `i` that are up on a deck.
fn decks(net: &Network, tall: &Heights, i: usize) -> Vec<(usize, f64, f64)> {
    let len = net.strands[i].curve.len;
    let n = (len / 10.0).ceil();
    let mut out: Vec<(usize, f64, f64)> = Vec::new();
    for k in 0..n as usize {
        let (a, b) = (len * k as f64 / n, len * (k + 1) as f64 / n);
        if tall.at(i, (a + b) / 2.0) > DECK {
            match out.last_mut() {
                Some(l) if a - l.2 < 1.0 => l.2 = b,
                _ => out.push((i, a, b)),
            }
        }
    }
    out
}

/// The shadow a stretch of road casts on level ground.
fn shadow(net: &Network, tall: &Heights, i: usize, a: f64, b: f64, o: &mut String) {
    let st = &net.strands[i];
    let n = ((b - a) / 20.0).ceil().max(1.0) as usize;
    let (mut left, mut right) = (Vec::new(), Vec::new());
    for k in 0..=n {
        let s = a + (b - a) * k as f64 / n as f64;
        let (p, z) = (st.curve.at(s), tall.at(i, s));
        let spot = |side: f64| {
            let half = st.half_paved() + EDGE * (z / DECK).min(1.0) - 1.0;
            let q = p.offset(side * (half + LANE * aux(st, s, side)));
            (q.x + SUN.0 * z, q.y + SUN.1 * z)
        };
        right.push(spot(1.0));
        left.push(spot(-1.0));
    }
    right.extend(left.into_iter().rev());
    o.push_str("<path d=\"");
    path_data(&right, o);
    writeln!(o, "Z\" fill=\"{SHADE}\"/>").unwrap();
}

/// Half the width of the lanes at station `s`. A ramp by itself has a roomier lane than it has
/// beside another road.
fn half_lanes(st: &Strand, s: f64) -> f64 {
    if st.lanes > 1 {
        return st.half_lanes();
    }
    let near = |at: f64| (s - at).abs();
    let joints = [(st.start, 0.0), (st.end, st.curve.len)].into_iter().filter(|e| matches!(e.0, End::Join { .. })).map(|e| near(e.1));
    let far = st.events.iter().map(|e| near(e.s)).chain(joints).fold(f64::INFINITY, f64::min);
    let t = ((far - 170.0) / 130.0).clamp(0.0, 1.0);
    st.half_lanes() + ROOMY * t * t * (3.0 - 2.0 * t)
}

/// The bridges of strand `i`: from where to where, and their outline as path data.
pub fn deck_shapes(net: &Network, tall: &Heights, i: usize) -> Vec<(usize, f64, f64, String)> {
    let shape = |a, b| {
        let mut o = String::new();
        ribbon(net, i, a, b, EDGE + 1.0, RAIL, &mut o);
        o.split('"').nth(1).unwrap_or_default().to_string()
    };
    spans(net, tall, i).into_iter().map(|(_, i, a, b, _)| (i, a, b, shape(a, b))).collect()
}

/// How much of an extra lane is open beside strand `st` at station `s`, from 0 to 1.
fn aux(st: &Strand, s: f64, side: f64) -> f64 {
    let mut w: f64 = 0.0;
    for (i, e) in st.events.iter().enumerate() {
        let (a, b) = st.aux_range(i);
        // A few feet of overlap hides the seam where the ramp takes over.
        let (a0, b0) = if e.merge { (a - SEAM, b) } else { (a, b + SEAM) };
        if e.side.sign() != side || s < a0 || s > b0 {
            continue;
        }
        let full = (a <= 0.0 && !e.merge) || (b >= st.curve.len && e.merge);
        let t = if e.merge { b - s } else { s - a } / st.taper().min(160.0);
        let t = if full { 1.0 } else { t.min(1.0) };
        w = w.max(t * t * (3.0 - 2.0 * t));
    }
    w
}

fn path_data(pts: &[(f64, f64)], o: &mut String) {
    for (i, (x, y)) in pts.iter().enumerate() {
        write!(o, "{}{x:.1} {y:.1}", if i == 0 { "M" } else { "L" }).unwrap();
    }
}

/// The paved shape of a stretch of strand, extra lanes included, grown by `extra`.
fn ribbon(net: &Network, i: usize, a: f64, b: f64, extra: f64, color: &str, o: &mut String) {
    let half = net.strands[i].half_paved() + extra;
    // Beside an extra lane the shoulder narrows to match the ramp's.
    let widen = net.strands[i].branch_offset() + RAMP_PAVED - net.strands[i].half_paved();
    band(net, i, a, b, &|_| half, widen, color, o);
}

fn lanes(net: &Network, i: usize, a: f64, b: f64, color: ColorMode, o: &mut String) {
    let st = &net.strands[i];
    let fill = if color == ColorMode::Route && st.lanes == 1 { ROUTES[st.dest % ROUTES.len()] } else { ASPHALT };
    band(net, i, a, b, &|s| half_lanes(st, s) + 0.5, LANE, fill, o);
}

#[allow(clippy::too_many_arguments)]
fn band(net: &Network, i: usize, a: f64, b: f64, half: &dyn Fn(f64) -> f64, widen: f64, color: &str, o: &mut String) {
    let st = &net.strands[i];
    let mut pts = Vec::new();
    // Run off the page rather than stopping dead at its edge.
    let mut poses: Vec<(f64, Pose)> = {
        let n = ((b - a) / 14.0).ceil().max(1.0);
        (0..=n as usize).map(|k| a + (b - a) * k as f64 / n).map(|s| (s, st.curve.at(s))).collect()
    };
    if a <= 0.0 && matches!(st.start, End::Road(_)) {
        poses.insert(0, (0.0, poses[0].1.drive(0.0, -80.0)));
    }
    if b >= st.curve.len && matches!(st.end, End::Road(_)) {
        let last = poses[poses.len() - 1];
        poses.push((last.0, last.1.drive(0.0, 80.0)));
    }
    for (s, p) in &poses {
        let q = p.offset(half(*s) + widen * aux(st, *s, 1.0));
        pts.push((q.x, q.y));
    }
    for (s, p) in poses.iter().rev() {
        let q = p.offset(-half(*s) - widen * aux(st, *s, -1.0));
        pts.push((q.x, q.y));
    }
    o.push_str("<path d=\"");
    path_data(&pts, o);
    writeln!(o, "Z\" fill=\"{color}\"/>").unwrap();
}

fn markings(net: &Network, i: usize, a: f64, b: f64, o: &mut String) {
    let st = &net.strands[i];
    let n = ((b - a) / 9.0).ceil().max(1.0) as usize;
    let at = |k: usize| a + (b - a) * k as f64 / n as f64;
    let mut line = |color: &str, width: f64, dash: &str, lateral: &dyn Fn(f64) -> Option<f64>| {
        let mut run: Vec<(f64, f64)> = Vec::new();
        let mut d = String::new();
        for k in 0..=n {
            let s = at(k);
            if let Some(x) = lateral(s) {
                let q = st.curve.at(s).offset(x);
                run.push((q.x, q.y));
            }
            if (lateral(s).is_none() || k == n) && !run.is_empty() {
                if run.len() > 1 {
                    path_data(&run, &mut d);
                }
                run.clear();
            }
        }
        if !d.is_empty() {
            // Keep dashes in step between a road and its redrawn bridges.
            let dash = if dash.is_empty() { String::new() } else { format!(" stroke-dasharray=\"{dash}\" stroke-dashoffset=\"{a:.1}\"") };
            writeln!(o, "<path d=\"{d}\" stroke=\"{color}\" stroke-width=\"{width}\"{dash}/>").unwrap();
        }
    };
    for side in [1.0, -1.0] {
        let color = if side > 0.0 { WHITE } else { YELLOW };
        // Between a ramp and its parent there is no solid line until the gore.
        let open = |s: f64| {
            st.events.iter().any(|e| {
                e.side.sign() == side && if e.merge { s > e.s - NOSE && s < e.s - SEAM / 2.0 } else { s > e.s + SEAM / 2.0 && s < e.s + NOSE }
            })
        };
        let attached = |s: f64| {
            matches!(st.start, End::Join { side: x, .. } if x.sign() != side && s < NOSE)
                || matches!(st.end, End::Join { side: x, .. } if x.sign() != side && st.curve.len - s < NOSE)
        };
        line(color, 1.7, "", &|s| {
            (!open(s) && !attached(s)).then(|| side * (half_lanes(st, s) + LANE * aux(st, s, side)))
        });
        line(WHITE, 1.7, "7 9", &|s| (open(s) || aux(st, s, side) > 0.9).then_some(side * st.half_lanes()));
    }
    if st.lanes > 1 {
        line(WHITE, 1.5, "13 24", &|_| Some(0.0));
    }

    // Stripes on the dead pavement between a ramp and its parent.
    let mut d = String::new();
    for e in &st.events {
        let sg = e.side.sign();
        let mut t = NOSE + 12.0;
        while t < 236.0 {
            let s = if e.merge { e.s - t } else { e.s + t };
            let back = if e.merge { 6.0 } else { -6.0 };
            if s > a && s < b {
                let p = st.curve.at(s).offset(sg * (st.half_lanes() + 1.0));
                let q = st.curve.at(s + back).offset(sg * (st.half_lanes() + peel(t).0 - 1.0));
                path_data(&[(p.x, p.y), (q.x, q.y)], &mut d);
            }
            t += 13.0;
        }
    }
    if !d.is_empty() {
        writeln!(o, "<path d=\"{d}\" stroke=\"{WHITE}\" stroke-width=\"1.8\" opacity=\"0.8\"/>").unwrap();
    }
}

/// Smooth value noise in [0, 1].
fn noise(x: f64, y: f64, seed: u64) -> f64 {
    let v = |i: f64, j: f64| Rng::new(seed ^ ((i as i64 as u64) << 20) ^ (j as i64 as u64), 9).unit();
    let (i, j) = (x.floor(), y.floor());
    let f = |t: f64| t * t * (3.0 - 2.0 * t);
    let (u, w) = (f(x - i), f(y - j));
    let top = v(i, j) * (1.0 - u) + v(i + 1.0, j) * u;
    let bottom = v(i, j + 1.0) * (1.0 - u) + v(i + 1.0, j + 1.0) * u;
    top * (1.0 - w) + bottom * w
}

/// Uneven grass and patches of woodland, kept off the roads.
fn scenery(net: &Network, seed: u64, o: &mut String) {
    let page = net.plan.page;
    let mut rng = Rng::new(seed, 3);
    o.push_str(
        "<defs><radialGradient id=\"a\"><stop offset=\"0\" stop-color=\"#5f7f45\" stop-opacity=\".55\"/>\
         <stop offset=\"1\" stop-color=\"#5f7f45\" stop-opacity=\"0\"/></radialGradient>\
         <radialGradient id=\"b\"><stop offset=\"0\" stop-color=\"#b3ae72\" stop-opacity=\".45\"/>\
         <stop offset=\"1\" stop-color=\"#b3ae72\" stop-opacity=\"0\"/></radialGradient></defs>\n",
    );
    for i in 0..44 {
        let (x, y, r) = (rng.range(0.0, page), rng.range(0.0, page), rng.range(250.0, 800.0));
        writeln!(o, "<circle cx=\"{x:.0}\" cy=\"{y:.0}\" r=\"{r:.0}\" fill=\"url(#{})\"/>", ["a", "b"][i % 2]).unwrap();
    }

    // Road points by grid square, so that each tree only looks at the squares around it.
    const SQUARE: f64 = 90.0;
    let square = |v: f64| (v / SQUARE).floor() as i64;
    let mut road: HashMap<(i64, i64), Vec<Pose>> = HashMap::new();
    for p in net.strands.iter().flat_map(|s| s.curve.span(0.0, s.curve.len, 30.0)) {
        road.entry((square(p.x), square(p.y))).or_default().push(p);
    }
    let clear = |x: f64, y: f64, gap: f64| {
        let (i, j) = (square(x), square(y));
        let near = (i - 1..=i + 1).flat_map(|i| (j - 1..=j + 1).map(move |j| (i, j)));
        near.filter_map(|at| road.get(&at)).flatten().all(|p| (p.x - x).hypot(p.y - y) > gap)
    };
    let mut trees: Vec<(f64, f64, f64, usize)> = Vec::new();
    let step = 34.0;
    let n = (page / step) as usize + 1;
    for j in 0..n {
        for i in 0..n {
            let x = (i as f64 + rng.range(-0.45, 0.45)) * step;
            let y = (j as f64 + rng.range(-0.45, 0.45)) * step;
            let (r, shade, luck) = (rng.range(13.0, 23.0), (rng.unit() * 3.0) as usize, rng.unit());
            let woods = 0.65 * noise(x / 620.0, y / 620.0, seed) + 0.35 * noise(x / 190.0, y / 190.0, seed ^ 77);
            if woods + 0.08 * luck < 0.6 && luck > 0.012 {
                continue;
            }
            if clear(x, y, 62.0 + r) {
                trees.push((x, y, r, shade));
            }
        }
    }
    let mut blobs = |pick: &dyn Fn(usize) -> bool, dx: f64, dy: f64, k: f64, style: &str| {
        o.push_str("<path d=\"");
        for t in trees.iter().filter(|t| pick(t.3)) {
            let (x, y, r) = (t.0 + dx * t.2, t.1 + dy * t.2, t.2 * k);
            write!(o, "M{:.0} {:.0}a{r:.0} {r:.0} 0 1 0 {:.0} 0a{r:.0} {r:.0} 0 1 0 {:.0} 0", x - r, y, 2.0 * r, -2.0 * r).unwrap();
        }
        writeln!(o, "\" {style}/>").unwrap();
    };
    blobs(&|_| true, 0.35, 0.45, 1.0, "fill=\"#2b3d22\" opacity=\"0.45\"");
    for (shade, color) in ["#4a6b39", "#55783f", "#416034"].iter().enumerate() {
        blobs(&|s| s == shade, 0.0, 0.0, 1.0, &format!("fill=\"{color}\""));
    }
    blobs(&|_| true, -0.25, -0.3, 0.5, "fill=\"#86a558\" opacity=\"0.35\"");
}
