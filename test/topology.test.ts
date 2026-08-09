import { describe, expect, it } from "vitest";
import { generateInterchange } from "../src/gen/generate";
import { validate } from "../src/core/validator";
import type { GenConfig } from "../src/core/types";

function configs(): GenConfig[] {
  const out: GenConfig[] = [];
  for (let n = 2; n <= 12; n++) {
    for (let seed = 1; seed <= 20; seed++) {
      out.push({ n, seed, placement: seed % 2 === 0 ? "random" : "even" });
    }
  }
  return out;
}

describe("flat comb topology (correctness)", () => {
  it("produces fully valid interchanges across sizes and seeds", () => {
    for (const config of configs()) {
      const ic = generateInterchange(config);
      const violations = validate(ic.topology.graph);
      expect(violations, `n=${config.n} seed=${config.seed}`).toEqual([]);
    }
  });

  it("declares exactly N(N-1) movements and N(N-1)/2 corridor pairs", () => {
    for (const n of [2, 5, 8, 12]) {
      const ic = generateInterchange({ n, seed: 1, placement: "even" });
      expect(ic.movements).toHaveLength(n * (n - 1));
      expect(ic.corridors).toHaveLength((n * (n - 1)) / 2);
    }
  });

  it("orders every comb's slots from page edge inward by ascending angular separation", () => {
    for (const n of [4, 8, 12]) {
      const ic = generateInterchange({ n, seed: 7, placement: "random" });
      for (const comb of ic.topology.combs) {
        const deltas = comb.slots.map((s) => ic.specs[s.movement]!.delta);
        for (let k = 1; k < deltas.length; k++) {
          expect(deltas[k]!).toBeGreaterThanOrEqual(deltas[k - 1]!);
        }
        expect(comb.slots.filter((s) => s.isSpineEnd)).toHaveLength(comb.slots.length > 0 ? 1 : 0);
      }
    }
  });
});

describe("growth tree (geometric guide)", () => {
  it("grows a tree: exactly nodes-1 edges, every road present as a leaf", () => {
    for (const n of [3, 6, 8, 12]) {
      const ic = generateInterchange({ n, seed: 5, placement: "random" });
      expect(ic.tree.edges).toHaveLength(ic.tree.nodes.length - 1);
      const leaves = ic.tree.nodes.filter((node) => node.kind === "leaf");
      expect(leaves.map((l) => l.road).sort((a, b) => a! - b!)).toEqual(
        Array.from({ length: n }, (_, i) => i),
      );
    }
  });

  it("gives every hub degree at least 3", () => {
    for (const n of [4, 8, 12]) {
      const ic = generateInterchange({ n, seed: 9, placement: "random" });
      for (const node of ic.tree.nodes) {
        if (node.kind !== "hub") continue;
        expect(ic.tree.incident[node.id]!.length).toBeGreaterThanOrEqual(3);
      }
    }
  });
});
