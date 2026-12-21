use junction_core::{generate, svg, Options};
use std::process::exit;

fn usage() -> ! {
    eprintln!("usage: cli --roads N --seed S [--svg FILE] [--json FILE]");
    exit(1)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (mut roads, mut seed, mut svg_path, mut json_path) = (None, None, None, None);
    let mut view: Option<(f64, f64, f64)> = None;
    let mut i = 0;
    while i < args.len() {
        let val = |i: usize| args.get(i + 1).cloned().unwrap_or_else(|| usage());
        match args[i].as_str() {
            "--roads" => roads = val(i).parse::<usize>().ok(),
            "--seed" => seed = val(i).parse::<i64>().ok(),
            "--svg" => svg_path = Some(val(i)),
            "--json" => json_path = Some(val(i)),
            "--view" => {
                let v: Vec<f64> = val(i).split(',').filter_map(|x| x.parse().ok()).collect();
                if v.len() == 3 {
                    view = Some((v[0], v[1], v[2]));
                }
            }
            _ => usage(),
        }
        i += 2;
    }
    let (roads, seed) = match (roads, seed) {
        (Some(r), Some(s)) => (r, s),
        _ => usage(),
    };
    if !(3..=12).contains(&roads) {
        eprintln!("--roads must be between 3 and 12");
        exit(1);
    }
    match generate(roads, seed, &Options::default()) {
        Ok(ic) => {
            if let Some(p) = svg_path {
                std::fs::write(&p, svg::render_view(&ic, view)).unwrap_or_else(|e| {
                    eprintln!("cannot write {p}: {e}");
                    exit(1)
                });
            }
            if let Some(p) = json_path {
                std::fs::write(&p, ic.to_json()).unwrap_or_else(|e| {
                    eprintln!("cannot write {p}: {e}");
                    exit(1)
                });
            }
        }
        Err(e) => {
            eprintln!("unroutable: roads={roads} seed={seed}: {e}");
            exit(2);
        }
    }
}
