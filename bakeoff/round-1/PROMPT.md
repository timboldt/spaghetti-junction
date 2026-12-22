Read PLAN.md in this repository, then carry out steps 1, 2 and 3 of its build order.

- Nobody is available to answer questions. Where the plan asks one, use its stated default.
  Where it says to stop for review, that is the end of this task. Don't start step 4.
- The section "Fixed command line and output" is a hard requirement. An outside scorer runs
  that command for 3 and 4 roads on seeds you won't be told, and checks the JSON.
  It also judges how the pictures look.
- The `web` crate only needs to be a stub that passes
  `cargo check -p web --target wasm32-unknown-unknown`. Put your effort into `core` and `cli`.
- `CARGO_HOME` is already set to `.cargo-home` in this repository, because the sandbox can't write
  to the usual place. Leave it that way. `rsvg-convert` is installed, so you can turn
  your SVGs into PNGs and look at them.
- Work only inside this repository. Don't read other folders on this machine, and don't use subagents.
- Leave the TypeScript version in place. Commit your work on the current branch as you go, and
  leave everything committed at the end. Don't push.
- Finish with a short summary of what works, what doesn't, and any seeds you know fail.
