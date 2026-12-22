# Spaghetti Junction

A generator and renderer for free-flowing highway interchanges — the paper-and-pencil
puzzle: place N roads around the edge of a page, then connect every entrance to every
exit with interstate-style ramps. No traffic lights, no roundabouts, and **no weaving**
(traffic never has to cross another stream to reach its exit). Crossings are fine —
they're drawn as over/under bridges.

## Run it

```sh
cargo run --release -p cli -- --roads 4 --seed 7 --svg out.svg --json out.json
cargo test --release --workspace
cargo check -p web --target wasm32-unknown-unknown   # web crate is a stub for now
```

- `core` does the work, `cli` is the command line and `web` is a stub.
- Exit code 0 on success, 2 if a seed can't be routed, with the reason on stderr.
- `PLAN.md` describes the approach and the JSON format. Steps 1 to 3 are done.

The original TypeScript demo was removed; it's still in the git history at commit `b5e52d6`.
