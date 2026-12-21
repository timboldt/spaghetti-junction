//! Interchange graph: nodes, edges, movements, and the path/run analysis the validator uses.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    L,
    R,
}

impl Side {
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
    pub id: usize,
    pub kind: NodeKind,
    /// Source/sink: owning road.
    pub road: Option<usize>,
    /// Diverge: side its branch leaves; merge: side its branch joins.
    pub side: Option<Side>,
}

#[derive(Clone, Debug)]
pub struct GEdge {
    pub id: usize,
    pub from: usize,
    pub to: usize,
    pub branch_at_from: bool,
    pub branch_at_to: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Movement {
    pub id: usize,
    pub from: usize,
    pub to: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Graph {
    pub nodes: Vec<GNode>,
    pub edges: Vec<GEdge>,
    pub movements: Vec<Movement>,
}

/// Incremental construction of a graph (used by tests and the generator).
#[derive(Default)]
pub struct GraphBuilder {
    pub nodes: Vec<GNode>,
    pub edges: Vec<GEdge>,
}

impl GraphBuilder {
    pub fn new() -> Self {
        Self::default()
    }
    fn add_node(&mut self, kind: NodeKind, road: Option<usize>, side: Option<Side>) -> usize {
        let id = self.nodes.len();
        self.nodes.push(GNode { id, kind, road, side });
        id
    }
    pub fn source(&mut self, road: usize) -> usize {
        self.add_node(NodeKind::Source, Some(road), None)
    }
    pub fn sink(&mut self, road: usize) -> usize {
        self.add_node(NodeKind::Sink, Some(road), None)
    }
    pub fn diverge(&mut self, side: Side) -> usize {
        self.add_node(NodeKind::Diverge, None, Some(side))
    }
    pub fn merge(&mut self, side: Side) -> usize {
        self.add_node(NodeKind::Merge, None, Some(side))
    }
    pub fn edge(&mut self, from: usize, to: usize, branch_at_from: bool, branch_at_to: bool) -> usize {
        let id = self.edges.len();
        self.edges.push(GEdge { id, from, to, branch_at_from, branch_at_to });
        id
    }
    pub fn build(self, pairs: &[(usize, usize)]) -> Graph {
        Graph {
            nodes: self.nodes,
            edges: self.edges,
            movements: pairs
                .iter()
                .enumerate()
                .map(|(id, &(from, to))| Movement { id, from, to })
                .collect(),
        }
    }
}

pub struct Adjacency {
    pub out_edges: Vec<Vec<usize>>,
    pub in_edges: Vec<Vec<usize>>,
}

pub fn adjacency(g: &Graph) -> Adjacency {
    let mut out_edges = vec![Vec::new(); g.nodes.len()];
    let mut in_edges = vec![Vec::new(); g.nodes.len()];
    for e in &g.edges {
        out_edges[e.from].push(e.id);
        in_edges[e.to].push(e.id);
    }
    Adjacency { out_edges, in_edges }
}

/// Kahn topological order of nodes, or None if the graph has a directed cycle.
pub fn topo_order(g: &Graph, adj: &Adjacency) -> Option<Vec<usize>> {
    let mut in_deg: Vec<usize> = g.nodes.iter().map(|n| adj.in_edges[n.id].len()).collect();
    let mut queue: Vec<usize> = g.nodes.iter().filter(|n| in_deg[n.id] == 0).map(|n| n.id).collect();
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

pub fn terminal_nodes(g: &Graph) -> (Vec<Option<usize>>, Vec<Option<usize>>) {
    let n_roads = g
        .nodes
        .iter()
        .filter_map(|n| n.road)
        .max()
        .map(|m| m + 1)
        .unwrap_or(0)
        .max(g.movements.iter().map(|m| m.from.max(m.to) + 1).max().unwrap_or(0));
    let mut sources = vec![None; n_roads];
    let mut sinks = vec![None; n_roads];
    for n in &g.nodes {
        match (n.kind, n.road) {
            (NodeKind::Source, Some(r)) => sources[r] = Some(n.id),
            (NodeKind::Sink, Some(r)) => sinks[r] = Some(n.id),
            _ => {}
        }
    }
    (sources, sinks)
}

pub struct MovementPaths {
    /// Per movement id: edge path source->sink, when exactly one exists.
    pub paths: Vec<Option<Vec<usize>>>,
    /// Per movement id: number of distinct directed paths (capped).
    pub counts: Vec<u64>,
}

/// Count directed paths for each movement and extract the path when unique. Requires acyclic.
pub fn movement_paths(g: &Graph, adj: &Adjacency, order: &[usize]) -> MovementPaths {
    let (sources, sinks) = terminal_nodes(g);
    let cap: u64 = 1_000_000;
    let mut paths = vec![None; g.movements.len()];
    let mut counts = vec![0u64; g.movements.len()];
    for m in &g.movements {
        let (src, dst) = match (sources.get(m.from).copied().flatten(), sinks.get(m.to).copied().flatten()) {
            (Some(s), Some(d)) => (s, d),
            _ => continue,
        };
        let mut ways = vec![0u64; g.nodes.len()];
        ways[dst] = 1;
        for &v in order.iter().rev() {
            if v == dst {
                continue;
            }
            let mut sum = 0u64;
            for &eid in &adj.out_edges[v] {
                sum += ways[g.edges[eid].to];
                if sum > cap {
                    sum = cap;
                }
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

/// Per edge: sorted list of movement ids whose unique path uses it.
pub fn movements_per_edge(g: &Graph, paths: &[Option<Vec<usize>>]) -> Vec<Vec<usize>> {
    let mut result = vec![Vec::new(); g.edges.len()];
    for m in &g.movements {
        if let Some(p) = &paths[m.id] {
            for &e in p {
                result[e].push(m.id);
            }
        }
    }
    result
}

#[derive(Clone, Debug)]
pub struct RunEvent {
    pub node: usize,
    pub is_merge: bool,
    pub side: Side,
    pub branch_edge: usize,
}

/// A maximal shared carriageway: a chain of edges linked through the "continue" direction.
#[derive(Clone, Debug)]
pub struct Run {
    pub edges: Vec<usize>,
    pub events: Vec<RunEvent>,
}

/// Extract maximal carriageway runs (assumes degree structure already validated).
pub fn extract_runs(g: &Graph, adj: &Adjacency) -> Vec<Run> {
    let mut starts = Vec::new();
    for e in &g.edges {
        let from = &g.nodes[e.from];
        if from.kind == NodeKind::Source || (from.kind == NodeKind::Diverge && e.branch_at_from) {
            starts.push(e.id);
        }
    }
    let mut runs = Vec::new();
    for start in starts {
        let mut run = Run { edges: Vec::new(), events: Vec::new() };
        let mut cur = Some(start);
        while let Some(eid) = cur {
            run.edges.push(eid);
            let edge = &g.edges[eid];
            let v = &g.nodes[edge.to];
            match v.kind {
                NodeKind::Sink => cur = None,
                NodeKind::Diverge => {
                    let outs = &adj.out_edges[v.id];
                    let branch = *outs.iter().find(|&&o| g.edges[o].branch_at_from).unwrap();
                    let cont = *outs.iter().find(|&&o| !g.edges[o].branch_at_from).unwrap();
                    run.events.push(RunEvent {
                        node: v.id,
                        is_merge: false,
                        side: v.side.unwrap(),
                        branch_edge: branch,
                    });
                    cur = Some(cont);
                }
                NodeKind::Merge => {
                    if edge.branch_at_to {
                        cur = None;
                    } else {
                        let ins = &adj.in_edges[v.id];
                        let branch = *ins.iter().find(|&&i| g.edges[i].branch_at_to).unwrap();
                        run.events.push(RunEvent {
                            node: v.id,
                            is_merge: true,
                            side: v.side.unwrap(),
                            branch_edge: branch,
                        });
                        cur = Some(adj.out_edges[v.id][0]);
                    }
                }
                NodeKind::Source => unreachable!("run entered a source"),
            }
        }
        runs.push(run);
    }
    runs
}
