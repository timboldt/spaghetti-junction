# Spaghetti Junction

A generator and renderer for free-flowing highway interchanges — the paper-and-pencil
puzzle: place N roads around the edge of a page, then connect every entrance to every
exit with interstate-style ramps. No traffic lights, no roundabouts, and **no weaving**
(traffic never has to cross another stream to reach its exit). Crossings are fine —
they're drawn as over/under bridges.

## Run it

```sh
npm install
npm run dev        # main page: http://localhost:5173
                   # seed gallery: http://localhost:5173/gallery.html
npm test           # validator, topology, routing, crossing + UI tests
npm run render     # dump an SVG from the CLI: npm run render -- out.svg 8 1 even 0
```

Config lives in the URL hash (`#n=8&seed=1&placement=random&uturns=1&color=origin`),
so any picture is shareable and reproducible.

## How it works

1. **Placement** (`src/gen/placement.ts`) — N road stubs around the page, aimed at the
   center, evenly spaced or seeded-random.
2. **Band assignment** (`src/geom/bands.ts`) — every movement is classified by its
   angular travel around the center: big left turns and through-movements *sweep*
   around the middle (deeper the farther they travel), short hops in either direction
   ride an outer *belt*, U-turns get innermost full circles. Each ramp is assigned a
   concentric arc radius such that ramps with overlapping angular intervals never
   share a radius — so arcs never collide, and "inner = higher" gives a globally
   consistent bridge order with no over/under cycles.
3. **Topology** (`src/gen/topology.ts`) — each entrance fans out through a chain of
   binary diverges, each exit fans in through merges, one dedicated ramp per movement
   between them. Every path is diverges-then-merges, which is provably weave-free.
4. **Validation** (`src/core/validator.ts`) — checks connectivity (exactly one path
   per movement), free-flow degree rules, acyclicity, dead pavement, and the general
   no-weaving rule via a deque test over shared carriageway runs (reusable for
   hand-drawn designs, not just generated ones).
5. **Routing** (`src/geom/routing.ts`) — ramps become G1 cubic chains: a spiral dive
   from the peel point, a circular arc at the assigned radius, a spiral climb to the
   join point, with a bounded curvature-repair loop.
6. **Rendering** (`src/render/svg.ts`) — crossings are found with a spatial hash;
   roads are stroked casing-then-fill in z order, and each upper road first strokes
   background-colored "halo windows" over the crossing points, severing the road
   below — the classic drawn-interchange bridge gap.
