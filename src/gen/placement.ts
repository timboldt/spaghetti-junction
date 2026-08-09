import { Rng } from "../core/rng";
import type { GenConfig, Road, Vec } from "../core/types";
import type { GeomParams } from "../geom/params";

const LABELS = "ABCDEFGHJKLMNPQRSTUVWXYZ";

/**
 * Place N road stubs around the page rectangle. Roads point radially at the page
 * center (which keeps all comb geometry purely polar). Angles are in SVG coords
 * (y down); visual clockwise = increasing angle.
 */
export function placeRoads(cfg: GenConfig, params: GeomParams): Road[] {
  const { n, placement } = cfg;
  const rng = new Rng(cfg.seed);
  const angles: number[] = [];
  if (placement === "even") {
    for (let k = 0; k < n; k++) {
      angles.push(normalizeAngle(-Math.PI / 2 + k * (2 * Math.PI) / n));
    }
  } else {
    // Uneven ring: sample gap weights, then pull any too-tight gap up to a floor so
    // adjacent combs never collide. Some roads cluster, others stand apart.
    const gaps: number[] = [];
    for (let k = 0; k < n; k++) gaps.push(0.3 + Math.pow(rng.next(), 1.6) * 1.9);
    const floor = 0.42;
    for (let pass = 0; pass < 4; pass++) {
      const total = gaps.reduce((s, g) => s + g, 0);
      let deficit = 0;
      for (let k = 0; k < n; k++) {
        const scaled = (gaps[k]! / total) * n;
        if (scaled < floor) {
          deficit += floor - scaled;
          gaps[k] = (floor / n) * total;
        }
      }
      if (deficit === 0) break;
    }
    const total = gaps.reduce((s, g) => s + g, 0);
    let phi = rng.range(0, 2 * Math.PI);
    for (let k = 0; k < n; k++) {
      angles.push(normalizeAngle(phi));
      phi += (gaps[k]! / total) * 2 * Math.PI;
    }
  }

  return angles.map((phi, index) => {
    const anchor = rayToRectEdge(params.center, phi, params.page.w, params.page.h);
    const dir = normalize({ x: params.center.x - anchor.x, y: params.center.y - anchor.y });
    return { index, label: LABELS[index % LABELS.length]!, anchor, dir, phi };
  });
}

/** Normalize an angle into [0, 2π). */
export function normalizeAngle(a: number): number {
  const t = a % (2 * Math.PI);
  return t < 0 ? t + 2 * Math.PI : t;
}

function rayToRectEdge(center: Vec, phi: number, w: number, h: number): Vec {
  const dx = Math.cos(phi);
  const dy = Math.sin(phi);
  const tx = dx === 0 ? Infinity : (dx > 0 ? w - center.x : -center.x) / dx;
  const ty = dy === 0 ? Infinity : (dy > 0 ? h - center.y : -center.y) / dy;
  const t = Math.min(tx, ty);
  return { x: center.x + t * dx, y: center.y + t * dy };
}

function normalize(v: Vec): Vec {
  const len = Math.hypot(v.x, v.y);
  return { x: v.x / len, y: v.y / len };
}
