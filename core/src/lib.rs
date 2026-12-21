//! Spaghetti Junction core: grow a free-flowing interchange one road at a time.

pub mod geom;
pub mod graph;
pub mod grow;
pub mod layout;
pub mod network;
pub mod output;
pub mod rng;
pub mod svg;
pub mod validator;

use network::Network;

/// A successfully generated interchange.
pub struct Generated {
    pub net: Network,
    pub svg: String,
    pub json: String,
    pub edges: usize,
}

/// Why a seed could not be routed. `svg` holds a partial picture for debugging.
pub struct Failure {
    pub reason: String,
    pub svg: Option<String>,
    pub json: Option<String>,
}

/// Generate the interchange for `roads` roads and `seed`, validate it, and render it.
pub fn generate(roads: usize, seed: u64) -> Result<Generated, Failure> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(45);
    let base = layout::initial_network(roads, seed);
    let mut order = grow::pending_movements(&base);
    if let Ok(o) = std::env::var("SJ_ORDER") {
        order = o.split(',').map(|m| { let (a, b) = m.split_once('-').unwrap(); (a.parse().unwrap(), b.parse().unwrap()) }).collect();
    }
    let mut last = None;
    let attempts = if std::env::var_os("SJ_NORETRY").is_some() { 1 } else { 6 };
    let log = |r: &grow::GrowResult| {
        if std::env::var_os("SJ_LOG").is_some() {
            for l in &r.log {
                eprintln!("  {l}");
            }
            eprintln!("  total cost {:.0}, worst ratio {:.2}", r.cost, r.worst);
        }
    };
    for _attempt in 0..attempts {
        let r = grow::grow(base.clone(), &order, deadline, grow::MAX_RIPUPS);
        log(&r);
        match r.failed {
            None => {
                let mut best = r;
                // A ramp with a long detour: try other growth orders, keep the cheapest.
                if best.worst > 1.0 && std::env::var_os("SJ_ORDER").is_none() {
                    for alt in grow::order_variants(&base) {
                        let r2 = grow::grow(base.clone(), &alt, deadline, 2);
                        log(&r2);
                        if r2.failed.is_none() && r2.cost < best.cost {
                            best = r2;
                        }
                    }
                }
                return finish(best.net, seed);
            }
            Some(m) => {
                // Route the troublesome movement earlier next time.
                order.retain(|&x| x != m);
                order.insert(0, m);
                last = Some((m, r.net));
            }
        }
        if std::time::Instant::now() > deadline {
            break;
        }
    }
    let (m, net) = last.unwrap();
    Err(Failure { reason: format!("no drivable ramp found for movement {}->{}", m.0, m.1), svg: Some(svg::render(&net, seed)), json: None })
}

fn finish(net: Network, seed: u64) -> Result<Generated, Failure> {
    let svg = svg::render(&net, seed);
    let out = match output::to_output(&net, seed) {
        Ok(o) => o,
        Err(reason) => return Err(Failure { reason, svg: Some(svg), json: None }),
    };
    let mut problems: Vec<String> = validator::validate(&out.graph()).iter().map(|v| v.to_string()).collect();
    problems.extend(out.check_geometry());
    if !problems.is_empty() {
        let n = problems.len();
        problems.truncate(5);
        return Err(Failure { reason: format!("{n} problem(s): {}", problems.join("; ")), svg: Some(svg), json: Some(out.to_json()) });
    }
    let edges = out.edges.len();
    Ok(Generated { net, svg, json: out.to_json(), edges })
}
