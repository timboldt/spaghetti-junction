import type { Movement, MovementId, Road, Side } from "../core/types";
import { normalizeAngle } from "./placement";

/**
 * A two-way pairing of movements a→b and b→a: one shared visual corridor (offset
 * lanes off one centerline, so opposing traffic follows itself and never crosses),
 * one consistent side label per direction so the comb builder can order peels/joins.
 * `a` is whichever road is reached from the other by the *shorter* way around the
 * page (delta ≤ π); this is a fixed, purely angular convention — unrelated to how
 * the grown tree happens to route between them geometrically.
 */
export interface CorridorPair {
  id: number;
  a: number;
  b: number;
  /** Angular separation between the two roads, in [0, π]. Larger = further apart. */
  delta: number;
  ab: MovementId;
  ba: MovementId;
}

/** Per-movement view, for the comb builder: which corridor it belongs to, the peel
 *  order key (delta), and which side it attaches on at each end. */
export interface RampSpec {
  movement: MovementId;
  from: number;
  to: number;
  corridor: number;
  delta: number;
  sideAtFrom: Side;
  sideAtTo: Side;
}

export function pairMovements(
  roads: Road[],
  movements: Movement[],
): { corridors: CorridorPair[]; specs: RampSpec[] } {
  const corridors: CorridorPair[] = [];
  const specs: RampSpec[] = new Array(movements.length);
  const byPair = new Map<string, Movement[]>();
  for (const m of movements) {
    const key = m.from < m.to ? `${m.from}:${m.to}` : `${m.to}:${m.from}`;
    let list = byPair.get(key);
    if (!list) byPair.set(key, (list = []));
    list.push(m);
  }

  for (const pair of byPair.values()) {
    const [i, j] = pair[0]!.from < pair[0]!.to ? [pair[0]!.from, pair[0]!.to] : [pair[0]!.to, pair[0]!.from];
    const d = normalizeAngle(roads[j]!.phi - roads[i]!.phi);
    const [a, b, delta] = d <= Math.PI ? [i, j, d] : [j, i, 2 * Math.PI - d];
    const abMove = pair.find((m) => m.from === a)!;
    const baMove = pair.find((m) => m.from === b)!;
    const corridor: CorridorPair = { id: corridors.length, a, b, delta, ab: abMove.id, ba: baMove.id };
    corridors.push(corridor);
    specs[abMove.id] = {
      movement: abMove.id, from: a, to: b, corridor: corridor.id, delta,
      sideAtFrom: "L", sideAtTo: "L",
    };
    specs[baMove.id] = {
      movement: baMove.id, from: b, to: a, corridor: corridor.id, delta,
      sideAtFrom: "R", sideAtTo: "R",
    };
  }
  return { corridors, specs };
}
