//! Independent geometric audit of a set of polylines (crossing angles and clearance), the same
//! rules an outside checker applies: paths may cross at `min_angle` or more, and may not run
//! within `clear` feet of each other except within `share` feet of a node they share.

use crate::geom::*;

pub struct AEdge<'a> {
    pub from: usize,
    pub to: usize,
    pub pts: &'a [V2],
}

struct Grid {
    cell: f64,
    x0: f64,
    y0: f64,
    nx: i64,
    ny: i64,
    cells: Vec<Vec<(u32, u32)>>,
}

impl Grid {
    fn new(edges: &[AEdge], cell: f64) -> Grid {
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for e in edges {
            for p in e.pts {
                x0 = x0.min(p.x);
                y0 = y0.min(p.y);
                x1 = x1.max(p.x);
                y1 = y1.max(p.y);
            }
        }
        let nx = (((x1 - x0) / cell) as i64 + 3).max(1);
        let ny = (((y1 - y0) / cell) as i64 + 3).max(1);
        let mut g = Grid { cell, x0: x0 - cell, y0: y0 - cell, nx, ny, cells: vec![Vec::new(); (nx * ny) as usize] };
        for (ei, e) in edges.iter().enumerate() {
            for (i, p) in e.pts.iter().enumerate() {
                let (cx, cy) = g.cell_of(*p);
                g.cells[(cy * nx + cx) as usize].push((ei as u32, i as u32));
            }
        }
        g
    }
    fn cell_of(&self, p: V2) -> (i64, i64) {
        let cx = (((p.x - self.x0) / self.cell) as i64).clamp(0, self.nx - 1);
        let cy = (((p.y - self.y0) / self.cell) as i64).clamp(0, self.ny - 1);
        (cx, cy)
    }
    fn query(&self, p: V2, r: f64, mut f: impl FnMut(u32, u32)) {
        let (cx0, cy0) = self.cell_of(v2(p.x - r, p.y - r));
        let (cx1, cy1) = self.cell_of(v2(p.x + r, p.y + r));
        for cy in cy0..=cy1 {
            for cx in cx0..=cx1 {
                for &(e, i) in &self.cells[(cy * self.nx + cx) as usize] {
                    f(e, i);
                }
            }
        }
    }
}

fn cumulative(pts: &[V2]) -> Vec<f64> {
    let mut c = vec![0.0; pts.len()];
    for i in 1..pts.len() {
        c[i] = c[i - 1] + pts[i].dist(pts[i - 1]);
    }
    c
}

struct Crossing {
    sa: f64,
    sb: f64,
    sin: f64,
}

pub fn audit(edges: &[AEdge], clear: f64, share: f64, min_angle_deg: f64, max_seg: f64) -> Vec<String> {
    let mut out = Vec::new();
    let cums: Vec<Vec<f64>> = edges.iter().map(|e| cumulative(e.pts)).collect();
    let grid = Grid::new(edges, 40.0f64.max(clear));
    let rq = clear.max(max_seg * 2.0) + 2.0;
    let seg_r = max_seg * 2.0 + 1.0;
    // Per pair (a<b): crossings and close vertex pairs.
    let ne = edges.len();
    let mut crossings: Vec<Vec<Crossing>> = (0..ne * ne).map(|_| Vec::new()).collect();
    let mut close: Vec<(usize, usize, f64, f64, f64)> = Vec::new(); // a,b,sa,sb,d
    let share_pos = |a: usize, b: usize| -> Vec<(f64, f64)> {
        let mut v = Vec::new();
        let (ea, eb) = (&edges[a], &edges[b]);
        let la = *cums[a].last().unwrap();
        let lb = *cums[b].last().unwrap();
        for (na, pa) in [(ea.from, 0.0), (ea.to, la)] {
            for (nb, pb) in [(eb.from, 0.0), (eb.to, lb)] {
                if na == nb {
                    v.push((pa, pb));
                }
            }
        }
        v
    };
    for (a, ea) in edges.iter().enumerate() {
        for (i, &p) in ea.pts.iter().enumerate() {
            grid.query(p, rq, |b, j| {
                let (b, j) = (b as usize, j as usize);
                if b <= a {
                    return;
                }
                let q = edges[b].pts[j];
                let d = p.dist(q);
                if d >= rq {
                    return;
                }
                let (sa, sb) = (cums[a][i], cums[b][j]);
                if d < clear {
                    close.push((a, b, sa, sb, d));
                }
                if d < seg_r && i + 1 < ea.pts.len() && j + 1 < edges[b].pts.len() {
                    if let Some((c, t, u)) = seg_intersect(p, ea.pts[i + 1], q, edges[b].pts[j + 1]) {
                        let da = (ea.pts[i + 1] - p).norm();
                        let db = (edges[b].pts[j + 1] - q).norm();
                        let sin = da.cross(db).abs();
                        let sac = sa + t * p.dist(ea.pts[i + 1]);
                        let sbc = sb + u * q.dist(edges[b].pts[j + 1]);
                        let _ = c;
                        let near_shared = share_pos(a, b)
                            .iter()
                            .any(|&(pa, pb)| (sac - pa).abs() <= max_seg * 2.0 && (sbc - pb).abs() <= max_seg * 2.0);
                        if !near_shared {
                            let v = &mut crossings[a * ne + b];
                            if !v.iter().any(|x| (x.sa - sac).abs() < 2.0 * max_seg + 4.0) {
                                v.push(Crossing { sa: sac, sb: sbc, sin });
                            }
                        }
                    }
                }
            });
        }
    }
    let min_sin = min_angle_deg.to_radians().sin();
    for a in 0..ne {
        for b in a + 1..ne {
            for c in &crossings[a * ne + b] {
                if c.sin < min_sin - 1e-9 {
                    out.push(format!(
                        "edges {a} and {b} cross at {:.1} degrees",
                        c.sin.asin().to_degrees()
                    ));
                }
            }
        }
    }
    for &(a, b, sa, sb, d) in &close {
        let shared = share_pos(a, b).iter().any(|&(pa, pb)| (sa - pa).abs() <= share && (sb - pb).abs() <= share);
        if shared {
            continue;
        }
        let in_cross = crossings[a * ne + b].iter().any(|c| {
            let rho = clear / c.sin.max(0.2) + 8.0;
            (sa - c.sa).abs() <= rho && (sb - c.sb).abs() <= rho
        });
        if in_cross {
            continue;
        }
        out.push(format!("edges {a} and {b} run {d:.1} ft apart (at {sa:.0} / {sb:.0})"));
        if out.len() > 40 {
            break;
        }
    }
    out.dedup();
    out
}
