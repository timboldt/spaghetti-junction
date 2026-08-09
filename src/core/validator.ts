import {
  adjacency,
  extractRuns,
  movementPaths,
  movementsPerEdge,
  topoOrder,
  type Run,
} from "./graph";
import type { EdgeId, InterchangeGraph, Movement, NodeId } from "./types";

export type Violation =
  | { kind: "degree"; node: NodeId; detail: string }
  | { kind: "cycle"; detail: string }
  | { kind: "unreachable"; movement: Movement }
  | { kind: "ambiguous"; movement: Movement; count: number }
  | { kind: "dead-edge"; edge: EdgeId }
  | { kind: "weave"; runStart: EdgeId; atNode: NodeId; detail: string };

/**
 * Validate an interchange graph: structural degree rules, acyclicity, full connectivity
 * (exactly one path per movement), no dead pavement, and the no-weaving deque test.
 * Returns an empty array when the interchange is valid.
 */
export function validate(g: InterchangeGraph): Violation[] {
  const violations: Violation[] = [];
  const adj = adjacency(g);

  // Structural degree rules. Bail out on failure: later checks assume this structure.
  for (const n of g.nodes) {
    const inDeg = adj.inEdges[n.id]!.length;
    const outDeg = adj.outEdges[n.id]!.length;
    const branchOuts = adj.outEdges[n.id]!.filter((e) => g.edges[e]!.branchAtFrom).length;
    const branchIns = adj.inEdges[n.id]!.filter((e) => g.edges[e]!.branchAtTo).length;
    const expect = (cond: boolean, detail: string) => {
      if (!cond) violations.push({ kind: "degree", node: n.id, detail });
    };
    switch (n.kind) {
      case "source":
        expect(inDeg === 0 && outDeg === 1, `source must be 0-in/1-out, got ${inDeg}/${outDeg}`);
        break;
      case "sink":
        expect(inDeg === 1 && outDeg === 0, `sink must be 1-in/0-out, got ${inDeg}/${outDeg}`);
        break;
      case "diverge":
        expect(inDeg === 1 && outDeg === 2, `diverge must be 1-in/2-out, got ${inDeg}/${outDeg}`);
        expect(branchOuts === 1, `diverge must have exactly one branch out-edge, got ${branchOuts}`);
        expect(n.side !== undefined, "diverge missing side label");
        break;
      case "merge":
        expect(inDeg === 2 && outDeg === 1, `merge must be 2-in/1-out, got ${inDeg}/${outDeg}`);
        expect(branchIns === 1, `merge must have exactly one branch in-edge, got ${branchIns}`);
        expect(n.side !== undefined, "merge missing side label");
        break;
    }
    if (inDeg > 1 && outDeg > 1) {
      violations.push({
        kind: "degree",
        node: n.id,
        detail: "node with in>1 and out>1 is an at-grade intersection",
      });
    }
  }
  if (violations.length > 0) return violations;

  const order = topoOrder(g, adj);
  if (order === null) {
    violations.push({ kind: "cycle", detail: "graph contains a directed cycle" });
    return violations;
  }

  const { paths, counts } = movementPaths(g, adj, order);
  for (const m of g.movements) {
    const count = counts[m.id]!;
    if (count === 0) violations.push({ kind: "unreachable", movement: m });
    else if (count > 1) violations.push({ kind: "ambiguous", movement: m, count });
  }

  const perEdge = movementsPerEdge(g, paths);
  for (const e of g.edges) {
    if (perEdge[e.id]!.size === 0) violations.push({ kind: "dead-edge", edge: e.id });
  }

  for (const run of extractRuns(g, adj)) {
    const weave = dequeTest(run, perEdge);
    if (weave) {
      violations.push({
        kind: "weave",
        runStart: run.edges[0]!,
        atNode: weave.atNode,
        detail: weave.detail,
      });
    }
  }

  return violations;
}

/**
 * The no-weaving deque test for one shared carriageway run.
 *
 * Streams on the pavement are tracked as an ordered deque of groups (left to right);
 * movements in one group are mutually unordered (they have shared history on this run,
 * so they can pre-sort themselves into lanes). A merge with side S pushes the joining
 * movements as a new group on end S. A diverge with side S must be able to remove all
 * exiting movements from end S — popping whole groups and at most splitting the final
 * group. If a non-exiting group blocks access, some stream would have to cross another
 * stream's lane to reach its exit: a weave.
 *
 * Returns null when the run is weave-free.
 */
export function dequeTest(
  run: Run,
  perEdge: Set<number>[],
): { atNode: NodeId; detail: string } | null {
  const first = run.edges[0]!;
  let deque: Set<number>[] = [];
  if (perEdge[first]!.size > 0) deque.push(new Set(perEdge[first]!));

  for (const ev of run.events) {
    if (ev.type === "merge") {
      const joining = perEdge[ev.branchEdge]!;
      if (joining.size > 0) {
        const group = new Set(joining);
        if (ev.side === "R") deque.push(group);
        else deque.unshift(group);
      }
    } else {
      const exiting = new Set(perEdge[ev.branchEdge]!);
      while (exiting.size > 0) {
        const end = ev.side === "R" ? deque[deque.length - 1] : deque[0];
        if (end === undefined) {
          return {
            atNode: ev.node,
            detail: "diverge expects streams that are not on this carriageway",
          };
        }
        const inEnd = [...end].filter((m) => exiting.has(m));
        if (inEnd.length === 0) {
          return {
            atNode: ev.node,
            detail: `stream must cross another to reach ${ev.side}-side exit`,
          };
        }
        for (const m of inEnd) {
          end.delete(m);
          exiting.delete(m);
        }
        if (end.size === 0) {
          if (ev.side === "R") deque.pop();
          else deque.shift();
        } else if (exiting.size > 0) {
          // Part of the end group stays: it blocks anything deeper from exiting here.
          return {
            atNode: ev.node,
            detail: `stream must cross another to reach ${ev.side}-side exit`,
          };
        }
      }
      deque = deque.filter((grp) => grp.size > 0);
    }
  }
  return null;
}
