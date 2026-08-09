import type { Vec } from "../core/types";

export const vec = (x: number, y: number): Vec => ({ x, y });
export const add = (a: Vec, b: Vec): Vec => ({ x: a.x + b.x, y: a.y + b.y });
export const sub = (a: Vec, b: Vec): Vec => ({ x: a.x - b.x, y: a.y - b.y });
export const mul = (a: Vec, s: number): Vec => ({ x: a.x * s, y: a.y * s });
export const len = (a: Vec): number => Math.hypot(a.x, a.y);
export const dist = (a: Vec, b: Vec): number => Math.hypot(a.x - b.x, a.y - b.y);
export const norm = (a: Vec): Vec => mul(a, 1 / len(a));
export const dot = (a: Vec, b: Vec): number => a.x * b.x + a.y * b.y;
export const cross = (a: Vec, b: Vec): number => a.x * b.y - a.y * b.x;
export const lerp = (a: Vec, b: Vec, t: number): Vec =>
  ({ x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t });

/** Right-hand side of direction d in SVG coords (y down): heading east → south. */
export const rightOf = (d: Vec): Vec => ({ x: -d.y, y: d.x });

/** Point at polar (angle, radius) about a center, SVG-coord angles. */
export const polar = (center: Vec, angle: number, radius: number): Vec => ({
  x: center.x + radius * Math.cos(angle),
  y: center.y + radius * Math.sin(angle),
});

export const angleOf = (center: Vec, p: Vec): number =>
  Math.atan2(p.y - center.y, p.x - center.x);
