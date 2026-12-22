This repository holds your own work so far on PLAN.md: steps 1, 2 and 3. Now carry out step 4:
scale to 8 roads, add rerouting, then try 12.

- Nobody is available to answer questions. Where the plan asks one, use its stated default.
  Stop after step 4. Don't start step 5.
- The section "Fixed command line and output" is still a hard requirement. An outside scorer runs
  that command for 4, 6 and 8 roads, and a few with 12, on seeds you won't be told, and checks the JSON.
  A seed that exits with code 2 counts as a miss, and so does one that takes over 60 seconds.
- 8 roads matter most. 12 is a stretch: get as far as you reasonably can. Don't let 3 and 4 roads get worse.
- A person will then judge the pictures, and that matters as much as the checks. In the last round
  a program could pass every check and still look wrong. The aim is a picture that looks like a real
  American interchange that grew over the years: overly complicated, but otherwise natural. Avoid
  pointless detours, wobbles, bridges in odd places, and a tight knot at the center.
- `CARGO_HOME` is already set to `.cargo-home` in this repository, because the sandbox can't write
  to the usual place. Leave it that way. `rsvg-convert` is installed, so you can turn
  your SVGs into PNGs and look at them.
- Work only inside this repository, plus `$TMPDIR` for temporary files. Don't read other folders on
  this machine, and don't use subagents.
- The old TypeScript demo that the plan mentions has already been removed. Commit your work on the
  current branch as you go, and leave everything committed at the end. Don't push.
- Finish with a short summary of what works, what doesn't, and any seeds you know fail.
