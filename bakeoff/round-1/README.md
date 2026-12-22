# Bake-off, round 1

Four Claude models built the same thing from the same plan: a Rust program that draws
free-flowing freeway interchanges with 3 or 4 roads. Run on 21 December 2026.

**Result:** Opus 5.6 made the best pictures and Sonnet 5.6 was the best value. The automated
checks barely separated the entries. Looking at the pictures did.

| Rank by eye | Model | Valid pictures | Cost (API prices) | Total time | Model working | Output tokens |
|---|---|---|---|---|---|---|
| 1 | Opus 5.6 | 100/100 | $4.54 | 37.2 min | 12.8 min | 96k |
| 2 | Sonnet 5.6 | 100/100 | $1.96 | 56.5 min | 9.3 min | 88k |
| 3 | Opus 5.5 | 98/100 | $11.05 | 95.4 min | 32.6 min | 195k |
| 4 | Sonnet 5.5 | 100/100 | $3.10 | 27.5 min | 18.6 min | 153k |

The rank is the project owner's judgment of the pictures. "Model working" is API time. The rest of
the total is mostly the model running its own builds and tests.

## Pictures

Same seed for all four. The seed gives each program a repeatable layout, not the same road positions.

| | 3 roads, seed 7301 | 4 roads, seed 7301 |
|---|---|---|
| Opus 5.6 | ![](img/opus-5-6-3-7301.jpg) | ![](img/opus-5-6-4-7301.jpg) |
| Sonnet 5.6 | ![](img/sonnet-5-6-3-7301.jpg) | ![](img/sonnet-5-6-4-7301.jpg) |
| Opus 5.5 | ![](img/opus-5-5-3-7301.jpg) | ![](img/opus-5-5-4-7301.jpg) |
| Sonnet 5.5 | ![](img/sonnet-5-5-3-7301.jpg) | ![](img/sonnet-5-5-4-7301.jpg) |

- **Opus 5.6:** smooth, compact ramps that follow the freeways, set in a convincing landscape.
- **Sonnet 5.6:** big sweeping loops, the closest to real spaghetti. Some long straight ramps look unnatural.
- **Opus 5.5:** believable, but tight knots at the center and some wobbly ramps.
- **Sonnet 5.5:** follows the rules, but with long detours and bridges in odd places.

## Conclusions

1. **Passing the checks isn't the same as looking right.** The lowest-ranked entry scored 100/100.
2. **Both 5.6 models beat both 5.5 models on looks,** and each cost less than its 5.5 counterpart.
3. **More effort didn't buy a better result here.** Opus 5.5 cost the most, took the longest and
   tested the most, and had the only two misses.
4. **Total time and cost measure different things.** Sonnet 5.6 was the cheapest but second slowest,
   because it spent most of its time waiting for its own tests.

## How it worked

- Every model got the same starting commit, [plan](PLAN.md) and [prompt](PROMPT.md), at medium effort,
  with a $25 cap. They ran one at a time in a shuffled order, with nobody to answer questions.
- A separate checker ran each finished program on 100 seeds the models weren't told: 50 each at 3 and
  4 roads. It checked that every entrance reaches every other exit, that no traffic has to weave, and that
  curves, crossings and gaps stay within limits. See [`check.py`](../check.py) and [`score.py`](../score.py).
- Opus 5.5's two misses were 3-road seeds (7324 and 7333) that it reported as unroutable. Every
  picture that was drawn passed.

## Read this with care

- One run per model. Luck could explain some of the differences.
- The ranking is one person's taste. The picture sheet hid model names behind letters, but costs and
  times were visible while the models ran.
- Opus 5.6 wrote the plan, prompt, scorer and this write-up, and described the pictures. It is also
  one of the entrants, and the winner.
- Costs are Claude Code's estimates at API prices, not a bill.
- Models shared one temp folder, so later ones could have found earlier leftovers. A search of the
  commands they ran found no sign of it, but it wasn't an exhaustive audit.
- 3 and 4 roads are the easy cases. The real test is 8 or more.

## What's here

- Code: tags `bakeoff/opus-5-6`, `bakeoff/sonnet-5-6`, `bakeoff/opus-5-5` and `bakeoff/sonnet-5-5`.
  The last commit on each was made afterwards: it only removes the old TypeScript demo and updates the README.
- `img/`: three seeds at each size, for each model.
- `results.csv` and `seeds/`: all measurements, and the result for each hidden seed.
- `summaries/`: each model's own closing message, unedited.
- [`../index.html`](../index.html): both rounds as one page.

To try an entry, check out its tag and run:

```sh
cargo run --release -p cli -- --roads 4 --seed 7301 --svg out.svg --json out.json
```
