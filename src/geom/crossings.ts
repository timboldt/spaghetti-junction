import type { Vec } from "../core/types";
import type { Polyline } from "./path";
import type { Routed } from "./routing";

export interface Drawable {
  id: number;
  kind: "spine" | "ramp";
  /** Road index for spines, movement id for ramps. */
  ref: number;
  /** For spines: entrance vs exit. */
  spineKind?: "entrance" | "exit";
  z: number;
  poly: Polyline;
  svgPath: string;
  color: string;
}

export interface Crossing {
  /** Drawable ids; `upper` bridges over `lower`. */
  upper: number;
  lower: number;
  point: Vec;
  /** Arc-length position of the hit on each drawable. */
  sUpper: number;
  sLower: number;
  /** Intersection angle in (0, π/2]. */
  angle: number;
}

/**
 * Find all crossings between drawables with a spatial hash over flattened segments.
 * Hits near legitimate junctions (a ramp leaving its origin comb or arriving at its
 * destination comb) are excluded — those are diverges/merges, not bridges.
 */
export interface CrossingOptions {
  /** Hits this close (arc length) to a ramp's own comb endpoint are junctions. */
  combEpsilon: number;
  /** Per road: anchor point and the radius of its comb fan region. Crossings between
   *  two ramps that both attach to a road, landing inside that road's fan, are comb
   *  artifacts (nested siblings grazing), not bridges. Ramp-over-spine hits are kept:
   *  a left exit flying over its own road's opposite carriageway is a real bridge. */
  roadAnchors: Vec[];
  fanRadius: number[];
}

export function findCrossings(
  drawables: Drawable[],
  routed: Routed,
  options: CrossingOptions,
): Crossing[] {
  const { combEpsilon, roadAnchors, fanRadius } = options;
  interface Seg {
    d: number;
    a: Vec;
    b: Vec;
    s0: number;
  }
  const segs: Seg[] = [];
  for (const d of drawables) {
    const { pts, s } = d.poly;
    for (let i = 0; i < pts.length - 1; i++) {
      segs.push({ d: d.id, a: pts[i]!, b: pts[i + 1]!, s0: s[i]! });
    }
  }

  const cell = 28;
  const hash = new Map<number, number[]>();
  const key = (cx: number, cy: number) => cx * 73856093 + cy * 19349663;
  segs.forEach((seg, idx) => {
    const x0 = Math.floor(Math.min(seg.a.x, seg.b.x) / cell);
    const x1 = Math.floor(Math.max(seg.a.x, seg.b.x) / cell);
    const y0 = Math.floor(Math.min(seg.a.y, seg.b.y) / cell);
    const y1 = Math.floor(Math.max(seg.a.y, seg.b.y) / cell);
    for (let cx = x0; cx <= x1; cx++) {
      for (let cy = y0; cy <= y1; cy++) {
        const k = key(cx, cy);
        let bucket = hash.get(k);
        if (!bucket) hash.set(k, (bucket = []));
        bucket.push(idx);
      }
    }
  });

  const movements = routed.ic.movements;
  const lengths = new Map<number, number>(
    drawables.map((d) => [d.id, d.poly.s[d.poly.s.length - 1]!]),
  );

  /** Is a hit at (sA on a, sB on b) a comb junction rather than a bridge? */
  const isJunction = (a: Drawable, sA: number, b: Drawable, sB: number, at: Vec): boolean => {
    // Ramp leaving its origin spine / arriving at its destination spine.
    const spineCheck = (x: Drawable, sX: number, y: Drawable): boolean => {
      if (x.kind !== "ramp" || y.kind !== "spine") return false;
      const m = movements[x.ref]!;
      if (y.spineKind === "entrance" && y.ref === m.from && sX < combEpsilon) return true;
      if (y.spineKind === "exit" && y.ref === m.to && lengths.get(x.id)! - sX < combEpsilon) {
        return true;
      }
      return false;
    };
    if (spineCheck(a, sA, b) || spineCheck(b, sB, a)) return true;

    // Two ramps attached to the same road, grazing inside that road's fan region.
    if (a.kind === "ramp" && b.kind === "ramp") {
      const m = movements[a.ref]!;
      const o = movements[b.ref]!;
      for (const road of [m.from, m.to]) {
        if (road !== o.from && road !== o.to) continue;
        const anchor = roadAnchors[road]!;
        if (Math.hypot(at.x - anchor.x, at.y - anchor.y) < fanRadius[road]!) return true;
      }
    }
    return false;
  };

  const byId = new Map(drawables.map((d) => [d.id, d]));
  const tested = new Set<number>();
  const raw: Crossing[] = [];
  for (const bucket of hash.values()) {
    for (let i = 0; i < bucket.length; i++) {
      for (let j = i + 1; j < bucket.length; j++) {
        const s1 = segs[bucket[i]!]!;
        const s2 = segs[bucket[j]!]!;
        if (s1.d === s2.d) continue;
        const pairKey = bucket[i]! * segs.length + bucket[j]!;
        if (tested.has(pairKey)) continue;
        tested.add(pairKey);
        const hit = segmentIntersection(s1.a, s1.b, s2.a, s2.b);
        if (!hit) continue;
        const dA = byId.get(s1.d)!;
        const dB = byId.get(s2.d)!;
        const sA = s1.s0 + hit.t * Math.hypot(s1.b.x - s1.a.x, s1.b.y - s1.a.y);
        const sB = s2.s0 + hit.u * Math.hypot(s2.b.x - s2.a.x, s2.b.y - s2.a.y);
        if (isJunction(dA, sA, dB, sB, hit.point)) continue;
        const [upper, lower, sU, sL] =
          dA.z >= dB.z ? [dA, dB, sA, sB] : [dB, dA, sB, sA];
        raw.push({
          upper: upper.id,
          lower: lower.id,
          point: hit.point,
          sUpper: sU,
          sLower: sL,
          angle: hit.angle,
        });
      }
    }
  }

  // Dedupe near-coincident hits from flattening (crossings exactly at segment joints).
  raw.sort((a, b) => a.upper - b.upper || a.lower - b.lower || a.sUpper - b.sUpper);
  const crossings: Crossing[] = [];
  for (const c of raw) {
    const prev = crossings[crossings.length - 1];
    if (
      prev &&
      prev.upper === c.upper &&
      prev.lower === c.lower &&
      Math.abs(prev.sUpper - c.sUpper) < 2
    ) {
      continue;
    }
    crossings.push(c);
  }
  return crossings;
}

function segmentIntersection(
  a: Vec,
  b: Vec,
  c: Vec,
  d: Vec,
): { point: Vec; t: number; u: number; angle: number } | null {
  const rx = b.x - a.x;
  const ry = b.y - a.y;
  const sx = d.x - c.x;
  const sy = d.y - c.y;
  const denom = rx * sy - ry * sx;
  if (Math.abs(denom) < 1e-12) return null;
  const t = ((c.x - a.x) * sy - (c.y - a.y) * sx) / denom;
  const u = ((c.x - a.x) * ry - (c.y - a.y) * rx) / denom;
  if (t < 0 || t > 1 || u < 0 || u > 1) return null;
  const lenR = Math.hypot(rx, ry);
  const lenS = Math.hypot(sx, sy);
  if (lenR < 1e-9 || lenS < 1e-9) return null;
  const cosA = Math.abs((rx * sx + ry * sy) / (lenR * lenS));
  return {
    point: { x: a.x + t * rx, y: a.y + t * ry },
    t,
    u,
    angle: Math.acos(Math.min(1, cosA)),
  };
}

/** Merge overlapping [s0, s1] windows on the same drawable. */
export function mergeWindows(windows: [number, number][]): [number, number][] {
  if (windows.length === 0) return [];
  const sorted = [...windows].sort((a, b) => a[0] - b[0]);
  const out: [number, number][] = [sorted[0]!.slice() as [number, number]];
  for (const w of sorted.slice(1)) {
    const last = out[out.length - 1]!;
    if (w[0] <= last[1]) last[1] = Math.max(last[1], w[1]);
    else out.push(w.slice() as [number, number]);
  }
  return out;
}

/** Extract the sub-polyline covering [s0, s1], with interpolated endpoints. */
export function slicePolyline(poly: Polyline, s0: number, s1: number): Vec[] {
  const { pts, s } = poly;
  const total = s[s.length - 1]!;
  const from = Math.max(0, s0);
  const to = Math.min(total, s1);
  if (to <= from) return [];
  const out: Vec[] = [];
  const at = (target: number): Vec => {
    let lo = 0;
    let hi = s.length - 1;
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      if (s[mid]! < target) lo = mid + 1;
      else hi = mid;
    }
    const i = Math.max(1, lo);
    const span = s[i]! - s[i - 1]!;
    const t = span > 0 ? (target - s[i - 1]!) / span : 0;
    return {
      x: pts[i - 1]!.x + (pts[i]!.x - pts[i - 1]!.x) * t,
      y: pts[i - 1]!.y + (pts[i]!.y - pts[i - 1]!.y) * t,
    };
  };
  out.push(at(from));
  for (let i = 0; i < s.length; i++) {
    if (s[i]! > from && s[i]! < to) out.push(pts[i]!);
  }
  out.push(at(to));
  return out;
}
