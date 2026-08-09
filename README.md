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

Everything in the picture is a **two-way road**: movements i→j and j→i are paired
into one corridor — a single centerline with a lane offset either side — so opposing
traffic follows itself and never crosses, like a real freeway.

1. **Placement** (`src/gen/placement.ts`) — N road stubs around the page, aimed at
   the center. Default placement samples uneven gaps (clustered roads, lonely roads)
   with a floor so combs never collide; `even` is available for symmetric pictures.
2. **Corridors** (`src/geom/corridors.ts`) — each road pair becomes a corridor
   classified by angular separation: nearby pairs arch across the outer *belt*,
   far pairs orbit deeper (through-corridors pass nearest the center), U-turns get
   innermost loops. Each corridor is assigned a concentric arc radius such that
   corridors with overlapping angular intervals never share a radius — so arcs never
   collide, and "inner = higher" gives a globally consistent bridge order with no
   over/under cycles.
3. **Topology** (`src/gen/topology.ts`) — each road's outbound side fans out through
   a chain of binary diverges, its inbound side through merges, one dedicated lane
   per movement between them. Every directed path is diverges-then-merges, which is
   provably weave-free.
4. **Validation** (`src/core/validator.ts`) — checks connectivity (exactly one path
   per movement), free-flow degree rules, acyclicity, dead pavement, and the general
   no-weaving rule via a deque test over shared carriageway runs (reusable for
   hand-drawn designs, not just generated ones).
5. **Routing** (`src/geom/routing.ts`) — each road extends inward as a two-way trunk
   that sheds one corridor at each fork, deepest corridors last, so junctions spread
   across the whole field instead of bunching at the page edge. Corridor centerlines
   are G1 cubic chains (fork bend → arc → fork bend) with a bounded curvature-repair
   loop; lanes are parallel offset curves.
6. **Rendering** (`src/render/svg.ts`) — crossings are found with a spatial hash on
   centerlines (hits at shared fork points are junctions, not bridges); roads are
   stroked casing-then-lanes in z order, and each upper road first strokes
   background-colored "halo windows" over its crossing points, severing the whole
   road below — both directions bridge together, like a real two-way overpass.
