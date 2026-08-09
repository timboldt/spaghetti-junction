import type { MovementId, NodeId, Vec } from "../core/types";
import type { Interchange } from "../gen/generate";
import type { Comb } from "../gen/topology";
import { normalizeAngle } from "../gen/placement";
import { RampPath } from "./path";
import { add, angleOf, dist, mul, polar, rightOf } from "./vec";

export interface RoutedRamp {
  movement: MovementId;
  path: RampPath;
  /** Draw order: lower z drawn first (beneath). Inner radii are higher. */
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
  /** Indexed by movement id. */
  ramps: RoutedRamp[];
  spines: RoutedSpine[];
  /** Movements whose ramps still exceed the curvature bound after repair. */
  warnings: string[];
}

const SPINE_Z = -1e6;
/** Radial drops larger than this use a spiral dive; smaller ones a single cubic blend. */
const SPIRAL_DROP = 60;

interface CombGeom {
  peel: Map<MovementId, Vec>;
  join: Map<MovementId, Vec>;
  nodePos: Map<NodeId, Vec>;
  spineEnds: Map<Comb, { edge: Vec; deep: Vec }>;
}

/**
 * Positions of every comb slot along its radial spine. Right-turn slots pack at
 * reduced spacing near the page edge (real interchanges peel right-turn exits at the
 * gore point), which also keeps their peel radii outside the belt radii.
 */
export function combGeometry(ic: Interchange): CombGeom {
  const { params, roads, topology, specs } = ic;
  const geom: CombGeom = {
    peel: new Map(),
    join: new Map(),
    nodePos: new Map(),
    spineEnds: new Map(),
  };
  for (const comb of topology.combs) {
    const road = roads[comb.road]!;
    // Right-hand traffic: the incoming carriageway sits right of the centerline
    // looking inward, the outgoing one left.
    const lateral = mul(
      rightOf(road.dir),
      comb.kind === "entrance" ? params.roadWidth : -params.roadWidth,
    );
    const at = (depth: number): Vec =>
      add(add(road.anchor, mul(road.dir, depth)), lateral);
    let depth = params.stubLength;
    for (const slot of comb.slots) {
      depth += specs[slot.movement]!.family === "belt"
        ? 0.6 * params.peelSpacing
        : params.peelSpacing;
      const p = at(depth);
      geom.nodePos.set(slot.node, p);
      (comb.kind === "entrance" ? geom.peel : geom.join).set(slot.movement, p);
    }
    geom.spineEnds.set(comb, { edge: at(0), deep: at(depth) });
  }
  return geom;
}

/** Route every ramp and spine as smooth curve geometry. */
export function routeInterchange(ic: Interchange): Routed {
  const { params, roads, movements, specs } = ic;
  const center = params.center;
  const geom = combGeometry(ic);
  const warnings: string[] = [];

  const spines: RoutedSpine[] = ic.topology.combs.map((comb) => {
    const ends = geom.spineEnds.get(comb)!;
    const path =
      comb.kind === "entrance"
        ? RampPath.line(ends.edge, ends.deep)
        : RampPath.line(ends.deep, ends.edge);
    return { road: comb.road, kind: comb.kind, path, z: SPINE_Z };
  });

  const ramps: RoutedRamp[] = new Array(movements.length);
  for (const m of movements) {
    const spec = specs[m.id]!;
    const roadFrom = roads[m.from]!;
    const roadTo = roads[m.to]!;
    const peel = geom.peel.get(m.id)!;
    const join = geom.join.get(m.id)!;
    const rPeel = dist(peel, center);
    const rJoin = dist(join, center);
    const r = spec.radius;
    const sigma = spec.sigma;
    const phiPeel = angleOf(center, peel);
    const phiJoin = angleOf(center, join);
    let span = normalizeAngle(sigma * (phiJoin - phiPeel));
    if (spec.family === "uturn" && span < Math.PI) span += 2 * Math.PI;
    const angleAt = (u: number): number => phiPeel + sigma * u;
    const arcTan = (u: number): Vec => {
      const a = angleAt(u);
      return { x: -Math.sin(a) * sigma, y: Math.cos(a) * sigma };
    };

    const build = (leadScale: number): RampPath => {
      let leadIn = lead(rPeel, r, leadScale);
      let leadOut = lead(rJoin, r, leadScale);
      if (leadIn + leadOut > 0.85 * span) {
        const k = (0.85 * span) / (leadIn + leadOut);
        leadIn *= k;
        leadOut *= k;
      }
      const dive = leadPath(center, peel, roadFrom.dir, rPeel, r, angleAt, arcTan, 0, leadIn, "in");
      const climb = leadPath(
        center, join, mul(roadTo.dir, -1), rJoin, r, angleAt, arcTan, span, leadOut, "out",
      );
      const arc = RampPath.arc(center, r, angleAt(leadIn), angleAt(span - leadOut));
      return RampPath.join(dive, arc, climb);
    };

    // Bounded fail-soft repair: widen the approach when curvature exceeds the bound.
    let path = build(1);
    for (let iter = 0, leadScale = 1; iter < 8; iter++) {
      const maxK = Math.max(...path.curvatureSamples());
      if (maxK <= 1 / params.rMinCurve) break;
      leadScale *= 1.3;
      path = build(leadScale);
      if (iter === 7) {
        warnings.push(
          `movement ${roadFrom.label}→${roadTo.label}: curvature radius ` +
            `${(1 / maxK).toFixed(1)} below bound ${params.rMinCurve}`,
        );
      }
    }
    ramps[m.id] = { movement: m.id, path, z: -r };
  }

  return { ic, ramps, spines, warnings };
}

/** Angular lead-in/out for the transition between a comb point at radius R and an arc at r. */
function lead(R: number, r: number, scale: number): number {
  const drop = Math.max(Math.abs(R - r), 40);
  return Math.min(2.6, Math.max(0.15, (1.1 * scale * drop) / r));
}

/**
 * Transition between a comb point (radial tangent, at the spine) and the central arc
 * (tangential). Large radial drops get a polar-sampled spiral whose radius eases over
 * the lead window — angle eases so the tangent is radial at the spine end and
 * tangential at the arc end. Small drops get a single cubic blend with capped handles.
 */
function leadPath(
  center: Vec,
  combPoint: Vec,
  combTangent: Vec,
  rComb: number,
  rArc: number,
  angleAt: (u: number) => number,
  arcTan: (u: number) => Vec,
  uComb: number,
  leadSpan: number,
  kind: "in" | "out",
): RampPath {
  const uArc = kind === "in" ? uComb + leadSpan : uComb - leadSpan;
  const drop = rComb - rArc;
  if (Math.abs(drop) <= SPIRAL_DROP) {
    const arcPoint = polar(center, angleAt(uArc), rArc);
    const chord = dist(combPoint, arcPoint);
    const handle = Math.min(0.42, 60 / Math.max(chord, 1));
    return kind === "in"
      ? RampPath.blend(combPoint, combTangent, arcPoint, arcTan(uArc), handle)
      : RampPath.blend(arcPoint, arcTan(uArc), combPoint, combTangent, handle);
  }

  const samples = Math.max(8, Math.ceil(leadSpan / 0.08));
  const pts: Vec[] = [];
  for (let s = 0; s <= samples; s++) {
    // t runs comb → arc; angle eases in (radial tangent at the comb), radius eases
    // out (tangential at the arc).
    const t = s / samples;
    const u = uComb + (uArc - uComb) * t * t;
    const radius = rArc + drop * (1 - t) * (1 - t);
    pts.push(polar(center, angleAt(u), radius));
  }
  // Snap the comb end to the exact peel/join point (polar reconstruction is exact
  // up to floating point, but be explicit).
  pts[0] = combPoint;
  if (kind === "out") pts.reverse();
  return RampPath.fromPoints(pts);
}
