# Spaghetti Junction

A generator and renderer for free-flowing highway interchanges — the paper-and-pencil
puzzle: place N roads around the edge of a page, then connect every entrance to every
exit with interstate-style ramps. No traffic lights, no roundabouts, and **no weaving**
(traffic never has to cross another stream to reach its exit). Crossings are fine —
they're drawn as over/under bridges, and hard reversals get a real 270°-ish cloverleaf
loop instead of a tight direct turn.

## Rust version (in progress — PLAN.md build steps 1–3)

A rewrite that grows the road network itself lives in the Cargo workspace next to the
TypeScript app (which stays until step 7):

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

## Run it (TypeScript version)

```sh
npm install
npm run dev        # main page: http://localhost:5173
                   # seed gallery: http://localhost:5173/gallery.html
npm test           # validator, topology, routing, crossing + UI tests
npm run render     # dump an SVG from the CLI: npm run render -- out.svg 8 1 random 0
```

Config lives in the URL hash (`#n=8&seed=1&placement=random&color=route`), so any
picture is shareable and reproducible.

## How it works

The picture is built in two independent layers: a **flat topology** that guarantees
correctness (unchanged in spirit since the very first version), and an **incrementally
grown tree** that only steers the geometry — giving the drawing an organic,
"laid down one road at a time" look without touching the part that has to be provably
right.

1. **Placement** (`src/gen/placement.ts`) — N road stubs around the page, aimed at the
   center. Default placement samples uneven gaps (clustered roads, lonely roads) with
   a floor so combs never collide; `even` is available for symmetric pictures.
2. **Pairing** (`src/gen/corridors.ts`) — movements i→j and j→i are paired by a fixed
   angular convention (not the grown tree) so their combs get consistent, opposite
   side labels — this is what makes the two directions of a road follow each other
   in the final drawing rather than cross.
3. **Topology** (`src/gen/topology.ts`) — each road's outbound side fans out through a
   chain of binary diverges, its inbound side through merges, one dedicated ramp per
   movement between them, ordered by angular separation. Every directed path is
   diverges-then-merges, which is provably weave-free — the same guarantee, and the
   same code shape, as the original flat model.
4. **Validation** (`src/core/validator.ts`) — checks connectivity (exactly one path
   per movement), free-flow degree rules, acyclicity, dead pavement, and the general
   no-weaving rule via a deque test over shared carriageway runs.
5. **Growth** (`src/gen/tree.ts`) — separately, roads are grown into a tree: the first
   two (picked roughly opposite each other) join directly; every next road grafts
   onto the existing network at one distance-weighted random point — splitting an
   edge into a new junction, or joining an existing one outright. Junctions land
   anywhere in the field, at varying degree, exactly as a real network would extend
   itself; occasional long "backtracking" grafts keep it from looking evenly planned.
6. **Routing** (`src/geom/routing.ts`) — each ramp's curve is tangent-matched at both
   ends and gently pulled toward the tree's actual path between the two roads (a
   detour hub that isn't between them gets filtered out, not forced), so ramps read
   as following the grown network. A turn sharp enough to be a near-reversal is drawn
   as a real loop instead.
7. **Rendering** (`src/render/svg.ts`) — crossings are found with a spatial hash;
   pieces are stroked casing-then-fill in z order, and each upper piece first strokes
   a background-colored "halo window" over its crossing points, severing the road
   below — the classic drawn-interchange bridge gap. Ramps are colored by corridor
   (a route's two directions share a hue) so the pairing is visible.
