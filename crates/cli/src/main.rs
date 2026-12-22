//! `cli --roads N --seed S --svg FILE --json FILE [--density 0..1] [--color asphalt|route]`

use interchange_core::render::{svg, ColorMode};
use std::process::ExitCode;

const USAGE: &str = "usage: cli --roads N --seed S [--svg FILE] [--json FILE] [--density 0..1] [--color asphalt|route] [--stats]";

struct Args {
    roads: usize,
    seed: u64,
    density: f64,
    svg: Option<String>,
    json: Option<String>,
    color: ColorMode,
    stats: bool,
}

fn parse() -> Result<Args, String> {
    let mut a = Args { roads: 6, seed: 1, density: interchange_core::DEFAULT_DENSITY, svg: None, json: None, color: ColorMode::Asphalt, stats: false };
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        if flag == "--stats" {
            a.stats = true;
            continue;
        }
        let v = it.next().ok_or(format!("{flag} needs a value"))?;
        let bad = |_| format!("bad value for {flag}: {v}");
        match flag.as_str() {
            "--roads" => a.roads = v.parse().map_err(bad)?,
            "--seed" => a.seed = v.parse().map_err(bad)?,
            "--density" => match v.parse() {
                Ok(d) if (0.0..=1.0).contains(&d) => a.density = d,
                _ => return Err(format!("--density must be from 0 to 1, got {v}")),
            },
            "--svg" => a.svg = Some(v),
            "--json" => a.json = Some(v),
            "--color" if v == "asphalt" => a.color = ColorMode::Asphalt,
            "--color" if v == "route" => a.color = ColorMode::Route,
            _ => return Err(format!("unknown option {flag} {v}")),
        }
    }
    Ok(a)
}

fn main() -> ExitCode {
    let args = match parse() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}\n{USAGE}");
            return ExitCode::from(1);
        }
    };
    let ic = match interchange_core::generate(args.roads, args.seed, args.density) {
        Ok(ic) => ic,
        Err(e) => {
            eprintln!("cannot route {} roads with seed {}: {e}", args.roads, args.seed);
            return ExitCode::from(2);
        }
    };
    if args.stats {
        let r = &ic.report;
        println!(
            "seed {} edges {} min radius {:.0} ft, {} crossings, shallowest {:.0} degrees, up to {:.0} ft high, slopes to {:.1}%, {:.1} ft under bridges",
            args.seed, ic.layout.graph.edges.len(), r.min_radius, r.crossings, r.min_crossing, r.top, 100.0 * r.max_grade, r.min_clear
        );
    }
    let files = [
        (args.svg, svg(&ic.network, &ic.heights, args.seed, args.color)),
        (args.json, ic.layout.to_json()),
    ];
    for (path, text) in files {
        if let Some(path) = path {
            if let Err(e) = std::fs::write(&path, text) {
                eprintln!("cannot write {path}: {e}");
                return ExitCode::from(1);
            }
        }
    }
    ExitCode::SUCCESS
}
