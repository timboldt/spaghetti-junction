//! Grows free-flowing highway interchanges, one road at a time.

pub mod check;
pub mod curve;
pub mod graph;
pub mod grow;
pub mod layout;
pub mod network;
pub mod place;
pub mod render;
pub mod rng;
pub mod search;
pub mod validator;

pub struct Interchange {
    pub network: network::Network,
    pub layout: layout::Layout,
    pub report: check::Report,
}

/// Build the interchange for a seed. An error says why it couldn't be routed; a result has
/// always passed every topology and geometry check.
pub fn generate(roads: usize, seed: u64) -> Result<Interchange, String> {
    if !(3..=12).contains(&roads) {
        return Err(format!("roads must be from 3 to 12, got {roads}"));
    }
    let network = grow::grow(roads, seed)?;
    let layout = layout::Layout::new(&network, seed);
    let report = check::check(&layout);
    if !report.problems.is_empty() {
        return Err(format!("the result breaks the rules: {}", report.problems.join("; ")));
    }
    Ok(Interchange { network, layout, report })
}
