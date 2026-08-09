import { describe, expect, it } from "vitest";
import { generateInterchange } from "../src/gen/generate";
import { routeInterchange, TRUNK_Z } from "../src/geom/routing";
import { angleOf, dist } from "../src/geom/vec";
import { normalizeAngle } from "../src/gen/placement";

describe("routing (two-way corridor network)", () => {
  it("starts and ends every corridor on its two roads' radial trunks", () => {
    for (const n of [3, 6, 8, 12]) {
      const ic = generateInterchange({ n, seed: 2, placement: "random", uTurns: false });
      const routed = routeInterchange(ic);
      const center = ic.params.center;
      for (const u of routed.units) {
        if (u.kind !== "corridor") continue;
        const c = ic.corridors[u.corridor!]!;
        const startAngle = angleOf(center, u.centerline.start);
        const endAngle = angleOf(center, u.centerline.end);
        expect(
          Math.abs(wrapped(startAngle - ic.roads[c.a]!.phi)),
          `corridor ${c.a}↔${c.b} start angle`,
        ).toBeLessThan(0.02);
        expect(
          Math.abs(wrapped(endAngle - ic.roads[c.b]!.phi)),
          `corridor ${c.a}↔${c.b} end angle`,
        ).toBeLessThan(0.02);
        expect(dist(u.centerline.start, center)).toBeGreaterThan(c.radius - 1);
      }
    }
  });

  it("keeps the two lanes of a corridor a constant width apart at the ends", () => {
    const ic = generateInterchange({ n: 8, seed: 1, placement: "random", uTurns: false });
    const routed = routeInterchange(ic);
    for (const u of routed.units) {
      if (u.kind !== "corridor") continue;
      const [laneA, laneB] = [u.lanes[0]!.path, u.lanes[1]!.path];
      const gap = dist(laneA.start, laneB.start);
      expect(gap).toBeGreaterThan(1.7 * ic.params.laneOffset);
      expect(gap).toBeLessThan(2.3 * ic.params.laneOffset);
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

  it("spreads forks along each trunk with the minimum gap, deepest last", () => {
    const ic = generateInterchange({ n: 10, seed: 3, placement: "random", uTurns: false });
    const routed = routeInterchange(ic);
    for (const u of routed.units) {
      if (u.kind !== "trunk") continue;
      const radii = u.joints.map((p) => dist(p, ic.params.center));
      for (let k = 1; k < radii.length; k++) {
        expect(radii[k]!).toBeLessThanOrEqual(
          radii[k - 1]! - ic.params.minForkGap + 0.01,
        );
      }
      expect(u.z).toBe(TRUNK_Z);
    }
  });

  it("gives corridors z equal to minus their arc radius", () => {
    const ic = generateInterchange({ n: 8, seed: 1, placement: "even", uTurns: true });
    const routed = routeInterchange(ic);
    for (const u of routed.units) {
      if (u.corridor === null) continue;
      expect(u.z).toBe(-ic.corridors[u.corridor]!.radius);
    }
  });
});

function wrapped(a: number): number {
  const t = normalizeAngle(a);
  return t > Math.PI ? t - 2 * Math.PI : t;
}
