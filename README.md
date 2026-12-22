# Spaghetti Junction

A generator and renderer for free-flowing highway interchanges — the paper-and-pencil
puzzle: place N roads around the edge of a page, then connect every entrance to every
exit with interstate-style ramps. No traffic lights, no roundabouts, and **no weaving**
(traffic never has to cross another stream to reach its exit). Crossings are fine —
they're drawn as over/under bridges.

## Where things stand

This is being rebuilt in Rust so that the road network itself grows, one connection at a time.
Several Claude models are competing to write it, so the code lives on branches for now:

- `bakeoff/opus-5-6`, `bakeoff/sonnet-5-6`, `bakeoff/opus-5-5` and `bakeoff/sonnet-5-5`: the round 1
  entries, which draw interchanges with 3 or 4 roads.
- [`bakeoff/round-1`](bakeoff/round-1/README.md): pictures, scores and conclusions, with the plan every
  model was given.
- [`bakeoff/`](bakeoff): the scripts that run and score the models.

To try an entry, check out its branch and run:

```sh
cargo run --release -p cli -- --roads 4 --seed 7 --svg out.svg --json out.json
```

The original TypeScript demo was removed; it's still in the git history at commit `b5e52d6`.
