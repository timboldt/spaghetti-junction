//! 2-D geometry. Coordinates are feet, y points down. A heading `h` is an angle with direction
//! (cos h, sin h); increasing h turns toward the traveller's RIGHT on screen.

use std::f64::consts::PI;
use std::ops::{Add, Mul, Neg, Sub};

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct V2 {
    pub x: f64,
    pub y: f64,
}

pub fn v2(x: f64, y: f64) -> V2 {
    V2 { x, y }
}

impl V2 {
    pub fn dot(self, o: V2) -> f64 {
        self.x * o.x + self.y * o.y
    }
    /// Positive when `o` lies to the right of `self` (on screen, y down).
    pub fn cross(self, o: V2) -> f64 {
        self.x * o.y - self.y * o.x
    }
    pub fn len(self) -> f64 {
        self.x.hypot(self.y)
    }
    pub fn dist(self, o: V2) -> f64 {
        (self - o).len()
    }
    pub fn norm(self) -> V2 {
        let l = self.len();
        if l < 1e-12 {
            v2(1.0, 0.0)
        } else {
            self * (1.0 / l)
        }
    }
    pub fn dir(h: f64) -> V2 {
        v2(h.cos(), h.sin())
    }
    /// Unit vector to the traveller's right when heading along `self`.
    pub fn right(self) -> V2 {
        v2(-self.y, self.x)
    }
    pub fn heading(self) -> f64 {
        self.y.atan2(self.x)
    }
}

impl Add for V2 {
    type Output = V2;
    fn add(self, o: V2) -> V2 {
        v2(self.x + o.x, self.y + o.y)
    }
}
impl Sub for V2 {
    type Output = V2;
    fn sub(self, o: V2) -> V2 {
        v2(self.x - o.x, self.y - o.y)
    }
}
impl Mul<f64> for V2 {
    type Output = V2;
    fn mul(self, k: f64) -> V2 {
        v2(self.x * k, self.y * k)
    }
}
impl Neg for V2 {
    type Output = V2;
    fn neg(self) -> V2 {
        v2(-self.x, -self.y)
    }
}

pub fn wrap_pi(a: f64) -> f64 {
    let mut a = a % (2.0 * PI);
    if a > PI {
        a -= 2.0 * PI;
    } else if a < -PI {
        a += 2.0 * PI;
    }
    a
}

pub fn mod2pi(a: f64) -> f64 {
    let r = a % (2.0 * PI);
    if r < 0.0 {
        r + 2.0 * PI
    } else {
        r
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Pose {
    pub p: V2,
    pub h: f64,
}

#[derive(Clone, Copy, Debug)]
pub enum Seg {
    Line { p0: V2, h: f64, len: f64 },
    /// Circular arc; `sweep` > 0 turns right (heading increases), < 0 turns left.
    Arc { p0: V2, h0: f64, r: f64, sweep: f64 },
}

impl Seg {
    pub fn len(&self) -> f64 {
        match *self {
            Seg::Line { len, .. } => len,
            Seg::Arc { r, sweep, .. } => r * sweep.abs(),
        }
    }

    pub fn pose_at(&self, s: f64) -> Pose {
        match *self {
            Seg::Line { p0, h, .. } => Pose { p: p0 + V2::dir(h) * s, h },
            Seg::Arc { p0, h0, r, sweep } => {
                let sg = sweep.signum();
                let phi = sg * s / r;
                let th = h0 + phi;
                let c = p0 + v2(-h0.sin(), h0.cos()) * (sg * r);
                Pose { p: c + v2(th.sin(), -th.cos()) * (sg * r), h: th }
            }
        }
    }

    fn split(&self, s: f64) -> (Seg, Seg) {
        match *self {
            Seg::Line { p0, h, len } => {
                (Seg::Line { p0, h, len: s }, Seg::Line { p0: p0 + V2::dir(h) * s, h, len: len - s })
            }
            Seg::Arc { p0, h0, r, sweep } => {
                let sg = sweep.signum();
                let a = sg * s / r;
                let mid = self.pose_at(s);
                (
                    Seg::Arc { p0, h0, r, sweep: a },
                    Seg::Arc { p0: mid.p, h0: mid.h, r, sweep: sweep - a },
                )
            }
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Path {
    pub segs: Vec<Seg>,
}

impl Path {
    pub fn new(segs: Vec<Seg>) -> Path {
        Path { segs: segs.into_iter().filter(|s| s.len() > 1e-7).collect() }
    }

    pub fn len(&self) -> f64 {
        self.segs.iter().map(|s| s.len()).sum()
    }

    pub fn pose_at(&self, s: f64) -> Pose {
        let mut rem = s.max(0.0);
        for (i, seg) in self.segs.iter().enumerate() {
            let l = seg.len();
            if rem <= l || i + 1 == self.segs.len() {
                return seg.pose_at(rem.min(l));
            }
            rem -= l;
        }
        panic!("pose_at on empty path");
    }

    pub fn start(&self) -> Pose {
        self.pose_at(0.0)
    }

    pub fn end(&self) -> Pose {
        self.pose_at(self.len())
    }

    pub fn split(&self, s: f64) -> (Path, Path) {
        let mut a = Vec::new();
        let mut b = Vec::new();
        let mut rem = s;
        for seg in &self.segs {
            let l = seg.len();
            if rem >= l {
                a.push(*seg);
                rem -= l;
            } else if rem <= 0.0 {
                b.push(*seg);
            } else {
                let (x, y) = seg.split(rem);
                a.push(x);
                b.push(y);
                rem = 0.0;
            }
        }
        (Path::new(a), Path::new(b))
    }

    pub fn reversed(&self) -> Path {
        let mut out = Vec::new();
        for seg in self.segs.iter().rev() {
            let e = seg.pose_at(seg.len());
            out.push(match *seg {
                Seg::Line { len, .. } => Seg::Line { p0: e.p, h: e.h + PI, len },
                Seg::Arc { r, sweep, .. } => Seg::Arc { p0: e.p, h0: e.h + PI, r, sweep: -sweep },
            });
        }
        Path { segs: out }
    }

    /// Parallel curve `d` feet to the right of travel (negative = left). None if an arc collapses.
    pub fn offset(&self, d: f64) -> Option<Path> {
        let mut out = Vec::new();
        for seg in &self.segs {
            match *seg {
                Seg::Line { p0, h, len } => {
                    out.push(Seg::Line { p0: p0 + V2::dir(h).right() * d, h, len })
                }
                Seg::Arc { p0, h0, r, sweep } => {
                    let nr = r - sweep.signum() * d;
                    if nr < 20.0 {
                        return None;
                    }
                    out.push(Seg::Arc { p0: p0 + V2::dir(h0).right() * d, h0, r: nr, sweep });
                }
            }
        }
        Some(Path { segs: out })
    }

    /// Minimum arc radius in the path (infinity for a straight path).
    pub fn min_radius(&self) -> f64 {
        self.segs
            .iter()
            .filter_map(|s| if let Seg::Arc { r, .. } = *s { Some(r) } else { None })
            .fold(f64::INFINITY, f64::min)
    }

    /// Uniform samples with spacing at most `max_step` (and at least half of it unless short).
    pub fn sample(&self, max_step: f64) -> Vec<Pose> {
        let total = self.len();
        let n = ((total / max_step).ceil() as usize).max(1);
        (0..=n).map(|i| self.pose_at(total * i as f64 / n as f64)).collect()
    }
}

/// Intersection of segments (a0,a1) and (b0,b1); returns (point, ta, tb) with t in [0,1].
pub fn seg_intersect(a0: V2, a1: V2, b0: V2, b1: V2) -> Option<(V2, f64, f64)> {
    let r = a1 - a0;
    let s = b1 - b0;
    let denom = r.cross(s);
    if denom.abs() < 1e-12 {
        return None;
    }
    let q = b0 - a0;
    let t = q.cross(s) / denom;
    let u = q.cross(r) / denom;
    if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) {
        Some((a0 + r * t, t, u))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arc_turns_right_on_screen() {
        let seg = Seg::Arc { p0: v2(0.0, 0.0), h0: 0.0, r: 100.0, sweep: PI / 2.0 };
        let e = seg.pose_at(seg.len());
        assert!((e.p.x - 100.0).abs() < 1e-9 && (e.p.y - 100.0).abs() < 1e-9);
        assert!((e.h - PI / 2.0).abs() < 1e-9);
    }

    #[test]
    fn split_and_reverse_roundtrip() {
        let path = Path::new(vec![
            Seg::Line { p0: v2(0.0, 0.0), h: 0.3, len: 200.0 },
            Seg::Arc { p0: v2(200.0 * 0.3f64.cos(), 200.0 * 0.3f64.sin()), h0: 0.3, r: 150.0, sweep: -1.2 },
        ]);
        let (a, b) = path.split(250.0);
        assert!((a.len() + b.len() - path.len()).abs() < 1e-9);
        assert!(a.end().p.dist(b.start().p) < 1e-9);
        let r = path.reversed();
        assert!(r.start().p.dist(path.end().p) < 1e-9);
        assert!(r.end().p.dist(path.start().p) < 1e-9);
        let mid = path.pose_at(300.0);
        let rm = r.pose_at(path.len() - 300.0);
        assert!(mid.p.dist(rm.p) < 1e-9);
    }

    #[test]
    fn offset_is_parallel() {
        let path = Path::new(vec![Seg::Arc { p0: v2(0.0, 0.0), h0: 0.0, r: 300.0, sweep: 1.0 }]);
        let off = path.offset(30.0).unwrap();
        let p = path.pose_at(100.0);
        let q = off.pose_at(off.len() * 100.0 / path.len());
        let d = (q.p - p.p).len();
        assert!((d - 30.0).abs() < 1e-6);
    }
}
