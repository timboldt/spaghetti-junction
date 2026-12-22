Step 4 is done: 5 to 12 roads now route, and 8 roads takes about 19 seconds on average (22 at most) on this 8-core machine. Everything is committed on `bakeoff/round-2-sonnet-5-6`, nothing is pushed, and I stopped before step 5.

**Test results**

The last sweep ran 200 seeds on the final code with no routing failures and no rule violations. They were checked by a second checker I wrote from the plan's rules, not by your scorer.

| Roads | Seeds | Slowest |
|---|---|---|
| 3 and 4 | 55 | 4 s |
| 5 to 7 | 56 | 12 s |
| 8 | 61 | 22 s |
| 9 to 11 | 9 | 13 s |
| 12 | 16 | 35 s |

**I know of no failing seeds.**

**What changed**
- **3 and 4 roads:** the routing code is untouched, and the three 4-road seeds I compared give identical JSON. Only marker placement and bridge deck drawing differ slightly.
- **5 roads and up:** each freeway passes to one side of the middle, so they cross at separate places rather than in one knot.
- **Ramp search:** a new search (`core/src/route.rs`) threads ramps through crowded areas. It tears out ramps that block others, then reroutes the worst detours.

**How the pictures look**
- **6 roads** is the best result: it reads as a plausible large interchange.
- **8 roads** looks natural up close, but is very busy from a distance. Some ramps still take large loops or have small S-bends.
- **12 roads** passes the checks, but it's a dense tangle that's hard to follow.
- **Thin lanes:** at 8 roads and up the page covers so much ground that lanes look thin unless you zoom in.

**Limits**
- **Bridges:** heights aren't modelled yet (step 5), so whichever road was laid later is drawn on top. Some spots have several bridge decks bunched together.
- **Slower machines:** the search runs in parallel, so fewer cores means longer runs. On 4 cores I'd expect 8 roads to still fit within 60 seconds, but 12 might not; I haven't tested either.
- **Clearance rule:** I read "no paths within 12 ft" as not applying where two paths cross at 20 degrees or more. A scorer that reads it more strictly would flag every bridge.
