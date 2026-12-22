Steps 1–3 are done and committed on `bakeoff/opus-5-6`, not pushed. I stopped at the review point in step 3. Every 3- and 4-road seed I tried with the final version routed and passed the rules.

**What works**
- **Growth:** freeways go down first, then ramps are added one at a time by a search over position and heading. Ramps can split from or join other ramps, and all splits come before all merges.
- **Seeds tested:** 360 four-road seeds (1–240, 5000–5119) and 400 three-road seeds (1–200, 9000–9199), with no failures.

| | Worst case found | Limit |
|---|---|---|
| Curve radius | 187 ft | 150 ft |
| Crossing angle | 39° | 20° |

- **Second check:** I wrote a separate Python checker, `crates/check_json.py`, that shares no code with the generator. It passed all 21 output files I gave it.
- **Command line:** the fixed command works, and running it twice on the same seed gave identical files. A picture takes a few seconds on this Mac. The slowest needed about 21 seconds of CPU time, so even a single core should stay under 60.
- **Pictures:** aerial-map style with lane lines, tapers, striped gores, bridges with shadows, and woodland. I added an optional `--color route` that tints ramps by destination.
- **Tests and `web`:** all 18 tests pass, including the ported validator tests. The `web` stub passes its wasm check.

**What doesn't, or isn't done**
- **Bridge heights:** later roads are simply drawn over earlier ones. Slopes aren't checked; that's step 5.
- **Awkward ramps:** a few 4-road pictures have one ramp that takes a long way round, such as seed 20 near road A. The rerouting in step 4 should fix these.
- **Similar layouts:** most 4-road pictures are variations on a stack or turbine interchange, and loops are uncommon.
- **5 or more roads:** the command accepts up to 12, but I only tried one 5-road seed, which routed.
- **README:** it still describes the TypeScript version, which is left in place.

**Known failing seeds:** none for 3 or 4 roads. A seed that can't be routed, or that breaks a rule, exits with code 2 and the reason on stderr.

To look at more seeds, build with `cargo build --release -p cli`, then run `crates/shots.sh 4 1 2 3`. It writes SVG, JSON and PNG files to `target/out`.
