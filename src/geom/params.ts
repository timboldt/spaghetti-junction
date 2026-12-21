import type { Vec } from "../core/types";

export interface GeomParams {
  page: { w: number; h: number };
  center: Vec;
  /** Width of a single traffic lane stroke. */
  roadWidth: number;
  /** Spacing between adjacent lane centerlines (through lanes, and the ramp
   *  lane's offset beyond them). */
  laneGap: number;
  casing: number;
  bridgeGap: number;
  /** Length of the stub from the page edge before the first peel/join slot. */
  stubLength: number;
  /** Spacing between successive peel/join slots along a road's local comb spine. */
  slotSpacing: number;
  /** Length of the straight deceleration/acceleration lane a ramp runs parallel
   *  and adjacent to the through lanes before curving away (or after curving in). */
  taperLength: number;
  /** Turns sharper than this (radians) render as a looping cloverleaf ramp instead of
   *  following the grown tree's path directly. */
  loopTurnThreshold: number;
  /** Radius of the decorative loop for hard-turn ramps. */
  loopRadius: number;
  /** Minimum turning radius for ramps (curvature sanity bound). */
  rMinCurve: number;
  /** Crossings shallower than this angle get special handling (radians). */
  minCrossingAngle: number;
  /** New grafts are rejected if they'd land closer than this to an existing tree node. */
  minNodeSeparation: number;
}

/** Default geometry, scaled with road count so stroke widths stay constant while the
 *  page grows to give an organically-grown network room to breathe. */
export function defaultParams(n: number): GeomParams {
  const scale = Math.max(1, Math.pow(n / 8, 0.7));
  const size = Math.round(900 * scale);
  const half = size / 2;
  return {
    page: { w: size, h: size },
    center: { x: half, y: half },
    roadWidth: 5.5,
    laneGap: 9,
    casing: 1.4,
    bridgeGap: 2.4,
    stubLength: 26,
    slotSpacing: 34,
    taperLength: 26,
    loopTurnThreshold: (140 * Math.PI) / 180,
    loopRadius: 24,
    rMinCurve: 2,
    minCrossingAngle: (15 * Math.PI) / 180,
    minNodeSeparation: 34,
  };
}
