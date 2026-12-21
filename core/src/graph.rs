//! Interchange graph and its topological validator (port of src/core/{types,graph,validator}.ts).

use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    L,
    R,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NodeKind {
    Source,
    Sink,
    Diverge,
    Merge,
}

#[derive(Clone, Debug)]
pub struct Node {
    pub kind: NodeKind,
    /// source/sink: owning road index.
    pub road: Option<usize>,
    /// diverge: side its branch leaves; merge: side its branch joins.
    pub side: Option<Side>,
}

#[derive(Clone, Debug)]
pub struct Edge {
    pub from: usize,
    pub to: usize,
    pub branch_at_from: bool,
    pub branch_at_to: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Movement {
    pub from: usize,
    pub to: usize,
}

/// Node and edge ids are their indices.
#[derive(Clone, Debug, Default)]
pub struct Graph {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    pub movements: Vec<Movement>,
}

impl Graph {
    pub fn node(&mut self, kind: NodeKind, road: Option<usize>, side: Option<Side>) -> usize {
        self.nodes.push(Node { kind, road, side });
        self.nodes.len() - 1
    }

    pub fn edge(&mut self, from: usize, to: usize, branch_at_from: bool, branch_at_to: bool) -> usize {
        self.edges.push(Edge { from, to, branch_at_from, branch_at_to });
        self.edges.len() - 1
    }

    fn adjacency(&self) -> (Vec<Vec<usize>>, Vec<Vec<usize>>) {
        let mut out = vec![Vec::new(); self.nodes.len()];
        let mut inn = vec![Vec::new(); self.nodes.len()];
        for (i, e) in self.edges.iter().enumerate() {
            out[e.from].push(i);
            inn[e.to].push(i);
        }
        (out, inn)
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Violation {
    Degree { node: usize, detail: String },
    Cycle,
    Unreachable { movement: Movement },
    Ambiguous { movement: Movement, count: u64 },
    DeadEdge { edge: usize },
    Weave { run_start: usize, at_node: usize, detail: String },
}

/// Structural degree rules, acyclicity, exactly one path per movement, no dead pavement,
/// and the no-weaving deque test. Empty when the interchange is valid.
pub fn validate(g: &Graph) -> Vec<Violation> {
    let mut v = Vec::new();
    let (out, inn) = g.adjacency();

    for (id, n) in g.nodes.iter().enumerate() {
        let (i, o) = (inn[id].len(), out[id].len());
        let branch_outs = out[id].iter().filter(|&&e| g.edges[e].branch_at_from).count();
        let branch_ins = inn[id].iter().filter(|&&e| g.edges[e].branch_at_to).count();
        let mut expect = |ok: bool, detail: String| {
            if !ok {
                v.push(Violation::Degree { node: id, detail });
            }
        };
        match n.kind {
            NodeKind::Source => expect(i == 0 && o == 1, format!("source must be 0-in/1-out, got {i}/{o}")),
            NodeKind::Sink => expect(i == 1 && o == 0, format!("sink must be 1-in/0-out, got {i}/{o}")),
            NodeKind::Diverge => {
                expect(i == 1 && o == 2, format!("diverge must be 1-in/2-out, got {i}/{o}"));
                expect(branch_outs == 1, format!("diverge needs one branch out-edge, got {branch_outs}"));
                expect(n.side.is_some(), "diverge missing side label".into());
            }
            NodeKind::Merge => {
                expect(i == 2 && o == 1, format!("merge must be 2-in/1-out, got {i}/{o}"));
                expect(branch_ins == 1, format!("merge needs one branch in-edge, got {branch_ins}"));
                expect(n.side.is_some(), "merge missing side label".into());
            }
        }
    }
    // Later checks assume the degree structure.
    if !v.is_empty() {
        return v;
    }

    // Kahn topological order.
    let mut deg: Vec<usize> = inn.iter().map(Vec::len).collect();
    let mut queue: Vec<usize> = (0..g.nodes.len()).filter(|&i| deg[i] == 0).collect();
    let mut order = Vec::new();
    while let Some(n) = queue.pop() {
        order.push(n);
        for &e in &out[n] {
            let w = g.edges[e].to;
            deg[w] -= 1;
            if deg[w] == 0 {
                queue.push(w);
            }
        }
    }
    if order.len() != g.nodes.len() {
        return vec![Violation::Cycle];
    }

    let mut per_edge: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); g.edges.len()];
    for (mid, &m) in g.movements.iter().enumerate() {
        let src = g.nodes.iter().position(|n| n.kind == NodeKind::Source && n.road == Some(m.from));
        let dst = g.nodes.iter().position(|n| n.kind == NodeKind::Sink && n.road == Some(m.to));
        let (Some(src), Some(dst)) = (src, dst) else {
            v.push(Violation::Unreachable { movement: m });
            continue;
        };
        let mut ways = vec![0u64; g.nodes.len()];
        ways[dst] = 1;
        for &n in order.iter().rev() {
            if n != dst {
                ways[n] = out[n].iter().map(|&e| ways[g.edges[e].to]).fold(0, |a, b| (a + b).min(1_000_000));
            }
        }
        match ways[src] {
            0 => v.push(Violation::Unreachable { movement: m }),
            1 => {
                let mut n = src;
                while n != dst {
                    let e = *out[n].iter().find(|&&e| ways[g.edges[e].to] > 0).expect("path exists");
                    per_edge[e].insert(mid);
                    n = g.edges[e].to;
                }
            }
            count => v.push(Violation::Ambiguous { movement: m, count }),
        }
    }
    for (e, set) in per_edge.iter().enumerate() {
        if set.is_empty() {
            v.push(Violation::DeadEdge { edge: e });
        }
    }

    // Maximal carriageway runs: start at a source or a diverge branch, follow the continuation.
    for (start, e) in g.edges.iter().enumerate() {
        let k = g.nodes[e.from].kind;
        if !(k == NodeKind::Source || (k == NodeKind::Diverge && e.branch_at_from)) {
            continue;
        }
        if let Some((at_node, detail)) = deque_test(g, &out, &inn, &per_edge, start) {
            v.push(Violation::Weave { run_start: start, at_node, detail });
        }
    }
    v
}

/// Streams on a run form a left-to-right deque of groups. A merge pushes a group on its side;
/// a diverge must remove all exiting streams from its side without reaching past another stream.
fn deque_test(
    g: &Graph,
    out: &[Vec<usize>],
    inn: &[Vec<usize>],
    per_edge: &[BTreeSet<usize>],
    start: usize,
) -> Option<(usize, String)> {
    let mut deque: std::collections::VecDeque<BTreeSet<usize>> = Default::default();
    if !per_edge[start].is_empty() {
        deque.push_back(per_edge[start].clone());
    }
    let mut eid = start;
    loop {
        let edge = &g.edges[eid];
        let n = edge.to;
        let node = &g.nodes[n];
        match node.kind {
            NodeKind::Sink | NodeKind::Source => return None,
            NodeKind::Merge => {
                if edge.branch_at_to {
                    return None;
                }
                let branch = *inn[n].iter().find(|&&i| g.edges[i].branch_at_to)?;
                let joining = per_edge[branch].clone();
                if !joining.is_empty() {
                    if node.side == Some(Side::R) {
                        deque.push_back(joining);
                    } else {
                        deque.push_front(joining);
                    }
                }
                eid = out[n][0];
            }
            NodeKind::Diverge => {
                let right = node.side == Some(Side::R);
                let branch = *out[n].iter().find(|&&o| g.edges[o].branch_at_from)?;
                let mut exiting = per_edge[branch].clone();
                let cross = format!("stream must cross another to reach {:?}-side exit", node.side.unwrap_or(Side::R));
                while !exiting.is_empty() {
                    let end = if right { deque.back_mut() } else { deque.front_mut() };
                    let Some(end) = end else {
                        return Some((n, "diverge expects streams that are not on this carriageway".into()));
                    };
                    let hit: Vec<usize> = end.intersection(&exiting).copied().collect();
                    if hit.is_empty() {
                        return Some((n, cross));
                    }
                    for m in hit {
                        end.remove(&m);
                        exiting.remove(&m);
                    }
                    if end.is_empty() {
                        if right {
                            deque.pop_back();
                        } else {
                            deque.pop_front();
                        }
                    } else if !exiting.is_empty() {
                        return Some((n, cross));
                    }
                }
                deque.retain(|s| !s.is_empty());
                eid = *out[n].iter().find(|&&o| !g.edges[o].branch_at_from)?;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use NodeKind::*;

    fn moves(g: &mut Graph, pairs: &[(usize, usize)]) {
        g.movements = pairs.iter().map(|&(from, to)| Movement { from, to }).collect();
    }
    fn src(g: &mut Graph, r: usize) -> usize {
        g.node(Source, Some(r), None)
    }
    fn snk(g: &mut Graph, r: usize) -> usize {
        g.node(Sink, Some(r), None)
    }
    fn div(g: &mut Graph, s: Side) -> usize {
        g.node(Diverge, None, Some(s))
    }
    fn mrg(g: &mut Graph, s: Side) -> usize {
        g.node(Merge, None, Some(s))
    }

    #[test]
    fn accepts_two_roads_with_crossover_ramps() {
        let mut g = Graph::default();
        let (a, b, c, d) = (src(&mut g, 0), src(&mut g, 1), snk(&mut g, 0), snk(&mut g, 1));
        g.edge(a, d, false, false);
        g.edge(b, c, false, false);
        moves(&mut g, &[(0, 1), (1, 0)]);
        assert_eq!(validate(&g), vec![]);
    }

    #[test]
    fn accepts_fan_out() {
        let mut g = Graph::default();
        let a = src(&mut g, 0);
        let (s1, s2, s3) = (snk(&mut g, 1), snk(&mut g, 2), snk(&mut g, 3));
        let (d1, d2) = (div(&mut g, Side::R), div(&mut g, Side::L));
        g.edge(a, d1, false, false);
        g.edge(d1, s1, true, false);
        g.edge(d1, d2, false, false);
        g.edge(d2, s2, true, false);
        g.edge(d2, s3, false, false);
        moves(&mut g, &[(0, 1), (0, 2), (0, 3)]);
        assert_eq!(validate(&g), vec![]);
    }

    #[test]
    fn accepts_fan_in() {
        let mut g = Graph::default();
        let (a, b, c) = (src(&mut g, 1), src(&mut g, 2), src(&mut g, 3));
        let o = snk(&mut g, 0);
        let (m1, m2) = (mrg(&mut g, Side::R), mrg(&mut g, Side::L));
        g.edge(a, m1, false, false);
        g.edge(b, m1, false, true);
        g.edge(m1, m2, false, false);
        g.edge(c, m2, false, true);
        g.edge(m2, o, false, false);
        moves(&mut g, &[(1, 0), (2, 0), (3, 0)]);
        assert_eq!(validate(&g), vec![]);
    }

    fn merge_then_diverge(exit: Side, pairs: &[(usize, usize)]) -> Vec<Violation> {
        let mut g = Graph::default();
        let (a, b) = (src(&mut g, 0), src(&mut g, 1));
        let (o2, o3) = (snk(&mut g, 2), snk(&mut g, 3));
        let (m, d) = (mrg(&mut g, Side::R), div(&mut g, exit));
        g.edge(a, m, false, false);
        g.edge(b, m, false, true);
        g.edge(m, d, false, false);
        g.edge(d, o3, true, false);
        g.edge(d, o2, false, false);
        moves(&mut g, pairs);
        validate(&g)
    }

    fn weaves(v: &[Violation]) -> bool {
        v.iter().any(|x| matches!(x, Violation::Weave { .. }))
    }

    #[test]
    fn accepts_benign_merge_then_diverge() {
        assert_eq!(merge_then_diverge(Side::R, &[(0, 2), (1, 3)]), vec![]);
    }

    #[test]
    fn rejects_cloverleaf_weave() {
        assert!(weaves(&merge_then_diverge(Side::R, &[(0, 3), (1, 2)])));
    }

    #[test]
    fn accepts_exit_opposite_the_joiner() {
        assert_eq!(merge_then_diverge(Side::L, &[(0, 3), (1, 2)]), vec![]);
    }

    #[test]
    fn reports_only_the_missing_movement() {
        let mut g = Graph::default();
        let (a, b, c, d) = (src(&mut g, 0), src(&mut g, 1), snk(&mut g, 0), snk(&mut g, 1));
        g.edge(a, d, false, false);
        g.edge(b, c, false, false);
        moves(&mut g, &[(0, 1), (1, 0), (0, 0)]);
        assert_eq!(validate(&g), vec![Violation::Unreachable { movement: Movement { from: 0, to: 0 } }]);
    }

    #[test]
    fn reports_ambiguous_routing() {
        let mut g = Graph::default();
        let (a, o) = (src(&mut g, 0), snk(&mut g, 1));
        let (d, m) = (div(&mut g, Side::R), mrg(&mut g, Side::R));
        g.edge(a, d, false, false);
        g.edge(d, m, true, true);
        g.edge(d, m, false, false);
        g.edge(m, o, false, false);
        moves(&mut g, &[(0, 1)]);
        assert!(validate(&g).iter().any(|x| matches!(x, Violation::Ambiguous { .. })));
    }

    #[test]
    fn reports_dead_edges() {
        let mut g = Graph::default();
        let (a, b, c, d) = (src(&mut g, 0), snk(&mut g, 1), src(&mut g, 2), snk(&mut g, 3));
        g.edge(a, b, false, false);
        g.edge(c, d, false, false);
        moves(&mut g, &[(0, 1)]);
        assert!(validate(&g).iter().any(|x| matches!(x, Violation::DeadEdge { .. })));
    }

    #[test]
    fn rejects_ternary_merges() {
        let mut g = Graph::default();
        let (a, b, c) = (src(&mut g, 0), src(&mut g, 1), src(&mut g, 2));
        let o = snk(&mut g, 0);
        let m = mrg(&mut g, Side::R);
        g.edge(a, m, false, false);
        g.edge(b, m, false, true);
        g.edge(c, m, false, true);
        g.edge(m, o, false, false);
        moves(&mut g, &[(0, 0), (1, 0), (2, 0)]);
        assert!(validate(&g).iter().any(|x| matches!(x, Violation::Degree { .. })));
    }

    #[test]
    fn rejects_cycles() {
        let mut g = Graph::default();
        let (a, o) = (src(&mut g, 0), snk(&mut g, 0));
        let (d, m) = (div(&mut g, Side::R), mrg(&mut g, Side::R));
        g.edge(a, m, false, false);
        g.edge(m, d, false, false);
        g.edge(d, o, true, false);
        g.edge(d, m, false, true);
        moves(&mut g, &[(0, 0)]);
        assert_eq!(validate(&g), vec![Violation::Cycle]);
    }
}
