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
  const spacing = (2 * Math.PI) / n;
  const angles: number[] = [];
  for (let k = 0; k < n; k++) {
    let phi = -Math.PI / 2 + k * spacing;
    if (placement === "random") {
      // ±0.25·spacing jitter keeps adjacent roads at least half a slot apart.
      phi += rng.range(-0.25 * spacing, 0.25 * spacing);
    }
    angles.push(normalizeAngle(phi));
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
