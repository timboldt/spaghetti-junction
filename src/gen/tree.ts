import type { Road, Vec } from "../core/types";
import { Rng } from "../core/rng";
import type { GeomParams } from "../geom/params";
import { dist, lerp } from "../geom/vec";
import { normalizeAngle } from "./placement";

export type TreeNodeId = number;

export interface TreeNode {
  id: TreeNodeId;
  kind: "leaf" | "hub";
  /** leaf: the road it is. */
  road?: number;
  pos: Vec;
}

export interface TreeEdge {
  id: number;
  a: TreeNodeId;
  b: TreeNodeId;
  /** Lineage color: inherited across splits, fresh at the graft that created it. */
  colorSeed: number;
  /** Set once this edge has been split into two; excluded from the final tree. */
  removed?: boolean;
}

export interface GrowthTree {
  nodes: TreeNode[];
  /** Live edges only (splits already resolved). */
  edges: TreeEdge[];
  /** road index -> its tree node id (== road index, by construction). */
  leafNode: number[];
  /** node id -> incident edge ids. */
  incident: number[][];
}

/**
 * Grow the interchange as a real road network grows: the first two roads (picked
 * roughly opposite each other) are joined by a direct trunk. Every subsequent road
 * grafts onto the existing network at one weighted-random point — either splitting
 * an existing edge (creating a new junction) or joining an existing junction outright
 * — with closer attachment points favored but not guaranteed, so a later road
 * occasionally has to reach back across the page to tap an early one (the
 * "backtracking" that keeps the result from looking laid out all at once).
 */
export function growTree(roads: Road[], seed: number, params: GeomParams): GrowthTree {
  const rng = new Rng(seed ^ 0x9e3779b9);
  const n = roads.length;
  const nodes: TreeNode[] = roads.map((r) => ({ id: r.index, kind: "leaf", road: r.index, pos: r.anchor }));
  const allEdges: TreeEdge[] = [];
  const incident: number[][] = roads.map(() => []);
  const live = (): TreeEdge[] => allEdges.filter((e) => !e.removed);

  const addNode = (pos: Vec): TreeNodeId => {
    const id = nodes.length;
    nodes.push({ id, kind: "hub", pos });
    incident.push([]);
    return id;
  };
  const addEdge = (a: TreeNodeId, b: TreeNodeId, colorSeed: number): number => {
    const id = allEdges.length;
    allEdges.push({ id, a, b, colorSeed });
    incident[a]!.push(id);
    incident[b]!.push(id);
    return id;
  };
  const removeEdge = (e: TreeEdge): void => {
    e.removed = true;
    incident[e.a] = incident[e.a]!.filter((id) => id !== e.id);
    incident[e.b] = incident[e.b]!.filter((id) => id !== e.id);
  };

  if (n < 2) return { nodes, edges: live(), leafNode: roads.map((r) => r.index), incident };

  // First pair: roughly opposite, with a little randomness so it isn't always the
  // exact antipode.
  const r0 = rng.int(n);
  let bestR1 = (r0 + 1) % n;
  let bestScore = -Infinity;
  for (let k = 0; k < n; k++) {
    if (k === r0) continue;
    const sep = Math.PI - Math.abs(normalizeAngle(roads[k]!.phi - roads[r0]!.phi) - Math.PI);
    const score = -sep + rng.range(-0.3, 0.3);
    if (score > bestScore) {
      bestScore = score;
      bestR1 = k;
    }
  }
  addEdge(r0, bestR1, 0);

  const order = rng.shuffle(
    Array.from({ length: n }, (_, i) => i).filter((i) => i !== r0 && i !== bestR1),
  );

  for (const rk of order) {
    const target = roads[rk]!.anchor;
    interface Candidate {
      weight: number;
      attach: () => { hub: TreeNodeId; colorSeed: number };
    }
    const tooClose = (p: Vec): boolean =>
      nodes.some((node) => dist(node.pos, p) < params.minNodeSeparation);

    const candidates: Candidate[] = [];
    for (const e of live()) {
      const pa = nodes[e.a]!.pos;
      const pb = nodes[e.b]!.pos;
      const t = rng.range(0.2, 0.8);
      const point = lerp(pa, pb, t);
      if (tooClose(point)) continue;
      const d = dist(point, target);
      candidates.push({
        weight: 1 / (d * d + 1),
        attach: () => {
          const hub = addNode(point);
          const colorSeed = e.colorSeed;
          removeEdge(e);
          addEdge(e.a, hub, colorSeed);
          addEdge(hub, e.b, colorSeed);
          return { hub, colorSeed };
        },
      });
    }
    for (const node of nodes) {
      if (node.kind !== "hub") continue;
      const d = dist(node.pos, target);
      candidates.push({
        weight: 1 / (d * d + 1),
        attach: () => ({ hub: node.id, colorSeed: rng.next() }),
      });
    }
    // If every split candidate got filtered by proximity (very tight layouts), fall
    // back to hub-only candidates, and if there are none of those either, allow the
    // closest split candidate through rather than stalling growth.
    if (candidates.length === 0) {
      for (const e of live()) {
        const point = lerp(nodes[e.a]!.pos, nodes[e.b]!.pos, 0.5);
        candidates.push({
          weight: 1,
          attach: () => {
            const hub = addNode(point);
            const colorSeed = e.colorSeed;
            removeEdge(e);
            addEdge(e.a, hub, colorSeed);
            addEdge(hub, e.b, colorSeed);
            return { hub, colorSeed };
          },
        });
      }
    }

    const total = candidates.reduce((s, c) => s + c.weight, 0);
    let r = rng.next() * total;
    let chosen = candidates[candidates.length - 1]!;
    for (const c of candidates) {
      r -= c.weight;
      if (r <= 0) {
        chosen = c;
        break;
      }
    }
    const { hub } = chosen.attach();
    addEdge(hub, rk, rng.next());
  }

  return { nodes, edges: live(), leafNode: roads.map((r) => r.index), incident };
}
