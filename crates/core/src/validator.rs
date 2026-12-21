//! Topology checks, ported from the TypeScript validator: degrees, cycles, one path per
//! trip, no unused pavement and no weaving. Adds the stricter rule the generator is built
//! on: on every trip, all the splits come before all the merges.

use crate::graph::*;
use std::collections::{BTreeSet, VecDeque};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Violation {
    Degree { node: NodeId, detail: String },
    Cycle,
    Unreachable { movement: Movement },
    Ambiguous { movement: Movement, count: u64 },
    DeadEdge { edge: EdgeId },
    Weave { node: NodeId, detail: String },
    SplitAfterMerge { movement: Movement, node: NodeId },
}

/// Everything wrong with the graph; empty when it is a valid interchange.
pub fn validate(g: &Graph) -> Vec<Violation> {
    let mut v = validate_weaving(g);
    if v.iter().any(|x| matches!(x, Violation::Degree { .. } | Violation::Cycle)) {
        return v;
    }
    let order = g.topo_order().expect("checked for cycles above");
    for (m, (_, path)) in g.movements.iter().zip(g.movement_paths(&order)) {
        let mut merged = false;
        for e in path.iter().flatten() {
            let node = g.edges[*e].to;
            match g.nodes[node] {
                NodeKind::Merge(_) => merged = true,
                NodeKind::Diverge(_) if merged => v.push(Violation::SplitAfterMerge { movement: *m, node }),
                _ => {}
            }
        }
    }
    v
}

/// The original rule set, which permits a merge before a split if no streams must cross.
pub fn validate_weaving(g: &Graph) -> Vec<Violation> {
    let mut v = Vec::new();
    let (out, inn) = g.adjacency();
    for (node, kind) in g.nodes.iter().enumerate() {
        let (i, o) = (inn[node].len(), out[node].len());
        let mut expect = |ok: bool, detail: String| {
            if !ok {
                v.push(Violation::Degree { node, detail });
            }
        };
        let want = match kind {
            NodeKind::Source(_) => (0, 1),
            NodeKind::Sink(_) => (1, 0),
            NodeKind::Diverge(_) => (1, 2),
            NodeKind::Merge(_) => (2, 1),
        };
        expect((i, o) == want, format!("{kind:?} must be {}-in/{}-out, got {i}/{o}", want.0, want.1));
        let outs = out[node].iter().filter(|&&e| g.edges[e].branch_at_from).count();
        let ins = inn[node].iter().filter(|&&e| g.edges[e].branch_at_to).count();
        expect(outs == matches!(kind, NodeKind::Diverge(_)) as usize, format!("{outs} branch out-edges"));
        expect(ins == matches!(kind, NodeKind::Merge(_)) as usize, format!("{ins} branch in-edges"));
    }
    if !v.is_empty() {
        return v; // later checks assume this structure
    }

    let Some(order) = g.topo_order() else {
        return vec![Violation::Cycle];
    };
    let paths = g.movement_paths(&order);
    for (m, (count, _)) in g.movements.iter().zip(&paths) {
        match count {
            0 => v.push(Violation::Unreachable { movement: *m }),
            1 => {}
            _ => v.push(Violation::Ambiguous { movement: *m, count: *count }),
        }
    }
    let per_edge = movements_per_edge(g, &paths);
    for (edge, set) in per_edge.iter().enumerate() {
        if set.is_empty() {
            v.push(Violation::DeadEdge { edge });
        }
    }
    for run in extract_runs(g) {
        if let Some((node, detail)) = deque_test(&run, &per_edge) {
            v.push(Violation::Weave { node, detail });
        }
    }
    v
}

/// The no-weaving test for one carriageway.
///
/// Streams are an ordered deque of groups, left to right. Trips in one group have shared
/// history, so they can sort themselves into lanes. A merge pushes a new group on its side;
/// a diverge must be able to take all its traffic from its side, splitting at most the last
/// group it touches. Anything in the way would have to be crossed: a weave.
pub fn deque_test(run: &Run, per_edge: &[BTreeSet<usize>]) -> Option<(NodeId, String)> {
    let mut deque: VecDeque<BTreeSet<usize>> = VecDeque::new();
    deque.push_back(per_edge[run.edges[0]].clone());
    for ev in &run.events {
        let branch = &per_edge[ev.branch];
        if ev.merge {
            match ev.side {
                Side::R => deque.push_back(branch.clone()),
                Side::L => deque.push_front(branch.clone()),
            }
        } else {
            let mut exiting = branch.clone();
            while !exiting.is_empty() {
                let end = match ev.side {
                    Side::R => deque.pop_back(),
                    Side::L => deque.pop_front(),
                };
                let Some(end) = end else {
                    return Some((ev.node, "diverge expects streams that are not on this carriageway".into()));
                };
                if end.is_empty() {
                    continue;
                }
                let stay: BTreeSet<usize> = end.difference(&exiting).copied().collect();
                let left: BTreeSet<usize> = exiting.difference(&end).copied().collect();
                if left.len() == exiting.len() || (!stay.is_empty() && !left.is_empty()) {
                    return Some((ev.node, format!("stream must cross another to reach {}-side exit", ev.side.name())));
                }
                exiting = left;
                if !stay.is_empty() {
                    match ev.side {
                        Side::R => deque.push_back(stay),
                        Side::L => deque.push_front(stay),
                    }
                }
            }
        }
    }
    None
}
