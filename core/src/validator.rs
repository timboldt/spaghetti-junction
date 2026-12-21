//! Topological validator: degree rules, acyclicity, connectivity (exactly one path per movement),
//! dead pavement, and the no-weaving deque test. Port of the TypeScript validator.

use crate::graph::*;
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq)]
pub enum Violation {
    Degree { node: usize, detail: String },
    Cycle,
    Unreachable { movement: Movement },
    Ambiguous { movement: Movement, count: u64 },
    DeadEdge { edge: usize },
    Weave { run_start: usize, at_node: usize, detail: String },
}

impl Violation {
    pub fn kind(&self) -> &'static str {
        match self {
            Violation::Degree { .. } => "degree",
            Violation::Cycle => "cycle",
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
            Violation::Cycle => write!(f, "graph contains a directed cycle"),
            Violation::Unreachable { movement } => {
                write!(f, "movement {}->{} has no path", movement.from, movement.to)
            }
            Violation::Ambiguous { movement, count } => {
                write!(f, "movement {}->{} has {count} paths", movement.from, movement.to)
            }
            Violation::DeadEdge { edge } => write!(f, "edge {edge} carries no movement"),
            Violation::Weave { run_start, at_node, detail } => {
                write!(f, "weave in run starting at edge {run_start}, node {at_node}: {detail}")
            }
        }
    }
}

pub fn validate(g: &Graph) -> Vec<Violation> {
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
            NodeKind::Source => expect(
                in_deg == 0 && out_deg == 1,
                format!("source must be 0-in/1-out, got {in_deg}/{out_deg}"),
            ),
            NodeKind::Sink => expect(
                in_deg == 1 && out_deg == 0,
                format!("sink must be 1-in/0-out, got {in_deg}/{out_deg}"),
            ),
            NodeKind::Diverge => {
                expect(
                    in_deg == 1 && out_deg == 2,
                    format!("diverge must be 1-in/2-out, got {in_deg}/{out_deg}"),
                );
                expect(
                    branch_outs == 1,
                    format!("diverge must have exactly one branch out-edge, got {branch_outs}"),
                );
                expect(n.side.is_some(), "diverge missing side label".to_string());
            }
            NodeKind::Merge => {
                expect(
                    in_deg == 2 && out_deg == 1,
                    format!("merge must be 2-in/1-out, got {in_deg}/{out_deg}"),
                );
                expect(
                    branch_ins == 1,
                    format!("merge must have exactly one branch in-edge, got {branch_ins}"),
                );
                expect(n.side.is_some(), "merge missing side label".to_string());
            }
        }
        if in_deg > 1 && out_deg > 1 {
            violations.push(Violation::Degree {
                node: n.id,
                detail: "node with in>1 and out>1 is an at-grade intersection".to_string(),
            });
        }
    }
    if !violations.is_empty() {
        return violations;
    }

    let order = match topo_order(g, &adj) {
        Some(o) => o,
        None => {
            violations.push(Violation::Cycle);
            return violations;
        }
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
/// Streams on the pavement are an ordered deque of groups (left to right); movements within one
/// group have shared history on this run and can pre-sort into lanes. A merge on side S pushes the
/// joining movements as a new group at end S. A diverge on side S must be able to remove all its
/// exiting movements from end S, popping whole groups and at most splitting the final group.
pub fn deque_test(run: &Run, per_edge: &[Vec<usize>]) -> Option<(usize, String)> {
    let first = run.edges[0];
    let mut deque: Vec<BTreeSet<usize>> = Vec::new();
    if !per_edge[first].is_empty() {
        deque.push(per_edge[first].iter().copied().collect());
    }
    for ev in &run.events {
        if ev.is_merge {
            let joining = &per_edge[ev.branch_edge];
            if !joining.is_empty() {
                let group: BTreeSet<usize> = joining.iter().copied().collect();
                if ev.side == Side::R {
                    deque.push(group);
                } else {
                    deque.insert(0, group);
                }
            }
        } else {
            let mut exiting: BTreeSet<usize> = per_edge[ev.branch_edge].iter().copied().collect();
            while !exiting.is_empty() {
                let idx = if ev.side == Side::R { deque.len().checked_sub(1) } else if deque.is_empty() { None } else { Some(0) };
                let idx = match idx {
                    Some(i) => i,
                    None => {
                        return Some((ev.node, "diverge expects streams that are not on this carriageway".into()))
                    }
                };
                let in_end: Vec<usize> = deque[idx].iter().copied().filter(|m| exiting.contains(m)).collect();
                if in_end.is_empty() {
                    return Some((ev.node, format!("stream must cross another to reach {}-side exit", ev.side.as_str())));
                }
                for m in in_end {
                    deque[idx].remove(&m);
                    exiting.remove(&m);
                }
                if deque[idx].is_empty() {
                    deque.remove(idx);
                } else if !exiting.is_empty() {
                    return Some((ev.node, format!("stream must cross another to reach {}-side exit", ev.side.as_str())));
                }
            }
            deque.retain(|g| !g.is_empty());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(v: &[Violation]) -> Vec<&'static str> {
        v.iter().map(|x| x.kind()).collect()
    }

    #[test]
    fn accepts_two_roads_with_crossover_ramps() {
        let mut b = GraphBuilder::new();
        let (in0, in1, out0, out1) = (b.source(0), b.source(1), b.sink(0), b.sink(1));
        b.edge(in0, out1, false, false);
        b.edge(in1, out0, false, false);
        let g = b.build(&[(0, 1), (1, 0)]);
        assert_eq!(validate(&g), vec![]);
    }

    #[test]
    fn accepts_all_diverge_fan_out() {
        let mut b = GraphBuilder::new();
        let in0 = b.source(0);
        let (s1, s2, s3) = (b.sink(1), b.sink(2), b.sink(3));
        let d1 = b.diverge(Side::R);
        let d2 = b.diverge(Side::L);
        b.edge(in0, d1, false, false);
        b.edge(d1, s1, true, false);
        b.edge(d1, d2, false, false);
        b.edge(d2, s2, true, false);
        b.edge(d2, s3, false, false);
        let g = b.build(&[(0, 1), (0, 2), (0, 3)]);
        assert_eq!(validate(&g), vec![]);
    }

    #[test]
    fn accepts_all_merge_fan_in() {
        let mut b = GraphBuilder::new();
        let (in1, in2, in3) = (b.source(1), b.source(2), b.source(3));
        let out0 = b.sink(0);
        let m1 = b.merge(Side::R);
        let m2 = b.merge(Side::L);
        b.edge(in1, m1, false, false);
        b.edge(in2, m1, false, true);
        b.edge(m1, m2, false, false);
        b.edge(in3, m2, false, true);
        b.edge(m2, out0, false, false);
        let g = b.build(&[(1, 0), (2, 0), (3, 0)]);
        assert_eq!(validate(&g), vec![]);
    }

    fn merge_then_diverge(m_side: Side, d_side: Side, moves: &[(usize, usize)]) -> Graph {
        let mut b = GraphBuilder::new();
        let (in0, in1) = (b.source(0), b.source(1));
        let (out2, out3) = (b.sink(2), b.sink(3));
        let m = b.merge(m_side);
        let d = b.diverge(d_side);
        b.edge(in0, m, false, false);
        b.edge(in1, m, false, true);
        b.edge(m, d, false, false);
        b.edge(d, out3, true, false);
        b.edge(d, out2, false, false);
        b.build(moves)
    }

    #[test]
    fn accepts_benign_merge_then_diverge() {
        let g = merge_then_diverge(Side::R, Side::R, &[(0, 2), (1, 3)]);
        assert_eq!(validate(&g), vec![]);
    }

    #[test]
    fn rejects_cloverleaf_weave() {
        let g = merge_then_diverge(Side::R, Side::R, &[(0, 3), (1, 2)]);
        assert!(kinds(&validate(&g)).contains(&"weave"));
    }

    #[test]
    fn accepts_exit_on_opposite_side_of_joiner() {
        let g = merge_then_diverge(Side::R, Side::L, &[(0, 3), (1, 2)]);
        assert_eq!(validate(&g), vec![]);
    }

    #[test]
    fn reports_missing_movement() {
        let mut b = GraphBuilder::new();
        let (in0, in1, out0, out1) = (b.source(0), b.source(1), b.sink(0), b.sink(1));
        b.edge(in0, out1, false, false);
        b.edge(in1, out0, false, false);
        let g = b.build(&[(0, 1), (1, 0), (0, 0)]);
        let v = validate(&g);
        assert_eq!(v.len(), 1);
        assert!(matches!(v[0], Violation::Unreachable { movement: Movement { from: 0, to: 0, .. } }));
    }

    #[test]
    fn reports_ambiguous_routing() {
        let mut b = GraphBuilder::new();
        let in0 = b.source(0);
        let out1 = b.sink(1);
        let d = b.diverge(Side::R);
        let m = b.merge(Side::R);
        b.edge(in0, d, false, false);
        b.edge(d, m, true, true);
        b.edge(d, m, false, false);
        b.edge(m, out1, false, false);
        let g = b.build(&[(0, 1)]);
        assert!(kinds(&validate(&g)).contains(&"ambiguous"));
    }

    #[test]
    fn reports_dead_edges() {
        let mut b = GraphBuilder::new();
        let (in0, out1, in2, out3) = (b.source(0), b.sink(1), b.source(2), b.sink(3));
        b.edge(in0, out1, false, false);
        b.edge(in2, out3, false, false);
        let g = b.build(&[(0, 1)]);
        assert!(kinds(&validate(&g)).contains(&"dead-edge"));
    }

    #[test]
    fn rejects_ternary_merges() {
        let mut b = GraphBuilder::new();
        let (in0, in1, in2, out0) = (b.source(0), b.source(1), b.source(2), b.sink(0));
        let m = b.merge(Side::R);
        b.edge(in0, m, false, false);
        b.edge(in1, m, false, true);
        b.edge(in2, m, false, true);
        b.edge(m, out0, false, false);
        let g = b.build(&[(0, 0), (1, 0), (2, 0)]);
        assert!(kinds(&validate(&g)).contains(&"degree"));
    }

    #[test]
    fn rejects_directed_cycles() {
        let mut b = GraphBuilder::new();
        let (in0, out0) = (b.source(0), b.sink(0));
        let d = b.diverge(Side::R);
        let m = b.merge(Side::R);
        b.edge(in0, m, false, false);
        b.edge(m, d, false, false);
        b.edge(d, out0, true, false);
        b.edge(d, m, false, true);
        let g = b.build(&[(0, 0)]);
        assert!(kinds(&validate(&g)).contains(&"cycle"));
    }
}
