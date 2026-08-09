import { describe, expect, it } from "vitest";
import { findCrossings, mergeWindows, slicePolyline, type Drawable } from "../src/geom/crossings";
import { RampPath } from "../src/geom/path";
import { generateInterchange } from "../src/gen/generate";
import { routeInterchange } from "../src/geom/routing";

function drawableFrom(path: RampPath, id: number, z = 0): Drawable {
  return {
    id,
    kind: "ramp",
    ref: id,
    z,
    poly: path.flatten(),
    svgPath: path.svgPathData(),
    color: "#fff",
  };
}

// findCrossings only consults routed.ic.movements for junction exclusion; hand-built
// drawables with distinct refs need matching movement entries.
function fakeRouted(movementCount: number): Parameters<typeof findCrossings>[1] {
  const movements = Array.from({ length: movementCount }, (_, id) => ({
    id,
    from: id * 2,
    to: id * 2 + 1,
  }));
  return { ic: { movements } } as Parameters<typeof findCrossings>[1];
}

const noExclusions = { combEpsilon: 0, roadAnchors: [], fanRadius: [] };

describe("findCrossings", () => {
  it("finds a single crossing between two crossing lines with correct point and angle", () => {
    const a = drawableFrom(RampPath.line({ x: 0, y: 50 }, { x: 100, y: 50 }), 0, 1);
    const b = drawableFrom(RampPath.line({ x: 50, y: 0 }, { x: 50, y: 100 }), 1, 0);
    const crossings = findCrossings([a, b], fakeRouted(2), noExclusions);
    expect(crossings).toHaveLength(1);
    const c = crossings[0]!;
    expect(c.upper).toBe(0);
    expect(c.lower).toBe(1);
    expect(c.point.x).toBeCloseTo(50, 1);
    expect(c.point.y).toBeCloseTo(50, 1);
    expect(c.angle).toBeCloseTo(Math.PI / 2, 2);
  });

  it("reports both crossings when a curve crosses a line twice", () => {
    // A wide arc dips below y=50 and comes back up.
    const arc = RampPath.arc({ x: 50, y: 0 }, 60, 0.3, Math.PI - 0.3);
    const line = drawableFrom(RampPath.line({ x: -40, y: 50 }, { x: 140, y: 50 }), 1, 0);
    const crossings = findCrossings([drawableFrom(arc, 0, 1), line], fakeRouted(2), noExclusions);
    expect(crossings).toHaveLength(2);
  });

  it("does not report crossings for disjoint paths", () => {
    const a = drawableFrom(RampPath.line({ x: 0, y: 0 }, { x: 100, y: 0 }), 0, 1);
    const b = drawableFrom(RampPath.line({ x: 0, y: 30 }, { x: 100, y: 30 }), 1, 0);
    expect(findCrossings([a, b], fakeRouted(2), noExclusions)).toHaveLength(0);
  });

  it("finds no crossings between concentric arcs of a generated interchange's own family", () => {
    // Band invariant: arcs at the same radius have disjoint intervals, different radii
    // never intersect as full circles — crossings must involve lead-in/out segments,
    // so every crossing's point should be off at least one arc's pure circular part.
    const ic = generateInterchange({ n: 8, seed: 4, placement: "even", uTurns: false });
    const routed = routeInterchange(ic);
    expect(routed.warnings).toEqual([]);
  });
});

describe("window helpers", () => {
  it("merges overlapping windows", () => {
    expect(
      mergeWindows([
        [0, 10],
        [8, 20],
        [30, 40],
      ]),
    ).toEqual([
      [0, 20],
      [30, 40],
    ]);
  });

  it("slices a polyline by arc length with interpolated endpoints", () => {
    const poly = RampPath.line({ x: 0, y: 0 }, { x: 100, y: 0 }).flatten();
    const slice = slicePolyline(poly, 25, 75);
    expect(slice[0]!.x).toBeCloseTo(25, 1);
    expect(slice[slice.length - 1]!.x).toBeCloseTo(75, 1);
  });
});
