//! Route many seeds and summarize: `sweep ROADS FIRST COUNT [DENSITY]`. Seeds run in parallel, each
//! on one thread, so the time shown is CPU time for a whole picture.

use interchange_core::{check::check, grow::grow_serial, heights::Heights, layout::Layout};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let a: Vec<u64> = args.iter().take(3).map(|s| s.parse().expect("a number")).collect();
    let (roads, first, count) = (a[0] as usize, a[1], a[2]);
    let density: f64 = args.get(3).map_or(interchange_core::DEFAULT_DENSITY, |s| s.parse().expect("a density from 0 to 1"));
    let next = AtomicU64::new(first);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let mut rows: Vec<(u64, f64, Result<(f64, f64, f64, f64, f64, f64), String>)> = std::thread::scope(|s| {
        let hands: Vec<_> = (0..threads)
            .map(|_| {
                s.spawn(|| {
                    let mut out = Vec::new();
                    loop {
                        let seed = next.fetch_add(1, SeqCst);
                        if seed >= first + count {
                            return out;
                        }
                        let t = Instant::now();
                        let r = grow_serial(roads, seed, density).and_then(|(cost, net, choice)| {
                            let r = check(&Layout::new(&net, &Heights::new(&net, &choice), seed));
                            if r.problems.is_empty() { 
                                let d = net.detours();
                                let n = d.len() as f64;
                                let worst = d.iter().copied().fold(0.0, f64::max);
                                Ok((cost, r.min_radius, r.min_crossing, d.iter().sum::<f64>() / n, worst, net.wobbles() as f64 / n))
                             } else { Err(r.problems.join("; ")) }
                        });
                        out.push((seed, t.elapsed().as_secs_f64(), r));
                    }
                })
            })
            .collect();
        hands.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    rows.sort_by_key(|r| r.0);
    let (mut mean, mut worst, mut wobbles) = (0.0, 0.0, 0.0);
    let (mut ok, mut cost, mut radius, mut angle) = (0, 0.0, f64::INFINITY, 90.0f64);
    for (seed, _, r) in &rows {
        match r {
            Ok(r) => {
                ok += 1;
                cost += r.0;
                mean += r.3;
                worst += r.4;
                wobbles += r.5;
                radius = radius.min(r.1);
                angle = angle.min(r.2);
            }
            Err(e) => println!("FAIL {seed}: {e}"),
        }
    }
    let secs: Vec<f64> = rows.iter().map(|r| r.1).collect();
    println!(
        "{roads} roads: {ok}/{count} ok, mean cost {:.0}, min radius {radius:.0}, min crossing {angle:.0}, CPU s mean {:.1} max {:.1}",
        cost / ok.max(1) as f64,
        secs.iter().sum::<f64>() / count as f64,
        secs.iter().copied().fold(0.0, f64::max)
    );
    let n = ok.max(1) as f64;
    println!("  trip length over direct: mean {:.2}, worst in a picture {:.2}; {:.2} bend changes per ramp", mean / n, worst / n, wobbles / n);
}
