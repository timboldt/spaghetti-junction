# Spaghetti Junction

A generator and renderer for free-flowing highway interchanges — the paper-and-pencil
puzzle: place N roads around the edge of a page, then connect every entrance to every
exit with interstate-style ramps. No traffic lights, no roundabouts, and **no weaving**
(traffic never has to cross another stream to reach its exit). Crossings are fine —
they're drawn as over/under bridges.

**[Try it in your browser](https://timboldt.github.io/spaghetti-junction/)**

## Run it

```sh
cargo run --release -p cli -- --roads 8 --seed 7 --svg out.svg --json out.json
cargo test --release --workspace
crates/web/build.sh && open target/web/index.html    # the web page
```

- `crates/core` does the work, `crates/cli` is the command line and `crates/web` is the web page.
- The web page is one file with the generator built in as WebAssembly, so it needs no server. It needs the
  `wasm32-unknown-unknown` Rust target and Python 3 to build. It has a replay of the growth, SVG export, and
  links that hold the settings, such as `#r8-s42-d50`. Such a link gives the same picture on any computer, but
  not the one the command line gives for that seed: in the page the eight growths never copy each other.
- Traffic in the page: `crates/core/src/traffic.rs` lists lanes, joints, speeds and bridges, and the `Traffic`
  class in `crates/web/page.html` drives cars over them. They keep their distance, make room before a merge and
  slow down for curves. They run at three times life speed, and their color shows the road they are leaving by.
- Every push to `main` rebuilds the page and publishes it to GitHub Pages (`.github/workflows/pages.yml`).
- Any road count from 3 to 12 works. On an 8-core Mac a picture takes about 2 s for 3 roads, 5 s for 4,
  15 to 20 s for 5 to 8 and 30 to 45 s for 12, using all cores.
- `--density` runs from 0, spread out, to 1, a dense tangle. The default is 0.5. It shrinks the page while curves
  keep their size, and draws ramps toward the middle. It has less effect above 8 roads, where there is less
  room to give up, and dense pictures take a little longer.
- `crates/shots.sh 4 1 2 3` renders 4-road seeds 1, 2 and 3 to PNG files in `target/out`. Build `cli` first.
- Exit code 0 on success, 2 if a seed can't be routed, with the reason on stderr.
- `PLAN.md` describes the approach and the JSON format. All its steps are done.
- `cargo run --release -p interchange-core --example sweep -- 8 1 20` routes 8-road seeds 1 to 20 and
  prints success rate, cost, trip lengths and bend changes. `python3 crates/check_json.py FILE...` is an
  independent check of the JSON.

## How it grows

1. **Freeways** (`place.rs`): opposite roads pair up. Out of many layouts, keep the one whose freeways
   cross furthest apart and least slanted, so there is no single knot in the middle.
2. **Growth** (`grow.rs`, `search.rs`): connections are added one at a time, each by a best-first search
   over position and heading. A ramp may go where others are in the way, at a price; those are torn out
   and routed again. The price rises each time, so the fighting dies down.
3. **Improvement**: the worst ramps, alone or with a few neighbors, are torn out and rerouted, and only
   changes that make the whole picture better are kept. Eight growths run side by side, and copies of
   the leaders replace those that fall behind.

4. **Bridges** (`heights.rs`): every road gets a height in feet, with slopes of at most 6%, at least 21 ft
   between roads that cross, and ramps level with the road they leave or join. Over or under is chosen one
   crossing at a time, and a crossing that doesn't fit is moved to the front of the line for the next try.
   Ramps that leave no room for workable heights are the first to be rerouted.

Effort is counted in map lookups, not seconds, so a seed always gives the same bytes. The one exception
is a safety net: after 42 s the program settles for the best finished picture. That should only happen
on a slow or very busy machine.

## Where it came from

Four Claude models competed to write this, and it carries on from Opus 5.6's entry. [`bakeoff/`](bakeoff)
has the write-ups of [round 1](bakeoff/round-1/README.md) and [round 2](bakeoff/round-2/README.md), and the
scripts that ran and scored the models. Each entry is kept as a tag, such as `bakeoff/round-2-sonnet-5-6`.

The original TypeScript demo was removed; it's still in the git history at commit `b5e52d6`.
