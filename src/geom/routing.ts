import type { MovementId, Vec } from "../core/types";
import type { Interchange } from "../gen/generate";
import { RampPath } from "./path";
import { dist, mul, polar } from "./vec";

export interface Lane {
  path: RampPath;
  /** The directed movement this lane carries; null for shared trunk lanes. */
  movement: MovementId | null;
  /** Road whose color this lane takes in origin mode (the traffic's origin). */
  originRoad: number;
  /** Road whose color this lane takes in destination mode. */
  destRoad: number;
}

/**
 * A piece of two-way road (or a one-way U-turn loop): one centerline, lanes offset
 * either side. Lanes of one unit follow each other by construction and never cross.
 */
export interface RoadUnit {
  id: number;
  kind: "trunk" | "corridor" | "uturn";
  /** Trunks: the road they belong to. */
  road: number | null;
  /** Corridors/U-turns: index into ic.corridors. */
  corridor: number | null;
  centerline: RampPath;
  lanes: Lane[];
  /** Draw order: lower z drawn first (beneath). Trunks lowest, inner radii highest. */
  z: number;
  /** Fork points this unit shares with other units — crossings there are junctions. */
  joints: Vec[];
}

export interface Routed {
  ic: Interchange;
  units: RoadUnit[];
  warnings: string[];
}

export const TRUNK_Z = -1e6;

/**
 * Route the interchange as a network of two-way roads: each road extends inward as a
 * trunk that sheds one corridor at each fork (deepest corridors last, so forks spread
 * through the field), and each corridor runs both directions' lanes along a single
 * centerline — like a real freeway, the opposing lanes follow each other.
 */
export function routeInterchange(ic: Interchange): Routed {
  const { params, roads, corridors } = ic;
  const center = params.center;
  const warnings: string[] = [];
  const units: RoadUnit[] = [];

  // Fork radius for each (road, corridor) attachment, walking each trunk from the
  // page edge inward with a minimum gap between forks (deepest corridors fork last).
  const forkRadius = new Map<string, number>();
  const trunkEnd: number[] = [];
  const attachedByRoad: (typeof corridors)[] = roads.map((road) =>
    corridors
      .filter((c) => c.a === road.index || c.b === road.index)
      .sort((x, y) => y.radius - x.radius),
  );
  for (const road of roads) {
    let prev = dist(road.anchor, center) - params.stubLength;
    for (const c of attachedByRoad[road.index]!) {
      const r = Math.min(c.radius + params.forkLead, prev - params.minForkGap);
      forkRadius.set(`${road.index}:${c.id}`, r);
      prev = r;
    }
    trunkEnd[road.index] = prev;
  }

  // Trunks: radial two-way stubs from the page edge to their deepest fork.
  for (const road of roads) {
    const centerline = RampPath.line(road.anchor, polar(center, road.phi, trunkEnd[road.index]!));
    const joints = attachedByRoad[road.index]!.map((c) =>
      polar(center, road.phi, forkRadius.get(`${road.index}:${c.id}`)!),
    );
    units.push({
      id: units.length,
      kind: "trunk",
      road: road.index,
      corridor: null,
      centerline,
      lanes: [
        // Canonical direction is inward: right offset carries inbound traffic.
        { path: centerline.offset(params.laneOffset), movement: null, originRoad: road.index, destRoad: road.index },
        { path: centerline.offset(-params.laneOffset), movement: null, originRoad: road.index, destRoad: road.index },
      ],
      z: TRUNK_Z,
      joints,
    });
  }

  for (const c of corridors) {
    const roadA = roads[c.a]!;
    const roadB = roads[c.b]!;
    const rho = c.radius;
    const fA = forkRadius.get(`${c.a}:${c.id}`)!;
    const fB = forkRadius.get(`${c.b}:${c.id}`)!;
    const forkA = polar(center, roadA.phi, fA);
    const forkB = polar(center, roadB.phi, fB);
    const span = c.family === "uturn" ? 2 * Math.PI : c.delta;
    const angleAt = (u: number): number => roadA.phi + u;
    const arcTan = (u: number): Vec => {
      const a = angleAt(u);
      return { x: -Math.sin(a), y: Math.cos(a) };
    };

    const build = (leadScale: number): RampPath => {
      let leadIn = lead(fA, rho, leadScale);
      let leadOut = lead(fB, rho, leadScale);
      if (leadIn + leadOut > 0.8 * span) {
        const k = (0.8 * span) / (leadIn + leadOut);
        leadIn *= k;
        leadOut *= k;
      }
      // Depart along the trunk (inward at A), bend into the arc, bend out and
      // arrive along the destination trunk (outward at B).
      const inA = roadA.dir;
      const outB = mul(roadB.dir, -1);
      const entry = polar(center, angleAt(leadIn), rho);
      const exit = polar(center, angleAt(span - leadOut), rho);
      const dive = RampPath.blend(forkA, inA, entry, arcTan(leadIn), 0.4);
      const climb = RampPath.blend(exit, arcTan(span - leadOut), forkB, outB, 0.4);
      return RampPath.join(dive, RampPath.arc(center, rho, angleAt(leadIn), angleAt(span - leadOut)), climb);
    };

    let path = build(1);
    for (let iter = 0, leadScale = 1; iter < 8; iter++) {
      const maxK = Math.max(...path.curvatureSamples());
      if (maxK <= 1 / params.rMinCurve) break;
      leadScale *= 1.3;
      path = build(leadScale);
      if (iter === 7) {
        warnings.push(
          `corridor ${roadA.label}↔${roadB.label}: curvature radius ` +
            `${(1 / maxK).toFixed(1)} below bound ${params.rMinCurve}`,
        );
      }
    }

    if (c.family === "uturn") {
      units.push({
        id: units.length,
        kind: "uturn",
        road: null,
        corridor: c.id,
        centerline: path,
        lanes: [{ path, movement: c.ab, originRoad: c.a, destRoad: c.a }],
        z: -rho,
        joints: [forkA],
      });
    } else {
      units.push({
        id: units.length,
        kind: "corridor",
        road: null,
        corridor: c.id,
        centerline: path,
        lanes: [
          { path: path.offset(params.laneOffset), movement: c.ab, originRoad: c.a, destRoad: c.b },
          { path: path.offset(-params.laneOffset), movement: c.ba, originRoad: c.b, destRoad: c.a },
        ],
        z: -rho,
        joints: [forkA, forkB],
      });
    }
  }

  return { ic, units, warnings };
}

/** Angular lead for the bend between a fork at radius R and the arc at radius r. */
function lead(R: number, r: number, scale: number): number {
  const drop = Math.max(Math.abs(R - r), 40);
  return Math.min(2.6, Math.max(0.15, (1.1 * scale * drop) / r));
}
