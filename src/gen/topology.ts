import { GraphBuilder } from "../core/graph";
import type {
  EdgeId,
  InterchangeGraph,
  Movement,
  MovementId,
  NodeId,
  Road,
  Side,
} from "../core/types";
import type { RampSpec } from "../geom/corridors";

export interface CombSlot {
  movement: MovementId;
  /** The diverge/merge node this ramp attaches at (terminal node when the comb has one slot). */
  node: NodeId;
  /** True for the deepest slot: its ramp is the spine's continuation, not a branch. */
  isSpineEnd: boolean;
  side: Side;
}

export interface Comb {
  road: number;
  kind: "entrance" | "exit";
  /** Ordered from the page edge inward. */
  slots: CombSlot[];
}

export interface Topology {
  graph: InterchangeGraph;
  combs: Comb[];
  /** Per movement id: the edge that is the movement's dedicated ramp (peel → join). */
  rampEdge: EdgeId[];
}

/**
 * Build the interchange graph as two-sided combs: each entrance fans out through a
 * chain of diverges, each exit fans in through a chain of merges, one dedicated ramp
 * edge per movement in between. Peels/joins are ordered from the page edge inward by
 * decreasing arc radius so sibling ramps nest instead of crossing. Every movement path
 * is diverges-then-merges, which is weave-free by construction.
 */
export function buildTopology(
  roads: Road[],
  movements: Movement[],
  specs: RampSpec[],
): Topology {
  const b = new GraphBuilder();
  const combs: Comb[] = [];
  // Per movement: where its ramp edge starts/ends and whether that end is a branch.
  const rampFrom: { node: NodeId; branch: boolean }[] = new Array(movements.length);
  const rampTo: { node: NodeId; branch: boolean }[] = new Array(movements.length);

  const byRadiusFromEdge = (a: MovementId, b2: MovementId) =>
    specs[b2]!.radius - specs[a]!.radius;

  for (const road of roads) {
    const i = road.index;
    const departing = movements.filter((m) => m.from === i).map((m) => m.id);
    const arriving = movements.filter((m) => m.to === i).map((m) => m.id);
    departing.sort(byRadiusFromEdge);
    arriving.sort(byRadiusFromEdge);

    const source = b.source(i);
    const sink = b.sink(i);

    // Entrance comb: In_i → d_1 → d_2 → … ; each d_t branches to slot t's ramp.
    {
      const slots: CombSlot[] = [];
      let prev = source;
      for (let t = 0; t < departing.length; t++) {
        const mid = departing[t]!;
        const side = specs[mid]!.sideAtFrom;
        if (t < departing.length - 1) {
          const d = b.diverge(side);
          b.edge(prev, d);
          rampFrom[mid] = { node: d, branch: true };
          slots.push({ movement: mid, node: d, isSpineEnd: false, side });
          prev = d;
        } else {
          rampFrom[mid] = { node: prev, branch: false };
          slots.push({ movement: mid, node: prev, isSpineEnd: true, side });
        }
      }
      combs.push({ road: i, kind: "entrance", slots });
    }

    // Exit comb: … → m_2 → m_1 → Out_i ; each m_t takes slot t's ramp as its branch.
    {
      const slots: CombSlot[] = [];
      let next = sink;
      for (let t = 0; t < arriving.length; t++) {
        const mid = arriving[t]!;
        const side = specs[mid]!.sideAtTo;
        if (t < arriving.length - 1) {
          const m = b.merge(side);
          b.edge(m, next);
          rampTo[mid] = { node: m, branch: true };
          slots.push({ movement: mid, node: m, isSpineEnd: false, side });
          next = m;
        } else {
          rampTo[mid] = { node: next, branch: false };
          slots.push({ movement: mid, node: next, isSpineEnd: true, side });
        }
      }
      combs.push({ road: i, kind: "exit", slots });
    }
  }

  const rampEdge: EdgeId[] = new Array(movements.length);
  for (const m of movements) {
    const from = rampFrom[m.id]!;
    const to = rampTo[m.id]!;
    rampEdge[m.id] = b.edge(from.node, to.node, {
      branchAtFrom: from.branch,
      branchAtTo: to.branch,
    });
  }

  return { graph: b.build(movements), combs, rampEdge };
}

/** All ordered movements between distinct roads, plus optional U-turns. */
export function allMovements(n: number, uTurns: boolean): Movement[] {
  const movements: Movement[] = [];
  for (let from = 0; from < n; from++) {
    for (let to = 0; to < n; to++) {
      if (from === to && !uTurns) continue;
      movements.push({ id: movements.length, from, to });
    }
  }
  return movements;
}
