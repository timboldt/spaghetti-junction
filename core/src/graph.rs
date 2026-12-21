//! Abstract interchange graph: sources, sinks, binary diverges and merges.

use std::fmt;

pub type NodeId = usize;
pub type EdgeId = usize;

/// Which side of a carriageway a branch attaches to, looking along travel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Side {
    L,
    R,
}

impl Side {
    pub fn sign(self) -> f64 {
        match self {
            Side::L => -1.0,
            Side::R => 1.0,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Side::L => "L",
            Side::R => "R",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeKind {
    Source,
    Sink,
    Diverge,
    Merge,
}

impl NodeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            NodeKind::Source => "source",
            NodeKind::Sink => "sink",
            NodeKind::Diverge => "diverge",
            NodeKind::Merge => "merge",
        }
    }
}

#[derive(Clone, Debug)]
pub struct GNode {
    pub id: NodeId,
    pub kind: NodeKind,
    /// source/sink: owning road index.
    pub road: Option<usize>,
    /// diverge: side its branch leaves; merge: side its branch joins.
    pub side: Option<Side>,
}

#[derive(Clone, Debug, Default)]
pub struct GEdge {
    pub id: EdgeId,
    pub from: NodeId,
    pub to: NodeId,
    /// This edge is the branch leaving its `from` diverge.
    pub branch_at_from: bool,
    /// This edge is the branch joining its `to` merge.
    pub branch_at_to: bool,
}

/// An origin -> destination traffic movement between roads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Movement {
    pub id: usize,
    pub from: usize,
    pub to: usize,
}

impl fmt::Display for Movement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}->{}", self.from, self.to)
    }
}

#[derive(Clone, Debug, Default)]
pub struct InterchangeGraph {
    pub nodes: Vec<GNode>,
    pub edges: Vec<GEdge>,
    pub movements: Vec<Movement>,
}

/// Every ordered pair of distinct roads.
pub fn all_movements(n: usize) -> Vec<Movement> {
    let mut v = Vec::new();
    for from in 0..n {
        for to in 0..n {
            if from != to {
                v.push(Movement { id: v.len(), from, to });
            }
        }
    }
    v
}

/// Incremental construction of an interchange graph.
#[derive(Default)]
pub struct GraphBuilder {
    pub nodes: Vec<GNode>,
    pub edges: Vec<GEdge>,
}

impl GraphBuilder {
    pub fn new() -> Self {
        Self::default()
    }
    fn add_node(&mut self, kind: NodeKind, road: Option<usize>, side: Option<Side>) -> NodeId {
        let id = self.nodes.len();
        self.nodes.push(GNode { id, kind, road, side });
        id
    }
    pub fn source(&mut self, road: usize) -> NodeId {
        self.add_node(NodeKind::Source, Some(road), None)
    }
    pub fn sink(&mut self, road: usize) -> NodeId {
        self.add_node(NodeKind::Sink, Some(road), None)
    }
    pub fn diverge(&mut self, side: Side) -> NodeId {
        self.add_node(NodeKind::Diverge, None, Some(side))
    }
    pub fn merge(&mut self, side: Side) -> NodeId {
        self.add_node(NodeKind::Merge, None, Some(side))
    }
    pub fn edge(&mut self, from: NodeId, to: NodeId) -> EdgeId {
        self.edge_with(from, to, false, false)
    }
    pub fn edge_with(&mut self, from: NodeId, to: NodeId, branch_at_from: bool, branch_at_to: bool) -> EdgeId {
        let id = self.edges.len();
        self.edges.push(GEdge { id, from, to, branch_at_from, branch_at_to });
        id
    }
    pub fn build(self, movements: Vec<Movement>) -> InterchangeGraph {
        InterchangeGraph { nodes: self.nodes, edges: self.edges, movements }
    }
}

pub struct Adjacency {
    pub out_edges: Vec<Vec<EdgeId>>,
    pub in_edges: Vec<Vec<EdgeId>>,
}

pub fn adjacency(g: &InterchangeGraph) -> Adjacency {
    let mut out_edges = vec![Vec::new(); g.nodes.len()];
    let mut in_edges = vec![Vec::new(); g.nodes.len()];
    for e in &g.edges {
        out_edges[e.from].push(e.id);
        in_edges[e.to].push(e.id);
    }
    Adjacency { out_edges, in_edges }
}

/// Kahn topological order of nodes, or None if the graph has a directed cycle.
pub fn topo_order(g: &InterchangeGraph, adj: &Adjacency) -> Option<Vec<NodeId>> {
    let mut in_deg: Vec<usize> = (0..g.nodes.len()).map(|n| adj.in_edges[n].len()).collect();
    let mut queue: Vec<NodeId> = (0..g.nodes.len()).filter(|&n| in_deg[n] == 0).collect();
    let mut order = Vec::with_capacity(g.nodes.len());
    while let Some(v) = queue.pop() {
        order.push(v);
        for &eid in &adj.out_edges[v] {
            let w = g.edges[eid].to;
            in_deg[w] -= 1;
            if in_deg[w] == 0 {
                queue.push(w);
            }
        }
    }
    if order.len() == g.nodes.len() {
        Some(order)
    } else {
        None
    }
}

pub struct MovementPaths {
    /// Per movement id: edge path source -> sink, or None when 0 or >1 paths exist.
    pub paths: Vec<Option<Vec<EdgeId>>>,
    /// Per movement id: number of distinct directed paths (capped).
    pub counts: Vec<u64>,
}

/// For each movement, count directed paths and extract the path when unique.
pub fn movement_paths(g: &InterchangeGraph, adj: &Adjacency, order: &[NodeId]) -> MovementPaths {
    const CAP: u64 = 1_000_000;
    let mut sources = vec![None; 0];
    let mut sinks = vec![None; 0];
    for n in &g.nodes {
        if let Some(r) = n.road {
            let slot = match n.kind {
                NodeKind::Source => &mut sources,
                NodeKind::Sink => &mut sinks,
                _ => continue,
            };
            if slot.len() <= r {
                slot.resize(r + 1, None);
            }
            slot[r] = Some(n.id);
        }
    }
    let max_id = g.movements.iter().map(|m| m.id + 1).max().unwrap_or(0);
    let mut paths = vec![None; max_id];
    let mut counts = vec![0u64; max_id];
    for m in &g.movements {
        let src = sources.get(m.from).copied().flatten();
        let dst = sinks.get(m.to).copied().flatten();
        let (Some(src), Some(dst)) = (src, dst) else { continue };
        let mut ways = vec![0u64; g.nodes.len()];
        ways[dst] = 1;
        for &v in order.iter().rev() {
            if v == dst {
                continue;
            }
            let mut sum = 0u64;
            for &eid in &adj.out_edges[v] {
                sum = (sum + ways[g.edges[eid].to]).min(CAP);
            }
            ways[v] = sum;
        }
        counts[m.id] = ways[src];
        if ways[src] != 1 {
            continue;
        }
        let mut path = Vec::new();
        let mut v = src;
        while v != dst {
            let eid = *adj.out_edges[v].iter().find(|&&e| ways[g.edges[e].to] > 0).unwrap();
            path.push(eid);
            v = g.edges[eid].to;
        }
        paths[m.id] = Some(path);
    }
    MovementPaths { paths, counts }
}

/// Per edge id: sorted movement ids whose unique path uses that edge.
pub fn movements_per_edge(g: &InterchangeGraph, paths: &[Option<Vec<EdgeId>>]) -> Vec<Vec<usize>> {
    let mut result = vec![Vec::new(); g.edges.len()];
    for m in &g.movements {
        if let Some(Some(path)) = paths.get(m.id) {
            for &eid in path {
                result[eid].push(m.id);
            }
        }
    }
    for r in &mut result {
        r.sort_unstable();
        r.dedup();
    }
    result
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventType {
    Diverge,
    Merge,
}

#[derive(Clone, Debug)]
pub struct RunEvent {
    pub node: NodeId,
    pub ty: EventType,
    pub side: Side,
    /// Diverge: the out-edge leaving the run. Merge: the in-edge joining the run.
    pub branch_edge: EdgeId,
}

/// A maximal shared carriageway: a chain of edges linked through the "continue" direction.
#[derive(Clone, Debug, Default)]
pub struct Run {
    pub edges: Vec<EdgeId>,
    /// events[i] is the interior node between edges[i] and edges[i+1].
    pub events: Vec<RunEvent>,
}

/// Extract maximal carriageway runs. Assumes degree structure is already validated.
pub fn extract_runs(g: &InterchangeGraph, adj: &Adjacency) -> Vec<Run> {
    let mut runs = Vec::new();
    for e in &g.edges {
        let from = &g.nodes[e.from];
        let starts = from.kind == NodeKind::Source || (from.kind == NodeKind::Diverge && e.branch_at_from);
        if !starts {
            continue;
        }
        let mut run = Run::default();
        let mut eid = Some(e.id);
        while let Some(cur) = eid {
            run.edges.push(cur);
            let edge = &g.edges[cur];
            let v = &g.nodes[edge.to];
            eid = match v.kind {
                NodeKind::Sink => None,
                NodeKind::Diverge => {
                    let outs = &adj.out_edges[v.id];
                    let branch = *outs.iter().find(|&&o| g.edges[o].branch_at_from).unwrap();
                    let cont = *outs.iter().find(|&&o| !g.edges[o].branch_at_from).unwrap();
                    run.events.push(RunEvent { node: v.id, ty: EventType::Diverge, side: v.side.unwrap(), branch_edge: branch });
                    Some(cont)
                }
                NodeKind::Merge => {
                    if edge.branch_at_to {
                        None
                    } else {
                        let ins = &adj.in_edges[v.id];
                        let branch = *ins.iter().find(|&&i| g.edges[i].branch_at_to).unwrap();
                        run.events.push(RunEvent { node: v.id, ty: EventType::Merge, side: v.side.unwrap(), branch_edge: branch });
                        Some(adj.out_edges[v.id][0])
                    }
                }
                NodeKind::Source => panic!("run entered a source node"),
            };
        }
        runs.push(run);
    }
    runs
}
