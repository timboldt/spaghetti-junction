//! End-to-end: generated interchanges pass the topological validator and the output
//! format's geometric rules, and the same arguments give the same bytes.

use spaghetti_core::{generate, output, validator};

fn check(roads: usize, seed: u64) {
    let g = generate(roads, seed).unwrap_or_else(|f| panic!("{roads} roads seed {seed}: {}", f.reason));
    let out = output::to_output(&g.net, seed).unwrap();
    assert_eq!(validator::validate(&out.graph()), vec![], "{roads} roads seed {seed}");
    assert_eq!(out.check_geometry(), Vec::<String>::new(), "{roads} roads seed {seed}");
    assert!(g.json.starts_with(&format!("{{\"version\":1,\"roads\":{roads},\"seed\":{seed},")));
}

#[test]
fn three_roads() {
    for seed in [1, 2, 3, 72] {
        check(3, seed);
    }
}

#[test]
fn four_roads() {
    for seed in [1, 20] {
        check(4, seed);
    }
}

#[test]
fn deterministic() {
    let a = generate(3, 5).ok().unwrap();
    let b = generate(3, 5).ok().unwrap();
    assert_eq!(a.json, b.json);
    assert_eq!(a.svg, b.svg);
}
