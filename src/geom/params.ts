import type { Vec } from "../core/types";

export interface GeomParams {
  page: { w: number; h: number };
  center: Vec;
  roadWidth: number;
  casing: number;
  bridgeGap: number;
  /** Distance between successive peel/join points along a comb spine. */
  peelSpacing: number;
  /** Length of the stub from the page edge before the first peel. */
  stubLength: number;
  /** Radius range for the sweep family (left turns + through, orbiting the center). */
  sweepRange: { rMin: number; rMax: number };
  /** Radius range for the right-turn belt (outside the sweep bands). */
  beltRange: { rMin: number; rMax: number };
  /** Movements with CW angular travel above this are routed as right-turn connectors. */
  sweepMaxAlpha: number;
  /** Left movements with CW angular travel at or below this ride the belt instead of
   *  diving to the sweep radii (their natural dip is shallow). */
  connectorMaxAlpha: number;
  /** Minimum turning radius for ramps (curvature sanity bound). */
  rMinCurve: number;
  /** Crossings shallower than this angle trigger a repair nudge (radians). */
  minCrossingAngle: number;
}

/**
 * Default geometry, scaled with road count so stroke widths stay constant
 * while the page grows to make room for more ramps.
 */
export function defaultParams(n: number): GeomParams {
  const scale = Math.max(1, Math.pow(n / 8, 0.75));
  const size = Math.round(1000 * scale);
  const half = size / 2;
  return {
    page: { w: size, h: size },
    center: { x: half, y: half },
    roadWidth: 7,
    casing: 1.6,
    bridgeGap: 2.5,
    peelSpacing: Math.max(12, 22 - 0.6 * n),
    stubLength: 30,
    sweepRange: { rMin: 0.19 * half, rMax: 0.67 * half },
    beltRange: { rMin: 0.7 * half, rMax: 0.86 * half },
    sweepMaxAlpha: 1.2 * Math.PI,
    connectorMaxAlpha: (75 * Math.PI) / 180,
    rMinCurve: 18,
    minCrossingAngle: (15 * Math.PI) / 180,
  };
}
