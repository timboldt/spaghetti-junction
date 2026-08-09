import { describe, expect, it } from "vitest";
import { generateInterchange } from "../src/gen/generate";
import { combGeometry, routeInterchange } from "../src/geom/routing";
import { dist, dot, norm, sub } from "../src/geom/vec";

describe("routing", () => {
  it("starts every ramp at its peel point and ends at its join point", () => {
    for (const n of [3, 6, 8, 12]) {
      const ic = generateInterchange({ n, seed: 2, placement: "random", uTurns: true });
      const geom = combGeometry(ic);
      const routed = routeInterchange(ic);
      for (const m of ic.movements) {
        const ramp = routed.ramps[m.id]!;
        expect(dist(ramp.path.start, geom.peel.get(m.id)!)).toBeLessThan(0.5);
        expect(dist(ramp.path.end, geom.join.get(m.id)!)).toBeLessThan(0.5);
      }
    }
  });

  it("leaves the spine roughly along the spine direction", () => {
    const ic = generateInterchange({ n: 8, seed: 1, placement: "even", uTurns: false });
    const routed = routeInterchange(ic);
    for (const m of ic.movements) {
      const ramp = routed.ramps[m.id]!;
      const a = ramp.path.start;
      const b = ramp.path.evalCubic(0, 0.15);
      const heading = norm(sub(b, a));
      const spineDir = ic.roads[m.from]!.dir;
      expect(
        dot(heading, spineDir),
        `movement ${m.from}→${m.to} departs against the spine`,
      ).toBeGreaterThan(0.55);
    }
  });

  it("meets the curvature bound without warnings across configurations", () => {
    for (let n = 2; n <= 12; n++) {
      for (let seed = 1; seed <= 5; seed++) {
        for (const uTurns of [false, true]) {
          const routed = routeInterchange(
            generateInterchange({ n, seed, placement: seed % 2 ? "even" : "random", uTurns }),
          );
          expect(routed.warnings, `n=${n} seed=${seed} uTurns=${uTurns}`).toEqual([]);
        }
      }
    }
  });

  it("assigns higher z to inner (smaller-radius) ramps", () => {
    const ic = generateInterchange({ n: 8, seed: 1, placement: "even", uTurns: false });
    const routed = routeInterchange(ic);
    for (const m of ic.movements) {
      expect(routed.ramps[m.id]!.z).toBe(-ic.specs[m.id]!.radius);
    }
  });
});
