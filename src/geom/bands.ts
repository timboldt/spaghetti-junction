import type { Movement, MovementId, Road, Side } from "../core/types";
import { normalizeAngle } from "../gen/placement";
import type { GeomParams } from "./params";

/**
 * Routing families:
 * - "sweep": substantial left turns through past-through movements; they orbit the
 *   center clockwise-visual on inner radii (deeper the farther they travel).
 * - "belt": short angular hops in either direction (right turns and slight lefts);
 *   they ride the outer belt near the page edge, sharper hops closer to the edge.
 * - "uturn": full orbits on dedicated innermost circles.
 */
export type RampFamily = "sweep" | "belt" | "uturn";

export interface RampSpec {
  movement: MovementId;
  from: number;
  to: number;
  family: RampFamily;
  /** Magnitude of angular travel around the center, radians (2π for U-turns). */
  alpha: number;
  /** Travel direction: +1 = increasing SVG angle (clockwise-visual, the RHT left-turn
   *  sense), -1 = the right-turn sense. */
  sigma: 1 | -1;
  /** Radius of the ramp's central arc about the page center. */
  radius: number;
  /** Side of the carriageway the ramp attaches to at both combs. */
  side: Side;
  /** Angular interval the arc occupies: start + span in increasing-angle direction. */
  interval: { start: number; span: number };
}

/**
 * Classify every movement into a routing family and assign each a concentric arc
 * radius such that no two ramps with overlapping angular intervals share a radius.
 * This is the anti-hairball mechanism, and it guarantees arcs at equal radii never
 * cross, giving a consistent global z-order for free.
 */
export function classifyAndAssignBands(
  roads: Road[],
  movements: Movement[],
  params: GeomParams,
): RampSpec[] {
  const specs: RampSpec[] = new Array(movements.length);
  const sweeps: RampSpec[] = [];
  const belt: RampSpec[] = [];
  const uturns: RampSpec[] = [];

  for (const m of movements) {
    const phiFrom = roads[m.from]!.phi;
    const phiTo = roads[m.to]!.phi;
    let spec: RampSpec;
    if (m.from === m.to) {
      spec = {
        movement: m.id, from: m.from, to: m.to,
        family: "uturn", alpha: 2 * Math.PI, sigma: 1, radius: 0, side: "L",
        interval: { start: phiFrom, span: 2 * Math.PI },
      };
      uturns.push(spec);
    } else {
      const alphaCw = normalizeAngle(phiTo - phiFrom);
      if (alphaCw > params.sweepMaxAlpha) {
        // Right turn: travels against the sweep sense by γ = 2π − α.
        const gamma = 2 * Math.PI - alphaCw;
        spec = {
          movement: m.id, from: m.from, to: m.to,
          family: "belt", alpha: gamma, sigma: -1, radius: 0, side: "R",
          interval: { start: phiTo, span: gamma },
        };
        belt.push(spec);
      } else if (alphaCw <= params.connectorMaxAlpha) {
        // Slight left: short hop in the sweep sense, but its natural dip is shallow,
        // so it rides the belt rather than diving to the sweep radii.
        spec = {
          movement: m.id, from: m.from, to: m.to,
          family: "belt", alpha: alphaCw, sigma: 1, radius: 0, side: "L",
          interval: { start: phiFrom, span: alphaCw },
        };
        belt.push(spec);
      } else {
        spec = {
          movement: m.id, from: m.from, to: m.to,
          family: "sweep", alpha: alphaCw, sigma: 1, radius: 0, side: "L",
          interval: { start: phiFrom, span: alphaCw },
        };
        sweeps.push(spec);
      }
    }
    specs[m.id] = spec;
  }

  // Sweeps: radius shrinks as angular travel grows — the natural dip of a smooth
  // path deepens with the angle it spans (through-movements orbit deepest).
  const sweepSpanMin = params.connectorMaxAlpha;
  const sweepSpanMax = params.sweepMaxAlpha;
  assignFamilyRadii(sweeps, params.sweepRange, (s) =>
    1 - (s.alpha - sweepSpanMin) / Math.max(sweepSpanMax - sweepSpanMin, 1e-9),
  );
  // Belt: sharper hops (less angular travel, either direction) closer to the edge.
  const beltSpanMax = 2 * Math.PI - params.sweepMaxAlpha;
  assignFamilyRadii(belt, params.beltRange, (s) => 1 - s.alpha / beltSpanMax);

  // U-turns: dedicated full circles inside the sweep bands, one radius each.
  const uGap = Math.max(
    params.roadWidth * 1.6,
    (params.sweepRange.rMin - 25) / Math.max(uturns.length, 1),
  );
  uturns.forEach((spec, k) => {
    spec.radius = Math.max(2.5 * params.rMinCurve, params.sweepRange.rMin - (k + 1) * uGap);
  });

  return specs;
}

/** Padding added to both interval ends when testing overlap, so end-to-end arcs
 *  at the same radius don't visually kiss near a shared road. */
const OVERLAP_PAD = 0.06;

function intervalsOverlap(
  a: { start: number; span: number },
  b: { start: number; span: number },
): boolean {
  const aStart = a.start - OVERLAP_PAD;
  const aSpan = Math.min(a.span + 2 * OVERLAP_PAD, 2 * Math.PI);
  const bStart = b.start - OVERLAP_PAD;
  const bSpan = Math.min(b.span + 2 * OVERLAP_PAD, 2 * Math.PI);
  if (aSpan >= 2 * Math.PI || bSpan >= 2 * Math.PI) return true;
  return (
    normalizeAngle(bStart - aStart) < aSpan || normalizeAngle(aStart - bStart) < bSpan
  );
}

/**
 * Greedy circular-interval track assignment: process longest spans first; each ramp
 * takes the free radius slot nearest its preferred position. Slot count starts at the
 * exact maximum overlap depth and grows only if greedy needs slack.
 */
function assignFamilyRadii(
  family: RampSpec[],
  range: { rMin: number; rMax: number },
  preferredFraction: (s: RampSpec) => number,
): void {
  if (family.length === 0) return;
  const sorted = [...family].sort((a, b) => b.alpha - a.alpha);

  let slots = maxOverlapDepth(sorted.map((s) => s.interval));
  for (; ; slots++) {
    const occupants: RampSpec[][] = Array.from({ length: slots }, () => []);
    const ok = sorted.every((spec) => {
      const want = Math.round(preferredFraction(spec) * (slots - 1));
      for (let offset = 0; offset < slots; offset++) {
        for (const sign of offset === 0 ? [1] : [1, -1]) {
          const slot = want + sign * offset;
          if (slot < 0 || slot >= slots) continue;
          if (occupants[slot]!.every((o) => !intervalsOverlap(o.interval, spec.interval))) {
            occupants[slot]!.push(spec);
            const f = slots === 1 ? 0.5 : slot / (slots - 1);
            spec.radius = range.rMin + f * (range.rMax - range.rMin);
            return true;
          }
        }
      }
      return false;
    });
    if (ok) return;
  }
}

/** Maximum number of circular intervals covering any single angle. */
function maxOverlapDepth(intervals: { start: number; span: number }[]): number {
  let depth = 1;
  for (const probe of intervals) {
    let count = 0;
    for (const other of intervals) {
      if (normalizeAngle(probe.start + 1e-9 - other.start) < other.span + 2 * OVERLAP_PAD) count++;
    }
    depth = Math.max(depth, count);
  }
  return depth;
}
