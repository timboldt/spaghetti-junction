//! Top-level generation: placement, through freeways, ramp growth, final verification.

use crate::grow::*;
use crate::net::*;
use crate::output::Interchange;
use crate::place::*;
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct Options {
    /// Wall-clock budget; None for unlimited (e.g. in WASM, where no clock is available).
    pub time_budget: Option<Duration>,
    pub max_attempts: u64,
}

impl Default for Options {
    fn default() -> Self {
        Options { time_budget: Some(Duration::from_secs(40)), max_attempts: 60 }
    }
}

pub fn generate(n: usize, seed: i64, opts: &Options) -> Result<Interchange, String> {
    if !(3..=12).contains(&n) {
        return Err(format!("roads must be between 3 and 12, got {n}"));
    }
    let deadline = opts.time_budget.map(|d| Instant::now() + d);
    let mut last = String::from("no attempt completed");
    for attempt in 0..opts.max_attempts {
        if let Some(d) = deadline {
            if Instant::now() > d {
                break;
            }
        }
        let layout = make_layout(n, seed as u64, attempt);
        let mut net = Net::new(n, layout.half, layout.roads);
        if !build_spines(&mut net, &layout.pairs) {
            last = format!("attempt {attempt}: through freeways do not fit");
            continue;
        }
        let prm = Params {
            salt: attempt,
            noise: if attempt == 0 { 0.0 } else { 0.06 },
            ..Params::default()
        };
        if let Err(e) = grow(&mut net, &prm, deadline) {
            last = format!("attempt {attempt}: {e}");
            continue;
        }
        let ic = Interchange::from_net(&net, seed);
        let issues = ic.check();
        if issues.is_empty() {
            return Ok(ic);
        }
        last = format!("attempt {attempt}: final check failed: {}", issues[0]);
    }
    Err(last)
}
