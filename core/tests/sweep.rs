//! Seed sweeps. `cargo test --release -p junction-core --test sweep -- --ignored --nocapture`
//! with SWEEP_ROADS, SWEEP_FROM, SWEEP_TO (exclusive) environment variables.

use junction_core::{generate, Options};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

fn env_u64(k: &str, d: u64) -> u64 {
    std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d)
}

#[test]
fn quick_seeds_are_valid() {
    for n in [3usize, 4] {
        for seed in 1..=3i64 {
            let ic = generate(n, seed, &Options::default()).unwrap_or_else(|e| panic!("n={n} seed={seed}: {e}"));
            assert_eq!(ic.check(), Vec::<String>::new(), "n={n} seed={seed}");
            // Same arguments, same bytes.
            let again = generate(n, seed, &Options::default()).unwrap();
            assert_eq!(ic.to_json(), again.to_json());
        }
    }
}

#[test]
#[ignore]
fn sweep() {
    let n = env_u64("SWEEP_ROADS", 4) as usize;
    let from = env_u64("SWEEP_FROM", 1);
    let to = env_u64("SWEEP_TO", 101);
    let next = Arc::new(AtomicU64::new(from));
    let results = Arc::new(Mutex::new(Vec::new()));
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).min(8);
    let mut hs = Vec::new();
    for _ in 0..threads {
        let (next, results) = (next.clone(), results.clone());
        hs.push(std::thread::spawn(move || loop {
            let seed = next.fetch_add(1, Ordering::SeqCst) as i64;
            if seed as u64 >= to {
                break;
            }
            let t = Instant::now();
            let r = generate(n, seed, &Options::default());
            let secs = t.elapsed().as_secs_f64();
            let status = match r {
                Ok(ic) => {
                    let issues = ic.check();
                    if issues.is_empty() {
                        "ok".to_string()
                    } else {
                        format!("INVALID {}", issues[0])
                    }
                }
                Err(e) => format!("FAIL {e}"),
            };
            results.lock().unwrap().push((seed, secs, status));
        }));
    }
    for h in hs {
        h.join().unwrap();
    }
    let mut r = results.lock().unwrap().clone();
    r.sort_by_key(|x| x.0);
    let bad: Vec<_> = r.iter().filter(|x| x.2 != "ok").collect();
    let max_t = r.iter().map(|x| x.1).fold(0.0, f64::max);
    let mean_t = r.iter().map(|x| x.1).sum::<f64>() / r.len() as f64;
    for b in &bad {
        println!("seed {} ({:.1}s): {}", b.0, b.1, b.2);
    }
    println!("roads={n} seeds {from}..{to}: {} ok, {} bad, mean {mean_t:.1}s, max {max_t:.1}s", r.len() - bad.len(), bad.len());
}
