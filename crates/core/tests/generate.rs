//! End to end: real seeds must route, pass every check, and come out the same twice.

use interchange_core::{generate, DEFAULT_DENSITY};
use interchange_core::render::{svg, ColorMode};

fn route(roads: usize, seeds: std::ops::Range<u64>) {
    for seed in seeds {
        let ic = generate(roads, seed, DEFAULT_DENSITY).unwrap_or_else(|e| panic!("{roads} roads, seed {seed}: {e}"));
        let g = &ic.layout.graph;
        // One source and sink per road, and one split and one merge per extra destination.
        assert_eq!(g.nodes.len(), 2 * roads + 2 * roads * (roads - 2));
        assert_eq!(g.edges.len(), roads + 3 * roads * (roads - 2));
        assert!(ic.report.min_radius >= 165.0 && ic.report.min_crossing >= if roads > 8 { 22.0 } else { 28.0 }, "{:?}", ic.report);
    }
}

#[test]
fn three_roads() {
    route(3, 1..7);
}

#[test]
fn four_roads() {
    route(4, 1..7);
}

#[test]
fn five_and_six_roads() {
    route(5, 1..2);
    route(6, 1..3);
}

#[test]
fn seven_and_eight_roads() {
    route(7, 1..2);
    route(8, 1..3);
}

/// The stretch goal; one is enough to notice if it breaks.
#[test]
fn twelve_roads() {
    route(12, 1..2);
}

#[test]
fn same_seed_same_bytes() {
    let (a, b) = (generate(4, 42, DEFAULT_DENSITY).unwrap(), generate(4, 42, DEFAULT_DENSITY).unwrap());
    assert_eq!(a.layout.to_json(), b.layout.to_json());
    assert_eq!(svg(&a.network, 42, ColorMode::Asphalt), svg(&b.network, 42, ColorMode::Asphalt));
}

#[test]
fn impossible_requests_are_reported() {
    assert!(generate(2, 1, DEFAULT_DENSITY).is_err());
}

#[test]
fn density_makes_a_smaller_page_that_still_passes() {
    let (loose, dense) = (generate(4, 7, 0.0).unwrap(), generate(4, 7, 1.0).unwrap());
    assert!(dense.network.plan.page < 0.8 * loose.network.plan.page);
    assert!(dense.report.problems.is_empty());
    assert!(generate(4, 7, 1.5).is_err());
}
