//! Port of test/validator.test.ts, plus the splits-before-merges rule.

use interchange_core::graph::{Graph, Movement, NodeKind::*, Side::*};
use interchange_core::validator::{validate, validate_weaving, Violation};

fn moves(g: &mut Graph, pairs: &[(usize, usize)]) {
    g.movements = pairs.iter().map(|&(from, to)| Movement { from, to }).collect();
}

#[test]
fn accepts_two_roads_with_direct_ramps() {
    let mut g = Graph::default();
    let (i0, i1) = (g.node(Source(0)), g.node(Source(1)));
    let (o0, o1) = (g.node(Sink(0)), g.node(Sink(1)));
    g.edge(i0, o1, false, false);
    g.edge(i1, o0, false, false);
    moves(&mut g, &[(0, 1), (1, 0)]);
    assert_eq!(validate(&g), vec![]);
}

#[test]
fn accepts_all_diverge_fan_out() {
    let mut g = Graph::default();
    let i0 = g.node(Source(0));
    let (s1, s2, s3) = (g.node(Sink(1)), g.node(Sink(2)), g.node(Sink(3)));
    let (d1, d2) = (g.node(Diverge(R)), g.node(Diverge(L)));
    g.edge(i0, d1, false, false);
    g.edge(d1, s1, true, false);
    g.edge(d1, d2, false, false);
    g.edge(d2, s2, true, false);
    g.edge(d2, s3, false, false);
    moves(&mut g, &[(0, 1), (0, 2), (0, 3)]);
    assert_eq!(validate(&g), vec![]);
}

#[test]
fn accepts_all_merge_fan_in() {
    let mut g = Graph::default();
    let (i1, i2, i3) = (g.node(Source(1)), g.node(Source(2)), g.node(Source(3)));
    let o0 = g.node(Sink(0));
    let (m1, m2) = (g.node(Merge(R)), g.node(Merge(L)));
    g.edge(i1, m1, false, false);
    g.edge(i2, m1, false, true);
    g.edge(m1, m2, false, false);
    g.edge(i3, m2, false, true);
    g.edge(m2, o0, false, false);
    moves(&mut g, &[(1, 0), (2, 0), (3, 0)]);
    assert_eq!(validate(&g), vec![]);
}

/// In_0 on the carriageway, In_1 merges right, then a diverge on `side` to Out_3.
fn merge_then_diverge(side: interchange_core::graph::Side, pairs: &[(usize, usize)]) -> Graph {
    let mut g = Graph::default();
    let (i0, i1) = (g.node(Source(0)), g.node(Source(1)));
    let (o2, o3) = (g.node(Sink(2)), g.node(Sink(3)));
    let (m, d) = (g.node(Merge(R)), g.node(Diverge(side)));
    g.edge(i0, m, false, false);
    g.edge(i1, m, false, true);
    g.edge(m, d, false, false);
    g.edge(d, o3, true, false);
    g.edge(d, o2, false, false);
    moves(&mut g, pairs);
    g
}

#[test]
fn weaving_benign_enter_right_exit_right() {
    let g = merge_then_diverge(R, &[(0, 2), (1, 3)]);
    assert_eq!(validate_weaving(&g), vec![]);
    // The new design forbids any split after a merge, even a harmless one.
    assert!(validate(&g).iter().any(|v| matches!(v, Violation::SplitAfterMerge { .. })));
}

#[test]
fn weaving_rejects_the_cloverleaf_weave() {
    let g = merge_then_diverge(R, &[(0, 3), (1, 2)]);
    assert!(validate_weaving(&g).iter().any(|v| matches!(v, Violation::Weave { .. })));
}

#[test]
fn weaving_accepts_exit_opposite_the_joiner() {
    let g = merge_then_diverge(L, &[(0, 3), (1, 2)]);
    assert_eq!(validate_weaving(&g), vec![]);
}

#[test]
fn reports_exactly_the_missing_movement() {
    let mut g = Graph::default();
    let (i0, i1) = (g.node(Source(0)), g.node(Source(1)));
    let (o0, o1) = (g.node(Sink(0)), g.node(Sink(1)));
    g.edge(i0, o1, false, false);
    g.edge(i1, o0, false, false);
    moves(&mut g, &[(0, 1), (1, 0), (0, 0)]);
    assert_eq!(validate(&g), vec![Violation::Unreachable { movement: Movement { from: 0, to: 0 } }]);
}

#[test]
fn reports_ambiguous_routing() {
    let mut g = Graph::default();
    let (i0, o1) = (g.node(Source(0)), g.node(Sink(1)));
    let (d, m) = (g.node(Diverge(R)), g.node(Merge(R)));
    g.edge(i0, d, false, false);
    g.edge(d, m, true, true);
    g.edge(d, m, false, false);
    g.edge(m, o1, false, false);
    moves(&mut g, &[(0, 1)]);
    assert!(validate(&g).iter().any(|v| matches!(v, Violation::Ambiguous { count: 2, .. })));
}

#[test]
fn reports_dead_edges() {
    let mut g = Graph::default();
    let (i0, o1) = (g.node(Source(0)), g.node(Sink(1)));
    let (i2, o3) = (g.node(Source(2)), g.node(Sink(3)));
    g.edge(i0, o1, false, false);
    g.edge(i2, o3, false, false);
    moves(&mut g, &[(0, 1)]);
    assert_eq!(validate(&g), vec![Violation::DeadEdge { edge: 1 }]);
}

#[test]
fn rejects_ternary_merges() {
    let mut g = Graph::default();
    let (i0, i1, i2) = (g.node(Source(0)), g.node(Source(1)), g.node(Source(2)));
    let (o0, m) = (g.node(Sink(0)), g.node(Merge(R)));
    g.edge(i0, m, false, false);
    g.edge(i1, m, false, true);
    g.edge(i2, m, false, true);
    g.edge(m, o0, false, false);
    moves(&mut g, &[(0, 0), (1, 0), (2, 0)]);
    assert!(validate(&g).iter().any(|v| matches!(v, Violation::Degree { .. })));
}

#[test]
fn rejects_directed_cycles() {
    let mut g = Graph::default();
    let (i0, o0) = (g.node(Source(0)), g.node(Sink(0)));
    let (d, m) = (g.node(Diverge(R)), g.node(Merge(R)));
    g.edge(i0, m, false, false);
    g.edge(m, d, false, false);
    g.edge(d, o0, true, false);
    g.edge(d, m, false, true);
    moves(&mut g, &[(0, 0)]);
    assert_eq!(validate(&g), vec![Violation::Cycle]);
}
