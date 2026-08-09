import type { MovementId, Vec } from "../core/types";
import type { Interchange } from "../gen/generate";
import type { GrowthTree } from "../gen/tree";
import type { GeomParams } from "./params";
import { RampPath } from "./path";
import { add, angleOf, dist, dot, len, mul, norm, rightOf, sub } from "./vec";

export interface RoutedRamp {
  movement: MovementId;
  path: RampPath;
  /** Draw order: lower z drawn first (beneath). */
  z: number;
}

export interface RoutedSpine {
  road: number;
  kind: "entrance" | "exit";
  path: RampPath;
  z: number;
}

export interface Routed {
  ic: Interchange;
  ramps: RoutedRamp[];
  spines: RoutedSpine[];
  warnings: string[];
}

const SPINE_Z = -1e6;

interface CombGeom {
  peel: Map<MovementId, Vec>;
  join: Map<MovementId, Vec>;
  spineEnds: Map<number, { edge: Vec; deep: Vec; kind: "entrance" | "exit"; road: number }>;
}

/** Positions of every comb slot along its road's short local spine. */
function combGeometry(ic: Interchange): CombGeom {
  const { params, roads, topology } = ic;
  const peel = new Map<MovementId, Vec>();
  const join = new Map<MovementId, Vec>();
  const spineEnds = new Map<number, { edge: Vec; deep: Vec; kind: "entrance" | "exit"; road: number }>();
  topology.combs.forEach((comb, i) => {
    const road = roads[comb.road]!;
    const lateral = mul(rightOf(road.dir), comb.kind === "entrance" ? params.roadWidth : -params.roadWidth);
    const at = (depth: number): Vec => add(add(road.anchor, mul(road.dir, depth)), lateral);
    comb.slots.forEach((slot, t) => {
      const p = at(params.stubLength + (t + 1) * params.slotSpacing);
      (comb.kind === "entrance" ? peel : join).set(slot.movement, p);
    });
    const deepDepth = params.stubLength + comb.slots.length * params.slotSpacing;
    spineEnds.set(i, { edge: at(0), deep: at(deepDepth), kind: comb.kind, road: comb.road });
  });
  return { peel, join, spineEnds };
}

/** Interior tree-node positions (excluding both leaf endpoints) on the unique tree
 *  path between two roads — the geometric guide that gives each ramp its organic
 *  bend through wherever the grown network happened to put a junction. */
function treeInteriorPath(tree: GrowthTree, fromRoad: number, toRoad: number): Vec[] {
  const edgeById = new Map(tree.edges.map((e) => [e.id, e]));
  const parent = new Map<number, number>();
  const visited = new Set<number>([fromRoad]);
  const queue: number[] = [fromRoad];
  while (queue.length > 0) {
    const cur = queue.shift()!;
    if (cur === toRoad) break;
    for (const edgeId of tree.incident[cur] ?? []) {
      const e = edgeById.get(edgeId)!;
      const next = e.a === cur ? e.b : e.a;
      if (visited.has(next)) continue;
      visited.add(next);
      parent.set(next, cur);
      queue.push(next);
    }
  }
  const chain: number[] = [toRoad];
  let cur = toRoad;
  while (cur !== fromRoad) {
    cur = parent.get(cur)!;
    chain.push(cur);
  }
  chain.reverse();
  return chain.slice(1, -1).map((id) => tree.nodes[id]!.pos);
}

/** Route every ramp and spine as smooth curve geometry. */
export function routeInterchange(ic: Interchange): Routed {
  const { params, roads, movements, tree } = ic;
  const geom = combGeometry(ic);
  const warnings: string[] = [];
  const pathCache = new Map<string, Vec[]>();

  const spines: RoutedSpine[] = [];
  geom.spineEnds.forEach((ends) => {
    const path =
      ends.kind === "entrance" ? RampPath.line(ends.edge, ends.deep) : RampPath.line(ends.deep, ends.edge);
    spines.push({ road: ends.road, kind: ends.kind, path, z: SPINE_Z });
  });

  const ramps: RoutedRamp[] = new Array(movements.length);
  for (const m of movements) {
    const roadFrom = roads[m.from]!;
    const roadTo = roads[m.to]!;
    const peel = geom.peel.get(m.id)!;
    const join = geom.join.get(m.id)!;
    const departTangent = roadFrom.dir;
    const arriveTangent = mul(roadTo.dir, -1);

    const pairKey = m.from < m.to ? `${m.from}:${m.to}` : `${m.to}:${m.from}`;
    let interior = pathCache.get(pairKey);
    if (!interior) {
      interior = treeInteriorPath(tree, m.from, m.to);
      pathCache.set(pairKey, interior);
    }
    const oriented = m.from < m.to ? interior : [...interior].reverse();
    // Drop any waypoint that doesn't make forward progress toward the join point:
    // a hub that's a detour relative to this specific pair (it primarily serves
    // other roads) would otherwise force the curve into a near-reversal to touch it.
    const orderedInterior = monotoneProgress(peel, join, oriented);

    const firstTarget = orderedInterior[0] ?? join;
    const lastSource = orderedInterior[orderedInterior.length - 1] ?? peel;
    const departTurn = turnAngle(departTangent, norm(sub(firstTarget, peel)));
    const arriveTurnSeverity = Math.abs(turnAngle(norm(sub(join, lastSource)), arriveTangent));
    const hard = Math.abs(departTurn) >= params.loopTurnThreshold || arriveTurnSeverity >= params.loopTurnThreshold;

    let path: RampPath;
    if (hard) {
      path = buildLoop(peel, departTangent, join, arriveTangent, departTurn, params);
    } else {
      path = buildBiasedBlend(peel, departTangent, join, arriveTangent, orderedInterior);
    }

    let maxK = Math.max(...path.curvatureSamples());
    for (let iter = 0; iter < 10 && maxK > 1 / params.rMinCurve; iter++) {
      path = hard
        ? buildLoop(peel, departTangent, join, arriveTangent, departTurn, params)
        : buildBiasedBlend(peel, departTangent, join, arriveTangent, orderedInterior, 1 + 0.35 * (iter + 1));
      maxK = Math.max(...path.curvatureSamples());
    }
    if (maxK > 1 / params.rMinCurve) {
      warnings.push(
        `movement ${roadFrom.label}→${roadTo.label}: curvature radius ` +
          `${(1 / maxK).toFixed(1)} below bound ${params.rMinCurve}`,
      );
    }
    ramps[m.id] = { movement: m.id, path, z: -dist(peel, join) };
  }

  return { ic, ramps, spines, warnings };
}

/**
 * A single tangent-matched cubic from p0 to p1, gently pulled toward the tree
 * path's interior waypoints rather than forced through them exactly — far more
 * forgiving of a detour hub than strict interpolation, while still bending the
 * curve to read as "following the grown network." `handleScale` widens the
 * tangent handles and softens the pull; the repair loop raises it to tame outliers.
 */
function buildBiasedBlend(p0: Vec, t0: Vec, p1: Vec, t1: Vec, interior: Vec[], handleScale = 1): RampPath {
  const chordLen = dist(p0, p1);
  const h = Math.min(0.48, 0.3 * handleScale) * chordLen;
  let c1 = add(p0, mul(norm(t0), h));
  let c2 = sub(p1, mul(norm(t1), h));
  if (interior.length > 0) {
    const sum = interior.reduce((acc, p) => add(acc, p), { x: 0, y: 0 });
    const centroid = mul(sum, 1 / interior.length);
    const pull = Math.min(0.42, 0.45 / handleScale);
    c1 = add(c1, mul(sub(centroid, c1), pull));
    c2 = add(c2, mul(sub(centroid, c2), pull));
  }
  return new RampPath([{ p0, p1: c1, p2: c2, p3: p1 }]);
}

/** Keep only waypoints that make strictly increasing progress from `start` toward
 *  `end` along the direct chord, so a hub that's a sideways detour for this
 *  particular pair gets skipped rather than forcing a near-reversal to touch it. */
function monotoneProgress(start: Vec, end: Vec, pts: Vec[]): Vec[] {
  const chord = sub(end, start);
  const chordLen = len(chord) || 1;
  const dir = mul(chord, 1 / chordLen);
  let last = 0;
  const kept: Vec[] = [];
  for (const p of pts) {
    const progress = dot(sub(p, start), dir);
    if (progress > last + 1e-6) {
      kept.push(p);
      last = progress;
    }
  }
  return kept;
}

function turnAngle(a: Vec, b: Vec): number {
  return Math.atan2(a.x * b.y - a.y * b.x, a.x * b.x + a.y * b.y);
}

/**
 * A near-reversal ramp: instead of forcing a tight direct curve, loop most of the
 * way around before merging — the classic cloverleaf leaf.
 */
function buildLoop(p0: Vec, t0: Vec, p1: Vec, t1: Vec, turn: number, params: GeomParams): RampPath {
  const sign = turn > 0 ? 1 : -1;
  const r = params.loopRadius;
  const center = add(p0, mul(rightOf(t0), sign * r));
  const startAngle = angleOf(center, p0);
  const sweep = sign * (2 * Math.PI - 0.85);
  const endAngle = startAngle + sweep;
  const arc = RampPath.arc(center, r, startAngle, endAngle);
  const endTangent = { x: -Math.sin(endAngle) * sign, y: Math.cos(endAngle) * sign };
  const finish = RampPath.blend(arc.end, endTangent, p1, t1, 0.4);
  return RampPath.join(arc, finish);
}
