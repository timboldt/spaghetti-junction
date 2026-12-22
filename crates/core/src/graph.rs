//! The interchange as a flat graph: what connects to what, with no geometry.

use std::collections::BTreeSet;

pub type NodeId = usize;
pub type EdgeId = usize;

/// Which side a branch attaches to, looking along travel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    L,
    R,
}

impl Side {
    /// +1 for right, -1 for left (the sign of a right-hand offset).
    pub fn sign(self) -> f64 {
        match self {
            Side::L => -1.0,
            Side::R => 1.0,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Side::L => "L",
            Side::R => "R",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeKind {
    Source(usize),
    Sink(usize),
    Diverge(Side),
    Merge(Side),
}

#[derive(Clone, Copy, Debug)]
pub struct Edge {
    pub from: NodeId,
    pub to: NodeId,
    pub branch_at_from: bool,
    pub branch_at_to: bool,
}

/// An origin -> destination trip between roads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Movement {
    pub from: usize,
    pub to: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Graph {
    pub nodes: Vec<NodeKind>,
    pub edges: Vec<Edge>,
    pub movements: Vec<Movement>,
}

pub fn all_movements(roads: usize) -> Vec<Movement> {
    (0..roads)
        .flat_map(|from| (0..roads).filter(move |&to| to != from).map(move |to| Movement { from, to }))
        .collect()
}

impl Graph {
    pub fn node(&mut self, kind: NodeKind) -> NodeId {
        self.nodes.push(kind);
        self.nodes.len() - 1
    }

    pub fn edge(&mut self, from: NodeId, to: NodeId, branch_at_from: bool, branch_at_to: bool) -> EdgeId {
        self.edges.push(Edge { from, to, branch_at_from, branch_at_to });
        self.edges.len() - 1
    }

    /// (out-edges, in-edges) per node.
    pub fn adjacency(&self) -> (Vec<Vec<EdgeId>>, Vec<Vec<EdgeId>>) {
        let mut out = vec![Vec::new(); self.nodes.len()];
        let mut inn = vec![Vec::new(); self.nodes.len()];
        for (i, e) in self.edges.iter().enumerate() {
            out[e.from].push(i);
            inn[e.to].push(i);
        }
        (out, inn)
    }

    /// Topological order of nodes, or None if there is a directed cycle.
    pub fn topo_order(&self) -> Option<Vec<NodeId>> {
        let (out, inn) = self.adjacency();
        let mut deg: Vec<usize> = inn.iter().map(Vec::len).collect();
        let mut queue: Vec<NodeId> = (0..self.nodes.len()).filter(|&n| deg[n] == 0).collect();
        let mut order = Vec::new();
        while let Some(v) = queue.pop() {
            order.push(v);
            for &e in &out[v] {
                let w = self.edges[e].to;
                deg[w] -= 1;
                if deg[w] == 0 {
                    queue.push(w);
                }
            }
        }
        (order.len() == self.nodes.len()).then_some(order)
    }

    /// Per movement: the number of distinct paths, and the path itself when it is unique.
    pub fn movement_paths(&self, order: &[NodeId]) -> Vec<(u64, Option<Vec<EdgeId>>)> {
        let (out, _) = self.adjacency();
        let find = |k: NodeKind| self.nodes.iter().position(|&n| n == k);
        self.movements
            .iter()
            .map(|m| {
                let (Some(src), Some(dst)) = (find(NodeKind::Source(m.from)), find(NodeKind::Sink(m.to))) else {
                    return (0, None);
                };
                let mut ways = vec![0u64; self.nodes.len()];
                ways[dst] = 1;
                for &v in order.iter().rev() {
                    if v != dst {
                        ways[v] = out[v].iter().fold(0u64, |s, &e| s.saturating_add(ways[self.edges[e].to]));
                    }
                }
                if ways[src] != 1 {
                    return (ways[src], None);
                }
                let mut path = Vec::new();
                let mut v = src;
                while v != dst {
                    let e = *out[v].iter().find(|&&e| ways[self.edges[e].to] > 0).unwrap();
                    path.push(e);
                    v = self.edges[e].to;
                }
                (1, Some(path))
            })
            .collect()
    }
}

#[derive(Clone, Debug)]
pub struct RunEvent {
    pub node: NodeId,
    pub merge: bool,
    pub side: Side,
    /// Diverge: the out-edge leaving the run. Merge: the in-edge joining it.
    pub branch: EdgeId,
}

/// A maximal shared carriageway: edges linked through the "continue" direction.
#[derive(Clone, Debug, Default)]
pub struct Run {
    pub edges: Vec<EdgeId>,
    pub events: Vec<RunEvent>,
}

/// Split the graph into carriageway runs. Assumes the degree rules already hold.
pub fn extract_runs(g: &Graph) -> Vec<Run> {
    let (out, inn) = g.adjacency();
    let mut runs = Vec::new();
    for (start, e) in g.edges.iter().enumerate() {
        let starts = match g.nodes[e.from] {
            NodeKind::Source(_) => true,
            NodeKind::Diverge(_) => e.branch_at_from,
            _ => false,
        };
        if !starts {
            continue;
        }
        let mut run = Run::default();
        let mut cur = Some(start);
        while let Some(eid) = cur {
            run.edges.push(eid);
            let v = g.edges[eid].to;
            cur = match g.nodes[v] {
                NodeKind::Diverge(side) => {
                    let branch = *out[v].iter().find(|&&o| g.edges[o].branch_at_from).unwrap();
                    run.events.push(RunEvent { node: v, merge: false, side, branch });
                    out[v].iter().copied().find(|&o| !g.edges[o].branch_at_from)
                }
                NodeKind::Merge(side) if !g.edges[eid].branch_at_to => {
                    let branch = *inn[v].iter().find(|&&i| g.edges[i].branch_at_to).unwrap();
                    run.events.push(RunEvent { node: v, merge: true, side, branch });
                    Some(out[v][0])
                }
                _ => None,
            };
        }
        runs.push(run);
    }
    runs
}

/// Per edge: which movements drive on it.
pub fn movements_per_edge(g: &Graph, paths: &[(u64, Option<Vec<EdgeId>>)]) -> Vec<BTreeSet<usize>> {
    let mut per = vec![BTreeSet::new(); g.edges.len()];
    for (m, (_, path)) in paths.iter().enumerate() {
        for &e in path.iter().flatten() {
            per[e].insert(m);
        }
    }
    per
}
