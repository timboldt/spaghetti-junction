# Spaghetti Junction in Rust: grow the interchange one road at a time

**Why the demo looks wrong** (from reading the code; Node isn't on this shell's path, so I couldn't render it)
- Every movement gets its own ramp: 56 for 8 roads. Each is one curve bent through a single point, blind to the others.
- The minimum curve radius is 2px, on roads 5.5px wide. The "grown" tree only nudges curves; nothing is really grown.

**New approach: the road network itself grows**
- Pair roughly opposite roads into through freeways and lay those first, as gentle curves. An odd road out ends in a T or Y.
- Add the remaining connections one at a time. Each new ramp may leave or join *existing* ramps, not just the freeways.
- One rule prevents weaving: on any trip, all the splits come before all the merges. So pavement is shared only by traffic with the same origin or the same destination.
- That avoids the flaw that broke the earlier shared-road attempt, where mixed traffic merged and then had to split again.
- Find each ramp with a search over position and heading that can only make drivable moves, so kinks can't occur.
- Search costs favor short, gentle ramps, right-hand exits, running beside existing roads, and crossing at steep angles. Loops and flyovers appear only where they are cheapest.
- After growth, tear out and reroute the worst ramps, keeping only improvements. The same seed always gives the same picture.

**Build order**
1. Rust workspace: `core` library, `cli` that writes SVG, `web` page (WASM, built with Trunk). Port the validator and its tests first.
2. Through freeways and road placement, with proper lanes, medians and tapers.
3. Ramp search and growth for 3–4 roads. **Stop here for you to judge the look** before I go further.
4. Scale to 8 roads, add rerouting, then try 12, where crowding is the main risk.
5. Bridge heights: consistent over/under, limited slopes, no bridge on top of a merge. Reroute any ramp that can't comply. Along with this, wider ramps and bolder bridges. **Stop here for you to judge the look.**
6. Web page: seed, road count, shareable link, SVG export, and a slider that replays the growth step by step.
7. Rewrite the README and delete the TypeScript version (it stays in git history).

**How we'll know it works**
- Across hundreds of seeds: every entrance reaches every other exit, with no weaving, no curve under the minimum radius and no shallow crossings. Unroutable seeds are reported, never hidden.
- I also render a fixed set of seeds to images and look at them at each step.

**Fixed command line and output** (so any build can be checked by the same outside scorer)
- Command: `cargo run --release -p cli -- --roads N --seed S --svg FILE --json FILE`
- Exit code 0 on success, 2 if the seed can't be routed, with the reason on stderr. At most 60 seconds per picture. Same arguments, same bytes.
- Units are feet, with y pointing down and traffic on the right. Lanes are 12 ft and the minimum curve radius is 150 ft.
- JSON top level: `{"version":1,"roads":N,"seed":S,"nodes":[...],"edges":[...]}`
- Node: `{"id","kind","x","y","road","side"}`. `kind` is `source`, `sink`, `diverge` or `merge`. `road` (0 to N-1) is for sources and sinks. `side` (`L` or `R`, looking along travel) is for diverges and merges.
- Each road has one source and one sink. A diverge is 1-in/2-out and a merge is 2-in/1-out.
- Edge: `{"id","from","to","branch_at_from","branch_at_to","points":[[x,y],...]}`. Exactly one edge out of a diverge, and one into a merge, is the branch.
- Each edge also has `"heights"`: feet above the ground at each of its points. Slopes stay under 6.5%, and roads that cross are at least 20 ft apart, surface to surface.
- `points` is the driven centerline in travel order, 5 to 20 ft apart, to at least 0.01 ft. It starts and ends within 40 ft of its nodes, so lanes can sit beside each other. Headings of joining edges match within 10 degrees.
- Paths may cross at 20 degrees or more. Paths may not run within 12 ft of each other, except within 400 ft of a node they share.

**Questions (I'll use the default unless you comment)**
- Browser page or native desktop app? Default: browser, as now.
- Aerial-map look (asphalt, lane lines, grass, bridge shadows) or pencil on paper? Default: aerial map, with a color-by-route toggle.
- Are left-hand exits allowed? Default: yes, but rare.
- How many roads by default? Default: 6, adjustable from 3 to 12.
