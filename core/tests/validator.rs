//! Port of test/validator.test.ts.

use spaghetti_core::graph::*;
use spaghetti_core::validator::{validate, Violation};

fn movements(pairs: &[(usize, usize)]) -> Vec<Movement> {
    pairs.iter().enumerate().map(|(id, &(from, to))| Movement { id, from, to }).collect()
}

fn kinds(v: &[Violation]) -> Vec<&'static str> {
    v.iter().map(|x| x.kind()).collect()
}

#[test]
fn accepts_two_roads_with_direct_crossover_ramps() {
    let mut b = GraphBuilder::new();
    let in0 = b.source(0);
    let in1 = b.source(1);
    let out0 = b.sink(0);
    let out1 = b.sink(1);
    b.edge(in0, out1);
    b.edge(in1, out0);
    let g = b.build(movements(&[(0, 1), (1, 0)]));
    assert_eq!(validate(&g), vec![]);
}

#[test]
fn accepts_an_all_diverge_fan_out_run() {
    let mut b = GraphBuilder::new();
    let in0 = b.source(0);
    let s1 = b.sink(1);
    let s2 = b.sink(2);
    let s3 = b.sink(3);
    let d1 = b.diverge(Side::R);
    let d2 = b.diverge(Side::L);
    b.edge(in0, d1);
    b.edge_with(d1, s1, true, false);
    b.edge(d1, d2);
    b.edge_with(d2, s2, true, false);
    b.edge(d2, s3);
    let g = b.build(movements(&[(0, 1), (0, 2), (0, 3)]));
    assert_eq!(validate(&g), vec![]);
}

#[test]
fn accepts_an_all_merge_fan_in_run() {
    let mut b = GraphBuilder::new();
    let in1 = b.source(1);
    let in2 = b.source(2);
    let in3 = b.source(3);
    let out0 = b.sink(0);
    let m1 = b.merge(Side::R);
    let m2 = b.merge(Side::L);
    b.edge(in1, m1);
    b.edge_with(in2, m1, false, true);
    b.edge(m1, m2);
    b.edge_with(in3, m2, false, true);
    b.edge(m2, out0);
    let g = b.build(movements(&[(1, 0), (2, 0), (3, 0)]));
    assert_eq!(validate(&g), vec![]);
}

/// Shared shape for the deque tests: In_0 and In_1 merge (side `ms`), then diverge (side `ds`)
/// to Out_3 (branch) and Out_2 (continue).
fn merge_then_diverge(ms: Side, ds: Side, pairs: &[(usize, usize)]) -> InterchangeGraph {
    let mut b = GraphBuilder::new();
    let in0 = b.source(0);
    let in1 = b.source(1);
    let out2 = b.sink(2);
    let out3 = b.sink(3);
    let m = b.merge(ms);
    let d = b.diverge(ds);
    b.edge(in0, m);
    b.edge_with(in1, m, false, true);
    b.edge(m, d);
    b.edge_with(d, out3, true, false);
    b.edge(d, out2);
    b.build(movements(pairs))
}

#[test]
fn accepts_a_benign_merge_then_diverge() {
    let g = merge_then_diverge(Side::R, Side::R, &[(0, 2), (1, 3)]);
    assert_eq!(validate(&g), vec![]);
}

#[test]
fn rejects_the_cloverleaf_weave() {
    let g = merge_then_diverge(Side::R, Side::R, &[(0, 3), (1, 2)]);
    assert!(kinds(&validate(&g)).contains(&"weave"));
}

#[test]
fn accepts_the_same_shape_when_the_exit_is_opposite_the_joiner() {
    let g = merge_then_diverge(Side::R, Side::L, &[(0, 3), (1, 2)]);
    assert_eq!(validate(&g), vec![]);
}

#[test]
fn reports_exactly_the_missing_movement() {
    let mut b = GraphBuilder::new();
    let in0 = b.source(0);
    let in1 = b.source(1);
    let out0 = b.sink(0);
    let out1 = b.sink(1);
    b.edge(in0, out1);
    b.edge(in1, out0);
    let g = b.build(movements(&[(0, 1), (1, 0), (0, 0)]));
    let v = validate(&g);
    assert_eq!(v.len(), 1);
    match &v[0] {
        Violation::Unreachable { movement } => assert_eq!((movement.from, movement.to), (0, 0)),
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn reports_ambiguous_routing() {
    let mut b = GraphBuilder::new();
    let in0 = b.source(0);
    let out1 = b.sink(1);
    let d = b.diverge(Side::R);
    let m = b.merge(Side::R);
    b.edge(in0, d);
    b.edge_with(d, m, true, true);
    b.edge(d, m);
    b.edge(m, out1);
    let g = b.build(movements(&[(0, 1)]));
    assert!(kinds(&validate(&g)).contains(&"ambiguous"));
}

#[test]
fn reports_dead_edges() {
    let mut b = GraphBuilder::new();
    let in0 = b.source(0);
    let out1 = b.sink(1);
    let in2 = b.source(2);
    let out3 = b.sink(3);
    b.edge(in0, out1);
    b.edge(in2, out3);
    let g = b.build(movements(&[(0, 1)]));
    assert!(kinds(&validate(&g)).contains(&"dead-edge"));
}

#[test]
fn rejects_ternary_merges_and_at_grade_nodes() {
    let mut b = GraphBuilder::new();
    let in0 = b.source(0);
    let in1 = b.source(1);
    let in2 = b.source(2);
    let out0 = b.sink(0);
    let m = b.merge(Side::R);
    b.edge(in0, m);
    b.edge_with(in1, m, false, true);
    b.edge_with(in2, m, false, true);
    b.edge(m, out0);
    let g = b.build(movements(&[(0, 0), (1, 0), (2, 0)]));
    assert!(kinds(&validate(&g)).contains(&"degree"));
}

#[test]
fn rejects_directed_cycles() {
    let mut b = GraphBuilder::new();
    let in0 = b.source(0);
    let out0 = b.sink(0);
    let d = b.diverge(Side::R);
    let m = b.merge(Side::R);
    b.edge(in0, m);
    b.edge(m, d);
    b.edge_with(d, out0, true, false);
    b.edge_with(d, m, false, true);
    let g = b.build(movements(&[(0, 0)]));
    assert!(kinds(&validate(&g)).contains(&"cycle"));
}
