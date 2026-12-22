# Bake-off, round 2

The two finalists from [round 1](../round-1/README.md) each carried on from their own code and took
the interchange from 4 roads to 8, then tried 12. Run on 21 December 2026.

**Result:** a draw on looks. Both entries passed every check, and they look very different. Sonnet 5.6
was better value, at a third of the cost.

| Model | Look | Valid pictures | Cost (API prices) | Total time | Model working | Output tokens |
|---|---|---|---|---|---|---|
| Opus 5.6 | Spider web | 55/55 | $5.42 | 136.9 min | 11.0 min | 79k |
| Sonnet 5.6 | Dense | 55/55 | $1.82 | 104.6 min | 7.0 min | 63k |

The project owner's verdict: "Sonnet makes denser graphs. Opus makes spider-web-like graphs. It isn't
clear that either is best." (Lightly edited: the original also gave the letters used on the picture sheet.)
"Model working" is API time. The rest of the total is mostly the model running its own builds and tests.

## Pictures

Same seed for both. The seed gives each program a repeatable layout, not the same road positions.

| | Opus 5.6 | Sonnet 5.6 |
|---|---|---|
| 6 roads, seed 7301 | ![](img/opus-5-6-6-7301.jpg) | ![](img/sonnet-5-6-6-7301.jpg) |
| 8 roads, seed 7301 | ![](img/opus-5-6-8-7301.jpg) | ![](img/sonnet-5-6-8-7301.jpg) |
| 8 roads, seed 7302 | ![](img/opus-5-6-8-7302.jpg) | ![](img/sonnet-5-6-8-7302.jpg) |
| 12 roads, seed 7301 | ![](img/opus-5-6-12-7301.jpg) | ![](img/sonnet-5-6-12-7301.jpg) |

- **Opus 5.6:** smooth curves, and you can follow a single ramp. The ramps are thin and spread evenly
  over the page, so there is no heart to it.
- **Sonnet 5.6:** a real tangle, with chunky roads and visible bridges. Some ramps kink or make odd
  loops, much of the page is empty, and at 12 roads the middle is a hairball.

## Conclusions

1. **Both models solved the hard part.** Neither round 1 program could draw 8 roads: Opus 5.6's failed
   the three seeds tried, and Sonnet 5.6's refused anything above 4.
2. **The checks can't pick a winner.** As in round 1, only looking at the pictures separates the entries,
   and this time that was a matter of taste.
3. **Sonnet 5.6 was the better value,** and it had further to come.
4. **Next:** carry on from Opus 5.6's code and make it denser. That became the `--density` setting on `main`.

## How it worked

- Each model continued from its own round 1 branch, with the same [prompt](PROMPT.md) and
  [plan](../round-1/PLAN.md), at medium effort, with a $25 cap. They ran one at a time, Opus 5.6 first.
- The same checker ran each finished program on 55 seeds the models weren't told: 10 with 4 roads,
  15 with 6, 25 with 8 and 5 with 12. Pictures were drawn one at a time.
- Slowest picture: 35.8 s for Opus 5.6 and 28.9 s for Sonnet 5.6, both at 12 roads. The limit was 60 s.

## Read this with care

- One run per model. Luck could explain some of the differences.
- The verdict is one person's taste. The picture sheet used letters, but the styles were familiar from
  round 1, and the names were known by the time the verdict was given.
- It wasn't an even start. Opus 5.6's round 1 code already managed some pictures with 5 and 6 roads.
- Opus 5.6 wrote the plan, prompt, scorer and this write-up, and described the pictures. It is also
  one of the entrants.
- Costs are Claude Code's estimates at API prices, not a bill.
- Opus 5.6's program stops improving a picture after 42 seconds, so a slow or busy computer could draw
  the same seed differently. Three seeds redrawn for each model (two with 8 roads, one with 12) matched exactly.

## What's here

- Code: tags `bakeoff/round-2-opus-5-6` and `bakeoff/round-2-sonnet-5-6`.
- `img/`: three seeds at each of 4, 6, 8 and 12 roads, for each model.
- `results.csv` and `seeds/`: all measurements, and the result for each hidden seed.
- `summaries/`: each model's own closing message, unedited.

To try an entry, check out its tag and run:

```sh
cargo run --release -p cli -- --roads 8 --seed 7301 --svg out.svg --json out.json
```
