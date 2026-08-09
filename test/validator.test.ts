import { describe, expect, it } from "vitest";
import { GraphBuilder } from "../src/core/graph";
import { validate, type Violation } from "../src/core/validator";
import type { Movement } from "../src/core/types";

function movements(pairs: [number, number][]): Movement[] {
  return pairs.map(([from, to], id) => ({ id, from, to }));
}

function kinds(violations: Violation[]): string[] {
  return violations.map((v) => v.kind);
}

describe("validate: basic structures", () => {
  it("accepts two roads with direct crossover ramps", () => {
    const b = new GraphBuilder();
    const in0 = b.source(0);
    const in1 = b.source(1);
    const out0 = b.sink(0);
    const out1 = b.sink(1);
    b.edge(in0, out1);
    b.edge(in1, out0);
    const g = b.build(movements([[0, 1], [1, 0]]));
    expect(validate(g)).toEqual([]);
  });

  it("accepts an all-diverge fan-out run", () => {
    // In_0 fans out to Out_1, Out_2, Out_3 via a chain of diverges.
    const b = new GraphBuilder();
    const in0 = b.source(0);
    const s1 = b.sink(1);
    const s2 = b.sink(2);
    const s3 = b.sink(3);
    const d1 = b.diverge("R");
    const d2 = b.diverge("L");
    b.edge(in0, d1);
    b.edge(d1, s1, { branchAtFrom: true });
    b.edge(d1, d2);
    b.edge(d2, s2, { branchAtFrom: true });
    b.edge(d2, s3);
    const g = b.build(movements([[0, 1], [0, 2], [0, 3]]));
    expect(validate(g)).toEqual([]);
  });

  it("accepts an all-merge fan-in run", () => {
    const b = new GraphBuilder();
    const in1 = b.source(1);
    const in2 = b.source(2);
    const in3 = b.source(3);
    const out0 = b.sink(0);
    const m1 = b.merge("R");
    const m2 = b.merge("L");
    b.edge(in1, m1);
    b.edge(in2, m1, { branchAtTo: true });
    b.edge(m1, m2);
    b.edge(in3, m2, { branchAtTo: true });
    b.edge(m2, out0);
    const g = b.build(movements([[1, 0], [2, 0], [3, 0]]));
    expect(validate(g)).toEqual([]);
  });
});

describe("validate: no-weaving deque test", () => {
  it("accepts a benign merge-then-diverge (enter right, still rightmost at right exit)", () => {
    // A: In_0 → Out_2 stays on the carriageway. B: In_1 merges R, then diverges R to Out_3.
    const b = new GraphBuilder();
    const in0 = b.source(0);
    const in1 = b.source(1);
    const out2 = b.sink(2);
    const out3 = b.sink(3);
    const m = b.merge("R");
    const d = b.diverge("R");
    b.edge(in0, m);
    b.edge(in1, m, { branchAtTo: true });
    b.edge(m, d);
    b.edge(d, out3, { branchAtFrom: true });
    b.edge(d, out2);
    const g = b.build(movements([[0, 2], [1, 3]]));
    expect(validate(g)).toEqual([]);
  });

  it("rejects the cloverleaf weave (merge R, then a different stream must exit R)", () => {
    // A: In_0 → Out_3 must exit R downstream. B: In_1 merges R first and continues to Out_2.
    // B now occupies the right lane between A and A's exit: weave.
    const b = new GraphBuilder();
    const in0 = b.source(0);
    const in1 = b.source(1);
    const out2 = b.sink(2);
    const out3 = b.sink(3);
    const m = b.merge("R");
    const d = b.diverge("R");
    b.edge(in0, m);
    b.edge(in1, m, { branchAtTo: true });
    b.edge(m, d);
    b.edge(d, out3, { branchAtFrom: true });
    b.edge(d, out2);
    const g = b.build(movements([[0, 3], [1, 2]]));
    const violations = validate(g);
    expect(kinds(violations)).toContain("weave");
  });

  it("accepts the same shape when the exit is on the opposite side of the joiner", () => {
    // B merges R and continues; A exits L. A can hold the left lane throughout: no weave.
    const b = new GraphBuilder();
    const in0 = b.source(0);
    const in1 = b.source(1);
    const out2 = b.sink(2);
    const out3 = b.sink(3);
    const m = b.merge("R");
    const d = b.diverge("L");
    b.edge(in0, m);
    b.edge(in1, m, { branchAtTo: true });
    b.edge(m, d);
    b.edge(d, out3, { branchAtFrom: true });
    b.edge(d, out2);
    const g = b.build(movements([[0, 3], [1, 2]]));
    expect(validate(g)).toEqual([]);
  });
});

describe("validate: connectivity and hygiene", () => {
  it("reports exactly the missing movement when a link is absent", () => {
    const b = new GraphBuilder();
    const in0 = b.source(0);
    const in1 = b.source(1);
    const out0 = b.sink(0);
    const out1 = b.sink(1);
    b.edge(in0, out1);
    // (1, 0) declared but no ramp built. Also leaves In_1/Out_0 with degree violations,
    // so use a spare direct edge to keep degrees legal.
    b.edge(in1, out0); // build it, then test the declared-but-unreachable case separately
    const g = b.build(movements([[0, 1], [1, 0], [0, 0]])); // U-turn (0,0) has no path
    const violations = validate(g);
    expect(violations).toHaveLength(1);
    expect(violations[0]).toMatchObject({ kind: "unreachable", movement: { from: 0, to: 0 } });
  });

  it("reports ambiguous routing when a movement has two paths", () => {
    const b = new GraphBuilder();
    const in0 = b.source(0);
    const out1 = b.sink(1);
    const d = b.diverge("R");
    const m = b.merge("R");
    b.edge(in0, d);
    b.edge(d, m, { branchAtFrom: true, branchAtTo: true });
    b.edge(d, m);
    b.edge(m, out1);
    const g = b.build(movements([[0, 1]]));
    const violations = validate(g);
    expect(kinds(violations)).toContain("ambiguous");
  });

  it("reports dead edges no movement uses", () => {
    const b = new GraphBuilder();
    const in0 = b.source(0);
    const out1 = b.sink(1);
    const in2 = b.source(2);
    const out3 = b.sink(3);
    b.edge(in0, out1);
    b.edge(in2, out3); // pavement with no declared movement
    const g = b.build(movements([[0, 1]]));
    const violations = validate(g);
    expect(kinds(violations)).toContain("dead-edge");
  });

  it("rejects ternary merges and at-grade nodes", () => {
    const b = new GraphBuilder();
    const in0 = b.source(0);
    const in1 = b.source(1);
    const in2 = b.source(2);
    const out0 = b.sink(0);
    const m = b.merge("R");
    b.edge(in0, m);
    b.edge(in1, m, { branchAtTo: true });
    b.edge(in2, m, { branchAtTo: true });
    b.edge(m, out0);
    const g = b.build(movements([[0, 0], [1, 0], [2, 0]]));
    expect(kinds(validate(g))).toContain("degree");
  });

  it("rejects directed cycles", () => {
    const b = new GraphBuilder();
    const in0 = b.source(0);
    const out0 = b.sink(0);
    const d = b.diverge("R");
    const m = b.merge("R");
    b.edge(in0, m);
    b.edge(m, d);
    b.edge(d, out0, { branchAtFrom: true });
    b.edge(d, m, { branchAtTo: true }); // loop back: cycle
    const g = b.build(movements([[0, 0]]));
    expect(kinds(validate(g))).toContain("cycle");
  });
});
