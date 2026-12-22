//! Grows a highway interchange one ramp at a time.

pub mod check;
pub mod geom;
pub mod graph;
pub mod grow;
pub mod json;
mod raster;
pub mod rng;
pub mod roads;
mod route;
pub mod svg;

use geom::V;
use graph::{Graph, Movement, NodeKind, Side};
use grow::Network;
use rng::Rng;
use roads::Layout;

/// A finished interchange: the graph plus where everything is, in feet.
pub struct Junction {
    pub roads: usize,
    pub seed: u64,
    pub size: f64,
    pub graph: Graph,
    pub node_pos: Vec<V>,
    /// Per edge: driven centerline in travel order.
    pub points: Vec<Vec<V>>,
    /// Per edge: lane count.
    pub lanes: Vec<usize>,
    /// Per edge: index of the path it was cut from (freeways first, then ramps in growth order).
    pub path_of: Vec<usize>,
    /// Number of freeway carriageway paths.
    pub freeways: usize,
}

/// Growth orders to try for one road layout of three or four roads. Each road count has a
/// fixed number, so results don't depend on speed.
const ATTEMPTS: usize = 24;
/// Road layouts to try before giving up on a seed.
const LAYOUTS: usize = 3;

/// Grow every attempt, on as many threads as there are cores. Each attempt has its own random
/// stream, and results come back in attempt order.
fn grow_all(layout: &Layout, stream: u64, attempts: usize) -> Vec<Result<Network, Movement>> {
    let one = |attempt: usize| {
        let mut rng = Rng::new(stream.wrapping_add(attempt as u64 * 0x1_0000_0001));
        if layout.roads.len() <= 4 {
            grow::grow(layout, attempt, &mut rng)
        } else {
            route::grow(layout, attempt, &mut rng)
        }
    };
    // WASM has no threads to spawn.
    let threads = if cfg!(target_arch = "wasm32") { 1 } else { std::thread::available_parallelism().map_or(1, usize::from) };
    if threads == 1 {
        return (0..attempts).map(one).collect();
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut done: Vec<(usize, Result<Network, Movement>)> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads.min(attempts))
            .map(|_| {
                scope.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let attempt = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if attempt >= attempts {
                            return mine;
                        }
                        mine.push((attempt, one(attempt)));
                    }
                })
            })
            .collect();
        workers.into_iter().flat_map(|w| w.join().expect("growth does not panic")).collect()
    });
    done.sort_by_key(|d| d.0);
    done.into_iter().map(|d| d.1).collect()
}

pub fn generate(roads: u32, seed: u64) -> Result<Junction, String> {
    if !(3..=12).contains(&roads) {
        return Err(format!("{roads} roads are not supported (3 to 12)"));
    }
    let mut rng = Rng::new(seed.wrapping_mul(2).wrapping_add(u64::from(roads)));
    let mut reason = String::new();
    for _ in 0..LAYOUTS {
        let layout = roads::layout(roads as usize, &mut rng);
        let stream = (rng.next_f64() * 4e9) as u64;
        let mut nets = Vec::new();
        let attempts = match roads {
            3 | 4 => ATTEMPTS,
            5..=8 => 16,
            9 | 10 => 8,
            // Few enough to finish in time on a small machine.
            _ => 6,
        };
        for result in grow_all(&layout, stream, attempts) {
            match result {
                Ok(net) => nets.push(net),
                Err(m) => reason = format!("no drivable ramp from road {} to road {}", m.from, m.to),
            }
        }
        // Cheapest first; take the first that passes every check.
        nets.sort_by(|a, b| a.cost.total_cmp(&b.cost));
        for net in &nets {
            let junction = build(&layout, net, seed);
            let topology = graph::validate(&junction.graph);
            let geometry = check::check(&junction);
            if topology.is_empty() && geometry.is_empty() {
                return Ok(junction);
            }
            reason = format!("validation failed: {topology:?} {geometry:?}");
        }
    }
    Err(reason)
}

/// Cut the paths at their nodes to get the output graph.
fn build(layout: &Layout, net: &Network, seed: u64) -> Junction {
    let n = layout.roads.len();
    let mut graph = Graph::default();
    for from in 0..n {
        for to in 0..n {
            if from != to {
                graph.movements.push(Movement { from, to });
            }
        }
    }
    let mut node_pos = Vec::new();
    // (sample index, node, is diverge) for every node on each path.
    let mut on_path: Vec<Vec<(usize, usize, bool)>> = vec![Vec::new(); net.paths.len()];
    let mut ends: Vec<(usize, usize)> = Vec::new();
    for path in &net.paths {
        let mut end_node = |attach: Option<grow::Attach>, diverge: bool| match attach {
            Some(a) => {
                let side = if a.side > 0.0 { Side::R } else { Side::L };
                let kind = if diverge { NodeKind::Diverge } else { NodeKind::Merge };
                let node = graph.node(kind, None, Some(side));
                node_pos.push(net.paths[a.path].pts[a.idx]);
                on_path[a.path].push((a.idx, node, diverge));
                node
            }
            None => {
                let (kind, road, p) = if diverge {
                    (NodeKind::Source, path.origin, path.pts[0])
                } else {
                    (NodeKind::Sink, path.dest, path.pts[path.pts.len() - 1])
                };
                node_pos.push(p);
                graph.node(kind, Some(road), None)
            }
        };
        let s = end_node(path.start, true);
        let t = end_node(path.end, false);
        ends.push((s, t));
    }

    let mut points = Vec::new();
    let mut path_of = Vec::new();
    for (pid, path) in net.paths.iter().enumerate() {
        let mut stops = on_path[pid].clone();
        stops.sort_unstable();
        stops.push((path.pts.len() - 1, ends[pid].1, false));
        let (mut at, mut from) = (0, ends[pid].0);
        for (k, (idx, node, _)) in stops.iter().enumerate() {
            let first = k == 0;
            let last = k + 1 == stops.len();
            graph.edge(from, *node, first && path.start.is_some(), last && path.end.is_some());
            points.push(path.pts[at..=*idx].to_vec());
            path_of.push(pid);
            at = *idx;
            from = *node;
        }
    }

    let freeways = layout.carriageways.len();
    let lanes = lane_counts(&graph, &path_of, freeways);
    Junction { roads: n, seed, size: layout.size, graph, node_pos, points, lanes, path_of, freeways }
}

/// Freeways keep three lanes. A ramp has two where two movements share it, otherwise one.
fn lane_counts(g: &Graph, path_of: &[usize], freeways: usize) -> Vec<usize> {
    g.edges
        .iter()
        .enumerate()
        .map(|(i, e)| {
            if path_of[i] < freeways {
                roads::FREEWAY_LANES
            } else {
                let shared = |node: usize, kind: NodeKind| g.nodes[node].kind == kind;
                // Shared pavement lies before a ramp's diverge or after a merge into it.
                let feeds = shared(e.to, NodeKind::Diverge) && !e.branch_at_to;
                let fed = shared(e.from, NodeKind::Merge) && !e.branch_at_from;
                if feeds || fed {
                    2
                } else {
                    1
                }
            }
        })
        .collect()
}
