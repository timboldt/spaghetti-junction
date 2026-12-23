//! Grows free-flowing highway interchanges, one road at a time.

pub mod check;
pub mod curve;
pub mod graph;
pub mod grow;
pub mod heights;
pub mod layout;
pub mod network;
pub mod place;
pub mod render;
pub mod rng;
pub mod search;
pub mod traffic;
pub mod validator;

pub struct Interchange {
    pub network: network::Network,
    pub heights: heights::Heights,
    pub layout: layout::Layout,
    pub report: check::Report,
}

/// Halfway between a spider web and a knot.
pub const DEFAULT_DENSITY: f64 = 0.5;

/// Build the interchange for a seed. An error says why it couldn't be routed; a result has
/// always passed every topology and geometry check.
/// `density` runs from 0 (spread out) to 1 (a dense tangle).
pub fn generate(roads: usize, seed: u64, density: f64) -> Result<Interchange, String> {
    if !(3..=12).contains(&roads) {
        return Err(format!("roads must be from 3 to 12, got {roads}"));
    }
    if !(0.0..=1.0).contains(&density) {
        return Err(format!("density must be from 0 to 1, got {density}"));
    }
    let (network, choice) = grow::grow(roads, seed, density)?;
    finish(network, &choice, seed)
}

/// Settle the heights, and check everything.
pub fn finish(mut network: network::Network, choice: &heights::Choice, seed: u64) -> Result<Interchange, String> {
    let heights = heights::Heights::new(&network, choice);
    network.set_over(&choice.over);
    let layout = layout::Layout::new(&network, &heights, seed);
    let report = check::check(&layout);
    if !report.problems.is_empty() {
        return Err(format!("the result breaks the rules: {}", report.problems.join("; ")));
    }
    Ok(Interchange { network, heights, layout, report })
}
