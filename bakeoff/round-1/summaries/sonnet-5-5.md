Steps 1–3 are done and committed on `bakeoff/sonnet-5-5`, nothing pushed, and I stopped before step 4. The command line from the plan routed every seed I tried for 3 and 4 roads, with no failures.

**What works**
- **Workspace:** `core` (package `junction-core`, since a package named `core` clashes with Rust's own), `cli`, and a `web` stub. `cargo check -p web --target wasm32-unknown-unknown` passes. There are no external dependencies.
- **Validator:** ported from TypeScript with all its tests, as the first step.
- **Roads and freeways:** roads are placed around a square page and roughly opposite ones are paired into through freeways. An odd third road ends in a T or Y.
- **Ramps:** each remaining movement is added one at a time, cheapest first. A ramp leaves an existing road that carries only traffic from the same origin and joins one that carries only traffic to the same destination. That makes every trip all splits then all merges, so there is no weaving.
- **Output:** the JSON has the plan's fields, and edge points are spaced about 12 ft apart. The SVG is an aerial-map style picture with lane lines, tapers, shoulders and bridge shadows. I rendered about 25 pictures to PNG and looked at them; they read as plausible interchanges.
- **Tests:** unit tests plus a full-seed test pass.
- **Seed sweeps:** 500 seeds for 3 roads (mean 0.2 s, max 0.4 s) and 300 seeds for 4 roads (mean 2.3 s, max 8 s). All passed the built-in checker.
- **Independent check:** a separate Python checker I wrote from the plan's rules agreed on 31 seeds per road count (100–130).
- **Determinism:** the same arguments give identical bytes for JSON and SVG. Seeds 0, negative and very large ones also work.

**What doesn't**
- **8 roads:** seed 1 fails after the 40 s budget, so the CLI exits 2 with a reason on stderr. 5 and 6 roads ran once each in about 10–12 s, but I haven't checked them further. Only 3 and 4 roads are tuned.
- **Failing seeds:** none known for 3 or 4 roads.
- **Unverified reading of the rules:** I couldn't see the outside scorer, so the crossing and 12 ft clearance rules follow my reading of the plan. Crossings near a crossing point are treated as exempt from the 12 ft rule.
- **Look:** some 4-road pictures have a crowded knot where the two freeways cross. A few ramps are long straight connectors.
- **Web stub:** it only exposes a small C interface. There is no page yet.

I also added a short Rust section to `README.md` and left the TypeScript version untouched.

The pictures are ready for you to judge. To regenerate one, run `cargo run --release -p cli -- --roads 4 --seed 7 --svg out.svg --json out.json`.
