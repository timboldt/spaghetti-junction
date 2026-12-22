//! Aerial-map rendering: grass, asphalt, lane lines, tapers and bridges.

use crate::geom::{heading_at, line_angle, segment_hit, V};
use crate::graph::{NodeKind, Side};
use crate::grow::{ACCEL, DECEL};
use crate::rng::Rng;
use crate::roads::LANE;
use crate::Junction;
use std::fmt::Write;

const GRASS: &str = "#6f8a55";
const ASPHALT: &str = "#55585e";
const KERB: &str = "#d8d5ca";
const WHITE: &str = "#f4f4ee";
const YELLOW: &str = "#f0c23c";
/// Distance from the pavement edge in to the edge line.
const SHOULDER: f64 = 3.0;
/// Extra paved shoulder on ramps, which also helps them read at map scale.
const RAMP_EXTRA: f64 = 2.0;

fn width(lanes: usize) -> f64 {
    lanes as f64 * LANE + 2.0 * SHOULDER
}

fn path_data(pts: &[V]) -> String {
    let mut d = String::new();
    for (i, p) in pts.iter().enumerate() {
        let _ = write!(d, "{}{:.1} {:.1}", if i == 0 { "M" } else { "L" }, p.x, p.y);
    }
    d
}

fn stroke(s: &mut String, pts: &[V], color: &str, w: f64, extra: &str) {
    if pts.len() > 1 {
        let _ = writeln!(s, "<path d=\"{}\" stroke=\"{color}\" stroke-width=\"{w:.1}\"{extra}/>", path_data(pts));
    }
}

/// An edge as drawn: its centerline, extended by the tapers, and its half width along the way.
struct Ribbon {
    line: Vec<V>,
    half: Vec<f64>,
    /// Samples added before the edge's first point.
    lead: usize,
    lanes: usize,
    path: usize,
    /// Auxiliary lanes beside a parent: (first sample, end, sign of the side facing the parent).
    aux: Vec<(usize, usize, f64)>,
}

impl Ribbon {
    fn side(&self, k: usize, off: f64) -> V {
        self.line[k].add(V::right(heading_at(&self.line, k)).mul(off))
    }

    fn outline(&self, from: usize, to: usize, grow: f64) -> Vec<V> {
        let mut pts: Vec<V> = (from..=to).map(|k| self.side(k, self.half[k] + grow)).collect();
        pts.extend((from..=to).rev().map(|k| self.side(k, -self.half[k] - grow)));
        pts
    }
}

const TAPER: usize = 18;

/// Where a branch's auxiliary lane opens out of (or closes into) its parent.
fn taper(parent: &[V], tip: V, parent_half: f64, own_half: f64) -> Vec<V> {
    let n = parent.len();
    let end = parent[n - 1];
    let right = V::right(heading_at(parent, n - 1));
    let aux = (tip.x - end.x) * right.x + (tip.y - end.y) * right.y;
    let inner = aux.signum() * (parent_half - own_half);
    let count = TAPER.min(n - 1);
    (0..count)
        .map(|i| {
            let k = n - 1 - count + i;
            let t = i as f64 / count as f64;
            let ease = t * t * (3.0 - 2.0 * t);
            parent[k].add(V::right(heading_at(parent, k)).mul(inner + (aux - inner) * ease))
        })
        .collect()
}

fn ribbons(j: &Junction) -> Vec<Ribbon> {
    let g = &j.graph;
    let half = |e: usize| width(j.lanes[e]) / 2.0 + if j.path_of[e] < j.freeways { 0.0 } else { RAMP_EXTRA };
    (0..g.edges.len())
        .map(|e| {
            let edge = &g.edges[e];
            let into = |node: usize| g.edges.iter().position(|o| o.to == node && !o.branch_at_to);
            let out_of = |node: usize| g.edges.iter().position(|o| o.from == node && !o.branch_at_from);
            let mut line = Vec::new();
            if edge.branch_at_from {
                if let Some(p) = into(edge.from) {
                    line = taper(&j.points[p], j.points[e][0], half(p), half(e));
                }
            }
            let lead = line.len();
            line.extend_from_slice(&j.points[e]);
            if edge.branch_at_to {
                if let Some(p) = out_of(edge.to) {
                    let mut back = j.points[p].clone();
                    back.reverse();
                    let tip = *j.points[e].last().expect("edge has points");
                    // The reversed parent has left and right swapped, which `taper` handles.
                    let mut tail = taper(&back, tip, half(p), half(e));
                    tail.reverse();
                    line.extend(tail);
                }
            }
            let mut halves = vec![half(e); line.len()];
            // Where lanes are added or dropped on the through road, change width gradually.
            let wider = |other: Option<usize>| other.map(half).filter(|&h| h > half(e));
            let len = halves.len();
            let span = 20.min(len);
            let before = (!edge.branch_at_from).then(|| wider(into(edge.from))).flatten();
            let after = (!edge.branch_at_to).then(|| wider(out_of(edge.to))).flatten();
            for i in 0..span {
                let t = 1.0 - i as f64 / span as f64;
                if let Some(h) = before {
                    halves[i] = halves[i].max(half(e) + (h - half(e)) * t);
                }
                if let Some(h) = after {
                    halves[len - 1 - i] = halves[len - 1 - i].max(half(e) + (h - half(e)) * t);
                }
            }
            // A branch to the right of its parent has the parent on its left.
            let inward = |node: usize| if g.nodes[node].side == Some(Side::R) { -1.0 } else { 1.0 };
            let mut aux = Vec::new();
            if edge.branch_at_from {
                aux.push((0, lead + DECEL + 12, inward(edge.from)));
            }
            if edge.branch_at_to {
                let end = lead + j.points[e].len();
                aux.push((end.saturating_sub(ACCEL + 12), line.len(), inward(edge.to)));
            }
            Ribbon { line, half: halves, lead, lanes: j.lanes[e], path: j.path_of[e], aux }
        })
        .collect()
}

/// Sample lookup by position, to find pavement near a point.
struct Index {
    n: usize,
    cells: Vec<Vec<(usize, usize)>>,
}

impl Index {
    fn new(size: f64, ribbons: &[Ribbon]) -> Index {
        let n = (size / 80.0) as usize + 12;
        let mut ix = Index { n, cells: vec![Vec::new(); n * n] };
        for (e, r) in ribbons.iter().enumerate() {
            for (k, &p) in r.line.iter().enumerate() {
                let c = ix.coord(p.y) * n + ix.coord(p.x);
                ix.cells[c].push((e, k));
            }
        }
        ix
    }
    fn coord(&self, v: f64) -> usize {
        ((v / 80.0) as isize + 5).clamp(1, self.n as isize - 2) as usize
    }
    fn near(&self, p: V) -> impl Iterator<Item = (usize, usize)> + '_ {
        let (x, y) = (self.coord(p.x), self.coord(p.y));
        (y - 1..=y + 1)
            .flat_map(move |j| (x - 1..=x + 1).map(move |i| j * self.n + i))
            .flat_map(move |c| self.cells[c].iter().copied())
    }
}

/// Draw one edge line. Beside its parent a branch draws the dashed lane divider; elsewhere a
/// line that would run over joining pavement is left out.
fn edge_line(s: &mut String, all: &[Ribbon], ix: &Index, e: usize, sign: f64, from: usize, to: usize, color: &str) {
    #[derive(Clone, Copy, PartialEq)]
    enum Paint {
        Solid,
        Divider,
        None,
    }
    let r = &all[e];
    let flush = |s: &mut String, run: &[V], paint: Paint| match paint {
        Paint::Solid => stroke(s, run, color, 1.6, ""),
        Paint::Divider => stroke(s, run, WHITE, 1.4, " stroke-dasharray=\"6 14\""),
        Paint::None => {}
    };
    let mut run: Vec<V> = Vec::new();
    let mut was = Paint::None;
    for k in from..=to {
        let p = r.side(k, sign * (r.half[k] - SHOULDER));
        let h = heading_at(&r.line, k);
        let zone = r.aux.iter().find(|a| a.0 <= k && k < a.1);
        // How far inside joining pavement the line may be before it counts as covered.
        let margin = match zone {
            Some(z) if z.2 == sign => -1.0,
            Some(_) => f64::INFINITY,
            None => 1.0,
        };
        let covered = ix.near(p).any(|(o, m)| {
            let other = &all[o];
            other.path != r.path
                && other.line[m].dist(p) < other.half[m] - margin
                && line_angle(h, heading_at(&other.line, m)) < 0.3
        });
        let paint = match (covered, zone) {
            (false, _) => Paint::Solid,
            (true, Some(z)) if z.2 == sign && k >= r.lead => Paint::Divider,
            _ => Paint::None,
        };
        if paint != was {
            run.push(p);
            flush(s, &run, was);
            run.clear();
            was = paint;
        }
        run.push(p);
    }
    flush(s, &run, was);
}

/// Lane lines and edge lines. `join` is off on bridge decks, where nothing joins.
fn markings(s: &mut String, all: &[Ribbon], ix: &Index, e: usize, from: usize, to: usize, join: bool) {
    let r = &all[e];
    let half = r.lanes as f64 * LANE / 2.0;
    for l in 1..r.lanes {
        let line: Vec<V> = (from..=to).map(|k| r.side(k, l as f64 * LANE - half)).collect();
        stroke(s, &line, WHITE, 1.2, " stroke-dasharray=\"10 30\"");
    }
    for (sign, color) in [(-1.0, YELLOW), (1.0, WHITE)] {
        if join {
            edge_line(s, all, ix, e, sign, from, to, color);
        } else {
            let line: Vec<V> = (from..=to).map(|k| r.side(k, sign * (r.half[k] - SHOULDER))).collect();
            stroke(s, &line, color, 1.6, "");
        }
    }
}

fn polygon(s: &mut String, pts: &[V], style: &str) {
    let _ = writeln!(s, "<path d=\"{}Z\" {style}/>", path_data(pts));
}

fn trees(s: &mut String, j: &Junction, all: &[Ribbon], ix: &Index) {
    let mut rng = Rng::new(j.seed ^ 0x5eed);
    // Clumps of woodland, kept clear of the pavement.
    for _ in 0..260 {
        let c = V::new(rng.range(0.0, j.size), rng.range(0.0, j.size));
        let spread = rng.range(40.0, 170.0);
        for _ in 0..(spread / 9.0) as usize {
            let p = c.add(V::new(rng.range(-spread, spread), rng.range(-spread, spread)).mul(0.7));
            let r = rng.range(9.0, 19.0);
            let shade = ["#4f6e3b", "#5a7a42", "#45633a"][rng.int(3)];
            if ix.near(p).any(|(e, k)| all[e].line[k].dist(p) < all[e].half[k] + r + 22.0) {
                continue;
            }
            let _ = writeln!(
                s,
                "<circle cx=\"{:.1}\" cy=\"{:.1}\" r=\"{r:.1}\" fill=\"#2f3f25\" opacity=\"0.35\"/><circle cx=\"{:.1}\" cy=\"{:.1}\" r=\"{r:.1}\" fill=\"{shade}\"/>",
                p.x + 6.0,
                p.y + 8.0,
                p.x,
                p.y
            );
        }
    }
}

/// Bridge decks as (edge, first sample, last sample), lowest level first.
fn bridges(j: &Junction, all: &[Ribbon], ix: &Index) -> Vec<(usize, usize, usize)> {
    let mut decks: Vec<(usize, usize, usize, usize)> = Vec::new();
    for (e, pts) in j.points.iter().enumerate() {
        for k in 0..pts.len() - 1 {
            for (o, m) in ix.near(pts[k]) {
                let q = &all[o].line;
                // The later path is the upper one.
                if j.path_of[e] <= j.path_of[o] || m + 1 >= q.len() {
                    continue;
                }
                let Some(_) = segment_hit(pts[k], pts[k + 1], q[m], q[m + 1]) else { continue };
                let angle = line_angle(heading_at(pts, k), heading_at(q, m));
                if angle < 0.3 {
                    continue;
                }
                let span = ((width(j.lanes[o]) / 2.0 + 16.0) / angle.sin() + 12.0).min(150.0);
                let reach = (span / 10.0).ceil() as usize;
                decks.push((j.path_of[e], e, k.saturating_sub(reach), (k + 1 + reach).min(pts.len() - 1)));
            }
        }
    }
    decks.sort_unstable();
    let mut out: Vec<(usize, usize, usize)> = Vec::new();
    for (_, e, a, b) in decks {
        match out.last_mut() {
            // A short gap between decks looks broken, so bridge it too.
            Some(last) if last.0 == e && a <= last.2 + 8 => last.2 = last.2.max(b),
            _ => out.push((e, a, b)),
        }
    }
    out
}

/// A square window on the page that holds every node and ramp, with some road beyond.
fn frame(j: &Junction) -> (V, f64) {
    let (mut lo, mut hi) = (V::new(j.size, j.size), V::new(0.0, 0.0));
    for (e, pts) in j.points.iter().enumerate() {
        // Freeway ends run to the page edge and don't need to be in view.
        let ramp = j.path_of[e] >= j.freeways;
        let ends = [j.node_pos[j.graph.edges[e].from], j.node_pos[j.graph.edges[e].to]];
        let kinds = [j.graph.edges[e].from, j.graph.edges[e].to].map(|n| j.graph.nodes[n].kind);
        let nodes = ends.iter().zip(kinds).filter(|(_, k)| matches!(k, NodeKind::Diverge | NodeKind::Merge)).map(|(p, _)| p);
        let stem_end = kinds[0] == NodeKind::Source || kinds[1] == NodeKind::Sink;
        for p in pts.iter().filter(|_| ramp && !stem_end).chain(nodes) {
            lo = V::new(lo.x.min(p.x), lo.y.min(p.y));
            hi = V::new(hi.x.max(p.x), hi.y.max(p.y));
        }
    }
    let side = ((hi.x - lo.x).max(hi.y - lo.y) + 500.0).min(j.size);
    let mid = lo.add(hi).mul(0.5);
    let corner = |c: f64| (c - side / 2.0).clamp(0.0, j.size - side);
    (V::new(corner(mid.x), corner(mid.y)), side)
}

pub fn to_svg(j: &Junction) -> String {
    let size = j.size;
    let (origin, view) = frame(j);
    let mut s = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{:.0} {:.0} {view:.0} {view:.0}\" width=\"1600\" height=\"1600\" fill=\"none\">\n<rect width=\"{size}\" height=\"{size}\" fill=\"{GRASS}\"/>\n",
        origin.x, origin.y
    );
    let all = ribbons(j);
    let ix = Index::new(size, &all);
    trees(&mut s, j, &all, &ix);
    s.push_str("<g stroke-linejoin=\"round\">\n");

    // Verge and kerb outlines, then asphalt, each for all edges so junctions join seamlessly.
    for (color, w) in [("#8c9668", 20.0), (KERB, 4.0)] {
        let style = format!("stroke=\"{color}\" stroke-width=\"{w}\"");
        for r in &all {
            polygon(&mut s, &r.outline(0, r.line.len() - 1, 0.0), &style);
        }
    }
    let asphalt = format!("fill=\"{ASPHALT}\" stroke=\"{ASPHALT}\" stroke-width=\"0.8\"");
    for r in &all {
        polygon(&mut s, &r.outline(0, r.line.len() - 1, 0.0), &asphalt);
    }
    for e in 0..all.len() {
        markings(&mut s, &all, &ix, e, 0, all[e].line.len() - 1, true);
    }

    for (e, a, b) in bridges(j, &all, &ix) {
        let r = &all[e];
        let (a, b) = (a + r.lead, b + r.lead);
        if b > a + 2 {
            let shadow: Vec<V> = r.outline(a + 1, b - 1, 3.0).iter().map(|p| p.add(V::new(12.0, 16.0))).collect();
            polygon(&mut s, &shadow, "fill=\"#000000\" opacity=\"0.33\"");
        }
        polygon(&mut s, &r.outline(a, b, 0.0), "fill=\"#6a6d73\"");
        for sign in [-1.0, 1.0] {
            let parapet: Vec<V> = (a..=b).map(|k| r.side(k, sign * (r.half[k] + 2.0))).collect();
            stroke(&mut s, &parapet, "#ece9df", 4.5, "");
        }
        markings(&mut s, &all, &ix, e, a, b, false);
    }
    s.push_str("</g>\n");

    // Route markers where each road leaves the page.
    let mut placed: Vec<V> = Vec::new();
    for (node, n) in j.graph.nodes.iter().enumerate() {
        if n.kind != NodeKind::Source {
            continue;
        }
        let road = n.road.expect("source has a road");
        let edge = j.graph.edges.iter().position(|e| e.from == node).expect("source has an edge");
        let pts = &j.points[edge];
        let h = heading_at(pts, 0);
        // Walk inwards from the page edge until the marker is well inside the window.
        let inside = |p: V| {
            let m = 110.0;
            p.x > origin.x + m && p.y > origin.y + m && p.x < origin.x + view - m && p.y < origin.y + view - m
        };
        let at = (0..pts.len())
            .map(|k| pts[k].add(V::right(heading_at(pts, k)).mul(105.0)))
            .find(|&p| inside(p) && placed.iter().all(|q| q.dist(p) > 130.0))
            .unwrap_or_else(|| pts[0].add(V::dir(h).mul(260.0)).add(V::right(h).mul(105.0)));
        placed.push(at);
        let _ = writeln!(
            s,
            "<circle cx=\"{0:.1}\" cy=\"{1:.1}\" r=\"48\" fill=\"#1d4f91\" stroke=\"#ffffff\" stroke-width=\"7\"/><text x=\"{0:.1}\" y=\"{2:.1}\" font-family=\"Helvetica, Arial, sans-serif\" font-weight=\"bold\" font-size=\"56\" text-anchor=\"middle\" fill=\"#ffffff\">{road}</text>",
            at.x,
            at.y,
            at.y + 20.0
        );
    }
    s.push_str("</svg>\n");
    s
}
