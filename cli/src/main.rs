use std::process::ExitCode;

const USAGE: &str = "usage: cli --roads N --seed S --svg FILE --json FILE";

struct Args {
    roads: u32,
    seed: u64,
    svg: Option<String>,
    json: Option<String>,
}

fn parse() -> Result<Args, String> {
    let mut a = Args { roads: 4, seed: 1, svg: None, json: None };
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        let value = it.next().ok_or_else(|| format!("{flag} needs a value"))?;
        match flag.as_str() {
            "--roads" => a.roads = value.parse().map_err(|_| format!("bad road count {value}"))?,
            "--seed" => a.seed = value.parse().map_err(|_| format!("bad seed {value}"))?,
            "--svg" => a.svg = Some(value),
            "--json" => a.json = Some(value),
            _ => return Err(format!("unknown flag {flag}")),
        }
    }
    Ok(a)
}

fn write(path: &Option<String>, text: impl FnOnce() -> String) -> Result<(), String> {
    match path {
        Some(p) => std::fs::write(p, text()).map_err(|e| format!("cannot write {p}: {e}")),
        None => Ok(()),
    }
}

fn main() -> ExitCode {
    let args = match parse() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}\n{USAGE}");
            return ExitCode::from(1);
        }
    };
    let junction = match junction_core::generate(args.roads, args.seed) {
        Ok(j) => j,
        Err(e) => {
            eprintln!("cannot route seed {} with {} roads: {e}", args.seed, args.roads);
            return ExitCode::from(2);
        }
    };
    let done = write(&args.json, || junction_core::json::to_json(&junction))
        .and_then(|()| write(&args.svg, || junction_core::svg::to_svg(&junction)));
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(1)
        }
    }
}
