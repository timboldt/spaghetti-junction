//! The growing road network: carriageway edges with dense centerline polylines.

use crate::geom::*;
use crate::graph::Side;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NKind {
    Source(usize),
    Sink(usize),
    Diverge(Side),
    Merge(Side),
    /// Temporary loose end of a road stub that has not been connected yet.
    FreeEnd,
}

#[derive(Clone, Debug)]
pub struct NNode {
    pub kind: NKind,
    pub pos: P,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdgeKind {
    /// Carriageway of a through freeway.
    Trunk,
    /// Carriageway of a road with no through partner (ends in a T or Y).
    Stub,
    Ramp,
}

/// Rendering hint: this end of the edge runs parallel beside its parent carriageway
/// (an auxiliary lane) before peeling away (diverge) or after joining (merge).
#[derive(Clone, Copy, Debug)]
pub struct Taper {
    /// Side of this edge on which the parent carriageway lies.
    pub parent_side: Side,
    /// Length of the parallel run, measured from this end.
    pub len: f64,
    /// Lateral distance from this edge's centerline to the parent's pavement edge.
    pub gap: f64,
}

#[derive(Clone, Debug)]
pub struct NEdge {
    pub from: usize,
    pub to: usize,
    pub pts: Vec<P>,
    pub lanes: u8,
    pub kind: EdgeKind,
    /// Movements (origin road, destination road) carried, sorted.
    pub movs: Vec<(usize, usize)>,
    pub branch_from: bool,
    pub branch_to: bool,
    /// Creation order of the road piece this edge belongs to (draw order, bridges).
    pub group: usize,
    pub alive: bool,
    pub taper_start: Option<Taper>,
    pub taper_end: Option<Taper>,
    /// Through carriageways: arc length of this piece's start along the whole carriageway,
    /// and of the carriageway's point nearest the page center.
    pub s0: f64,
    pub s_center: Option<f64>,
}

impl NEdge {
    pub fn width(&self) -> f64 {
        LANE * self.lanes as f64
    }
    pub fn len(&self) -> f64 {
        poly_len(&self.pts)
    }
}

pub const LANE: f64 = 12.0;

#[derive(Clone, Debug)]
pub struct Road {
    pub index: usize,
    /// Where the road axis meets the page edge.
    pub anchor: P,
    /// Unit vector pointing into the page.
    pub dir: P,
    pub label: char,
}

#[derive(Clone, Debug)]
pub struct Network {
    pub size: f64,
    pub roads: Vec<Road>,
    pub nodes: Vec<NNode>,
    pub edges: Vec<NEdge>,
    pub next_group: usize,
    /// Through pairs (a, b) and the odd road out, if any.
    pub pairs: Vec<(usize, usize)>,
    pub odd: Vec<usize>,
}

impl Network {
    pub fn add_node(&mut self, kind: NKind, pos: P) -> usize {
        self.nodes.push(NNode { kind, pos });
        self.nodes.len() - 1
    }

    pub fn add_edge(&mut self, e: NEdge) -> usize {
        self.edges.push(e);
        self.edges.len() - 1
    }

    pub fn new_group(&mut self) -> usize {
        self.next_group += 1;
        self.next_group - 1
    }

    pub fn alive_edges(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.edges.len()).filter(|&i| self.edges[i].alive)
    }

    pub fn out_edges(&self, n: usize) -> Vec<usize> {
        self.alive_edges().filter(|&e| self.edges[e].from == n).collect()
    }

    pub fn in_edges(&self, n: usize) -> Vec<usize> {
        self.alive_edges().filter(|&e| self.edges[e].to == n).collect()
    }

    /// Split edge `e` at arc length `s`, inserting a node of `kind`. Returns
    /// (node, upstream edge, downstream edge); the upstream piece keeps index `e`.
    pub fn split_edge(&mut self, e: usize, s: f64, kind: NKind) -> (usize, usize, usize) {
        let old = self.edges[e].clone();
        let cum = cum_len(&old.pts);
        let total = *cum.last().unwrap();
        let at = pose_at(&old.pts, &cum, s).pos;
        let node = self.add_node(kind, at);
        let up_pts = sub_poly(&old.pts, &cum, 0.0, s);
        let down_pts = sub_poly(&old.pts, &cum, s, total);
        let down = NEdge {
            from: node,
            pts: down_pts,
            branch_from: false,
            taper_start: None,
            s0: old.s0 + s,
            ..old.clone()
        };
        {
            let up = &mut self.edges[e];
            up.to = node;
            up.pts = up_pts;
            up.branch_to = false;
            up.taper_end = None;
        }
        let d = self.add_edge(down);
        (node, e, d)
    }
}
