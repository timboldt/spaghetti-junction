//! Plane geometry in feet, y pointing down. Headings are angles of (cos, sin); a positive
//! curvature increases the heading, which on screen (y down) is a right turn.

use std::f64::consts::PI;
use std::ops::{Add, Mul, Neg, Sub};

pub const TAU: f64 = 2.0 * PI;

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct P {
    pub x: f64,
    pub y: f64,
}

pub const fn p(x: f64, y: f64) -> P {
    P { x, y }
}

impl Add for P {
    type Output = P;
    fn add(self, o: P) -> P {
        p(self.x + o.x, self.y + o.y)
    }
}
impl Sub for P {
    type Output = P;
    fn sub(self, o: P) -> P {
        p(self.x - o.x, self.y - o.y)
    }
}
impl Mul<f64> for P {
    type Output = P;
    fn mul(self, k: f64) -> P {
        p(self.x * k, self.y * k)
    }
}
impl Neg for P {
    type Output = P;
    fn neg(self) -> P {
        p(-self.x, -self.y)
    }
}

impl P {
    pub fn dot(self, o: P) -> f64 {
        self.x * o.x + self.y * o.y
    }
    pub fn cross(self, o: P) -> f64 {
        self.x * o.y - self.y * o.x
    }
    pub fn len(self) -> f64 {
        self.x.hypot(self.y)
    }
    pub fn dist(self, o: P) -> f64 {
        (self - o).len()
    }
    pub fn norm(self) -> P {
        let l = self.len();
        if l < 1e-12 {
            p(1.0, 0.0)
        } else {
            self * (1.0 / l)
        }
    }
    /// Unit normal on the right-hand side when travelling along `self` (y down).
    pub fn right(self) -> P {
        p(-self.y, self.x)
    }
    pub fn angle(self) -> f64 {
        self.y.atan2(self.x)
    }
}

pub fn dir(theta: f64) -> P {
    p(theta.cos(), theta.sin())
}

/// Wrap to (-PI, PI].
pub fn wrap(a: f64) -> f64 {
    let mut a = a % TAU;
    if a <= -PI {
        a += TAU;
    } else if a > PI {
        a -= TAU;
    }
    a
}

pub fn mod2pi(a: f64) -> f64 {
    let r = a % TAU;
    if r < 0.0 {
        r + TAU
    } else {
        r
    }
}

/// Acute angle between two undirected lines with headings a and b, in [0, PI/2].
pub fn line_angle(a: f64, b: f64) -> f64 {
    let d = wrap(a - b).abs();
    if d > PI / 2.0 {
        PI - d
    } else {
        d
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub pos: P,
    pub th: f64,
}

/// Advance along an arc of curvature `k` by length `s`.
pub fn arc(pose: Pose, k: f64, s: f64) -> Pose {
    if k.abs() < 1e-9 {
        Pose { pos: pose.pos + dir(pose.th) * s, th: pose.th }
    } else {
        let th1 = pose.th + k * s;
        let x = pose.pos.x + (th1.sin() - pose.th.sin()) / k;
        let y = pose.pos.y - (th1.cos() - pose.th.cos()) / k;
        Pose { pos: p(x, y), th: th1 }
    }
}

/// Sample an arc at roughly `step` spacing, excluding the start point, including the end.
pub fn sample_arc(pose: Pose, k: f64, s: f64, step: f64, out: &mut Vec<P>) -> Pose {
    let n = ((s / step).ceil() as usize).max(1);
    for i in 1..=n {
        out.push(arc(pose, k, s * i as f64 / n as f64).pos);
    }
    arc(pose, k, s)
}

/// Cumulative arc length of a polyline.
pub fn cum_len(pts: &[P]) -> Vec<f64> {
    let mut c = Vec::with_capacity(pts.len());
    let mut acc = 0.0;
    c.push(0.0);
    for w in pts.windows(2) {
        acc += w[0].dist(w[1]);
        c.push(acc);
    }
    c
}

pub fn poly_len(pts: &[P]) -> f64 {
    pts.windows(2).map(|w| w[0].dist(w[1])).sum()
}

fn seg_index(cum: &[f64], s: f64) -> usize {
    // Largest i with cum[i] <= s, clamped so i+1 is valid.
    let n = cum.len();
    if n < 2 {
        return 0;
    }
    match cum.binary_search_by(|v| v.partial_cmp(&s).unwrap()) {
        Ok(i) => i.min(n - 2),
        Err(i) => i.saturating_sub(1).min(n - 2),
    }
}

/// Point and heading at arc length s.
pub fn pose_at(pts: &[P], cum: &[f64], s: f64) -> Pose {
    let i = seg_index(cum, s);
    let a = pts[i];
    let b = pts[i + 1];
    let l = cum[i + 1] - cum[i];
    let t = if l > 1e-12 { ((s - cum[i]) / l).clamp(0.0, 1.0) } else { 0.0 };
    Pose { pos: a + (b - a) * t, th: (b - a).angle() }
}

/// Sub-polyline between arc lengths s0 < s1 (with interpolated end points).
pub fn sub_poly(pts: &[P], cum: &[f64], s0: f64, s1: f64) -> Vec<P> {
    let mut out = vec![pose_at(pts, cum, s0).pos];
    for i in 0..pts.len() {
        if cum[i] > s0 + 1e-6 && cum[i] < s1 - 1e-6 {
            out.push(pts[i]);
        }
    }
    out.push(pose_at(pts, cum, s1).pos);
    out
}

/// Resample at uniform spacing close to `step` (never longer). Keeps both end points.
pub fn resample(pts: &[P], step: f64) -> Vec<P> {
    let cum = cum_len(pts);
    let total = *cum.last().unwrap();
    let n = ((total / step).ceil() as usize).max(1);
    (0..=n).map(|i| pose_at(pts, &cum, total * i as f64 / n as f64).pos).collect()
}

/// Per-vertex unit tangents (central differences).
pub fn tangents(pts: &[P]) -> Vec<P> {
    let n = pts.len();
    (0..n)
        .map(|i| {
            let a = pts[i.saturating_sub(1)];
            let b = pts[(i + 1).min(n - 1)];
            (b - a).norm()
        })
        .collect()
}

/// Offset each vertex laterally by u(i) (positive = right of travel).
pub fn offset_by(pts: &[P], u: impl Fn(usize) -> f64) -> Vec<P> {
    let t = tangents(pts);
    pts.iter().enumerate().map(|(i, &q)| q + t[i].right() * u(i)).collect()
}

pub fn offset(pts: &[P], u: f64) -> Vec<P> {
    offset_by(pts, |_| u)
}

/// Distance from q to segment ab, plus the parameter t in [0,1].
pub fn seg_dist(q: P, a: P, b: P) -> (f64, f64) {
    let ab = b - a;
    let l2 = ab.dot(ab);
    let t = if l2 < 1e-12 { 0.0 } else { ((q - a).dot(ab) / l2).clamp(0.0, 1.0) };
    ((a + ab * t).dist(q), t)
}

/// Proper intersection of segments ab and cd: returns (t on ab, u on cd).
pub fn seg_intersect(a: P, b: P, c: P, d: P) -> Option<(f64, f64)> {
    let r = b - a;
    let s = d - c;
    let den = r.cross(s);
    if den.abs() < 1e-12 {
        return None;
    }
    let t = (c - a).cross(s) / den;
    let u = (c - a).cross(r) / den;
    if (0.0..1.0).contains(&t) && (0.0..1.0).contains(&u) {
        Some((t, u))
    } else {
        None
    }
}

/// Signed curvature at each interior vertex from the circumcircle of neighbours.
pub fn curvature3(a: P, b: P, c: P) -> f64 {
    let ab = a.dist(b);
    let bc = b.dist(c);
    let ca = c.dist(a);
    let area2 = (b - a).cross(c - a);
    if ab * bc * ca < 1e-12 {
        return 0.0;
    }
    2.0 * area2 / (ab * bc * ca)
}

pub fn cubic_bezier(p0: P, p1: P, p2: P, p3: P, n: usize) -> Vec<P> {
    (0..=n)
        .map(|i| {
            let t = i as f64 / n as f64;
            let u = 1.0 - t;
            p0 * (u * u * u) + p1 * (3.0 * u * u * t) + p2 * (3.0 * u * t * t) + p3 * (t * t * t)
        })
        .collect()
}

// ---------------------------------------------------------------------------------------
// Dubins paths (shortest paths for a vehicle with bounded curvature, forward only).

#[derive(Clone, Copy, Debug)]
pub struct Dubins {
    /// Segment curvature signs: +1 = increasing heading ("L" in the math frame), 0 straight.
    pub kinds: [i8; 3],
    /// Segment lengths in feet.
    pub lens: [f64; 3],
    pub r: f64,
}

impl Dubins {
    pub fn length(&self) -> f64 {
        self.lens.iter().sum()
    }
    pub fn sample(&self, start: Pose, step: f64, out: &mut Vec<P>) -> Pose {
        let mut pose = start;
        for i in 0..3 {
            if self.lens[i] > 1e-9 {
                pose = sample_arc(pose, self.kinds[i] as f64 / self.r, self.lens[i], step, out);
            }
        }
        pose
    }
}

/// All feasible Dubins words from q0 to q1 with turning radius r.
pub fn dubins_all(q0: Pose, q1: Pose, r: f64) -> Vec<Dubins> {
    let dx = q1.pos.x - q0.pos.x;
    let dy = q1.pos.y - q0.pos.y;
    let d = dx.hypot(dy) / r;
    let theta = mod2pi(dy.atan2(dx));
    let a = mod2pi(q0.th - theta);
    let b = mod2pi(q1.th - theta);
    let (sa, sb, ca, cb) = (a.sin(), b.sin(), a.cos(), b.cos());
    let c_ab = (a - b).cos();
    let mut out = Vec::with_capacity(6);
    let mut push = |kinds: [i8; 3], t: f64, pp: f64, q: f64| {
        if t.is_finite() && pp.is_finite() && q.is_finite() {
            out.push(Dubins { kinds, lens: [t * r, pp * r, q * r], r });
        }
    };
    // LSL
    {
        let tmp0 = d + sa - sb;
        let psq = 2.0 + d * d - 2.0 * c_ab + 2.0 * d * (sa - sb);
        if psq >= 0.0 {
            let tmp1 = (cb - ca).atan2(tmp0);
            push([1, 0, 1], mod2pi(tmp1 - a), psq.sqrt(), mod2pi(b - tmp1));
        }
    }
    // RSR
    {
        let tmp0 = d - sa + sb;
        let psq = 2.0 + d * d - 2.0 * c_ab + 2.0 * d * (sb - sa);
        if psq >= 0.0 {
            let tmp1 = (ca - cb).atan2(tmp0);
            push([-1, 0, -1], mod2pi(a - tmp1), psq.sqrt(), mod2pi(tmp1 - b));
        }
    }
    // LSR
    {
        let psq = -2.0 + d * d + 2.0 * c_ab + 2.0 * d * (sa + sb);
        if psq >= 0.0 {
            let pp = psq.sqrt();
            let tmp0 = (-ca - cb).atan2(d + sa + sb) - (-2.0f64).atan2(pp);
            push([1, 0, -1], mod2pi(tmp0 - a), pp, mod2pi(tmp0 - b));
        }
    }
    // RSL
    {
        let psq = -2.0 + d * d + 2.0 * c_ab - 2.0 * d * (sa + sb);
        if psq >= 0.0 {
            let pp = psq.sqrt();
            let tmp0 = (ca + cb).atan2(d - sa - sb) - 2.0f64.atan2(pp);
            push([-1, 0, 1], mod2pi(a - tmp0), pp, mod2pi(b - tmp0));
        }
    }
    // RLR
    {
        let tmp0 = (6.0 - d * d + 2.0 * c_ab + 2.0 * d * (sa - sb)) / 8.0;
        if tmp0.abs() <= 1.0 {
            let pp = mod2pi(TAU - tmp0.acos());
            let t = mod2pi(a - (ca - cb).atan2(d - sa + sb) + pp / 2.0);
            push([-1, 1, -1], t, pp, mod2pi(a - b - t + pp));
        }
    }
    // LRL
    {
        let tmp0 = (6.0 - d * d + 2.0 * c_ab + 2.0 * d * (sb - sa)) / 8.0;
        if tmp0.abs() <= 1.0 {
            let pp = mod2pi(TAU - tmp0.acos());
            let t = mod2pi(-a - (ca - cb).atan2(d + sa - sb) + pp / 2.0);
            push([1, -1, 1], t, pp, mod2pi(b - a - t + pp));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dubins_words_reach_the_goal() {
        let cases = [
            (Pose { pos: p(0.0, 0.0), th: 0.0 }, Pose { pos: p(800.0, 300.0), th: 1.0 }),
            (Pose { pos: p(0.0, 0.0), th: 0.3 }, Pose { pos: p(-500.0, 200.0), th: -2.0 }),
            (Pose { pos: p(10.0, 50.0), th: 2.0 }, Pose { pos: p(100.0, 80.0), th: 2.5 }),
            (Pose { pos: p(0.0, 0.0), th: 0.0 }, Pose { pos: p(0.0, 300.0), th: PI }),
        ];
        for (q0, q1) in cases {
            let words = dubins_all(q0, q1, 200.0);
            assert!(!words.is_empty());
            for w in words {
                let mut pts = Vec::new();
                let end = w.sample(q0, 5.0, &mut pts);
                assert!(end.pos.dist(q1.pos) < 1e-6, "{w:?} ended at {:?}, want {:?}", end.pos, q1.pos);
                assert!(wrap(end.th - q1.th).abs() < 1e-6);
            }
        }
    }

    #[test]
    fn arc_and_curvature_agree() {
        let mut pts = vec![p(0.0, 0.0)];
        sample_arc(Pose { pos: p(0.0, 0.0), th: 0.0 }, 1.0 / 300.0, 400.0, 10.0, &mut pts);
        for w in pts.windows(3) {
            let k = curvature3(w[0], w[1], w[2]);
            assert!((k - 1.0 / 300.0).abs() < 1e-6, "{k}");
        }
    }
}
