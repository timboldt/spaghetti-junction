Steps 1–3 are done and committed on `bakeoff/opus-5-5` (not pushed). I stopped before step 4, as the plan asks, so you can judge the look.

**Results**
- I ran the fixed command on seeds 1–300 for both 3 and 4 roads with the final build. All 600 exited 0.
- Every JSON passed two checkers: the one built into the CLI, and `scripts/check_output.py`, which I wrote separately from the plan's spec. Both check connectivity, no weaving, point spacing, end distances, headings, minimum radius, crossing angles and the 12 ft clearance rule.
- Same arguments give the same bytes.
- Time per picture on this machine: about 1 s for 3 roads; 2–18 s for 4 roads when run alone, 27 s at worst with four running at once. There is a 45 s internal deadline, after which it exits 2 with a reason rather than overrun 60 s.
- `cargo check -p web --target wasm32-unknown-unknown` passes (`web` is a stub), and 17 Rust tests pass. These include the port of all 11 validator tests.

**What it builds**
- **Freeways:** the most opposite roads are paired into through freeways: 3 lanes each way with a grass median, laid as gentle curves. An odd road out gets a stub that splits into a T or trumpet.
- **Ramps:** each remaining movement is added one at a time. Each ramp is found by a search over position and heading that can only make drivable curves (radius 230 ft or more), then smoothed into single gentle curves where that is cheaper.
- **No weaving:** ramps may leave or join existing ramps, not just freeways. They only leave pavement carrying traffic from their own origin, and only join pavement going to their own destination, so every trip splits before it merges.
- **Picture:** an aerial-map look, with lane lines, shoulders, tapered exit and entrance lanes, bridge shadows and a scale bar.

**Choices of mine that change the result**
- **Order:** left turns are added first, then right turns. On 16 test seeds this gave the lowest total ramp cost; right turns first was about 25% worse.
- **When a ramp is blocked:** it tears out the ramp in its way and routes both again. If a ramp still takes a long detour, it tries two other orders and keeps the cheapest. This is a limited form of the rerouting planned for step 4, added because some seeds failed without it.
- **Exit and entrance placement:** a soft cost puts exits before the center crossing and entrances after it. Without it, an early entrance could leave no room for later exits.

**What you should judge, and what doesn't work yet**
- **Four roads look alike:** most four-road layouts end up as a tight knot of loops around the center crossing, with right-turn ramps outside. The splits-before-merges rule pushes the loops there. Whether that knot looks right is your call.
- **Bridges:** the road built later is always drawn on top. There are no real bridge heights or slopes yet (step 5).
- **Lanes:** ramps are 1 lane (2 where they continue a stub), and freeways keep 3 lanes throughout, apart from the added exit and entrance lanes.
- **Not done:** rerouting to improve looks (step 4), 5 or more roads (the CLI accepts up to 12, but I haven't tested above 4), the web page, and a colour-by-route option.

**Seeds that fail:** none that I know of for 3 or 4 roads, across seeds 0–400 for 3 roads, 0–300 for 4 roads, plus a few very large seeds.

The README has a new section on the Rust version. The TypeScript version is untouched.
