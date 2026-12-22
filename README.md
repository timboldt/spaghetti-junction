# Spaghetti Junction

A generator and renderer for free-flowing highway interchanges — the paper-and-pencil
puzzle: place N roads around the edge of a page, then connect every entrance to every
exit with interstate-style ramps. No traffic lights, no roundabouts, and **no weaving**
(traffic never has to cross another stream to reach its exit). Crossings are fine —
they're drawn as over/under bridges.

## Rust rewrite (in progress, see PLAN.md)

Steps 1-3 of the build order are done: a Cargo workspace with `core` (package `junction-core`),
`cli` and a stub `web` crate.

```sh
cargo run --release -p cli -- --roads 4 --seed 7 --svg out.svg --json out.json
cargo test --release                       # validator, geometry, Dubins, a few full seeds
SWEEP_ROADS=4 SWEEP_FROM=1 SWEEP_TO=301 \
  cargo test --release -p junction-core --test sweep sweep -- --ignored --nocapture
cargo check -p web --target wasm32-unknown-unknown
```

Exit code 0 on success, 2 if the seed cannot be routed (reason on stderr), 1 on bad arguments.
Optional `--view CX,CY,WIDTH` renders a close-up. Only 3 and 4 roads are tuned so far.

How it works: roads are placed around a square page; roughly opposite roads are paired into
through freeways (two one-way carriageways, exact arcs and lines). The remaining movements are
then added one ramp at a time, cheapest first. A ramp leaves an existing road that carries only
traffic from the same origin and joins an existing road that carries only traffic to the same
destination, so every trip is all diverges then all merges (no weaving). Each ramp is the cheapest
Dubins path (minimum radius 170 ft) between sampled states on those roads that clears every
geometric rule (30 ft clearance, crossings at 35 degrees or more).

The original TypeScript demo was removed; it's still in the git history at commit `b5e52d6`.
