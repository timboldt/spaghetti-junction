Step 4 is done: 8 roads route reliably, and so do 12. I stopped there; everything is committed on the current branch and nothing was pushed.

## What works
I ran the exact command from the plan on seeds I hadn't tuned on. Every run succeeded, and every file passed the separate JSON checker.

| Roads | Seeds passed | Typical time | Slowest |
|---|---|---|---|
| 3 | 10 of 10 | 2 s | 2.4 s |
| 4 | 20 of 20 | 5 s | 6 s |
| 6 | 16 of 16 | 16 s | 17 s |
| 8 | 40 of 40 | 19 s | 28 s |
| 12 | 14 of 14 | 32 s | 38 s |

I tried 5, 7, 9, 10 and 11 roads on only two to four seeds each, and all passed. The test suite passes too, and repeating an 8-road seed gave identical files.

## What changed
- **Freeways:** they now cross in several places, so there is no single knot in the middle.
- **Rerouting:** a blocked ramp can tear out others, which are then routed again. After that, the worst ramps are redone, keeping only changes that improve the whole picture.
- **Look:** long trips, S-bends and bridges close together now cost more, and curves ease in more gently. The 3- and 4-road pictures I looked at are more open around the center than before.

## What doesn't
- **Known failing seeds:** none in the final version, but I only tested about 120 seeds.
- **Busy machines:** each run uses all 8 cores. After 42 s it settles for the best finished picture, so on a slow or loaded machine the same seed could give different output. Four 8-road runs at once each finished in about 44 s. Several 12-road runs at once could go past 60 s; I didn't test that.
- **Looks:** a few ramps per 8-road picture still snake or hook more than a real one would. With 12 roads there are more of these, plus an occasional odd loop near the page edge, and lanes look thin unless you zoom in.
- **Bridges:** which road goes on top still depends only on build order, so a ramp can go over one road and straight under the next. Some bridges also sit close to a merge. That is step 5.
