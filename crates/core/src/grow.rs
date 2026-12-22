//! Grow the interchange: freeways first, then one connection at a time. A ramp that finds no
//! room may tear out others, which are then routed again. Once everything is connected, the
//! ugliest ramps are torn out and rerouted, and changes that help are kept. Ramps in the way of
//! a workable set of bridge heights count as the ugliest of all.

use crate::curve::wrap;
use crate::graph::{all_movements, Side};
use crate::heights::{choose, Choice};
use crate::network::{Crossing, End, Network};
use crate::place::{plan, Plan};
use crate::rng::Rng;
use crate::search::{find_ramp, outlying, Taste, KNOT};

/// Growths carried on side by side per picture; the best one wins.
const TEAM: u64 = 8;

/// Effort per growth, in map lookups: for the first round, and for each one after it. Counted,
/// not timed, so that the output never depends on the machine.
fn effort(roads: usize) -> (u64, u64) {
    match roads {
        3 => (3_000_000, 500_000),
        4 => (5_000_000, 1_500_000),
        5..=8 => (16_000_000, 4_000_000),
        _ => (30_000_000, 4_500_000),
    }
}
/// Most rounds after the first ...
const ROUNDS: usize = 14;
/// ... of which this many, at most, once there is a finished picture to improve.
const POLISH: usize = 6;
/// A safety net for very slow machines only: settle for what is finished after this long.
/// Reaching it is the one way that the output can depend on the machine.
const PATIENCE: f64 = 42.0;

type Trip = (usize, usize);

/// The price of a crossing with no room to climb over. Far more than any ugliness.
const NO_CLIMB: f64 = 1e8;
/// How hard to look for workable bridge heights: after each change, and at the end.
const GLANCE: usize = 50;
const STUDY: usize = 300;

/// The price of tearing out a ramp, the first time.
const TEAR: f64 = 1500.0;

fn taste(seed: u64, density: f64) -> Taste {
    let mut look = Rng::new(seed, 2);
    Taste {
        gentle: look.range(4.0, 8.0),
        crossing: look.range(170.0, 330.0),
        freeway_node: look.range(150.0, 900.0),
        loopiness: look.range(500.0, 1500.0),
        loop_ramp: look.range(500.0, 2800.0),
        knot: 0.3,
        wobble: 260.0,
        drive: 0.5,
        pull: 0.4 * density,
    }
}

/// One picture in progress.
#[derive(Clone)]
struct Growth<'a> {
    plan: &'a Plan,
    taste: Taste,
    rng: Rng,
    /// How much to shuffle the order of growth.
    noise: f64,
    easy_first: bool,
    net: Network,
    /// Trips still to be routed; the last one is next.
    todo: Vec<Trip>,
    /// Ramps that may still be torn out before starting over.
    tears: usize,
    /// How bad the picture is, and each strand's share. Only once `todo` is empty.
    score: (f64, Vec<f64>),
    /// How often each trip's ramp was torn out; ones that keep getting in the way cost more.
    torn: Vec<f64>,
    /// Most that each trip's ramp may cost.
    limits: Vec<f64>,
    /// How often no way was found for each trip.
    failed: Vec<usize>,
    stuck: Vec<Trip>,
    work: u64,
}

/// Why routing stopped.
enum Halt {
    Stuck,
    Beaten,
    Tired,
}

impl Growth<'_> {
    fn new(plan: &Plan, seed: u64, k: u64) -> Growth<'_> {
        let n = plan.roads.len();
        let mut g = Growth {
            plan,
            taste: taste(seed, plan.density),
            rng: Rng::new(seed, 100 + k),
            noise: 0.6 + 0.35 * k as f64,
            easy_first: k % 4 == 3,
            net: Network::new(plan.clone()),
            todo: vec![],
            tears: 0,
            score: (f64::INFINITY, vec![]),
            torn: vec![0.0; n * n],
            limits: vec![f64::INFINITY; n * n],
            failed: vec![0; n * n],
            stuck: vec![],
            work: 0,
        };
        g.restart();
        g
    }

    fn restart(&mut self) {
        let n = self.plan.roads.len();
        let through = |m: Trip| self.plan.trunks.iter().any(|t| (t.0, t.1) == m || (t.1, t.0) == m);
        let trips: Vec<Trip> = all_movements(n).iter().map(|m| (m.from, m.to)).filter(|&m| !through(m)).collect();
        let mut todo: Vec<(f64, Trip)> = trips.iter().map(|&m| (self.rank(m) + self.rng.range(0.0, self.noise), m)).collect();
        // Left turns first: they are the hard ones, and right turns fit in around them. A
        // few growths go the other way round, for layouts where that is what works.
        todo.sort_by(|a, b| if self.easy_first { a.0.total_cmp(&b.0) } else { b.0.total_cmp(&a.0) });
        self.todo = todo.into_iter().map(|t| t.1).collect();
        self.net = Network::new(self.plan.clone());
        self.tears = 12 * n;
    }

    /// How hard a trip is to route: long left turns first.
    fn rank(&self, m: Trip) -> f64 {
        let r = &self.plan.roads;
        let turn = wrap(r[m.1].pose.th + std::f64::consts::PI - r[m.0].pose.th);
        if turn > 0.0 { 2.0 + turn } else { -turn }
    }

    /// Route the trips in `todo`, tearing out and requeueing whatever is in the way. Stops
    /// when the picture gets worse than `bound` or the work passes `until`.
    fn route(&mut self, bound: f64, until: u64) -> Result<(), Halt> {
        let n = self.plan.roads.len();
        while let Some(&m) = self.todo.last() {
            if self.work > until {
                return Err(Halt::Tired);
            }
            let price = (self.tears > 0).then(|| {
                let mut price = vec![0.0; self.net.strands.len()];
                for i in (0..price.len()).rev() {
                    let st = &self.net.strands[i];
                    price[i] += TEAR * (1.0 + self.torn[st.origin * n + st.dest]);
                    let up = price[i];
                    self.net.parents(i).for_each(|p| price[p] += 0.6 * up);
                }
                price
            });
            let rips = match find_ramp(&self.net, &self.taste, m.0, m.1, price, self.limits[m.0 * n + m.1], &mut self.work) {
                Some(found) => {
                    self.todo.pop();
                    self.net.add(found.strand);
                    found.rips
                }
                None => {
                    // Boxed in by freeways or by ramps it depends on. Leave it for last, when
                    // there will be more ramps to share; failing that, clear out one that
                    // shares an end with it.
                    if self.tears == 0 {
                        self.stuck.push(m);
                        return Err(Halt::Stuck);
                    }
                    self.tears -= 1;
                    let failed = &mut self.failed[m.0 * n + m.1];
                    *failed += 1;
                    if *failed % 2 == 1 && self.todo.len() > 1 {
                        self.todo.rotate_right(1);
                        continue;
                    }
                    let kin = |i: &usize| {
                        let st = &self.net.strands[*i];
                        st.lanes == 1 && (st.origin == m.0 || st.dest == m.1)
                    };
                    let kin: Vec<usize> = (0..self.net.strands.len()).filter(kin).collect();
                    if kin.is_empty() {
                        self.todo.rotate_right(1);
                        continue;
                    }
                    vec![kin[(self.rng.unit() * kin.len() as f64) as usize]]
                }
            };
            if !rips.is_empty() {
                self.tears = self.tears.saturating_sub(1);
                let mut lost: Vec<Trip> = self.net.remove(&rips).iter().map(|s| (s.origin, s.dest)).collect();
                lost.iter().for_each(|l| self.torn[l.0 * n + l.1] += 1.0);
                lost.sort_by(|a, b| self.rank(*b).total_cmp(&self.rank(*a)));
                let at = if self.todo.last() == Some(&m) { self.todo.len() - 1 } else { self.todo.len() };
                self.todo.splice(at..at, lost);
            }
            if bound.is_finite() && self.evaluate().0 >= bound {
                return Err(Halt::Beaten);
            }
        }
        Ok(())
    }

    /// Carry on for this much work: finish growing, then improve.
    fn advance(&mut self, effort: u64) {
        let until = self.work + effort;
        while !self.todo.is_empty() {
            match self.route(f64::INFINITY, until) {
                Ok(()) => self.score = self.judge(),
                Err(Halt::Tired) => return,
                Err(_) => self.restart(),
            }
        }
        while self.work < until {
            self.improve(until);
        }
    }

    /// Tear out a ramp or a few, the worst ones most often, and keep the result if it is better.
    fn improve(&mut self, until: u64) {
        let net = &self.net;
        let mut hanging = vec![1.0; net.strands.len()];
        for i in (0..hanging.len()).rev() {
            net.parents(i).for_each(|p| hanging[p] += hanging[i]);
        }
        let odds: Vec<f64> = self.score.1.iter().zip(&hanging).map(|(s, h)| if *h > 12.0 { 0.0 } else { s * s / h }).collect();
        let mut pick = self.rng.unit() * odds.iter().sum::<f64>();
        let Some(i) = odds.iter().position(|o| { pick -= o; pick < 0.0 }) else {
            self.work += 1000;
            return;
        };
        // Until the bridges can be built, looks come second.
        let broken = self.score.0 >= NO_CLIMB;
        let mut trial = self.clone();
        let mut out = vec![i];
        // Often the way is blocked by a neighbor, so move a few together.
        let near: Vec<usize> = (0..net.strands.len())
            .filter(|&j| {
                let (a, b) = (&net.strands[i], &net.strands[j]);
                let touch = |c: &Crossing| (c.upper, c.lower) == (i, j) || (c.lower, c.upper) == (i, j);
                j != i && b.lanes == 1 && hanging[j] < 6.0 && (a.origin == b.origin || a.dest == b.dest || net.crossings.iter().any(touch))
            })
            .collect();
        for _ in 0..(self.rng.unit() * 4.0) as usize {
            if !near.is_empty() {
                out.push(near[(self.rng.unit() * near.len() as f64) as usize]);
            }
        }
        let n = self.plan.roads.len();
        trial.todo.clear();
        for st in trial.net.remove(&out) {
            trial.limits[st.origin * n + st.dest] = if broken { st.cost * 2.0 + 3000.0 } else { st.cost * 1.25 + 500.0 };
            trial.todo.push((st.origin, st.dest));
        }
        trial.todo.sort_by(|a, b| self.rank(*b).total_cmp(&self.rank(*a)));
        if self.rng.unit() < 0.5 {
            let (j, last) = ((self.rng.unit() * trial.todo.len() as f64) as usize, trial.todo.len() - 1);
            trial.todo.swap(j, last);
        }
        trial.tears = if self.rng.unit() < if broken { 0.6 } else { 0.3 } { 2 } else { 0 };
        if trial.route(self.score.0, until).is_ok() {
            trial.score = trial.judge();
            if trial.score.0 < self.score.0 {
                self.net = trial.net;
                self.score = trial.score;
            }
        }
        self.work = trial.work.max(self.work + 1);
        self.rng = trial.rng;
    }

    /// The price of each strand's shape and position, bridges aside.
    fn shape(&self, i: usize) -> f64 {
        let (net, t) = (&self.net, &self.taste);
        let st = &net.strands[i];
        if st.lanes > 1 {
            return 0.0;
        }
        let c = &st.curve;
        let (mut cost, mut net_turn, mut turning) = (t.drive * (st.before + st.after), 0.0, 0.0);
        for w in c.pts.windows(2) {
            let turn = wrap(w[1].th - w[0].th);
            net_turn += turn;
            turning += turn.abs();
            cost += c.ds * (1.0 + t.gentle * (215.0 * turn / c.ds).powi(2) + outlying(net.plan.page, t.pull, w[0]));
        }
        // Turning one way and back again is a wobble.
        cost += 700.0 * (turning - f64::abs(net_turn));
        // Nobody likes a tour of the county.
        let direct = net.entry(st.origin).dist(net.exit(st.dest));
        cost += 1.5 * (st.before + c.len + st.after - 1.3 * direct - 400.0).max(0.0);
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

    /// `evaluate`, and whether the bridges can be built.
    fn judge(&mut self) -> (f64, Vec<f64>) {
        let (mut total, mut share) = self.evaluate();
        let choice = choose(&self.net, 0, GLANCE);
        self.work += choice.work;
        for &c in &choice.failed {
            let c = self.net.crossings[c];
            total += NO_CLIMB;
            // Any ramp close by may be the one that leaves no room.
            for d in self.net.crossings.iter().filter(|d| (c.x - d.x).hypot(c.y - d.y) < 500.0) {
                let blame = if (d.upper, d.lower) == (c.upper, c.lower) { 1e5 } else { 2e4 };
                for i in [d.upper, d.lower] {
                    share[i] += if self.net.strands[i].lanes > 1 { 0.0 } else { blame };
                }
            }
        }
        (total, share)
    }

    /// How bad the whole picture is, and each strand's share.
    fn evaluate(&self) -> (f64, Vec<f64>) {
        let net = &self.net;
        let mut share: Vec<f64> = (0..net.strands.len()).map(|i| self.shape(i)).collect();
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

/// Best of all growths and its bridges, or what couldn't be built.
pub fn grow(n: usize, seed: u64, density: f64) -> Result<(Network, Choice), String> {
    grow_with(n, seed, density, run_parallel, PATIENCE).map(|b| (b.1, b.2))
}

/// The same as `grow` on a single thread and with no time limit, with the cost.
pub fn grow_serial(n: usize, seed: u64, density: f64) -> Result<(f64, Network, Choice), String> {
    grow_with(n, seed, density, run_serial, f64::INFINITY)
}

/// One growth by itself, for callers that run several side by side in their own way.
pub struct Solo(Growth<'static>);

impl Solo {
    /// Growth number `k` of the usual team. Keeps its plan in memory for good.
    pub fn new(n: usize, seed: u64, density: f64, k: u64) -> Solo {
        Solo(Growth::new(Box::leak(Box::new(plan(n, seed, density))), seed, k))
    }

    /// Work for one picture, in the units of `advance`.
    pub fn effort(n: usize) -> u64 {
        let (first, more) = effort(n);
        first + POLISH as u64 * more
    }

    /// Carry on for this much work. Returns how bad the picture is, once there is one with
    /// bridges that can be built.
    pub fn advance(&mut self, effort: u64) -> Option<f64> {
        self.0.advance(effort);
        (self.0.score.0 < NO_CLIMB).then_some(self.0.score.0)
    }

    pub fn picture(&self) -> Option<(Network, Choice)> {
        let choice = (self.0.score.0 < NO_CLIMB).then(|| choose(&self.0.net, 0, STUDY))?;
        choice.failed.is_empty().then(|| (self.0.net.clone(), choice))
    }
}

#[cfg(not(target_arch = "wasm32"))]
struct Clock(std::time::Instant);
#[cfg(not(target_arch = "wasm32"))]
impl Clock {
    fn start() -> Self {
        Clock(std::time::Instant::now())
    }
    fn elapsed(&self) -> f64 {
        self.0.elapsed().as_secs_f64()
    }
}

/// Browsers have no such limit.
#[cfg(target_arch = "wasm32")]
struct Clock;
#[cfg(target_arch = "wasm32")]
impl Clock {
    fn start() -> Self {
        Clock
    }
    fn elapsed(&self) -> f64 {
        0.0
    }
}

type Runner = fn(&mut [Growth], u64);

fn grow_with(n: usize, seed: u64, density: f64, run: Runner, patience: f64) -> Result<(f64, Network, Choice), String> {
    let plan = plan(n, seed, density);
    let mut team: Vec<Growth> = (0..TEAM).map(|k| Growth::new(&plan, seed, k)).collect();
    let (first, more) = effort(n);
    let clock = Clock::start();
    run(&mut team, first);
    let mut polished = 0;
    for round in 1..=ROUNDS {
        // Until one has bridges that can be built they all go on by themselves, since copies of
        // one that hasn't would share its dead end.
        let done = team.iter().filter(|g| g.score.0 < NO_CLIMB).count();
        if done > 0 {
            if polished == POLISH || clock.elapsed() > patience {
                break;
            }
            polished += 1;
            // The leaders carry on, and take the places of those that fell behind.
            team.sort_by(|a, b| a.score.0.total_cmp(&b.score.0));
            let keep = done.min(if polished > POLISH / 2 { 2 } else { TEAM as usize / 2 });
            for i in keep..team.len() {
                team[i] = team[i % keep].clone();
                team[i].rng = Rng::new(seed, 1000 * round as u64 + i as u64);
            }
        }
        if clock.elapsed() > 1.2 * patience {
            break;
        }
        run(&mut team, more);
    }
    let mut cramped = usize::MAX;
    let mut stuck: Vec<Trip> = team.iter().flat_map(|g| g.stuck.iter().chain(g.todo.last()).copied()).collect();
    team.sort_by(|a, b| a.score.0.total_cmp(&b.score.0));
    for g in team.into_iter().filter(|g| g.score.0.is_finite()) {
        let choice = choose(&g.net, 0, STUDY);
        if choice.failed.is_empty() {
            return Ok((g.score.0, g.net, choice));
        }
        cramped = cramped.min(choice.failed.len());
    }
    if cramped < usize::MAX {
        return Err(format!("no room to climb over at {cramped} crossings, in the best of {TEAM} growths"));
    }
    stuck.sort();
    stuck.dedup();
    let list: Vec<String> = stuck.iter().map(|m| format!("{} to {}", m.0, m.1)).collect();
    Err(format!("no room for a ramp in any of {TEAM} growths (stuck on road {})", list.join(", road ")))
}

fn run_serial(team: &mut [Growth], effort: u64) {
    team.iter_mut().for_each(|g| g.advance(effort));
}

/// One thread per growth. They never talk to each other, so results don't depend on timing.
#[cfg(not(target_arch = "wasm32"))]
fn run_parallel(team: &mut [Growth], effort: u64) {
    std::thread::scope(|scope| {
        for g in team {
            scope.spawn(move || g.advance(effort));
        }
    });
}

#[cfg(target_arch = "wasm32")]
fn run_parallel(team: &mut [Growth], effort: u64) {
    run_serial(team, effort)
}
