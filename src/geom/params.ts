import type { Vec } from "../core/types";

export interface GeomParams {
  page: { w: number; h: number };
  center: Vec;
  /** Width of a single traffic lane stroke. */
  roadWidth: number;
  /** Lateral distance from a two-way centerline to each lane's centerline. */
  laneOffset: number;
  casing: number;
  bridgeGap: number;
  /** Length of the stub from the page edge before the first fork. */
  stubLength: number;
  /** How far above a corridor's arc radius its fork sits on the trunk. */
  forkLead: number;
  /** Minimum radial spacing between successive forks along a trunk. */
  minForkGap: number;
  /** Radius range for link corridors (deeper the farther apart the roads). */
  sweepRange: { rMin: number; rMax: number };
  /** Radius range for the belt (short hops between nearby roads). */
  beltRange: { rMin: number; rMax: number };
  /** Road pairs separated by at most this angle ride the belt. */
  connectorMaxAlpha: number;
  /** Minimum turning radius for ramps (curvature sanity bound). */
  rMinCurve: number;
  /** Crossings shallower than this angle trigger special handling (radians). */
  minCrossingAngle: number;
}

/**
 * Default geometry, scaled with road count so stroke widths stay constant
 * while the page grows to make room for more corridors.
 */
export function defaultParams(n: number): GeomParams {
  const scale = Math.max(1, Math.pow(n / 8, 0.75));
  const size = Math.round(1000 * scale);
  const half = size / 2;
  return {
    page: { w: size, h: size },
    center: { x: half, y: half },
    roadWidth: 5.5,
    laneOffset: 5.2,
    casing: 1.4,
    bridgeGap: 2.4,
    stubLength: 24,
    forkLead: 34,
    minForkGap: 16,
    sweepRange: { rMin: 0.2 * half, rMax: 0.62 * half },
    beltRange: { rMin: 0.66 * half, rMax: 0.8 * half },
    connectorMaxAlpha: (75 * Math.PI) / 180,
    rMinCurve: 16,
    minCrossingAngle: (15 * Math.PI) / 180,
  };
}
