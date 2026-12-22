# Spaghetti Junction

A generator and renderer for free-flowing highway interchanges — the paper-and-pencil
puzzle: place N roads around the edge of a page, then connect every entrance to every
exit with interstate-style ramps. No traffic lights, no roundabouts, and **no weaving**
(traffic never has to cross another stream to reach its exit). Crossings are fine —
they're drawn as over/under bridges.

## Rust version (in progress — PLAN.md build steps 1–3)

A rewrite that grows the road network itself lives in this Cargo workspace:

```sh
cargo run --release -p cli -- --roads 4 --seed 7 --svg out.svg --json out.json
cargo test --release -p spaghetti-core          # validator port, geometry, end-to-end
scripts/sweep.sh /tmp/sweep 4 1 100             # many seeds + independent JSON check
cargo check -p web --target wasm32-unknown-unknown   # web crate is a stub for now
```

Exit code 0 on success, 2 when a seed can't be routed (reason on stderr). `--debug`
writes the partial picture of a failed seed. Units are feet, y down, right-hand traffic.

- `core/src/layout.rs` places roads, pairs opposite ones into through freeways
  (3 lanes, grass median) and gives an unpaired road a stub that ends in a T or Y.
- `core/src/grow.rs` adds the remaining movements one at a time. A ramp may leave only
  pavement whose traffic all comes from its origin (before any merge) and join only
  pavement whose traffic all goes to its destination (after any diverge), so every trip
  splits before it merges and nothing weaves. Each ramp is found by a hybrid A* over
  position and heading with bounded-curvature arcs (radius >= 230 ft) and Dubins
  shots, then smoothed by replacing runs of steps with single gentle curves. Costs favor
  short gentle ramps, right-hand exits, running beside existing roads and steep
  crossings. A blocked movement tears out the ramp in its way and both are re-routed.
- `core/src/output.rs` writes the fixed JSON format and checks its geometric rules;
  `scripts/check_output.py` checks the same rules independently.
- `core/src/svg.rs` draws the aerial map: asphalt, shoulders, lane lines, tapers,
  bridge shadows (for now, the later-built road is the upper one).

Debug knobs: `SJ_LOG=1` (per-ramp log), `SJ_ORDER=0-1,2-3` (growth order),
`SJ_NORETRY=1`.

The original TypeScript demo was removed; it's still in the git history at commit `b5e52d6`.
