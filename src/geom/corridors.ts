import type { Movement, MovementId, Road, Side } from "../core/types";
import { normalizeAngle } from "../gen/placement";
import type { GeomParams } from "./params";

/**
 * A two-way road corridor serving movements i→j and j→i together: one centerline,
 * two lanes offset either side, like a real freeway. `a` is the canonical end —
 * traveling a→b goes the short way around the center in increasing SVG angle.
 *
 * Families:
 * - "belt": short hops between nearby roads; ride the outer belt, sharper = closer
 *   to the page edge.
 * - "link": everything else, orbiting deeper the farther apart the roads are
 *   (through-corridors pass nearest the center).
 * - "uturn": one-way loop ramps on dedicated innermost circles.
 */
export interface CorridorSpec {
  id: number;
  a: number;
  b: number;
  family: "belt" | "link" | "uturn";
  /** Angular separation of the two roads (≤ π), or 2π for U-turns. */
  delta: number;
  /** Radius of the corridor's central arc about the page center. */
  radius: number;
  /** Angular interval the arc occupies: start + span in increasing-angle direction. */
  interval: { start: number; span: number };
  /** Movement a→b, and b→a (null for U-turns). */
  ab: MovementId;
  ba: MovementId | null;
}

/** Per-movement view of its corridor, for topology construction. */
export interface RampSpec {
  movement: MovementId;
  from: number;
  to: number;
  corridor: number;
  radius: number;
  /** Side the branch leaves the origin comb (relative to inbound travel). */
  sideAtFrom: Side;
  /** Side the branch joins the destination comb (relative to outbound travel). */
  sideAtTo: Side;
}

export interface CorridorPlan {
  corridors: CorridorSpec[];
  /** Indexed by movement id. */
  specs: RampSpec[];
}

/**
 * Pair movements into two-way corridors and assign each corridor a concentric arc
 * radius such that corridors with overlapping angular intervals never share a radius.
 * Arcs at equal radii therefore never cross, giving a consistent bridge z-order.
 */
export function buildCorridors(
  roads: Road[],
  movements: Movement[],
  params: GeomParams,
): CorridorPlan {
  const byPair = new Map<string, Movement[]>();
  for (const m of movements) {
    const key = m.from <= m.to ? `${m.from}:${m.to}` : `${m.to}:${m.from}`;
    let list = byPair.get(key);
    if (!list) byPair.set(key, (list = []));
    list.push(m);
  }

  const corridors: CorridorSpec[] = [];
  const specs: RampSpec[] = new Array(movements.length);
  const belt: CorridorSpec[] = [];
  const links: CorridorSpec[] = [];
  const uturns: CorridorSpec[] = [];

  for (const pair of byPair.values()) {
    const first = pair[0]!;
    if (first.from === first.to) {
      const c: CorridorSpec = {
        id: corridors.length,
        a: first.from,
        b: first.to,
        family: "uturn",
        delta: 2 * Math.PI,
        radius: 0,
        interval: { start: roads[first.from]!.phi, span: 2 * Math.PI },
        ab: first.id,
        ba: null,
      };
      corridors.push(c);
      uturns.push(c);
      specs[first.id] = {
        movement: first.id, from: first.from, to: first.to,
        corridor: c.id, radius: 0, sideAtFrom: "L", sideAtTo: "L",
      };
      continue;
    }

    const [i, j] = first.from < first.to ? [first.from, first.to] : [first.to, first.from];
    const d = normalizeAngle(roads[j]!.phi - roads[i]!.phi);
    const [a, b, delta] = d <= Math.PI ? [i, j, d] : [j, i, 2 * Math.PI - d];
    const c: CorridorSpec = {
      id: corridors.length,
      a,
      b,
      family: delta <= params.connectorMaxAlpha ? "belt" : "link",
      delta,
      radius: 0,
      interval: { start: roads[a]!.phi, span: delta },
      ab: -1,
      ba: null,
    };
    for (const m of pair) {
      if (m.from === a) c.ab = m.id;
      else c.ba = m.id;
      // Traveling toward increasing angle departs on the inbound lane's left and
      // arrives on the outbound lane's left; the reverse direction mirrors.
      const towardIncreasing = m.from === a;
      specs[m.id] = {
        movement: m.id, from: m.from, to: m.to,
        corridor: c.id, radius: 0,
        sideAtFrom: towardIncreasing ? "L" : "R",
        sideAtTo: towardIncreasing ? "L" : "R",
      };
    }
    corridors.push(c);
    (c.family === "belt" ? belt : links).push(c);
  }

  // Links: deeper the farther apart the roads (through-corridors orbit innermost).
  const cMax = params.connectorMaxAlpha;
  assignFamilyRadii(links, params.sweepRange, (c) =>
    1 - (c.delta - cMax) / Math.max(Math.PI - cMax, 1e-9),
  );
  // Belt: sharper hops closer to the page edge.
  assignFamilyRadii(belt, params.beltRange, (c) => 1 - c.delta / cMax);

  // U-turns: dedicated full circles inside the link bands, one radius each.
  const uGap = Math.max(
    params.roadWidth * 2.2,
    (params.sweepRange.rMin - 25) / Math.max(uturns.length, 1),
  );
  uturns.forEach((c, k) => {
    c.radius = Math.max(2.5 * params.rMinCurve, params.sweepRange.rMin - (k + 1) * uGap);
  });

  for (const spec of specs) spec.radius = corridors[spec.corridor]!.radius;
  return { corridors, specs };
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
 * Greedy circular-interval track assignment: process longest spans first; each
 * corridor takes the free radius slot nearest its preferred position. Slot count
 * starts at the exact maximum overlap depth and grows only if greedy needs slack.
 */
function assignFamilyRadii(
  family: CorridorSpec[],
  range: { rMin: number; rMax: number },
  preferredFraction: (c: CorridorSpec) => number,
): void {
  if (family.length === 0) return;
  const sorted = [...family].sort((a, b) => b.delta - a.delta);

  let slots = maxOverlapDepth(sorted.map((c) => c.interval));
  for (; ; slots++) {
    const occupants: CorridorSpec[][] = Array.from({ length: slots }, () => []);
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
