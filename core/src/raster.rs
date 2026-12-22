//! Fast answers to "may a ramp heading this way be here?".
//!
//! Every pavement sample stamps a disk into a fine grid, filed under its heading (lines, so
//! modulo a half turn). A query only has to look at one cell.

use crate::geom::V;
use std::f64::consts::PI;

pub const BINS: usize = 18;
const ALL: u32 = (1 << BINS) - 1;

struct Layer {
    cell: f64,
    n: usize,
    counts: Vec<[u8; BINS]>,
    mask: Vec<u32>,
}

impl Layer {
    fn new(size: f64, cell: f64) -> Layer {
        let n = (size / cell) as usize + 1;
        Layer { cell, n, counts: vec![[0; BINS]; n * n], mask: vec![0; n * n] }
    }

    fn at(&self, p: V) -> u32 {
        let (x, y) = ((p.x / self.cell) as isize, (p.y / self.cell) as isize);
        if x < 0 || y < 0 || x >= self.n as isize || y >= self.n as isize {
            return 0;
        }
        self.mask[y as usize * self.n + x as usize]
    }

    fn stamp(&mut self, p: V, bin: usize, radius: f64, add: bool) {
        let c = self.cell;
        let lo = |v: f64| (((v - radius) / c).floor().max(0.0)) as usize;
        let hi = |v: f64, n: usize| (((v + radius) / c).floor().max(0.0) as usize).min(n - 1);
        for y in lo(p.y)..=hi(p.y, self.n) {
            let dy = (y as f64 + 0.5) * c - p.y;
            for x in lo(p.x)..=hi(p.x, self.n) {
                let dx = (x as f64 + 0.5) * c - p.x;
                if dx * dx + dy * dy > radius * radius {
                    continue;
                }
                let k = y * self.n + x;
                let count = &mut self.counts[k][bin];
                *count = if add { count.saturating_add(1) } else { count.saturating_sub(1) };
                if *count == 0 {
                    self.mask[k] &= !(1 << bin);
                } else {
                    self.mask[k] |= 1 << bin;
                }
            }
        }
    }
}

pub fn bin(heading: f64) -> usize {
    ((heading.rem_euclid(PI) / PI * BINS as f64) as usize).min(BINS - 1)
}

/// Bins within `spread` bins of `b`.
fn around(b: usize, spread: usize) -> u32 {
    let mut m = 0;
    for d in 0..=2 * spread {
        m |= 1 << ((b + BINS + d - spread) % BINS);
    }
    m & ALL
}

pub struct Raster {
    /// Pavement clearance.
    near: Layer,
    /// A wider band beside pavement, where running alongside is welcome.
    halo: Layer,
    /// Surroundings of diverges and merges.
    nodes: Layer,
    forbid: [u32; BINS],
    beside: [u32; BINS],
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Spot {
    Open,
    /// Passing over or under pavement at a fair angle.
    Crossing,
    Blocked,
}

impl Raster {
    pub fn new(size: f64) -> Raster {
        let mut forbid = [0; BINS];
        let mut beside = [0; BINS];
        for b in 0..BINS {
            forbid[b] = around(b, 3);
            beside[b] = around(b, 1);
        }
        Raster { near: Layer::new(size, 10.0), halo: Layer::new(size, 40.0), nodes: Layer::new(size, 20.0), forbid, beside }
    }

    pub fn path(&mut self, pts: &[V], hdg: &[f64], freeway: bool, add: bool) {
        let (clear, wide) = if freeway { (48.0, 150.0) } else { (38.0, 110.0) };
        for (&p, &h) in pts.iter().zip(hdg) {
            self.near.stamp(p, bin(h), clear, add);
        }
        for i in (0..pts.len()).step_by(3) {
            self.halo.stamp(pts[i], bin(hdg[i]), wide, add);
        }
    }

    pub fn node(&mut self, p: V, add: bool) {
        self.nodes.stamp(p, 0, 110.0, add);
    }

    pub fn spot(&self, p: V, heading: f64) -> Spot {
        let m = self.near.at(p);
        if m == 0 {
            Spot::Open
        } else if m & self.forbid[bin(heading)] != 0 || self.nodes.at(p) != 0 {
            Spot::Blocked
        } else {
            Spot::Crossing
        }
    }

    /// How many distinct headings of pavement pass close by.
    pub fn crowding(&self, p: V) -> usize {
        self.halo.at(p).count_ones() as usize
    }

    pub fn alongside(&self, p: V, heading: f64) -> bool {
        self.halo.at(p) & self.beside[bin(heading)] != 0
    }
}
