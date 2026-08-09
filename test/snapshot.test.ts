import { createHash } from "node:crypto";
import { describe, expect, it } from "vitest";
import { generateInterchange } from "../src/gen/generate";
import { renderInterchange } from "../src/render";

describe("determinism", () => {
  it("renders byte-identical SVG for the same config", () => {
    const config = { n: 8, seed: 42, placement: "random" as const, uTurns: true };
    const a = renderInterchange(generateInterchange(config));
    const b = renderInterchange(generateInterchange(config));
    expect(a).toBe(b);
  });

  it("changes output when the seed changes", () => {
    const a = renderInterchange(
      generateInterchange({ n: 8, seed: 1, placement: "random", uTurns: false }),
    );
    const b = renderInterchange(
      generateInterchange({ n: 8, seed: 2, placement: "random", uTurns: false }),
    );
    expect(a).not.toBe(b);
  });

  it("matches the locked reference hash for the default picture", () => {
    // Locks RNG, iteration order, and float formatting. Update the hash deliberately
    // when the renderer or geometry intentionally changes.
    const svg = renderInterchange(
      generateInterchange({ n: 8, seed: 1, placement: "even", uTurns: false }),
    );
    const hash = createHash("sha256").update(svg).digest("hex").slice(0, 16);
    expect(hash).toBe("3c449c5c38cdc553");
  });
});
