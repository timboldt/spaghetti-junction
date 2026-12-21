//! Vectors, polylines and arc-straight-arc (Dubins) paths.
//! Coordinates are feet with y down, so increasing heading is a right turn.

use std::f64::consts::{PI, TAU};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V {
    pub x: f64,
    pub y: f64,
}

impl V {
    pub fn new(x: f64, y: f64) -> V {
        V { x, y }
    }
    pub fn dir(heading: f64) -> V {
        V::new(heading.cos(), heading.sin())
    }
    /// Unit vector to the right of travel.
    pub fn right(heading: f64) -> V {
        V::new(-heading.sin(), heading.cos())
    }
    pub fn add(self, o: V) -> V {
        V::new(self.x + o.x, self.y + o.y)
    }
    pub fn sub(self, o: V) -> V {
        V::new(self.x - o.x, self.y - o.y)
    }
    pub fn mul(self, k: f64) -> V {
        V::new(self.x * k, self.y * k)
    }
    pub fn len(self) -> f64 {
        self.x.hypot(self.y)
    }
    pub fn dist(self, o: V) -> f64 {
        self.sub(o).len()
    }
    pub fn angle(self) -> f64 {
        self.y.atan2(self.x)
    }
}

/// Absolute difference between two headings, in [0, π].
pub fn heading_diff(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(TAU);
    d.min(TAU - d)
}

#[derive(Clone, Copy, Debug)]
pub struct Pose {
    pub p: V,
    pub h: f64,
}

/// Arc, straight, arc. `s0`/`s1` are turn directions (+1 right, -1 left).
#[derive(Clone, Copy, Debug)]
pub struct Csc {
    pub s0: f64,
    pub s1: f64,
    pub r0: f64,
    pub r1: f64,
    pub turn0: f64,
    pub straight: f64,
    pub turn1: f64,
}

impl Csc {
    pub fn solve(a: Pose, b: Pose, s0: f64, s1: f64, r0: f64, r1: f64) -> Option<Csc> {
        let c0 = a.p.add(V::right(a.h).mul(s0 * r0));
        let c1 = b.p.add(V::right(b.h).mul(s1 * r1));
        let d = c1.sub(c0);
        let k = s1 * r1 - s0 * r0;
        let q = d.x * d.x + d.y * d.y - k * k;
        if q < 0.0 {
            return None;
        }
        let straight = q.sqrt();
        let phi = d.angle() - k.atan2(straight);
        let wrap = |t: f64| {
            let t = t.rem_euclid(TAU);
            // Only rounding noise: dropping a real turn would leave a jog in the path.
            if t > TAU - 1e-7 {
                0.0
            } else {
                t
            }
        };
        Some(Csc { s0, s1, r0, r1, turn0: wrap(s0 * (phi - a.h)), straight, turn1: wrap(s1 * (b.h - phi)) })
    }

    pub fn length(&self) -> f64 {
        self.r0 * self.turn0 + self.straight + self.r1 * self.turn1
    }

    /// Appends samples (about every 5 ft) after the start pose, which is not repeated.
    pub fn sample(&self, a: Pose, out: &mut Vec<V>) {
        let mut pose = a;
        for (len, curv) in [
            (self.r0 * self.turn0, self.s0 / self.r0),
            (self.straight, 0.0),
            (self.r1 * self.turn1, self.s1 / self.r1),
        ] {
            if len < 1e-6 {
                continue;
            }
            let n = (len / 5.0).ceil() as usize;
            let at = |s: f64| {
                if curv == 0.0 {
                    Pose { p: pose.p.add(V::dir(pose.h).mul(s)), h: pose.h }
                } else {
                    let h = pose.h + curv * s;
                    let p = pose.p.add(V::new(h.sin() - pose.h.sin(), pose.h.cos() - h.cos()).mul(1.0 / curv));
                    Pose { p, h }
                }
            };
            for i in 1..=n {
                out.push(at(len * i as f64 / n as f64).p);
            }
            pose = at(len);
        }
    }
}

/// Resample to equal arc-length steps as close to `step` as possible, keeping both ends.
pub fn resample(pts: &[V], step: f64) -> Vec<V> {
    let total: f64 = pts.windows(2).map(|w| w[0].dist(w[1])).sum();
    let n = ((total / step).round() as usize).max(1);
    let ds = total / n as f64;
    let mut out = Vec::with_capacity(n + 1);
    out.push(pts[0]);
    let mut acc = 0.0;
    let mut i = 0;
    for k in 1..n {
        let target = ds * k as f64;
        while i + 2 < pts.len() && acc + pts[i].dist(pts[i + 1]) < target {
            acc += pts[i].dist(pts[i + 1]);
            i += 1;
        }
        let seg = pts[i].dist(pts[i + 1]).max(1e-9);
        out.push(pts[i].add(pts[i + 1].sub(pts[i]).mul(((target - acc) / seg).clamp(0.0, 1.0))));
    }
    out.push(pts[pts.len() - 1]);
    out
}

/// Heading of the polyline at vertex i (central difference).
pub fn heading_at(pts: &[V], i: usize) -> f64 {
    let a = pts[i.saturating_sub(1)];
    let b = pts[(i + 1).min(pts.len() - 1)];
    b.sub(a).angle()
}

/// Intersection of segments ab and cd, as parameters along each.
pub fn segment_hit(a: V, b: V, c: V, d: V) -> Option<(f64, f64)> {
    let r = b.sub(a);
    let s = d.sub(c);
    let den = r.x * s.y - r.y * s.x;
    if den.abs() < 1e-12 {
        return None;
    }
    let q = c.sub(a);
    let t = (q.x * s.y - q.y * s.x) / den;
    let u = (q.x * r.y - q.y * r.x) / den;
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then_some((t, u))
}

/// Angle between two lines with the given headings, in [0, π/2].
pub fn line_angle(a: f64, b: f64) -> f64 {
    let d = heading_diff(a, b);
    d.min(PI - d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csc_reaches_the_goal_pose() {
        let a = Pose { p: V::new(0.0, 0.0), h: 0.3 };
        let b = Pose { p: V::new(900.0, 700.0), h: 2.1 };
        for s0 in [-1.0, 1.0] {
            for s1 in [-1.0, 1.0] {
                let c = Csc::solve(a, b, s0, s1, 250.0, 400.0).unwrap();
                let mut pts = vec![a.p];
                c.sample(a, &mut pts);
                assert!(pts.last().unwrap().dist(b.p) < 1e-6);
                assert!(heading_diff(heading_at(&pts, pts.len() - 1), b.h) < 0.02);
            }
        }
    }

    #[test]
    fn resample_keeps_ends_and_spacing() {
        let out = resample(&[V::new(0.0, 0.0), V::new(103.0, 0.0)], 10.0);
        assert_eq!(out.len(), 11);
        assert!(out.windows(2).all(|w| (w[0].dist(w[1]) - 10.3).abs() < 1e-9));
    }
}
