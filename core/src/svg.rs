//! Aerial-map SVG rendering: asphalt ribbons with shoulders, lane lines, tapers, bridge decks.

use crate::geom::*;
use crate::graph::*;
use crate::net::LANE;
use crate::output::Interchange;
use std::fmt::Write;

const MARGIN: f64 = 220.0;
const GRASS: &str = "#7d9460";
const SHOULDER: &str = "#a6a49a";
const ASPHALT: &str = "#3d3f44";
const DECK: &str = "#c9c7bd";

struct Ribbon<'a> {
    pts: &'a [V2],
    cum: Vec<f64>,
    /// Full width (ft) at each vertex.
    w: Vec<f64>,
}

fn cumulative(pts: &[V2]) -> Vec<f64> {
    let mut c = vec![0.0; pts.len()];
    for i in 1..pts.len() {
        c[i] = c[i - 1] + pts[i].dist(pts[i - 1]);
    }
    c
}

fn normals(pts: &[V2]) -> Vec<V2> {
    let n = pts.len();
    (0..n)
        .map(|i| {
            let a = pts[i.saturating_sub(1)];
            let b = pts[(i + 1).min(n - 1)];
            (b - a).norm().right()
        })
        .collect()
}

fn f(v: f64) -> String {
    let s = format!("{v:.1}");
    s.strip_suffix(".0").map(|x| x.to_string()).unwrap_or(s)
}

fn poly_path(pts: &[V2], close: bool) -> String {
    let mut d = String::new();
    for (i, p) in pts.iter().enumerate() {
        let _ = write!(d, "{}{},{} ", if i == 0 { "M" } else { "L" }, f(p.x), f(p.y));
    }
    if close {
        d.push('Z');
    }
    d
}

impl<'a> Ribbon<'a> {
    fn outline(&self, extra: f64, lo: usize, hi: usize) -> Vec<V2> {
        let nm = normals(self.pts);
        let mut left = Vec::new();
        let mut right = Vec::new();
        for i in lo..=hi {
            let hw = self.w[i] / 2.0 + extra;
            left.push(self.pts[i] - nm[i] * hw);
            right.push(self.pts[i] + nm[i] * hw);
        }
        right.reverse();
        left.extend(right);
        left
    }

    /// Runs of vertices where `offset_fn` yields Some; offset in ft to the right of centerline.
    fn line_runs(&self, lo: usize, hi: usize, offset: impl Fn(usize) -> Option<f64>) -> Vec<Vec<V2>> {
        let nm = normals(self.pts);
        let mut runs = Vec::new();
        let mut cur: Vec<V2> = Vec::new();
        for i in lo..=hi {
            match offset(i) {
                Some(o) => cur.push(self.pts[i] + nm[i] * o),
                None => {
                    if cur.len() > 1 {
                        runs.push(std::mem::take(&mut cur));
                    }
                    cur.clear();
                }
            }
        }
        if cur.len() > 1 {
            runs.push(cur);
        }
        runs
    }
}

/// Lane markings. `trim` = [left start, right start, left end, right end] distances (ft) over
/// which the edge lines are omitted (where ramps attach); `pre`/`post` are off-page extensions.
fn markings(out: &mut String, r: &Ribbon, lo: usize, hi: usize, trim: [f64; 4], pre: f64, post: f64) {
    let total = *r.cum.last().unwrap();
    let left_ok = |i: usize| r.cum[i] >= pre + trim[0] && r.cum[i] <= total - post - trim[2];
    let right_ok = |i: usize| r.cum[i] >= pre + trim[1] && r.cum[i] <= total - post - trim[3];
    for run in r.line_runs(lo, hi, |i| if left_ok(i) { Some(-r.w[i] / 2.0 + 1.8) } else { None }) {
        let _ = writeln!(out, "<path d=\"{}\" stroke=\"#e2b631\" stroke-width=\"1.6\" fill=\"none\"/>", poly_path(&run, false));
    }
    for run in r.line_runs(lo, hi, |i| if right_ok(i) { Some(r.w[i] / 2.0 - 1.8) } else { None }) {
        let _ = writeln!(out, "<path d=\"{}\" stroke=\"#ececec\" stroke-width=\"1.6\" fill=\"none\"/>", poly_path(&run, false));
    }
    let dash_trim_s = trim[0].min(trim[1]) * 0.5;
    let dash_trim_e = trim[2].min(trim[3]) * 0.5;
    for k in 1..4 {
        let k = k as f64;
        let runs = r.line_runs(lo, hi, |i| {
            if r.cum[i] < pre + dash_trim_s + 15.0 * (dash_trim_s > 0.0) as i32 as f64
                || r.cum[i] > total - post - dash_trim_e - 15.0 * (dash_trim_e > 0.0) as i32 as f64
            {
                return None;
            }
            if LANE * k < r.w[i] - 7.0 {
                Some(-r.w[i] / 2.0 + LANE * k)
            } else {
                None
            }
        });
        for run in runs {
            let _ = writeln!(
                out,
                "<path d=\"{}\" stroke=\"#ececec\" stroke-width=\"1.3\" stroke-dasharray=\"10 30\" fill=\"none\"/>",
                poly_path(&run, false)
            );
        }
    }
}

pub fn render(ic: &Interchange) -> String {
    render_view(ic, None)
}

/// Render with an optional (center x, center y, width) view box, for close-up inspection.
pub fn render_view(ic: &Interchange, view: Option<(f64, f64, f64)>) -> String {
    let g = &ic.graph;
    let adj = adjacency(g);
    let ne = g.edges.len();
    let own_w: Vec<f64> = ic.edges.iter().map(|e| e.lanes as f64 * LANE).collect();

    // Extended polylines (roads run off the page) and width profiles with tapers.
    let ext_len = MARGIN + 40.0;
    let mut pts_all: Vec<Vec<V2>> = Vec::new();
    let mut w_all: Vec<Vec<f64>> = Vec::new();
    for e in &g.edges {
        let mut pts = ic.edges[e.id].pts.clone();
        let from = &g.nodes[e.from];
        let to = &g.nodes[e.to];
        let mut pre = 0usize;
        if from.kind == NodeKind::Source {
            let d = (pts[1] - pts[0]).norm();
            let k = (ext_len / 12.0) as usize;
            let mut ext: Vec<V2> = (1..=k).map(|i| pts[0] - d * (12.0 * i as f64)).collect();
            ext.reverse();
            pre = ext.len();
            ext.extend(pts);
            pts = ext;
        }
        if to.kind == NodeKind::Sink {
            let n = pts.len();
            let d = (pts[n - 1] - pts[n - 2]).norm();
            let last = pts[n - 1];
            let k = (ext_len / 12.0) as usize;
            for i in 1..=k {
                pts.push(last + d * (12.0 * i as f64));
            }
        }
        let cum = cumulative(&pts);
        let total = *cum.last().unwrap();
        let w = own_w[e.id];
        // Start width: continuation out of a diverge starts at the in-edge's width; out of a
        // merge starts at the continuing in-edge's width.
        let mut w0 = w;
        match from.kind {
            NodeKind::Diverge if !e.branch_at_from => w0 = own_w[adj.in_edges[from.id][0]],
            NodeKind::Merge => {
                let cont = adj.in_edges[from.id].iter().find(|&&i| !g.edges[i].branch_at_to).unwrap();
                w0 = own_w[*cont];
            }
            _ => {}
        }
        let taper = 220.0f64.min(total * 0.45);
        let s0 = cum[pre];
        let ws: Vec<f64> = cum
            .iter()
            .map(|&s| {
                let t = ((s - s0) / taper).clamp(0.0, 1.0);
                if s < s0 {
                    w0
                } else {
                    w0 + (w - w0) * (t * t * (3.0 - 2.0 * t))
                }
            })
            .collect();
        pts_all.push(pts);
        w_all.push(ws);
    }
    let ribbons: Vec<Ribbon> = (0..ne)
        .map(|i| Ribbon { pts: &pts_all[i], cum: cumulative(&pts_all[i]), w: w_all[i].clone() })
        .collect();
    // Order: ascending z.
    let mut order: Vec<usize> = (0..ne).collect();
    order.sort_by_key(|&i| (ic.edges[i].z, i));

    // Crossings (for bridge decks): upper edge gets a deck around each crossing.
    let mut decks: Vec<(usize, usize, usize)> = Vec::new(); // (upper edge, lo vertex, hi vertex)
    for a in 0..ne {
        for b in a + 1..ne {
            let (ea, eb) = (&g.edges[a], &g.edges[b]);
            let shares = ea.from == eb.from || ea.from == eb.to || ea.to == eb.from || ea.to == eb.to;
            let (pa, pb) = (&ic.edges[a].pts, &ic.edges[b].pts);
            let mut found: Vec<(usize, usize, f64)> = Vec::new();
            for i in 0..pa.len() - 1 {
                for j in 0..pb.len() - 1 {
                    if pa[i].dist(pb[j]) > 40.0 {
                        continue;
                    }
                    if let Some((_, _, _)) = seg_intersect(pa[i], pa[i + 1], pb[j], pb[j + 1]) {
                        let sin = (pa[i + 1] - pa[i]).norm().cross((pb[j + 1] - pb[j]).norm()).abs();
                        found.push((i, j, sin));
                    }
                }
            }
            let mut last: Option<(usize, usize)> = None;
            for (i, j, sin) in found {
                if shares && (i < 5 || j < 5 || i + 6 > pa.len() || j + 6 > pb.len()) {
                    continue;
                }
                if let Some((li, lj)) = last {
                    if (i as isize - li as isize).abs() < 6 && (j as isize - lj as isize).abs() < 6 {
                        continue;
                    }
                }
                last = Some((i, j));
                let (up, lo_e, iu, il) = if ic.edges[a].z > ic.edges[b].z { (a, b, i, j) } else { (b, a, j, i) };
                let _ = il;
                let reach = (own_w[lo_e] / 2.0 + 14.0) / sin.max(0.3) + 26.0;
                let steps = (reach / 12.0).ceil() as usize;
                let off = ic.edges[up].pts.len();
                let _ = off;
                // Map to extended polyline vertex indices (extension prefix shifts indices).
                let pre = pts_all[up].len() - ic.edges[up].pts.len() - if g.nodes[g.edges[up].to].kind == NodeKind::Sink { (ext_len / 12.0) as usize } else { 0 };
                let lo = (iu + pre).saturating_sub(steps);
                let hi = (iu + pre + steps).min(pts_all[up].len() - 1);
                decks.push((up, lo, hi));
            }
        }
    }

    let size = 2.0 * (ic.half + MARGIN);
    let (vx, vy, vs) = match view {
        Some((cx, cy, w)) => (cx - w / 2.0, cy - w / 2.0, w),
        None => (-ic.half - MARGIN, -ic.half - MARGIN, size),
    };
    let mut out = String::new();
    let _ = writeln!(
        out,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{} {} {} {}\" width=\"1600\" height=\"1600\">",
        f(vx),
        f(vy),
        f(vs),
        f(vs)
    );
    let _ = writeln!(out, "<title>Spaghetti junction: {} roads, seed {}</title>", ic.n, ic.seed);
    let _ = writeln!(out, "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"{GRASS}\"/>", f(-ic.half - MARGIN), f(-ic.half - MARGIN), f(size), f(size));
    // Shade the area outside the mapped page.
    let _ = writeln!(
        out,
        "<path fill-rule=\"evenodd\" fill=\"#10140c\" fill-opacity=\"0.28\" d=\"M{a},{a} H{b} V{b} H{a} Z M{c},{c} H{d} V{d} H{c} Z\"/>",
        a = f(-ic.half - MARGIN),
        b = f(ic.half + MARGIN),
        c = f(-ic.half),
        d = f(ic.half)
    );
    let _ = writeln!(out, "<g stroke-linejoin=\"round\" stroke-linecap=\"butt\">");
    // Shoulders.
    for &i in &order {
        let r = &ribbons[i];
        let _ = writeln!(out, "<path d=\"{}\" fill=\"{SHOULDER}\" stroke=\"{SHOULDER}\" stroke-width=\"2\"/>", poly_path(&r.outline(2.5, 0, r.pts.len() - 1), true));
    }
    for &i in &order {
        let r = &ribbons[i];
        let _ = writeln!(out, "<path d=\"{}\" fill=\"{ASPHALT}\" stroke=\"{ASPHALT}\" stroke-width=\"0.8\"/>", poly_path(&r.outline(0.0, 0, r.pts.len() - 1), true));
    }
    for &i in &order {
        let r = &ribbons[i];
        let e = &g.edges[i];
        let (from, to) = (&g.nodes[e.from], &g.nodes[e.to]);
        let side_idx = |side: Option<Side>| if side == Some(Side::L) { 0 } else { 1 };
        let mut trim = [0.0f64; 4];
        let pre = if from.kind == NodeKind::Source { ext_len - (ext_len % 12.0) } else { 0.0 };
        let post = if to.kind == NodeKind::Sink { ext_len - (ext_len % 12.0) } else { 0.0 };
        match from.kind {
            NodeKind::Diverge => {
                if e.branch_at_from {
                    trim[1 - side_idx(from.side)] = 60.0;
                } else {
                    trim[side_idx(from.side)] = 70.0;
                }
            }
            NodeKind::Merge => trim[side_idx(from.side)] = 70.0,
            _ => {}
        }
        match to.kind {
            NodeKind::Diverge => trim[2 + side_idx(to.side)] = 70.0,
            NodeKind::Merge => {
                if e.branch_at_to {
                    trim[2 + 1 - side_idx(to.side)] = 60.0;
                } else {
                    trim[2 + side_idx(to.side)] = 70.0;
                }
            }
            _ => {}
        }
        markings(&mut out, r, 0, r.pts.len() - 1, trim, pre, post);
    }
    // Bridge decks.
    for &(up, lo, hi) in &decks {
        let r = &ribbons[up];
        if hi <= lo {
            continue;
        }
        let shadow: Vec<V2> = r.outline(4.0, lo, hi).into_iter().map(|p| p + v2(6.0, 8.0)).collect();
        let _ = writeln!(out, "<path d=\"{}\" fill=\"#000\" fill-opacity=\"0.38\"/>", poly_path(&shadow, true));
        let _ = writeln!(out, "<path d=\"{}\" fill=\"{DECK}\" stroke=\"{DECK}\" stroke-width=\"1.5\"/>", poly_path(&r.outline(3.2, lo, hi), true));
        let _ = writeln!(out, "<path d=\"{}\" fill=\"{ASPHALT}\"/>", poly_path(&r.outline(0.0, lo, hi), true));
        let mut s = String::new();
        markings(&mut s, r, lo, hi, [0.0; 4], 0.0, 0.0);
        out.push_str(&s);
    }
    let _ = writeln!(out, "</g>");
    // Road labels.
    for (i, rd) in ic.roads.iter().enumerate() {
        let p = rd.anchor - rd.dir * (MARGIN * 0.55) + rd.dir.right() * (rd.off + 95.0);
        let label = ((b'A' + i as u8) as char).to_string();
        let _ = writeln!(
            out,
            "<circle cx=\"{}\" cy=\"{}\" r=\"46\" fill=\"#1f2a14\" fill-opacity=\"0.75\"/><text x=\"{}\" y=\"{}\" font-family=\"Helvetica,Arial,sans-serif\" font-size=\"60\" font-weight=\"bold\" fill=\"#f4f1e6\" text-anchor=\"middle\">{}</text>",
            f(p.x), f(p.y), f(p.x), f(p.y + 21.0), label
        );
    }
    out.push_str("</svg>\n");
    out
}

