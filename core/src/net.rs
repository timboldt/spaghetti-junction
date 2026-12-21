//! The growing road network: nodes, edges with exact geometry, and the movements each edge carries.

use crate::geom::*;
use crate::graph::*;

pub const LANE: f64 = 12.0;

#[derive(Clone, Debug)]
pub struct Road {
    /// Centerline point on the page boundary.
    pub anchor: V2,
    /// Unit vector pointing into the page.
    pub dir: V2,
    /// Offset of each carriageway from the centerline.
    pub off: f64,
}

#[derive(Clone, Debug)]
pub struct NodeRec {
    pub kind: NodeKind,
    pub road: Option<usize>,
    pub side: Option<Side>,
    pub pos: V2,
}

#[derive(Clone, Debug)]
pub struct EdgeRec {
    pub from: usize,
    pub to: usize,
    pub bf: bool,
    pub bt: bool,
    pub path: Path,
    pub dense: Vec<V2>,
    pub len: f64,
    pub z: usize,
    pub moves: Vec<(usize, usize)>,
    pub spine: bool,
}

pub const DENSE_STEP: f64 = 6.0;

impl EdgeRec {
    pub fn refresh(&mut self) {
        self.len = self.path.len();
        self.dense = self.path.sample(DENSE_STEP).into_iter().map(|p| p.p).collect();
    }
    /// Arc length of dense vertex `i`.
    pub fn s_at(&self, i: usize) -> f64 {
        self.len * i as f64 / (self.dense.len() - 1) as f64
    }
    pub fn single_origin(&self) -> Option<usize> {
        let f = self.moves.first()?.0;
        if self.moves.iter().all(|m| m.0 == f) {
            Some(f)
        } else {
            None
        }
    }
    pub fn single_dest(&self) -> Option<usize> {
        let f = self.moves.first()?.1;
        if self.moves.iter().all(|m| m.1 == f) {
            Some(f)
        } else {
            None
        }
    }
}

#[derive(Clone, Debug)]
pub struct Net {
    pub n: usize,
    pub half: f64,
    pub roads: Vec<Road>,
    pub nodes: Vec<NodeRec>,
    pub edges: Vec<EdgeRec>,
    pub routed: Vec<(usize, usize)>,
    pub z_next: usize,
}

impl Net {
    pub fn new(n: usize, half: f64, roads: Vec<Road>) -> Net {
        let mut nodes = Vec::new();
        for (i, r) in roads.iter().enumerate() {
            nodes.push(NodeRec {
                kind: NodeKind::Source,
                road: Some(i),
                side: None,
                pos: r.anchor + r.dir.right() * r.off,
            });
        }
        for (i, r) in roads.iter().enumerate() {
            nodes.push(NodeRec {
                kind: NodeKind::Sink,
                road: Some(i),
                side: None,
                pos: r.anchor - r.dir.right() * r.off,
            });
        }
        Net { n, half, roads, nodes, edges: Vec::new(), routed: Vec::new(), z_next: 0 }
    }

    pub fn source(&self, road: usize) -> usize {
        road
    }
    pub fn sink(&self, road: usize) -> usize {
        self.n + road
    }

    pub fn add_edge(&mut self, from: usize, to: usize, bf: bool, bt: bool, path: Path, spine: bool) -> usize {
        let z = self.z_next;
        self.z_next += 1;
        let mut e = EdgeRec { from, to, bf, bt, path, dense: vec![], len: 0.0, z, moves: vec![], spine };
        e.refresh();
        self.edges.push(e);
        self.edges.len() - 1
    }

    /// Split edge `id` at arc length `s` with a new node; returns the node id.
    /// The existing id keeps the upstream half; a new edge holds the downstream half.
    pub fn split_edge(&mut self, id: usize, s: f64, kind: NodeKind, side: Side) -> usize {
        let (pa, pb) = self.edges[id].path.split(s);
        let pos = pa.end().p;
        let node = self.nodes.len();
        self.nodes.push(NodeRec { kind, road: None, side: Some(side), pos });
        let old = self.edges[id].clone();
        {
            let e = &mut self.edges[id];
            e.to = node;
            e.bt = false;
            e.path = pa;
            e.refresh();
        }
        let mut e2 = old;
        e2.from = node;
        e2.bf = false;
        e2.path = pb;
        e2.refresh();
        self.edges.push(e2);
        node
    }

    pub fn graph(&self) -> Graph {
        Graph {
            nodes: self
                .nodes
                .iter()
                .enumerate()
                .map(|(id, n)| GNode { id, kind: n.kind, road: n.road, side: n.side })
                .collect(),
            edges: self
                .edges
                .iter()
                .enumerate()
                .map(|(id, e)| GEdge { id, from: e.from, to: e.to, branch_at_from: e.bf, branch_at_to: e.bt })
                .collect(),
            movements: self
                .routed
                .iter()
                .enumerate()
                .map(|(id, &(from, to))| Movement { id, from, to })
                .collect(),
        }
    }

    /// Recompute which movements each edge carries (from unique paths).
    pub fn recompute_moves(&mut self) -> Result<(), String> {
        let g = self.graph();
        let adj = adjacency(&g);
        let order = topo_order(&g, &adj).ok_or("cycle in network")?;
        let mp = movement_paths(&g, &adj, &order);
        let per = movements_per_edge(&g, &mp.paths);
        for (ei, e) in self.edges.iter_mut().enumerate() {
            e.moves = per[ei].iter().map(|&m| self.routed[m]).collect();
        }
        Ok(())
    }
}

/// Lanes for an edge carrying `flow` movements.
pub fn lanes_for(flow: usize, spine: bool) -> usize {
    let l = match flow {
        0 | 1 => 1,
        2 | 3 => 2,
        4..=6 => 3,
        _ => 4,
    };
    if spine {
        l.max(2)
    } else {
        l
    }
}
