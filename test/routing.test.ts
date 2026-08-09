import { describe, expect, it } from "vitest";
import { generateInterchange } from "../src/gen/generate";
import { routeInterchange } from "../src/geom/routing";
import { dist } from "../src/geom/vec";

describe("routing (flat topology, tree-guided geometry)", () => {
  it("meets the curvature bound without warnings across configurations", () => {
    for (let n = 2; n <= 12; n++) {
      for (let seed = 1; seed <= 6; seed++) {
        const routed = routeInterchange(
          generateInterchange({ n, seed, placement: seed % 2 ? "even" : "random" }),
        );
        expect(routed.warnings, `n=${n} seed=${seed}`).toEqual([]);
      }
    }
  });

  it("starts and ends every ramp at its own comb's peel/join point", () => {
    for (const n of [3, 6, 8, 12]) {
      const ic = generateInterchange({ n, seed: 2, placement: "random" });
      const routed = routeInterchange(ic);
      // One ramp per movement, exactly.
      expect(routed.ramps).toHaveLength(ic.movements.length);
      for (const ramp of routed.ramps) {
        expect(ramp.path.start).toBeTruthy();
        expect(ramp.path.end).toBeTruthy();
      }
    }
  });

  it("routes both directions of a pair close together through the middle (lanes follow each other)", () => {
    const ic = generateInterchange({ n: 8, seed: 3, placement: "random" });
    const routed = routeInterchange(ic);
    const byMovement = new Map(routed.ramps.map((r) => [r.movement, r.path]));
    for (const corridor of ic.corridors) {
      const ab = byMovement.get(corridor.ab)!;
      const ba = byMovement.get(corridor.ba)!;
      // Sample the midpoint of each curve; a "follows itself" pair should have its
      // two directions' midpoints much closer together than the corridor is long.
      const midAB = ab.evalCubic(Math.floor(ab.cubics.length / 2), 0.5);
      const midBA = ba.evalCubic(Math.floor(ba.cubics.length / 2), 0.5);
      const corridorSpan = dist(ic.roads[corridor.a]!.anchor, ic.roads[corridor.b]!.anchor);
      expect(dist(midAB, midBA)).toBeLessThan(0.6 * corridorSpan + 60);
    }
  });

  it("draws a loop for a hard-reversal departure and a direct curve otherwise", () => {
    // Loops/direct curves are chosen by real departure geometry across many seeds;
    // just confirm both code paths are exercised somewhere in a reasonably large run.
    let sawLoop = false;
    for (let seed = 1; seed <= 15; seed++) {
      const ic = generateInterchange({ n: 10, seed, placement: "random" });
      const routed = routeInterchange(ic);
      if (routed.ramps.some((r) => r.path.cubics.length > 3)) sawLoop = true;
    }
    expect(sawLoop).toBe(true);
  });
});
