//! Aerial-map style SVG: grass, asphalt with shoulders, lane lines, tapers and bridge shadows.

use crate::geom::*;
use crate::graph::Side;
use crate::network::*;
use crate::output::SegGrid;
use std::fmt::Write;

const GRASS: &str = "#6f8c4c";
const SHOULDER: &str = "#5c5e61";
const CONCRETE: &str = "#b9b5aa";
const ASPHALT: &str = "#46484c";
const YELLOW: &str = "#e2c044";
const WHITE: &str = "#f2f2ee";

#[derive(Clone, Copy, PartialEq)]
enum Style {
    Solid(&'static str),
    Dashed,
    None,
}

struct Profile {
    pts: Vec<P>,
    lo: Vec<f64>,
    hi: Vec<f64>,
    lo_cas: Vec<f64>,
    hi_cas: Vec<f64>,
    left: Vec<(f64, Style)>,
    right: Vec<(f64, Style)>,
}

fn smooth(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[allow(clippy::needless_range_loop)]
fn profile(e: &NEdge) -> Profile {
    let pts = resample(&e.pts, 5.0);
    let cum = cum_len(&pts);
    let total = *cum.last().unwrap();
    let w2 = e.width() / 2.0;
    let n = pts.len();
    // Shoulders: narrower on the left, wider on the right, as built.
    let (sl, sr) = if e.kind == EdgeKind::Ramp { (4.0, 6.0) } else { (6.0, 8.0) };
    let mut pr = Profile {
        lo: vec![-w2; n],
        hi: vec![w2; n],
        lo_cas: vec![-w2 - sl; n],
        hi_cas: vec![w2 + sr; n],
        left: vec![(-w2 + 1.5, Style::Solid(YELLOW)); n],
        right: vec![(w2 - 1.5, Style::Solid(WHITE)); n],
        pts,
    };
    for (taper, from_start) in [(e.taper_start, true), (e.taper_end, false)] {
        let Some(t) = taper else { continue };
        let sgn = t.parent_side.sign();
        let tv = t.len.min(110.0);
        for i in 0..n {
            let s = if from_start { cum[i] } else { total - cum[i] };
            if s > t.len + 80.0 {
                continue;
            }
            let par = s <= t.len;
            let inner = if par { t.gap } else { t.gap + (w2 - t.gap) * smooth((s - t.len) / 80.0) };
            // Outer edge grows out of the parent's pavement edge over the taper.
            let outer = -sgn * w2 + (sgn * t.gap + sgn * w2) * (1.0 - smooth(s / tv));
            let (lo, hi) = if sgn > 0.0 { (outer, inner) } else { (-inner, outer) };
            pr.lo[i] = lo;
            pr.hi[i] = hi;
            let line = if par { (sgn * t.gap, Style::Dashed) } else { (sgn * (inner - 1.5), Style::Solid(if sgn > 0.0 { WHITE } else { YELLOW })) };
            let outer_line = if s < tv * 0.6 { (outer, Style::None) } else { (outer + sgn * 1.5, Style::Solid(if sgn > 0.0 { YELLOW } else { WHITE })) };
            if sgn > 0.0 {
                pr.right[i] = line;
                pr.left[i] = outer_line;
                pr.hi_cas[i] = if par { hi } else { hi + sr * smooth((s - t.len) / 80.0) };
                pr.lo_cas[i] = lo - sl;
            } else {
                pr.left[i] = line;
                pr.right[i] = outer_line;
                pr.lo_cas[i] = if par { lo } else { lo - sl * smooth((s - t.len) / 80.0) };
                pr.hi_cas[i] = hi + sr;
            }
        }
    }
    pr
}

fn path_d(pts: &[P], close: bool) -> String {
    let mut d = String::with_capacity(pts.len() * 14);
    for (i, q) in pts.iter().enumerate() {
        let _ = write!(d, "{}{:.1} {:.1}", if i == 0 { "M" } else { "L" }, q.x, q.y);
    }
    if close {
        d.push('Z');
    }
    d
}

fn band(pts: &[P], lo: &[f64], hi: &[f64], range: std::ops::Range<usize>) -> Vec<P> {
    let t = tangents(pts);
    let mut poly: Vec<P> = range.clone().map(|i| pts[i] + t[i].right() * lo[i]).collect();
    poly.extend(range.rev().map(|i| pts[i] + t[i].right() * hi[i]));
    poly
}

fn lines(out: &mut String, pts: &[P], spec: &[(f64, Style)]) {
    let t = tangents(pts);
    let mut i = 0;
    while i < spec.len() {
        let st = spec[i].1;
        let mut j = i;
        while j + 1 < spec.len() && spec[j + 1].1 == st {
            j += 1;
        }
        if st != Style::None && j > i {
            let run: Vec<P> = (i..=j).map(|k| pts[k] + t[k].right() * spec[k].0).collect();
            let attrs = match st {
                Style::Solid(c) => format!("stroke=\"{c}\" stroke-width=\"1.1\""),
                Style::Dashed => format!("stroke=\"{WHITE}\" stroke-width=\"1.1\" stroke-dasharray=\"10 20\""),
                Style::None => unreachable!(),
            };
            let _ = writeln!(out, "<path d=\"{}\" fill=\"none\" {attrs}/>", path_d(&run, false));
        }
        i = j.max(i + 1);
    }
}

struct Crossing {
    upper: usize,
    at: f64,
    half_span: f64,
}

pub fn render(net: &Network, seed: u64) -> String {
    let size = net.size;
    let mut order: Vec<usize> = net.alive_edges().collect();
    order.sort_by_key(|&e| (net.edges[e].group, e));
    let rank: std::collections::HashMap<usize, usize> = order.iter().enumerate().map(|(r, &e)| (e, r)).collect();
    let profiles: Vec<Option<Profile>> = (0..net.edges.len()).map(|e| if net.edges[e].alive { Some(profile(&net.edges[e])) } else { None }).collect();

    // Crossings: the edge drawn later is the upper one.
    let mut grid = SegGrid::new(60.0);
    for &e in &order {
        let pr = profiles[e].as_ref().unwrap();
        for (k, w) in pr.pts.windows(2).enumerate() {
            grid.insert(e, k, w[0], w[1]);
        }
    }
    let mut crossings: Vec<Crossing> = Vec::new();
    for &a in &order {
        let pa = profiles[a].as_ref().unwrap();
        let ca = cum_len(&pa.pts);
        for (k, w) in pa.pts.windows(2).enumerate() {
            for (b, bk) in grid.query(w[0], w[1], 0.0) {
                if net.edges[b].group == net.edges[a].group || rank[&b] >= rank[&a] {
                    continue;
                }
                let pb = &profiles[b].as_ref().unwrap().pts;
                if let Some((t, _)) = seg_intersect(w[0], w[1], pb[bk], pb[bk + 1]) {
                    let ang = line_angle((w[1] - w[0]).angle(), (pb[bk + 1] - pb[bk]).angle()).max(0.3);
                    let half_span = (net.edges[b].width() / 2.0 + 8.0) / ang.sin();
                    crossings.push(Crossing { upper: a, at: ca[k] + t * w[0].dist(w[1]), half_span });
                }
            }
        }
    }

    let mut s = String::new();
    let px = 1200.0;
    let _ = writeln!(
        s,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{px}\" height=\"{px}\" viewBox=\"0 0 {size} {size}\" stroke-linejoin=\"round\">"
    );
    let _ = writeln!(
        s,
        "<defs><filter id=\"grain\" x=\"0\" y=\"0\" width=\"100%\" height=\"100%\"><feTurbulence type=\"fractalNoise\" baseFrequency=\"0.0025\" numOctaves=\"4\" seed=\"{}\"/><feColorMatrix type=\"matrix\" values=\"0 0 0 0 0.18  0 0 0 0 0.26  0 0 0 0 0.08  0 0 0 1.6 -0.55\"/></filter><filter id=\"soft\" x=\"-20%\" y=\"-20%\" width=\"140%\" height=\"140%\"><feGaussianBlur stdDeviation=\"7\"/></filter></defs>",
        seed % 1000
    );
    let _ = writeln!(s, "<rect width=\"{size}\" height=\"{size}\" fill=\"{GRASS}\"/>");
    let _ = writeln!(s, "<rect width=\"{size}\" height=\"{size}\" filter=\"url(#grain)\" opacity=\"0.55\"/>");

    for &e in &order {
        let ed = &net.edges[e];
        let pr = profiles[e].as_ref().unwrap();
        let cum = cum_len(&pr.pts);
        let n = pr.pts.len();
        let span_range = |c: &Crossing, extra: f64| {
            let a = c.at - c.half_span - extra;
            let b = c.at + c.half_span + extra;
            let i0 = cum.iter().position(|&v| v >= a).unwrap_or(0);
            let i1 = cum.iter().rposition(|&v| v <= b).unwrap_or(n - 1);
            i0..(i1 + 1).max(i0 + 2).min(n)
        };
        // Bridge shadows fall on whatever lies below.
        for c in crossings.iter().filter(|c| c.upper == e) {
            let r = span_range(c, 30.0);
            let poly: Vec<P> = band(&pr.pts, &pr.lo, &pr.hi, r).into_iter().map(|q| q + p(10.0, 14.0)).collect();
            let _ = writeln!(s, "<path d=\"{}\" fill=\"#000\" opacity=\"0.38\" filter=\"url(#soft)\"/>", path_d(&poly, true));
        }
        let edge_lo: Vec<f64> = pr.lo_cas.iter().zip(&pr.lo).map(|(c, l)| if c < l { c - 1.5 } else { *c }).collect();
        let edge_hi: Vec<f64> = pr.hi_cas.iter().zip(&pr.hi).map(|(c, h)| if c > h { c + 1.5 } else { *c }).collect();
        let _ = writeln!(s, "<path d=\"{}\" fill=\"{CONCRETE}\"/>", path_d(&band(&pr.pts, &edge_lo, &edge_hi, 0..n), true));
        let _ = writeln!(s, "<path d=\"{}\" fill=\"{SHOULDER}\"/>", path_d(&band(&pr.pts, &pr.lo_cas, &pr.hi_cas, 0..n), true));
        let _ = writeln!(s, "<path d=\"{}\" fill=\"{ASPHALT}\"/>", path_d(&band(&pr.pts, &pr.lo, &pr.hi, 0..n), true));
        // Lane dividers.
        for k in 1..ed.lanes {
            let u = -ed.width() / 2.0 + LANE * k as f64;
            let spec: Vec<(f64, Style)> = (0..n)
                .map(|i| if pr.lo[i] <= u - 4.0 && pr.hi[i] >= u + 4.0 { (u, Style::Dashed) } else { (u, Style::None) })
                .collect();
            lines(&mut s, &pr.pts, &spec);
        }
        lines(&mut s, &pr.pts, &pr.left);
        lines(&mut s, &pr.pts, &pr.right);
        // Parapets on bridge spans.
        for c in crossings.iter().filter(|c| c.upper == e) {
            let r = span_range(c, 0.0);
            let t = tangents(&pr.pts);
            for side in [Side::L, Side::R] {
                let run: Vec<P> = r
                    .clone()
                    .map(|i| pr.pts[i] + t[i].right() * if side == Side::L { pr.lo[i] - 1.5 } else { pr.hi[i] + 1.5 })
                    .collect();
                let _ = writeln!(s, "<path d=\"{}\" fill=\"none\" stroke=\"#d9d6cc\" stroke-width=\"3\"/>", path_d(&run, false));
            }
        }
    }

    for road in &net.roads {
        let at = road.anchor + road.dir * 170.0 + road.dir.right() * 0.0;
        let at = p(at.x.clamp(90.0, size - 90.0), at.y.clamp(90.0, size - 90.0));
        let _ = writeln!(
            s,
            "<text x=\"{:.0}\" y=\"{:.0}\" font-family=\"Helvetica,Arial,sans-serif\" font-weight=\"bold\" font-size=\"110\" text-anchor=\"middle\" dominant-baseline=\"central\" fill=\"#fff\" stroke=\"#1d2416\" stroke-width=\"14\" paint-order=\"stroke\">{}</text>",
            at.x, at.y, road.label
        );
    }
    // Scale bar and caption.
    let y = size - 70.0;
    let _ = writeln!(s, "<g font-family=\"Helvetica,Arial,sans-serif\" font-size=\"46\" fill=\"#fff\">");
    let _ = writeln!(s, "<rect x=\"60\" y=\"{:.0}\" width=\"500\" height=\"14\" fill=\"#fff\"/><rect x=\"310\" y=\"{:.0}\" width=\"250\" height=\"14\" fill=\"#1d2416\"/>", y, y);
    let _ = writeln!(s, "<text x=\"60\" y=\"{:.0}\">0</text><text x=\"560\" y=\"{:.0}\" text-anchor=\"middle\">500 ft</text>", y - 14.0, y - 14.0);
    let _ = writeln!(s, "<text x=\"{:.0}\" y=\"{:.0}\" text-anchor=\"end\" opacity=\"0.85\">{} roads · seed {}</text></g>", size - 60.0, y + 14.0, net.roads.len(), seed);
    s.push_str("</svg>\n");
    s
}
