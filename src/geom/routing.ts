import type { MovementId, Vec } from "../core/types";
import type { Interchange } from "../gen/generate";
import type { GrowthTree } from "../gen/tree";
import type { GeomParams } from "./params";
import { RampPath } from "./path";
import { add, angleOf, dist, dot, len, lerp, mul, norm, rightOf, sub } from "./vec";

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

/**
 * Positions of every comb slot along its road's short local spine. Each road shows
 * two through lanes (offset ±1.5·laneGap, the spine); every ramp attaches one lane
 * further out (±3·laneGap) — an outer, shoulder-side lane the through traffic never
 * touches, exactly like a real exit/entrance lane.
 */
function combGeometry(ic: Interchange): CombGeom {
  const { params, roads, topology } = ic;
  const peel = new Map<MovementId, Vec>();
  const join = new Map<MovementId, Vec>();
  const spineEnds = new Map<number, { edge: Vec; deep: Vec; kind: "entrance" | "exit"; road: number }>();
  topology.combs.forEach((comb, i) => {
    const road = roads[comb.road]!;
    const sign = comb.kind === "entrance" ? 1 : -1;
    const rampLateral = mul(rightOf(road.dir), sign * params.laneGap * 3);
    const throughLateral = mul(rightOf(road.dir), sign * params.laneGap * 1.5);
    const at = (depth: number, lateral: Vec): Vec => add(add(road.anchor, mul(road.dir, depth)), lateral);
    comb.slots.forEach((slot, t) => {
      const p = at(params.stubLength + (t + 1) * params.slotSpacing, rampLateral);
      (comb.kind === "entrance" ? peel : join).set(slot.movement, p);
    });
    const deepDepth = params.stubLength + comb.slots.length * params.slotSpacing;
    spineEnds.set(i, {
      edge: at(0, throughLateral),
      deep: at(deepDepth, throughLateral),
      kind: comb.kind,
      road: comb.road,
    });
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
      path = buildBend(peel, departTangent, join, arriveTangent, orderedInterior);
    }

    let maxK = Math.max(...path.curvatureSamples());
    for (let iter = 0; iter < 8 && !hard && maxK > 1 / params.rMinCurve; iter++) {
      // Damp the bend point's pull toward the chord each round: the endpoint
      // tangents never move, so this only softens the curve, never kinks it.
      path = buildBend(peel, departTangent, join, arriveTangent, orderedInterior, 1 - 0.12 * (iter + 1));
      maxK = Math.max(...path.curvatureSamples());
    }
    if (maxK > 1 / params.rMinCurve) {
      warnings.push(
        `movement ${roadFrom.label}→${roadTo.label}: curvature radius ` +
          `${(1 / maxK).toFixed(1)} below bound ${params.rMinCurve}`,
      );
    }

    // Deceleration/acceleration lanes: straight, parallel to the road, running
    // right alongside its through lanes — the ramp reads as its own lane easing
    // out of (or into) traffic rather than peeling off from a single point.
    const taperIn = RampPath.line(sub(peel, mul(departTangent, params.taperLength)), peel);
    const taperOut = RampPath.line(join, add(join, mul(arriveTangent, params.taperLength)));
    path = RampPath.join(taperIn, path, taperOut);

    ramps[m.id] = { movement: m.id, path, z: -dist(peel, join) };
  }

  return { ic, ramps, spines, warnings };
}

/**
 * A curve from p0 to p1 whose departure and arrival exactly match t0/t1 (so it
 * leaves and joins the road parallel to it, like a real ramp — never kinked), bent
 * through one point pulled toward the tree path's interior waypoints. Locking the
 * end tangents this way, rather than nudging their control handles, is what keeps
 * the bend entirely in the *middle* of the curve; `weight` (damped by the repair
 * loop) softens how far that bend point is pulled off the direct chord.
 */
function buildBend(p0: Vec, t0: Vec, p1: Vec, t1: Vec, interior: Vec[], weight = 1): RampPath {
  if (interior.length === 0) return RampPath.blend(p0, t0, p1, t1, 0.42);
  const sum = interior.reduce((acc, p) => add(acc, p), { x: 0, y: 0 });
  const centroid = mul(sum, 1 / interior.length);
  const chordMid = lerp(p0, p1, 0.5);
  const bend = add(chordMid, mul(sub(centroid, chordMid), weight));
  return RampPath.throughPoints([p0, bend, p1], t0, t1);
}

/**
 * Keep only waypoints that make strictly increasing progress from `start` toward
 * `end` along the direct chord *and* stay reasonably close to it — a hub that's a
 * sideways or overshooting detour for this particular pair (it primarily serves
 * other roads) gets skipped rather than forcing the curve wildly off its own path.
 * Progress alone isn't enough to catch this: a point can score "forward" progress
 * while sitting far off to the side, which is exactly what a detour hub does.
 */
function monotoneProgress(start: Vec, end: Vec, pts: Vec[]): Vec[] {
  const chord = sub(end, start);
  const chordLen = len(chord) || 1;
  const dir = mul(chord, 1 / chordLen);
  const perp = rightOf(dir);
  const maxSide = 0.55 * chordLen + 50;
  let last = 0;
  const kept: Vec[] = [];
  for (const p of pts) {
    const rel = sub(p, start);
    const progress = dot(rel, dir);
    const side = Math.abs(dot(rel, perp));
    if (progress > last + 1e-6 && progress < chordLen * 1.15 && side < maxSide) {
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
 * A near-reversal ramp: instead of forcing a tight direct curve, loop the *other*
 * way around before merging — the classic cloverleaf leaf. To end up facing the
 * same relative direction as a direct turn of `turn` radians would, but via the
 * long way round, the loop must sweep exactly `turn` minus a full circle in
 * turn's own sign — never more than one full revolution, by construction.
 */
function buildLoop(p0: Vec, t0: Vec, p1: Vec, t1: Vec, turn: number, params: GeomParams): RampPath {
  const turnSign = turn >= 0 ? 1 : -1;
  const sweep = turn - turnSign * 2 * Math.PI;
  const sweepSign = sweep >= 0 ? 1 : -1;
  const r = params.loopRadius;
  const center = add(p0, mul(rightOf(t0), sweepSign * r));
  const startAngle = angleOf(center, p0);
  const endAngle = startAngle + sweep;
  const arc = RampPath.arc(center, r, startAngle, endAngle);
  const endTangent = { x: -Math.sin(endAngle) * sweepSign, y: Math.cos(endAngle) * sweepSign };
  const finish = RampPath.blend(arc.end, endTangent, p1, t1, 0.4);
  return RampPath.join(arc, finish);
}
