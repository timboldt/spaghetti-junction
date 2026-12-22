//! Grow the interchange: freeways first, then one connection at a time.

use crate::graph::{all_movements, Movement};
use crate::network::Network;
use crate::place::{plan, Plan};
use crate::rng::Rng;
use crate::search::{find_ramp, Taste};
use crate::curve::wrap;

/// Growth orders tried per picture. Fixed, not timed, so output never depends on the machine.
pub const ATTEMPTS: u64 = 24;

/// One complete growth attempt: the network and its total cost.
pub fn attempt(plan: &Plan, seed: u64, k: u64) -> Result<(f64, Network), Movement> {
    let mut look = Rng::new(seed, 2);
    let taste = Taste {
        gentle: look.range(1.6, 3.2),
        crossing: look.range(170.0, 330.0),
        freeway_node: look.range(150.0, 420.0),
        loopiness: look.range(150.0, 900.0),
    };
    let mut net = Network::new(plan.clone());
    let mut rng = Rng::new(seed, 100 + k);
    // Roughly easiest first: right turns, then ever longer left turns.
    let noise = 0.6 + 0.35 * (k % 8) as f64;
    let mut todo: Vec<(f64, Movement)> = all_movements(plan.roads.len())
        .into_iter()
        .filter(|m| !plan.trunks.iter().any(|t| (t.0, t.1) == (m.from, m.to) || (t.1, t.0) == (m.from, m.to)))
        .map(|m| {
            let turn = wrap(plan.roads[m.to].pose.th + std::f64::consts::PI - plan.roads[m.from].pose.th);
            (if turn > 0.0 { turn } else { 2.0 - turn } + rng.range(0.0, noise), m)
        })
        .collect();
    todo.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut total = 0.0;
    for (_, m) in todo {
        let found = find_ramp(&net, &taste, m.from, m.to).ok_or(m)?;
        total += found.cost;
        net.add(found.strand);
    }
    Ok((total, net))
}

/// Best of all attempts, or the connections that couldn't be made.
pub fn grow(n: usize, seed: u64) -> Result<Network, String> {
    let plan = plan(n, seed);
    let results = run_all(&plan, seed);
    let mut stuck: Vec<Movement> = Vec::new();
    let mut best: Option<(f64, Network)> = None;
    for r in results {
        match r {
            Ok((cost, net)) => {
                if best.as_ref().is_none_or(|b| cost < b.0) {
                    best = Some((cost, net));
                }
            }
            Err(m) if !stuck.contains(&m) => stuck.push(m),
            Err(_) => {}
        }
    }
    best.map(|b| b.1).ok_or_else(|| {
        let list: Vec<String> = stuck.iter().map(|m| format!("{} to {}", m.from, m.to)).collect();
        format!("no room for a ramp in any of {ATTEMPTS} growth orders (stuck on road {})", list.join(", road "))
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn run_all(plan: &Plan, seed: u64) -> Vec<Result<(f64, Network), Movement>> {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()) as u64;
    let mut all: Vec<_> = std::thread::scope(|scope| {
        let hands: Vec<_> = (0..threads)
            .map(|t| {
                scope.spawn(move || {
                    (t..ATTEMPTS).step_by(threads as usize).map(|k| (k, attempt(plan, seed, k))).collect::<Vec<_>>()
                })
            })
            .collect();
        hands.into_iter().flat_map(|h| h.join().expect("growth thread panicked")).collect()
    });
    all.sort_by_key(|r| r.0); // results must not depend on thread timing
    all.into_iter().map(|r| r.1).collect()
}

#[cfg(target_arch = "wasm32")]
fn run_all(plan: &Plan, seed: u64) -> Vec<Result<(f64, Network), Movement>> {
    (0..ATTEMPTS).map(|k| attempt(plan, seed, k)).collect()
}
