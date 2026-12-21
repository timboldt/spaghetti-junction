//! cargo run --release -p cli -- --roads N --seed S --svg FILE --json FILE
//!
//! Exit code 0 on success, 2 if the seed cannot be routed (reason on stderr), 1 on usage errors.

use std::process::ExitCode;

struct Args {
    roads: usize,
    seed: u64,
    svg: Option<String>,
    json: Option<String>,
    debug: bool,
    quiet: bool,
}

fn parse() -> Result<Args, String> {
    let mut a = Args { roads: 4, seed: 1, svg: None, json: None, debug: false, quiet: false };
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        let mut val = |name: &str| it.next().ok_or(format!("{name} needs a value"));
        match flag.as_str() {
            "--roads" => a.roads = val("--roads")?.parse().map_err(|_| "--roads must be an integer")?,
            "--seed" => a.seed = val("--seed")?.parse().map_err(|_| "--seed must be a non-negative integer")?,
            "--svg" => a.svg = Some(val("--svg")?),
            "--json" => a.json = Some(val("--json")?),
            "--debug" => a.debug = true,
            "--quiet" => a.quiet = true,
            "-h" | "--help" => {
                return Err("usage: cli --roads N --seed S [--svg FILE] [--json FILE] [--debug] [--quiet]".into());
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    if !(2..=12).contains(&a.roads) {
        return Err("--roads must be between 2 and 12".into());
    }
    Ok(a)
}

fn write(path: &Option<String>, body: &str) -> Result<(), String> {
    if let Some(p) = path {
        std::fs::write(p, body).map_err(|e| format!("cannot write {p}: {e}"))?;
    }
    Ok(())
}

fn main() -> ExitCode {
    let args = match parse() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(1);
        }
    };
    let started = std::time::Instant::now();
    let result = spaghetti_core::generate(args.roads, args.seed);
    match result {
        Ok(gen) => {
            if let Err(e) = write(&args.svg, &gen.svg).and_then(|_| write(&args.json, &gen.json)) {
                eprintln!("{e}");
                return ExitCode::from(1);
            }
            if !args.quiet {
                eprintln!("ok: {} roads, seed {}, {} edges, {:.2}s", args.roads, args.seed, gen.edges, started.elapsed().as_secs_f64());
            }
            ExitCode::SUCCESS
        }
        Err(fail) => {
            eprintln!("unroutable: {} roads, seed {}: {}", args.roads, args.seed, fail.reason);
            if args.debug {
                if let Some(svg) = &fail.svg {
                    let _ = write(&args.svg, svg);
                }
                if let Some(json) = &fail.json {
                    let _ = write(&args.json, json);
                }
            }
            ExitCode::from(2)
        }
    }
}
