import { describe, expect, it } from "vitest";
import { findCrossings, mergeWindows, slicePolyline, type Drawable } from "../src/geom/crossings";
import { RampPath } from "../src/geom/path";

function drawableFrom(path: RampPath, id: number, z = 0, joints: { x: number; y: number }[] = []): Drawable {
  return { id, z, poly: path.flatten(), joints };
}

const noExclusions = { jointEpsilon: 0, grazeAngle: 0, grazeEpsilon: 0 };

describe("findCrossings", () => {
  it("finds a single crossing between two crossing lines with correct point and angle", () => {
    const a = drawableFrom(RampPath.line({ x: 0, y: 50 }, { x: 100, y: 50 }), 0, 1);
    const b = drawableFrom(RampPath.line({ x: 50, y: 0 }, { x: 50, y: 100 }), 1, 0);
    const crossings = findCrossings([a, b], noExclusions);
    expect(crossings).toHaveLength(1);
    const c = crossings[0]!;
    expect(c.upper).toBe(0);
    expect(c.lower).toBe(1);
    expect(c.point.x).toBeCloseTo(50, 1);
    expect(c.point.y).toBeCloseTo(50, 1);
    expect(c.angle).toBeCloseTo(Math.PI / 2, 2);
  });

  it("reports both crossings when a curve crosses a line twice", () => {
    const arc = RampPath.arc({ x: 50, y: 0 }, 60, 0.3, Math.PI - 0.3);
    const line = drawableFrom(RampPath.line({ x: -40, y: 50 }, { x: 140, y: 50 }), 1, 0);
    expect(findCrossings([drawableFrom(arc, 0, 1), line], noExclusions)).toHaveLength(2);
  });

  it("does not report crossings for disjoint paths", () => {
    const a = drawableFrom(RampPath.line({ x: 0, y: 0 }, { x: 100, y: 0 }), 0, 1);
    const b = drawableFrom(RampPath.line({ x: 0, y: 30 }, { x: 100, y: 30 }), 1, 0);
    expect(findCrossings([a, b], noExclusions)).toHaveLength(0);
  });

  it("excludes hits near a joint shared by both drawables", () => {
    const joint = { x: 50, y: 50 };
    const a = drawableFrom(RampPath.line({ x: 0, y: 50 }, { x: 100, y: 50 }), 0, 1, [joint]);
    const b = drawableFrom(RampPath.line({ x: 50, y: 0 }, { x: 50, y: 100 }), 1, 0, [joint]);
    expect(findCrossings([a, b], { jointEpsilon: 10, grazeAngle: 0, grazeEpsilon: 0 })).toHaveLength(0);
    // A joint on only one drawable does not exclude the hit.
    const c = drawableFrom(RampPath.line({ x: 50, y: 0 }, { x: 50, y: 100 }), 1, 0, []);
    expect(findCrossings([a, c], { jointEpsilon: 10, grazeAngle: 0, grazeEpsilon: 0 })).toHaveLength(1);
  });

  it("excludes shallow grazes near any joint but keeps steep crossings there", () => {
    const joint = { x: 0, y: 0 };
    // Two nearly-parallel lines crossing at a very shallow angle near the joint.
    const a = drawableFrom(RampPath.line({ x: 0, y: 0 }, { x: 200, y: 10 }), 0, 1, [joint]);
    const shallow = drawableFrom(RampPath.line({ x: 0, y: 5 }, { x: 200, y: 0 }), 1, 0, []);
    expect(
      findCrossings([a, shallow], { jointEpsilon: 0, grazeAngle: 0.2, grazeEpsilon: 300 }),
    ).toHaveLength(0);
    const steep = drawableFrom(RampPath.line({ x: 100, y: -50 }, { x: 100, y: 50 }), 2, 0, []);
    expect(
      findCrossings([a, steep], { jointEpsilon: 0, grazeAngle: 0.2, grazeEpsilon: 300 }),
    ).toHaveLength(1);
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
