import { describe, expect, it } from "vitest";
import { generateInterchange } from "../src/gen/generate";
import { validate } from "../src/core/validator";
import type { GenConfig } from "../src/core/types";

function configs(): GenConfig[] {
  const out: GenConfig[] = [];
  for (let n = 2; n <= 12; n++) {
    for (const uTurns of [false, true]) {
      for (let seed = 1; seed <= 20; seed++) {
        out.push({ n, seed, placement: seed % 2 === 0 ? "random" : "even", uTurns });
      }
    }
  }
  return out;
}

describe("topology generator", () => {
  it("produces fully valid interchanges across sizes, seeds, and U-turn settings", () => {
    for (const config of configs()) {
      const ic = generateInterchange(config);
      const violations = validate(ic.topology.graph);
      expect(
        violations,
        `n=${config.n} seed=${config.seed} uTurns=${config.uTurns}`,
      ).toEqual([]);
    }
  });

  it("declares exactly N(N−1) movements (+N with U-turns)", () => {
    for (const n of [2, 5, 8, 12]) {
      const base = generateInterchange({ n, seed: 1, placement: "even", uTurns: false });
      expect(base.movements).toHaveLength(n * (n - 1));
      const withU = generateInterchange({ n, seed: 1, placement: "even", uTurns: true });
      expect(withU.movements).toHaveLength(n * n);
    }
  });

  it("orders every comb's slots from page edge inward by decreasing arc radius", () => {
    for (const n of [4, 8, 12]) {
      const ic = generateInterchange({ n, seed: 7, placement: "random", uTurns: true });
      for (const comb of ic.topology.combs) {
        const radii = comb.slots.map((s) => ic.specs[s.movement]!.radius);
        for (let k = 1; k < radii.length; k++) {
          expect(radii[k]!).toBeLessThanOrEqual(radii[k - 1]!);
        }
        expect(comb.slots.filter((s) => s.isSpineEnd)).toHaveLength(
          comb.slots.length > 0 ? 1 : 0,
        );
      }
    }
  });

  it("assigns no two ramps with overlapping angular intervals to the same radius", () => {
    for (const n of [6, 8, 12]) {
      const ic = generateInterchange({ n, seed: 3, placement: "even", uTurns: false });
      const specs = ic.specs;
      for (let a = 0; a < specs.length; a++) {
        for (let b = a + 1; b < specs.length; b++) {
          const sa = specs[a]!;
          const sb = specs[b]!;
          if (sa.radius !== sb.radius) continue;
          // Same radius: intervals must be disjoint on the circle.
          const gapAB = ((sb.interval.start - sa.interval.start) % (2 * Math.PI) + 2 * Math.PI) % (2 * Math.PI);
          const gapBA = ((sa.interval.start - sb.interval.start) % (2 * Math.PI) + 2 * Math.PI) % (2 * Math.PI);
          const disjoint = gapAB >= sa.interval.span && gapBA >= sb.interval.span;
          expect(disjoint, `movements ${a} and ${b} share radius with overlapping arcs`).toBe(true);
        }
      }
    }
  });
});
