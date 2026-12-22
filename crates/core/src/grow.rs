//! Grow the interchange: freeways first, then one connection at a time. A ramp that finds no
//! room may tear out others, which are then routed again. Once everything is connected, the
//! ugliest ramps are torn out and rerouted, and changes that help are kept.

use crate::curve::wrap;
use crate::graph::{all_movements, Movement, Side};
use crate::network::{End, Network};
use crate::place::{plan, Plan};
use crate::rng::Rng;
use crate::search::{find_ramp, Taste, KNOT};

/// Independent growths per picture; the best one wins.
pub const ATTEMPTS: u64 = 8;

/// Total effort per growth, in map lookups. Counted, not timed, so that the output never
/// depends on the machine.
fn effort(roads: usize) -> u64 {
    match roads {
        3 => 6_000_000,
        4 => 14_000_000,
        5..=8 => 40_000_000,
        _ => 60_000_000,
    }
}

type Outcome = Result<(f64, Network), Vec<Movement>>;

fn taste(seed: u64) -> Taste {
    let mut look = Rng::new(seed, 2);
    Taste {
        gentle: look.range(4.0, 8.0),
        crossing: look.range(170.0, 330.0),
        freeway_node: look.range(150.0, 900.0),
        loopiness: look.range(500.0, 1500.0),
        loop_ramp: look.range(500.0, 2800.0),
        knot: 0.3,
        drive: 0.4,
    }
}

struct Grower<'a> {
    plan: &'a Plan,
    taste: Taste,
    /// How often each trip's ramp was torn out; ones that keep getting in the way cost more.
    torn: Vec<f64>,
    work: u64,
    /// Work at which to give up.
    budget: u64,
}

impl Grower<'_> {
    /// How hard a trip is to route: long left turns first.
    fn rank(&self, m: (usize, usize)) -> f64 {
        let r = &self.plan.roads;
        let turn = wrap(r[m.1].pose.th + std::f64::consts::PI - r[m.0].pose.th);
        if turn > 0.0 { 2.0 + turn } else { -turn }
    }

    /// Route all of `todo`, tearing out and requeueing whatever is in the way.
    fn route(&mut self, net: &mut Network, mut todo: Vec<(usize, usize)>, mut tears: usize) -> Result<(), (usize, usize)> {
        let n = self.plan.roads.len();
        todo.reverse();
        while let Some(m) = todo.pop() {
            if self.work > self.budget {
                return Err(m);
            }
            let mut found = find_ramp(net, &self.taste, m.0, m.1, None, &mut self.work);
            if found.is_none() && tears > 0 {
                tears -= 1;
                let mut price = vec![0.0; net.strands.len()];
                for i in (0..net.strands.len()).rev() {
                    let st = &net.strands[i];
                    price[i] += 700.0 * (1.0 + self.torn[st.origin * n + st.dest]);
                    let up = price[i];
                    net.parents(i).for_each(|p| price[p] += 0.6 * up);
                }
                found = find_ramp(net, &self.taste, m.0, m.1, Some(price), &mut self.work);
            }
            let found = found.ok_or(m)?;
            net.add(found.strand);
            if !found.rips.is_empty() {
                let mut lost = net.remove(&found.rips);
                lost.iter().for_each(|l| self.torn[l.0 * n + l.1] += 1.0);
                lost.sort_by(|a, b| self.rank(*a).total_cmp(&self.rank(*b)));
                todo.extend(lost);
            }
        }
        Ok(())
    }

    /// The price of each strand's shape and position, bridges aside.
    fn shape(&self, net: &Network, i: usize) -> f64 {
        let (st, t) = (&net.strands[i], &self.taste);
        if st.lanes > 1 {
            return 0.0;
        }
        let c = &st.curve;
        let (mut cost, mut net_turn, mut turning) = (t.drive * (st.before + st.after), 0.0, 0.0);
        for w in c.pts.windows(2) {
            let turn = wrap(w[1].th - w[0].th);
            net_turn += turn;
            turning += turn.abs();
            cost += c.ds * (1.0 + t.gentle * (215.0 * turn / c.ds).powi(2));
        }
        // Turning one way and back again is a wobble.
        cost += 350.0 * (turning - f64::abs(net_turn));
        cost += (t.loopiness + t.loop_ramp) * (f64::abs(net_turn) - 3.3).max(0.0);
        for e in [st.start, st.end] {
            if let End::Join { strand, side, .. } = e {
                let trunk = net.strands[strand].lanes > 1;
                cost += if trunk { t.freeway_node } else { 0.0 };
                cost += if side == Side::R { 0.0 } else if trunk { 2500.0 } else { 60.0 };
            }
        }
        cost
    }

    /// How bad the whole picture is, and each strand's share.
    fn score(&self, net: &Network) -> (f64, Vec<f64>) {
        let mut share: Vec<f64> = (0..net.strands.len()).map(|i| self.shape(net, i)).collect();
        for c in &net.crossings {
            let near = net.crossings.iter().filter(|d| (c.x - d.x).abs() < KNOT && (c.y - d.y).abs() < KNOT).count() - 1;
            let cost = self.taste.crossing * (1.0 + 2.0 * c.angle.cos().powi(2) + 0.6 * self.taste.knot * near as f64);
            share[c.upper] += cost / 2.0;
            share[c.lower] += cost / 2.0;
        }
        // Weigh the worst ramps more: one long detour spoils the picture.
        for (s, st) in share.iter_mut().zip(&net.strands) {
            *s = if st.lanes > 1 { 0.0 } else { *s * (*s / 4000.0).sqrt() };
        }
        (share.iter().sum(), share)
    }
}

/// One complete growth: the network and how bad it is, or the trips that couldn't be made.
pub fn attempt(plan: &Plan, seed: u64, k: u64) -> Outcome {
    let n = plan.roads.len();
    let mut g = Grower { plan, taste: taste(seed), torn: vec![0.0; n * n], work: 0, budget: effort(n) };
    let mut rng = Rng::new(seed, 100 + k);
    let through = |m: &Movement| plan.trunks.iter().any(|t| (t.0, t.1) == (m.from, m.to) || (t.1, t.0) == (m.from, m.to));
    let all: Vec<(usize, usize)> = all_movements(n).iter().filter(|m| !through(m)).map(|m| (m.from, m.to)).collect();
    let mut stuck = Vec::new();
    let mut best: Option<(f64, Vec<f64>, Network)> = None;
    while best.is_none() && g.work < g.budget {
        let noise = 0.6 + 0.35 * (k % 8) as f64;
        let mut todo: Vec<(f64, (usize, usize))> = all.iter().map(|&m| (g.rank(m) + rng.range(0.0, noise), m)).collect();
        // Left turns first: they are the hard ones, and right turns fit in around them. A
        // few growths go the other way round, for layouts where that is what works.
        todo.sort_by(|a, b| if k % 4 == 3 { b.0.total_cmp(&a.0) } else { a.0.total_cmp(&b.0) });
        let mut net = Network::new(plan.clone());
        match g.route(&mut net, todo.into_iter().map(|t| t.1).collect(), 6 * n) {
            Ok(()) => {
                let (total, share) = g.score(&net);
                best = Some((total, share, net));
            }
            Err(m) => stuck.push(Movement { from: m.0, to: m.1 }),
        }
    }
    let Some((mut total, mut share, mut net)) = best else { return Err(stuck) };

    while g.work < g.budget {
        // Pick a ramp to redo, the worst ones most often.
        let sum: f64 = share.iter().map(|s| s * s).sum();
        let mut pick = rng.unit() * sum;
        let i = share.iter().position(|s| { pick -= s * s; pick < 0.0 }).unwrap_or(share.len() - 1);
        let mut trial = net.clone();
        let mut lost = trial.remove(&[i]);
        if lost.len() > 12 {
            continue;
        }
        if rng.unit() < 0.5 {
            lost.sort_by(|a, b| g.rank(*a).total_cmp(&g.rank(*b)));
        }
        if rng.unit() < 0.5 && lost.len() > 1 {
            let j = (rng.unit() * lost.len() as f64) as usize;
            lost.swap(0, j);
        }
        if g.route(&mut trial, lost, 2).is_ok() {
            let (t, s) = g.score(&trial);
            if t < total {
                (total, share, net) = (t, s, trial);
            }
        }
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

type Runner = fn(&Plan, u64) -> Vec<Outcome>;

fn grow_with(n: usize, seed: u64, run: Runner) -> Result<(f64, Network), String> {
    let plan = plan(n, seed);
    let mut stuck: Vec<Movement> = Vec::new();
    let mut best: Option<(f64, Network)> = None;
    for outcome in run(&plan, seed) {
        match outcome {
            Ok(found) if best.as_ref().is_none_or(|b| found.0 < b.0) => best = Some(found),
            Err(list) => stuck.extend(list),
            _ => {}
        }
    }
    best.ok_or_else(|| {
        let mut list: Vec<String> = stuck.iter().map(|m| format!("{} to {}", m.from, m.to)).collect();
        list.sort();
        list.dedup();
        format!("no room for a ramp in any of {ATTEMPTS} growths (stuck on road {})", list.join(", road "))
    })
}

fn run_serial(plan: &Plan, seed: u64) -> Vec<Outcome> {
    (0..ATTEMPTS).map(|k| attempt(plan, seed, k)).collect()
}

/// One thread per attempt, collected in order so results don't depend on timing.
#[cfg(not(target_arch = "wasm32"))]
fn run_parallel(plan: &Plan, seed: u64) -> Vec<Outcome> {
    std::thread::scope(|scope| {
        let hands: Vec<_> = (0..ATTEMPTS).map(|k| scope.spawn(move || attempt(plan, seed, k))).collect();
        hands.into_iter().map(|h| h.join().expect("growth thread panicked")).collect()
    })
}

#[cfg(target_arch = "wasm32")]
fn run_parallel(plan: &Plan, seed: u64) -> Vec<Outcome> {
    run_serial(plan, seed)
}
