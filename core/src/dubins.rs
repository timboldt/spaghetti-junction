//! Dubins shortest paths between two poses for a given turning radius.
//! Our headings increase toward the right on screen; "Inc" arcs turn right, "Dec" arcs left.

use crate::geom::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Inc,
    Dec,
    Straight,
}

#[derive(Clone, Copy, Debug)]
pub struct Dubins {
    pub kind: [Move; 3],
    /// Normalised lengths: arcs in radians, straight in units of rho.
    pub t: [f64; 3],
    pub rho: f64,
}

impl Dubins {
    pub fn length(&self) -> f64 {
        (self.t[0] + self.t[1] + self.t[2]) * self.rho
    }

    /// Length of the first/last arc in feet (0 if that piece is straight).
    pub fn first_arc_len(&self) -> f64 {
        if self.kind[0] == Move::Straight { 0.0 } else { self.t[0] * self.rho }
    }
    pub fn last_arc_len(&self) -> f64 {
        if self.kind[2] == Move::Straight { 0.0 } else { self.t[2] * self.rho }
    }

    pub fn to_path(&self, start: Pose) -> Path {
        let mut segs = Vec::new();
        let mut cur = start;
        for i in 0..3 {
            let seg = match self.kind[i] {
                Move::Straight => Seg::Line { p0: cur.p, h: cur.h, len: self.t[i] * self.rho },
                Move::Inc => Seg::Arc { p0: cur.p, h0: cur.h, r: self.rho, sweep: self.t[i] },
                Move::Dec => Seg::Arc { p0: cur.p, h0: cur.h, r: self.rho, sweep: -self.t[i] },
            };
            if seg.len() > 1e-9 {
                cur = seg.pose_at(seg.len());
                segs.push(seg);
            }
        }
        Path::new(segs)
    }
}

/// Mirror-image convention: the classic formulas use counter-clockwise = "L". With y down and
/// heading = atan2(dy, dx), counter-clockwise numerically means heading increases = our Inc.
const L: Move = Move::Inc;
const R: Move = Move::Dec;
const S: Move = Move::Straight;

/// All feasible Dubins words from `a` to `b` for radius `rho` (unsorted).
pub fn dubins_all(a: Pose, b: Pose, rho: f64, out: &mut Vec<Dubins>) {
    let d = (b.p - a.p).len() / rho;
    let theta = (b.p.y - a.p.y).atan2(b.p.x - a.p.x);
    let alpha = mod2pi(a.h - theta);
    let beta = mod2pi(b.h - theta);
    let (sa, ca) = alpha.sin_cos();
    let (sb, cb) = beta.sin_cos();
    let cab = (alpha - beta).cos();
    let mut push = |kind: [Move; 3], t: f64, p: f64, q: f64| {
        if t.is_finite() && p.is_finite() && q.is_finite() {
            out.push(Dubins { kind, t: [t, p, q], rho });
        }
    };
    // LSL
    {
        let tmp0 = d + sa - sb;
        let psq = 2.0 + d * d - 2.0 * cab + 2.0 * d * (sa - sb);
        if psq >= 0.0 {
            let tmp1 = (cb - ca).atan2(tmp0);
            push([L, S, L], mod2pi(tmp1 - alpha), psq.sqrt(), mod2pi(beta - tmp1));
        }
    }
    // RSR
    {
        let tmp0 = d - sa + sb;
        let psq = 2.0 + d * d - 2.0 * cab + 2.0 * d * (sb - sa);
        if psq >= 0.0 {
            let tmp1 = (ca - cb).atan2(tmp0);
            push([R, S, R], mod2pi(alpha - tmp1), psq.sqrt(), mod2pi(tmp1 - beta));
        }
    }
    // LSR
    {
        let psq = -2.0 + d * d + 2.0 * cab + 2.0 * d * (sa + sb);
        if psq >= 0.0 {
            let p = psq.sqrt();
            let tmp0 = (-ca - cb).atan2(d + sa + sb) - (-2.0f64).atan2(p);
            push([L, S, R], mod2pi(tmp0 - alpha), p, mod2pi(tmp0 - mod2pi(beta)));
        }
    }
    // RSL
    {
        let psq = -2.0 + d * d + 2.0 * cab - 2.0 * d * (sa + sb);
        if psq >= 0.0 {
            let p = psq.sqrt();
            let tmp0 = (ca + cb).atan2(d - sa - sb) - 2.0f64.atan2(p);
            push([R, S, L], mod2pi(alpha - tmp0), p, mod2pi(beta - tmp0));
        }
    }
    // RLR
    {
        let tmp0 = (6.0 - d * d + 2.0 * cab + 2.0 * d * (sa - sb)) / 8.0;
        if tmp0.abs() <= 1.0 {
            let p = mod2pi(2.0 * std::f64::consts::PI - tmp0.acos());
            let t = mod2pi(alpha - (ca - cb).atan2(d - sa + sb) + mod2pi(p / 2.0));
            let q = mod2pi(alpha - beta - t + mod2pi(p));
            push([R, L, R], t, p, q);
        }
    }
    // LRL
    {
        let tmp0 = (6.0 - d * d + 2.0 * cab + 2.0 * d * (sb - sa)) / 8.0;
        if tmp0.abs() <= 1.0 {
            let p = mod2pi(2.0 * std::f64::consts::PI - tmp0.acos());
            let t = mod2pi(-alpha - (ca - cb).atan2(d + sa - sb) + p / 2.0);
            let q = mod2pi(mod2pi(beta) - alpha - t + mod2pi(p));
            push([L, R, L], t, p, q);
        }
    }
}

/// Shortest word, if any.
pub fn dubins_shortest(a: Pose, b: Pose, rho: f64) -> Option<Dubins> {
    let mut v = Vec::new();
    dubins_all(a, b, rho, &mut v);
    v.into_iter().min_by(|x, y| x.length().partial_cmp(&y.length()).unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rng::Rng;

    #[test]
    fn every_word_reaches_the_goal() {
        let mut rng = Rng::new(42);
        let mut checked = 0;
        for _ in 0..2000 {
            let a = Pose { p: v2(rng.range(-500.0, 500.0), rng.range(-500.0, 500.0)), h: rng.range(-3.1, 3.1) };
            let b = Pose { p: v2(rng.range(-500.0, 500.0), rng.range(-500.0, 500.0)), h: rng.range(-3.1, 3.1) };
            let mut words = Vec::new();
            dubins_all(a, b, 150.0, &mut words);
            for w in words {
                let path = w.to_path(a);
                let e = path.end();
                assert!(e.p.dist(b.p) < 1e-4, "{:?} ends {:?} want {:?}", w.kind, e.p, b.p);
                assert!(wrap_pi(e.h - b.h).abs() < 1e-6, "{:?} heading", w.kind);
                assert!((path.len() - w.length()).abs() < 1e-6);
                checked += 1;
            }
        }
        assert!(checked > 5000);
    }
}
