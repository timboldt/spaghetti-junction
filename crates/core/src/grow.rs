//! Grow the interchange: freeways first, then one connection at a time.

use crate::graph::{all_movements, Movement};
use crate::network::Network;
use crate::place::{plan, Plan};
use crate::rng::Rng;
use crate::search::{find_ramp, Taste};
use crate::curve::wrap;

/// Growth orders tried per picture. Fixed, not timed, so output never depends on the machine.
pub const ATTEMPTS: u64 = 32;
/// Attempts run in rounds; each round gives up on anything worse than the best so far.
const ROUND: u64 = 8;

#[derive(Debug)]
pub enum Failure {
    /// No ramp could be found for this connection.
    Stuck(Movement),
    /// Already costlier than a finished attempt.
    Beaten,
}
type Outcome = Result<(f64, Network), Failure>;

/// One complete growth attempt: the network and its total cost.
pub fn attempt(plan: &Plan, seed: u64, k: u64, bound: f64) -> Outcome {
    let mut look = Rng::new(seed, 2);
    let taste = Taste {
        gentle: look.range(3.0, 6.0),
        crossing: look.range(170.0, 330.0),
        freeway_node: look.range(150.0, 900.0),
        loopiness: look.range(500.0, 1500.0),
        loop_ramp: look.range(500.0, 2800.0),
    };
    let mut net = Network::new(plan.clone());
    let mut rng = Rng::new(seed, 100 + k);
    // Left turns first: they are the hard ones, and right turns fit in around them. A few
    // attempts go the other way round, for layouts where that is what works.
    let easy_first = k % 4 == 3;
    let noise = 0.6 + 0.35 * (k % 8) as f64;
    let mut todo: Vec<(f64, Movement)> = all_movements(plan.roads.len())
        .into_iter()
        .filter(|m| !plan.trunks.iter().any(|t| (t.0, t.1) == (m.from, m.to) || (t.1, t.0) == (m.from, m.to)))
        .map(|m| {
            let turn = wrap(plan.roads[m.to].pose.th + std::f64::consts::PI - plan.roads[m.from].pose.th);
            let rank = match (easy_first, turn > 0.0) {
                (true, true) => turn,
                (true, false) => 2.0 - turn,
                (false, true) => 2.0 + turn,
                (false, false) => -turn,
            };
            (rank + rng.range(0.0, noise), m)
        })
        .collect();
    todo.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut total = 0.0;
    for (_, m) in todo {
        let found = find_ramp(&net, &taste, m.from, m.to).ok_or(Failure::Stuck(m))?;
        // Weigh the worst ramps more: one long detour spoils the picture.
        total += found.cost * (found.cost.max(0.0) / 4000.0).sqrt();
        if total >= bound {
            return Err(Failure::Beaten);
        }
        net.add(found.strand);
    }
    Ok((total, net))
}

/// Best of all attempts, or the connections that couldn't be made.
pub fn grow(n: usize, seed: u64) -> Result<Network, String> {
    grow_with(n, seed, run_parallel).map(|b| b.1)
}

/// The same result as `grow` on a single thread, with its cost.
pub fn grow_serial(n: usize, seed: u64) -> Result<(f64, Network), String> {
    grow_with(n, seed, run_serial)
}

type Runner = fn(&Plan, u64, std::ops::Range<u64>, f64) -> Vec<Outcome>;

fn grow_with(n: usize, seed: u64, run: Runner) -> Result<(f64, Network), String> {
    let plan = plan(n, seed);
    let mut stuck: Vec<Movement> = Vec::new();
    let mut best: Option<(f64, Network)> = None;
    for first in (0..ATTEMPTS).step_by(ROUND as usize) {
        let bound = best.as_ref().map_or(f64::INFINITY, |b| b.0);
        for outcome in run(&plan, seed, first..first + ROUND, bound) {
            match outcome {
                Ok(found) if best.as_ref().is_none_or(|b| found.0 < b.0) => best = Some(found),
                Err(Failure::Stuck(m)) if !stuck.contains(&m) => stuck.push(m),
                _ => {}
            }
        }
    }
    best.ok_or_else(|| {
        let list: Vec<String> = stuck.iter().map(|m| format!("{} to {}", m.from, m.to)).collect();
        format!("no room for a ramp in any of {ATTEMPTS} growth orders (stuck on road {})", list.join(", road "))
    })
}

fn run_serial(plan: &Plan, seed: u64, ks: std::ops::Range<u64>, bound: f64) -> Vec<Outcome> {
    ks.map(|k| attempt(plan, seed, k, bound)).collect()
}

/// One thread per attempt, collected in order so results don't depend on timing.
#[cfg(not(target_arch = "wasm32"))]
fn run_parallel(plan: &Plan, seed: u64, ks: std::ops::Range<u64>, bound: f64) -> Vec<Outcome> {
    std::thread::scope(|scope| {
        let hands: Vec<_> = ks.map(|k| scope.spawn(move || attempt(plan, seed, k, bound))).collect();
        hands.into_iter().map(|h| h.join().expect("growth thread panicked")).collect()
    })
}

#[cfg(target_arch = "wasm32")]
fn run_parallel(plan: &Plan, seed: u64, ks: std::ops::Range<u64>, bound: f64) -> Vec<Outcome> {
    run_serial(plan, seed, ks, bound)
}
