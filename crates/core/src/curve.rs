//! Driven centerlines. Units are feet, y points down, so a positive heading change is a
//! right turn and the right-hand normal of heading `th` is `(-sin th, cos th)`.

use std::f64::consts::{PI, TAU};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pose {
    pub x: f64,
    pub y: f64,
    pub th: f64,
}

impl Pose {
    /// The pose `right` feet to the right (negative: left), same heading.
    pub fn offset(self, right: f64) -> Pose {
        Pose { x: self.x - right * self.th.sin(), y: self.y + right * self.th.cos(), th: self.th }
    }

    /// Drive `len` feet at constant curvature `k`.
    pub fn drive(self, k: f64, len: f64) -> Pose {
        if k.abs() < 1e-9 {
            return Pose { x: self.x + len * self.th.cos(), y: self.y + len * self.th.sin(), th: self.th };
        }
        let th = self.th + k * len;
        Pose { x: self.x + (th.sin() - self.th.sin()) / k, y: self.y - (th.cos() - self.th.cos()) / k, th }
    }

    pub fn dist(self, o: Pose) -> f64 {
        let (dx, dy) = (self.x - o.x, self.y - o.y);
        (dx * dx + dy * dy).sqrt()
    }

    pub fn reversed(self) -> Pose {
        Pose { th: self.th + PI, ..self }
    }
}

/// Wrap to [0, tau). Quick for angles that are nearly there already.
pub fn turn(mut a: f64) -> f64 {
    if a.abs() > 40.0 {
        a = a.rem_euclid(TAU);
    }
    while a < 0.0 {
        a += TAU;
    }
    while a >= TAU {
        a -= TAU;
    }
    a
}

/// Wrap to (-pi, pi].
pub fn wrap(a: f64) -> f64 {
    let r = turn(a);
    if r > PI {
        r - TAU
    } else {
        r
    }
}

/// Angle between two lines, ignoring direction, in [0, pi/2].
pub fn line_angle(a: f64, b: f64) -> f64 {
    let d = wrap(a - b).abs();
    d.min(PI - d)
}

/// Target spacing of stored points.
pub const DS: f64 = 5.0;

/// A smooth curve sampled at (nearly) uniform arc length.
#[derive(Clone, Debug, Default)]
pub struct Curve {
    pub pts: Vec<Pose>,
    pub ds: f64,
    pub len: f64,
}

impl Curve {
    /// Build from closely spaced points; headings are estimated from the points.
    pub fn from_points(raw: &[(f64, f64)]) -> Curve {
        let mut pts: Vec<Pose> = raw.iter().map(|&(x, y)| Pose { x, y, th: 0.0 }).collect();
        // Two passes: resampling by chord length needs headings, which need sane spacing.
        for _ in 0..2 {
            set_headings(&mut pts);
            pts = resample(&pts);
        }
        set_headings(&mut pts);
        let len: f64 = pts.windows(2).map(|w| arc(w[0], w[1])).sum();
        Curve { ds: len / (pts.len() - 1) as f64, len, pts }
    }

    pub fn at(&self, s: f64) -> Pose {
        let u = (s / self.ds).clamp(0.0, (self.pts.len() - 1) as f64);
        let i = (u as usize).min(self.pts.len() - 2);
        hermite(self.pts[i], self.pts[i + 1], u - i as f64)
    }

    /// Evenly spaced poses from `s0` to `s1`, no further apart than `step`.
    pub fn span(&self, s0: f64, s1: f64, step: f64) -> Vec<Pose> {
        let n = ((s1 - s0) / step).ceil().max(1.0) as usize;
        (0..=n).map(|i| self.at(s0 + (s1 - s0) * i as f64 / n as f64)).collect()
    }

    /// Signed curvature at `s`.
    pub fn curvature(&self, s: f64) -> f64 {
        let (a, b) = ((s - 10.0).max(0.0), (s + 10.0).min(self.len));
        wrap(self.at(b).th - self.at(a).th) / (b - a)
    }

    pub fn parallel(&self, right: f64) -> Curve {
        Curve::from_points(&self.pts.iter().map(|p| p.offset(right)).map(|p| (p.x, p.y)).collect::<Vec<_>>())
    }

    pub fn reversed(&self) -> Curve {
        Curve { pts: self.pts.iter().rev().map(|p| p.reversed()).collect(), ..*self }
    }

    pub fn min_radius(&self) -> f64 {
        let k = self.pts.windows(3).map(|w| wrap(w[2].th - w[0].th).abs() / (2.0 * self.ds)).fold(1e-9, f64::max);
        1.0 / k
    }
}

fn arc(a: Pose, b: Pose) -> f64 {
    let half = wrap(b.th - a.th) / 2.0;
    a.dist(b) * if half.abs() < 1e-6 { 1.0 } else { half / half.sin() }
}

fn hermite(a: Pose, b: Pose, t: f64) -> Pose {
    let l = arc(a, b);
    let (t2, t3) = (t * t, t * t * t);
    let (h0, h1, h2, h3) = (2.0 * t3 - 3.0 * t2 + 1.0, t3 - 2.0 * t2 + t, 3.0 * t2 - 2.0 * t3, t3 - t2);
    Pose {
        x: h0 * a.x + h1 * l * a.th.cos() + h2 * b.x + h3 * l * b.th.cos(),
        y: h0 * a.y + h1 * l * a.th.sin() + h2 * b.y + h3 * l * b.th.sin(),
        th: a.th + wrap(b.th - a.th) * t,
    }
}

fn set_headings(p: &mut [Pose]) {
    let n = p.len();
    let chord: Vec<f64> = p.windows(2).map(|w| (w[1].y - w[0].y).atan2(w[1].x - w[0].x)).collect();
    let len: Vec<f64> = p.windows(2).map(|w| w[0].dist(w[1])).collect();
    for i in 1..n - 1 {
        let w = len[i - 1] / (len[i - 1] + len[i]);
        p[i].th = chord[i - 1] + wrap(chord[i] - chord[i - 1]) * w;
    }
    if n < 3 {
        p[0].th = chord[0];
        p[n - 1].th = chord[0];
    } else {
        // Continue the neighboring arc to the end.
        p[0].th = chord[0] - wrap(p[1].th - chord[0]);
        p[n - 1].th = chord[n - 2] + wrap(chord[n - 2] - p[n - 2].th);
    }
}

fn resample(p: &[Pose]) -> Vec<Pose> {
    let mut cum = vec![0.0];
    for w in p.windows(2) {
        cum.push(cum[cum.len() - 1] + arc(w[0], w[1]));
    }
    let total = cum[cum.len() - 1];
    let n = (total / DS).round().max(2.0) as usize;
    let mut j = 0;
    (0..=n)
        .map(|i| {
            let s = total * i as f64 / n as f64;
            while j + 2 < cum.len() && cum[j + 1] < s {
                j += 1;
            }
            hermite(p[j], p[j + 1], ((s - cum[j]) / (cum[j + 1] - cum[j])).clamp(0.0, 1.0))
        })
        .collect()
}

/// Round off curvature jumps, so arcs ease in and out the way real ramps do. Minimizes
/// distance from the input plus `reach`-scaled third differences, with the first and last
/// few points pinned. `reach` is in feet; transitions come out roughly four times as long.
pub fn smooth(raw: &[(f64, f64)], reach: f64) -> Vec<(f64, f64)> {
    let n = raw.len();
    if n < 12 || reach <= 0.0 {
        return raw.to_vec();
    }
    let lambda = (reach / DS).powi(6);
    const D3: [f64; 4] = [-1.0, 3.0, -3.0, 1.0];
    // Symmetric banded matrix, a[i][j] = A[i][i+j].
    let mut a = vec![[0.0f64; 4]; n];
    let mut bx = vec![0.0; n];
    let mut by = vec![0.0; n];
    for i in 0..n {
        let w = if i < 4 || i + 4 >= n { 1e4 * lambda.max(1.0) } else { 1.0 };
        a[i][0] = w;
        bx[i] = w * raw[i].0;
        by[i] = w * raw[i].1;
    }
    for i in 0..n - 3 {
        for p in 0..4 {
            for q in p..4 {
                a[i + p][q - p] += lambda * D3[p] * D3[q];
            }
        }
    }
    // Banded LDL^T.
    for i in 0..n {
        let d = a[i][0];
        for p in 1..4.min(n - i) {
            let f = a[i][p] / d;
            for q in p..4.min(n - i) {
                a[i + p][q - p] -= f * a[i][q];
            }
            bx[i + p] -= f * bx[i];
            by[i + p] -= f * by[i];
        }
    }
    for i in (0..n).rev() {
        for p in 1..4.min(n - i) {
            bx[i] -= a[i][p] * bx[i + p];
            by[i] -= a[i][p] * by[i + p];
        }
        bx[i] /= a[i][0];
        by[i] /= a[i][0];
    }
    bx.into_iter().zip(by).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arc_survives_resampling() {
        let start = Pose { x: 100.0, y: 50.0, th: 0.3 };
        let raw: Vec<_> = (0..=100).map(|i| start.drive(1.0 / 200.0, i as f64 * 4.0)).map(|p| (p.x, p.y)).collect();
        let c = Curve::from_points(&raw);
        assert!((c.len - 400.0).abs() < 0.01, "{}", c.len);
        assert!((c.min_radius() - 200.0).abs() < 1.0, "{}", c.min_radius());
        let (a, b) = (c.at(203.3), start.drive(1.0 / 200.0, 203.3));
        assert!(a.dist(b) < 0.01 && wrap(a.th - b.th).abs() < 1e-3);
    }

    #[test]
    fn smoothing_keeps_the_ends_and_the_radius() {
        let (mut p, mut raw) = (Pose::default(), Vec::new());
        for i in 0..200 {
            raw.push((p.x, p.y));
            p = p.drive(if (60..120).contains(&i) { 1.0 / 230.0 } else { 0.0 }, DS);
        }
        let s = smooth(&raw, 30.0);
        assert!((s[0].0 - raw[0].0).abs() < 1e-3 && (s[199].1 - raw[199].1).abs() < 1e-3);
        assert!(Curve::from_points(&s).min_radius() > 195.0);
    }
}
