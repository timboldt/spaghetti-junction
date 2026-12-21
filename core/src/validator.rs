//! Topological validator: degree rules, acyclicity, exactly one path per movement,
//! no dead pavement, and the no-weaving deque test. Ported from the TypeScript version.

use crate::graph::*;
use std::collections::VecDeque;

#[derive(Clone, Debug, PartialEq)]
pub enum Violation {
    Degree { node: NodeId, detail: String },
    Cycle { detail: String },
    Unreachable { movement: Movement },
    Ambiguous { movement: Movement, count: u64 },
    DeadEdge { edge: EdgeId },
    Weave { run_start: EdgeId, at_node: NodeId, detail: String },
}

impl Violation {
    pub fn kind(&self) -> &'static str {
        match self {
            Violation::Degree { .. } => "degree",
            Violation::Cycle { .. } => "cycle",
            Violation::Unreachable { .. } => "unreachable",
            Violation::Ambiguous { .. } => "ambiguous",
            Violation::DeadEdge { .. } => "dead-edge",
            Violation::Weave { .. } => "weave",
        }
    }
}

impl std::fmt::Display for Violation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Violation::Degree { node, detail } => write!(f, "degree at node {node}: {detail}"),
            Violation::Cycle { detail } => write!(f, "cycle: {detail}"),
            Violation::Unreachable { movement } => write!(f, "movement {movement} unreachable"),
            Violation::Ambiguous { movement, count } => write!(f, "movement {movement} has {count} paths"),
            Violation::DeadEdge { edge } => write!(f, "edge {edge} carries no traffic"),
            Violation::Weave { run_start, at_node, detail } => {
                write!(f, "weave on run from edge {run_start} at node {at_node}: {detail}")
            }
        }
    }
}

/// Validate an interchange graph. Returns an empty vector when it is valid.
pub fn validate(g: &InterchangeGraph) -> Vec<Violation> {
    let mut violations = Vec::new();
    let adj = adjacency(g);

    for n in &g.nodes {
        let in_deg = adj.in_edges[n.id].len();
        let out_deg = adj.out_edges[n.id].len();
        let branch_outs = adj.out_edges[n.id].iter().filter(|&&e| g.edges[e].branch_at_from).count();
        let branch_ins = adj.in_edges[n.id].iter().filter(|&&e| g.edges[e].branch_at_to).count();
        let mut expect = |cond: bool, detail: String| {
            if !cond {
                violations.push(Violation::Degree { node: n.id, detail });
            }
        };
        match n.kind {
            NodeKind::Source => expect(in_deg == 0 && out_deg == 1, format!("source must be 0-in/1-out, got {in_deg}/{out_deg}")),
            NodeKind::Sink => expect(in_deg == 1 && out_deg == 0, format!("sink must be 1-in/0-out, got {in_deg}/{out_deg}")),
            NodeKind::Diverge => {
                expect(in_deg == 1 && out_deg == 2, format!("diverge must be 1-in/2-out, got {in_deg}/{out_deg}"));
                expect(branch_outs == 1, format!("diverge must have exactly one branch out-edge, got {branch_outs}"));
                expect(n.side.is_some(), "diverge missing side label".into());
            }
            NodeKind::Merge => {
                expect(in_deg == 2 && out_deg == 1, format!("merge must be 2-in/1-out, got {in_deg}/{out_deg}"));
                expect(branch_ins == 1, format!("merge must have exactly one branch in-edge, got {branch_ins}"));
                expect(n.side.is_some(), "merge missing side label".into());
            }
        }
        if in_deg > 1 && out_deg > 1 {
            violations.push(Violation::Degree { node: n.id, detail: "node with in>1 and out>1 is an at-grade intersection".into() });
        }
    }
    if !violations.is_empty() {
        return violations;
    }

    let Some(order) = topo_order(g, &adj) else {
        violations.push(Violation::Cycle { detail: "graph contains a directed cycle".into() });
        return violations;
    };

    let mp = movement_paths(g, &adj, &order);
    for m in &g.movements {
        let count = mp.counts[m.id];
        if count == 0 {
            violations.push(Violation::Unreachable { movement: *m });
        } else if count > 1 {
            violations.push(Violation::Ambiguous { movement: *m, count });
        }
    }

    let per_edge = movements_per_edge(g, &mp.paths);
    for e in &g.edges {
        if per_edge[e.id].is_empty() {
            violations.push(Violation::DeadEdge { edge: e.id });
        }
    }

    for run in extract_runs(g, &adj) {
        if let Some((at_node, detail)) = deque_test(&run, &per_edge) {
            violations.push(Violation::Weave { run_start: run.edges[0], at_node, detail });
        }
    }
    violations
}

/// The no-weaving deque test for one shared carriageway run.
///
/// Streams on the pavement are an ordered deque of groups (left to right); movements in
/// one group are mutually unordered. A merge with side S pushes the joining movements as
/// a new group on end S. A diverge with side S must remove all exiting movements from end
/// S, popping whole groups and at most splitting the final group. Otherwise some stream
/// would have to cross another stream's lane: a weave.
pub fn deque_test(run: &Run, per_edge: &[Vec<usize>]) -> Option<(NodeId, String)> {
    let mut deque: VecDeque<Vec<usize>> = VecDeque::new();
    let first = run.edges[0];
    if !per_edge[first].is_empty() {
        deque.push_back(per_edge[first].clone());
    }
    for ev in &run.events {
        match ev.ty {
            EventType::Merge => {
                let joining = &per_edge[ev.branch_edge];
                if !joining.is_empty() {
                    match ev.side {
                        Side::R => deque.push_back(joining.clone()),
                        Side::L => deque.push_front(joining.clone()),
                    }
                }
            }
            EventType::Diverge => {
                let mut exiting: Vec<usize> = per_edge[ev.branch_edge].clone();
                let cross = || Some((ev.node, format!("stream must cross another to reach {}-side exit", ev.side.as_str())));
                while !exiting.is_empty() {
                    let end = match ev.side {
                        Side::R => deque.back_mut(),
                        Side::L => deque.front_mut(),
                    };
                    let Some(end) = end else {
                        return Some((ev.node, "diverge expects streams that are not on this carriageway".into()));
                    };
                    let in_end: Vec<usize> = end.iter().copied().filter(|m| exiting.contains(m)).collect();
                    if in_end.is_empty() {
                        return cross();
                    }
                    end.retain(|m| !in_end.contains(m));
                    exiting.retain(|m| !in_end.contains(m));
                    let removed_all = end.is_empty();
                    if removed_all {
                        match ev.side {
                            Side::R => deque.pop_back(),
                            Side::L => deque.pop_front(),
                        };
                    } else if !exiting.is_empty() {
                        return cross();
                    }
                }
                deque.retain(|g| !g.is_empty());
            }
        }
    }
    None
}
