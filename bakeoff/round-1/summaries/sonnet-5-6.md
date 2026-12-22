Steps 1–3 are built and committed on `bakeoff/sonnet-5-6` (not pushed). The plan says to stop here for you to judge the look, so I haven't started step 4.

**What works**
- The fixed command works for 3 and 4 roads. Seeds 1–200 all routed for both counts, so I know of no failing seeds.
- All 400 outputs passed a separate, stricter check I wrote from your format rules:
  - The tightest curve is 201 ft (the limit is 150).
  - The shallowest crossing is 34° (the limit is 20°).
  - Non-adjacent roads never come closer than 16.9 ft (the limit is 12).
  - There is no weaving.
- The same arguments gave identical bytes on the seeds I ran twice.
- On this 8-core machine, 3 roads take about 1 s. 4 roads took a median of 3.2 s and at most 8.3 s.
- The 14 tests, including the ported validator tests, and the `web` WASM check pass. There are no external crates.
- Pictures are aerial-map style, with tapers, lane lines, bridge shadows and trees.

**What doesn't, or falls short**
- **Some 4-road pictures sprawl.** 3-road pictures mostly look like real Y interchanges, and many 4-road ones look like stack or turbine junctions. Others, such as seeds 6 and 7, have a ramp swinging far out. Step 4's rerouting is the natural fix.
- **The ramp search differs from the plan's wording.** It tries arc–straight–arc curves, chaining two when one won't fit, rather than stepping through a grid of positions and headings. Nothing rewards running beside existing roads or prefers steeper crossings.
- **No rerouting yet.** Instead, each seed is grown in 24 different orders and the cheapest result is kept.
- **Bridge heights aren't planned (step 5).** Later ramps are simply drawn on top, so over and under may not be physically consistent.
- **No left-hand freeway exits.** You allowed them as rare, but none appeared in the 400 outputs. Ramps splitting from other ramps do go left.
- **Slow on few cores.** A 4-road picture uses about 25 s of CPU time, so a single-core or heavily loaded scoring machine would have less margin under the 60 s limit.
- **Other road counts** exit with code 2 and a "not supported yet" message.
- **The color-by-route toggle isn't built**, and `web` is only the stub.

The TypeScript version is untouched. To look at a picture:

```
cargo run --release -p cli -- --roads 4 --seed 3 --svg out.svg --json out.json
```
