import type {
  EdgeId,
  GEdge,
  GNode,
  InterchangeGraph,
  Movement,
  NodeId,
  Side,
} from "./types";

/** Incremental construction of an interchange graph. */
export class GraphBuilder {
  readonly nodes: GNode[] = [];
  readonly edges: GEdge[] = [];

  source(road: number): NodeId {
    return this.addNode({ kind: "source", road });
  }

  sink(road: number): NodeId {
    return this.addNode({ kind: "sink", road });
  }

  diverge(side: Side): NodeId {
    return this.addNode({ kind: "diverge", side });
  }

  merge(side: Side): NodeId {
    return this.addNode({ kind: "merge", side });
  }

  edge(
    from: NodeId,
    to: NodeId,
    opts?: { branchAtFrom?: boolean; branchAtTo?: boolean },
  ): EdgeId {
    const id = this.edges.length;
    this.edges.push({ id, from, to, ...opts });
    return id;
  }

  build(movements: Movement[]): InterchangeGraph {
    return { nodes: this.nodes, edges: this.edges, movements };
  }

  private addNode(partial: Omit<GNode, "id">): NodeId {
    const id = this.nodes.length;
    this.nodes.push({ id, ...partial });
    return id;
  }
}

export interface Adjacency {
  outEdges: EdgeId[][];
  inEdges: EdgeId[][];
}

export function adjacency(g: InterchangeGraph): Adjacency {
  const outEdges: EdgeId[][] = g.nodes.map(() => []);
  const inEdges: EdgeId[][] = g.nodes.map(() => []);
  for (const e of g.edges) {
    outEdges[e.from]!.push(e.id);
    inEdges[e.to]!.push(e.id);
  }
  return { outEdges, inEdges };
}

/** Kahn topological order of nodes, or null if the graph has a directed cycle. */
export function topoOrder(g: InterchangeGraph, adj: Adjacency): NodeId[] | null {
  const inDeg = g.nodes.map((n) => adj.inEdges[n.id]!.length);
  const queue: NodeId[] = [];
  for (const n of g.nodes) if (inDeg[n.id] === 0) queue.push(n.id);
  const order: NodeId[] = [];
  while (queue.length > 0) {
    const v = queue.pop()!;
    order.push(v);
    for (const eid of adj.outEdges[v]!) {
      const w = g.edges[eid]!.to;
      if (--inDeg[w]! === 0) queue.push(w);
    }
  }
  return order.length === g.nodes.length ? order : null;
}

export function terminalNodes(g: InterchangeGraph): {
  sources: Map<number, NodeId>;
  sinks: Map<number, NodeId>;
} {
  const sources = new Map<number, NodeId>();
  const sinks = new Map<number, NodeId>();
  for (const n of g.nodes) {
    if (n.kind === "source" && n.road !== undefined) sources.set(n.road, n.id);
    if (n.kind === "sink" && n.road !== undefined) sinks.set(n.road, n.id);
  }
  return { sources, sinks };
}

export interface MovementPathsResult {
  /** Per movement id: edge-id path source→sink, or null when 0 or >1 paths exist. */
  paths: (EdgeId[] | null)[];
  /** Per movement id: number of distinct directed paths (capped to avoid overflow). */
  counts: number[];
}

/**
 * For each movement, count directed paths In_from → Out_to and extract the path when unique.
 * Requires an acyclic graph (pass the order from topoOrder).
 */
export function movementPaths(
  g: InterchangeGraph,
  adj: Adjacency,
  order: NodeId[],
): MovementPathsResult {
  const { sources, sinks } = terminalNodes(g);
  const paths: (EdgeId[] | null)[] = [];
  const counts: number[] = [];
  const reverseOrder = [...order].reverse();
  const CAP = 1_000_000;

  for (const m of g.movements) {
    const src = sources.get(m.from);
    const dst = sinks.get(m.to);
    if (src === undefined || dst === undefined) {
      paths[m.id] = null;
      counts[m.id] = 0;
      continue;
    }
    // ways[v] = number of paths v → dst, by backward DP over reverse topological order.
    const ways = new Array<number>(g.nodes.length).fill(0);
    ways[dst] = 1;
    for (const v of reverseOrder) {
      if (v === dst) continue;
      let sum = 0;
      for (const eid of adj.outEdges[v]!) {
        sum += ways[g.edges[eid]!.to]!;
        if (sum > CAP) sum = CAP;
      }
      ways[v] = sum;
    }
    const count = ways[src]!;
    counts[m.id] = count;
    if (count !== 1) {
      paths[m.id] = null;
      continue;
    }
    // ways[src] === 1 means every node on the path has exactly one out-edge with ways > 0.
    const path: EdgeId[] = [];
    let v = src;
    while (v !== dst) {
      const eid = adj.outEdges[v]!.find((e) => ways[g.edges[e]!.to]! > 0)!;
      path.push(eid);
      v = g.edges[eid]!.to;
    }
    paths[m.id] = path;
  }
  return { paths, counts };
}

/** Per edge id: set of movement ids whose unique path uses that edge. */
export function movementsPerEdge(
  g: InterchangeGraph,
  paths: (EdgeId[] | null)[],
): Set<number>[] {
  const result: Set<number>[] = g.edges.map(() => new Set());
  for (const m of g.movements) {
    const path = paths[m.id];
    if (!path) continue;
    for (const eid of path) result[eid]!.add(m.id);
  }
  return result;
}

export interface RunEvent {
  node: NodeId;
  type: "diverge" | "merge";
  side: Side;
  /** Diverge: the out-edge leaving the run. Merge: the in-edge joining the run. */
  branchEdge: EdgeId;
}

/** A maximal shared carriageway: a chain of edges linked through the "continue" direction. */
export interface Run {
  edges: EdgeId[];
  /** events[i] is the interior node between edges[i] and edges[i+1]. */
  events: RunEvent[];
}

/**
 * Extract maximal carriageway runs. A run starts at a source out-edge or at a diverge's
 * branch edge, and follows the continuing (non-branch) direction through interior
 * diverges/merges until a sink or until it joins another carriageway as a merge branch.
 * Assumes degree structure already validated (binary diverges/merges, branch flags set).
 */
export function extractRuns(g: InterchangeGraph, adj: Adjacency): Run[] {
  const startEdges: EdgeId[] = [];
  for (const e of g.edges) {
    const from = g.nodes[e.from]!;
    if (from.kind === "source" || (from.kind === "diverge" && e.branchAtFrom)) {
      startEdges.push(e.id);
    }
  }

  const runs: Run[] = [];
  for (const start of startEdges) {
    const run: Run = { edges: [], events: [] };
    let eid: EdgeId | null = start;
    while (eid !== null) {
      run.edges.push(eid);
      const edge: GEdge = g.edges[eid]!;
      const v = g.nodes[edge.to]!;
      if (v.kind === "sink") {
        eid = null;
      } else if (v.kind === "diverge") {
        const outs = adj.outEdges[v.id]!;
        const branch = outs.find((o) => g.edges[o]!.branchAtFrom)!;
        const cont = outs.find((o) => !g.edges[o]!.branchAtFrom)!;
        run.events.push({ node: v.id, type: "diverge", side: v.side!, branchEdge: branch });
        eid = cont;
      } else if (v.kind === "merge") {
        if (edge.branchAtTo) {
          eid = null; // this run ends by joining another carriageway
        } else {
          const ins = adj.inEdges[v.id]!;
          const branch = ins.find((i) => g.edges[i]!.branchAtTo)!;
          run.events.push({ node: v.id, type: "merge", side: v.side!, branchEdge: branch });
          eid = adj.outEdges[v.id]![0]!;
        }
      } else {
        throw new Error(`run entered unexpected node kind ${v.kind}`);
      }
    }
    runs.push(run);
  }
  return runs;
}
