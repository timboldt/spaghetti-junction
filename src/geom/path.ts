import type { Vec } from "../core/types";
import { add, dist, len, mul, norm, sub } from "./vec";

export interface Cubic {
  p0: Vec;
  p1: Vec;
  p2: Vec;
  p3: Vec;
}

export interface Polyline {
  pts: Vec[];
  /** Cumulative arc length at each point. */
  s: number[];
}

const SAMPLES_PER_CUBIC = 24;

/** A ramp centerline: a G1-continuous chain of cubic Beziers. */
export class RampPath {
  constructor(readonly cubics: Cubic[]) {}

  static line(a: Vec, b: Vec): RampPath {
    return new RampPath([{ p0: a, p1: lerpPt(a, b, 1 / 3), p2: lerpPt(a, b, 2 / 3), p3: b }]);
  }

  /**
   * Circular arc about `center` at radius `r`, from angle `a0` to `a1`.
   * The signed difference is the actual travel (may exceed 2π is not supported;
   * callers pass unnormalized monotone angles).
   */
  static arc(center: Vec, r: number, a0: number, a1: number): RampPath {
    const travel = a1 - a0;
    const n = Math.max(1, Math.ceil(Math.abs(travel) / (Math.PI / 2)));
    const step = travel / n;
    const k = (4 / 3) * Math.tan(Math.abs(step) / 4) * r;
    const sign = Math.sign(step);
    const cubics: Cubic[] = [];
    for (let i = 0; i < n; i++) {
      const b0 = a0 + i * step;
      const b1 = b0 + step;
      const p0 = pt(center, r, b0);
      const p3 = pt(center, r, b1);
      const t0 = tangent(b0, sign);
      const t1 = tangent(b1, sign);
      cubics.push({ p0, p1: add(p0, mul(t0, k)), p2: sub(p3, mul(t1, k)), p3 });
    }
    return new RampPath(cubics);
  }

  /** Single cubic joining two point/tangent pairs (tangents unit, pointing along travel). */
  static blend(p0: Vec, t0: Vec, p3: Vec, t3: Vec, handleFactor = 0.45): RampPath {
    const h = handleFactor * dist(p0, p3);
    return new RampPath([{ p0, p1: add(p0, mul(t0, h)), p2: sub(p3, mul(t3, h)), p3 }]);
  }

  /**
   * Smooth curve through `pts` with explicit tangents pinned at both ends (interior
   * points use the standard Catmull-Rom average of their neighbors).
   */
  static throughPoints(pts: Vec[], startTangent: Vec, endTangent: Vec): RampPath {
    if (pts.length < 2) throw new Error("throughPoints needs at least 2 points");
    const segLen = (i: number) => dist(pts[i]!, pts[i + 1]!);
    // Direction only; magnitude is decided per-cubic below, clamped to that
    // cubic's own segment length so a short hop next to a long one can't
    // overshoot into a loop (the classic uneven-spacing Catmull-Rom failure).
    const dirs: Vec[] = pts.map((_, i) => {
      if (i === 0) return norm(startTangent);
      if (i === pts.length - 1) return norm(endTangent);
      const d = sub(pts[i + 1]!, pts[i - 1]!);
      return len(d) > 1e-9 ? norm(d) : startTangent;
    });
    const cubics: Cubic[] = [];
    for (let i = 0; i < pts.length - 1; i++) {
      const p0 = pts[i]!;
      const p3 = pts[i + 1]!;
      const handle = segLen(i) / 3;
      cubics.push({
        p0,
        p1: add(p0, mul(dirs[i]!, handle)),
        p2: sub(p3, mul(dirs[i + 1]!, handle)),
        p3,
      });
    }
    return new RampPath(cubics);
  }

  /** Smooth interpolating curve through sampled points (Catmull-Rom converted to cubics). */
  static fromPoints(pts: Vec[]): RampPath {
    if (pts.length < 2) throw new Error("fromPoints needs at least 2 points");
    const tangents: Vec[] = pts.map((_, i) => {
      const prev = pts[Math.max(0, i - 1)]!;
      const next = pts[Math.min(pts.length - 1, i + 1)]!;
      const scale = i === 0 || i === pts.length - 1 ? 1 : 0.5;
      return mul(sub(next, prev), scale);
    });
    const cubics: Cubic[] = [];
    for (let i = 0; i < pts.length - 1; i++) {
      const p0 = pts[i]!;
      const p3 = pts[i + 1]!;
      cubics.push({
        p0,
        p1: add(p0, mul(tangents[i]!, 1 / 3)),
        p2: sub(p3, mul(tangents[i + 1]!, 1 / 3)),
        p3,
      });
    }
    return new RampPath(cubics);
  }

  static join(...paths: RampPath[]): RampPath {
    return new RampPath(paths.flatMap((p) => p.cubics));
  }

  get start(): Vec {
    return this.cubics[0]!.p0;
  }

  get end(): Vec {
    return this.cubics[this.cubics.length - 1]!.p3;
  }

  evalCubic(i: number, t: number): Vec {
    const { p0, p1, p2, p3 } = this.cubics[i]!;
    const u = 1 - t;
    return {
      x: u * u * u * p0.x + 3 * u * u * t * p1.x + 3 * u * t * t * p2.x + t * t * t * p3.x,
      y: u * u * u * p0.y + 3 * u * u * t * p1.y + 3 * u * t * t * p2.y + t * t * t * p3.y,
    };
  }

  /** Flattening with cumulative arc length; sample count adapts to each cubic's size. */
  flatten(): Polyline {
    const pts: Vec[] = [];
    const s: number[] = [];
    let total = 0;
    for (let i = 0; i < this.cubics.length; i++) {
      const c = this.cubics[i]!;
      const hullLen = dist(c.p0, c.p1) + dist(c.p1, c.p2) + dist(c.p2, c.p3);
      const samples = Math.min(SAMPLES_PER_CUBIC, Math.max(2, Math.ceil(hullLen / 3)));
      const startJ = i === 0 ? 0 : 1;
      for (let j = startJ; j <= samples; j++) {
        const p = this.evalCubic(i, j / samples);
        if (pts.length > 0) total += dist(pts[pts.length - 1]!, p);
        pts.push(p);
        s.push(total);
      }
    }
    return { pts, s };
  }

  /** Total arc length. */
  length(): number {
    const { s } = this.flatten();
    return s[s.length - 1]!;
  }

  /** Point and direction-of-travel tangent at the given distance from the start
   *  (clamped to the path's extent). */
  pointAtLength(target: number): { point: Vec; tangent: Vec } {
    const { pts, s } = this.flatten();
    const total = s[s.length - 1]!;
    const t = Math.max(0, Math.min(total, target));
    let lo = 0;
    let hi = s.length - 1;
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      if (s[mid]! < t) lo = mid + 1;
      else hi = mid;
    }
    const i = Math.max(1, lo);
    const span = s[i]! - s[i - 1]!;
    const u = span > 0 ? (t - s[i - 1]!) / span : 0;
    const a = pts[i - 1]!;
    const b = pts[i]!;
    return { point: { x: a.x + (b.x - a.x) * u, y: a.y + (b.y - a.y) * u }, tangent: norm(sub(b, a)) };
  }

  /**
   * Parallel curve at signed distance `d` (positive = right of travel direction).
   * Built by offsetting decimated flattened samples along their normals.
   */
  offset(d: number): RampPath {
    const { pts, s } = this.flatten();
    const targetSpacing = 8;
    const picked: Vec[] = [];
    let nextS = 0;
    for (let i = 0; i < pts.length; i++) {
      if (i === 0 || i === pts.length - 1 || s[i]! >= nextS) {
        picked.push(pts[i]!);
        nextS = s[i]! + targetSpacing;
      }
    }
    const out: Vec[] = picked.map((p, i) => {
      const prev = picked[Math.max(0, i - 1)]!;
      const next = picked[Math.min(picked.length - 1, i + 1)]!;
      const tx = next.x - prev.x;
      const ty = next.y - prev.y;
      const len = Math.hypot(tx, ty) || 1;
      // rightOf(tangent) in SVG coords: (-ty, tx)/len
      return { x: p.x + (-ty / len) * d, y: p.y + (tx / len) * d };
    });
    return RampPath.fromPoints(out);
  }

  /** Sampled curvature values along the path (1/radius). */
  curvatureSamples(perCubic = 16): number[] {
    const out: number[] = [];
    for (const { p0, p1, p2, p3 } of this.cubics) {
      for (let j = 0; j <= perCubic; j++) {
        const t = j / perCubic;
        const u = 1 - t;
        const dx =
          3 * u * u * (p1.x - p0.x) + 6 * u * t * (p2.x - p1.x) + 3 * t * t * (p3.x - p2.x);
        const dy =
          3 * u * u * (p1.y - p0.y) + 6 * u * t * (p2.y - p1.y) + 3 * t * t * (p3.y - p2.y);
        const ddx = 6 * u * (p2.x - 2 * p1.x + p0.x) + 6 * t * (p3.x - 2 * p2.x + p1.x);
        const ddy = 6 * u * (p2.y - 2 * p1.y + p0.y) + 6 * t * (p3.y - 2 * p2.y + p1.y);
        const speed = Math.hypot(dx, dy);
        if (speed < 1e-6) continue;
        out.push(Math.abs(dx * ddy - dy * ddx) / (speed * speed * speed));
      }
    }
    return out;
  }

  svgPathData(): string {
    const parts: string[] = [`M ${f(this.start.x)} ${f(this.start.y)}`];
    for (const { p1, p2, p3 } of this.cubics) {
      parts.push(`C ${f(p1.x)} ${f(p1.y)} ${f(p2.x)} ${f(p2.y)} ${f(p3.x)} ${f(p3.y)}`);
    }
    return parts.join(" ");
  }
}

function pt(center: Vec, r: number, a: number): Vec {
  return { x: center.x + r * Math.cos(a), y: center.y + r * Math.sin(a) };
}

/** Unit tangent of circular motion at angle a, for the given travel sign. */
function tangent(a: number, sign: number): Vec {
  return { x: -Math.sin(a) * sign, y: Math.cos(a) * sign };
}

function lerpPt(a: Vec, b: Vec, t: number): Vec {
  return { x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t };
}

export function f(x: number): string {
  const s = x.toFixed(2);
  return s === "-0.00" ? "0" : s.replace(/\.?0+$/, "");
}
