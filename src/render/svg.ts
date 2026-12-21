import { findCrossings, mergeWindows, slicePolyline, type Crossing, type Drawable } from "../geom/crossings";
import { f, type Polyline } from "../geom/path";
import { add, dist, mul, rightOf } from "../geom/vec";
import type { Routed } from "../geom/routing";
import { darkTheme, type Theme } from "./theme";

export type ColorMode = "route" | "mono";

export interface RenderOptions {
  theme?: Theme;
  labels?: boolean;
  colorMode?: ColorMode;
  /** Overlay tree hubs and crossing markers for tuning. */
  debug?: boolean;
}

interface Piece {
  id: number;
  z: number;
  /** SVG path data for each visual lane line: two parallel through lanes for a
   *  spine, one for a ramp. */
  lanes: string[];
  /** Casing/halo width spanning every lane in this piece, including the gap
   *  between them. */
  casingWidth: number;
  color: string;
  /** Roads this piece touches, for the same-road-fan crossing exclusion. */
  roads: number[];
}

/**
 * Render routed geometry to an SVG string with over/under bridges.
 *
 * Every ramp and comb spine is stroked casing-then-fill in ascending z order; before
 * an upper piece is drawn, background-colored "halo windows" are stroked along its
 * own geometry at each crossing point, severing the lower piece there — the classic
 * drawn-interchange bridge gap. Spines (through traffic) render as two lanes;
 * ramps (exit/entrance traffic) render as one, with a straight taper visible
 * alongside the through lanes before it curves away.
 */
export function renderSvg(routed: Routed, options: RenderOptions = {}): string {
  const theme = options.theme ?? darkTheme;
  const labels = options.labels ?? true;
  const colorMode = options.colorMode ?? "route";
  const { ic } = routed;
  const { w, h } = ic.params.page;
  const width = ic.params.roadWidth;
  const rampCasingWidth = width + 2 * ic.params.casing;
  const spineCasingWidth = ic.params.laneGap + width + 2 * ic.params.casing;

  const pieces: Piece[] = [];
  const centerlines: Polyline[] = [];
  for (const spine of routed.spines) {
    const laneA = spine.path.offset(ic.params.laneGap / 2);
    const laneB = spine.path.offset(-ic.params.laneGap / 2);
    pieces.push({
      id: pieces.length,
      z: spine.z,
      lanes: [laneA.svgPathData(), laneB.svgPathData()],
      casingWidth: spineCasingWidth,
      color: theme.monoFill,
      roads: [spine.road],
    });
    centerlines.push(spine.path.flatten());
  }
  for (const ramp of routed.ramps) {
    const movement = ic.movements[ramp.movement]!;
    const corridor = ic.specs[ramp.movement]!.corridor;
    const color =
      colorMode === "mono" ? theme.monoFill : theme.roadColor(corridor / Math.max(ic.corridors.length, 1));
    pieces.push({
      id: pieces.length,
      z: ramp.z,
      lanes: [ramp.path.svgPathData()],
      casingWidth: rampCasingWidth,
      color,
      roads: [movement.from, movement.to],
    });
    centerlines.push(ramp.path.flatten());
  }
  const drawables: Drawable[] = pieces.map((p, i) => ({ id: p.id, z: p.z, poly: centerlines[i]!, joints: [] }));

  const roadAnchors = ic.roads.map((r) => r.anchor);
  const fanRadius = ic.params.stubLength + 6 * width;
  const crossings = findCrossings(drawables, { jointEpsilon: 0, grazeAngle: 0, grazeEpsilon: 0 }).filter(
    (c) => !isSameRoadFanArtifact(c, pieces, roadAnchors, fanRadius),
  );

  const windows = new Map<number, [number, number][]>();
  for (const c of crossings) {
    const upperCasing = pieces[c.upper]!.casingWidth;
    const lowerCasing = pieces[c.lower]!.casingWidth;
    const sin = Math.max(Math.sin(c.angle), 0.12);
    const tan = Math.max(Math.tan(c.angle), 0.12);
    const halfLen = Math.min(
      (upperCasing + 2 * ic.params.bridgeGap) / 2 / tan + lowerCasing / 2 / sin + 2.5,
      4 * upperCasing,
    );
    let list = windows.get(c.upper);
    if (!list) windows.set(c.upper, (list = []));
    list.push([c.sUpper - halfLen, c.sUpper + halfLen]);
  }

  const parts: string[] = [
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" width="${w}" height="${h}">`,
    `<rect width="${w}" height="${h}" fill="${theme.background}"/>`,
  ];

  const polyById = new Map(drawables.map((d) => [d.id, d.poly]));
  const ordered = [...pieces].sort((a, b) => a.z - b.z || a.id - b.id);
  for (const piece of ordered) {
    for (const [s0, s1] of mergeWindows(windows.get(piece.id) ?? [])) {
      const pts = slicePolyline(polyById.get(piece.id)!, s0, s1);
      if (pts.length < 2) continue;
      const data = `M ${pts.map((p) => `${f(p.x)} ${f(p.y)}`).join(" L ")}`;
      parts.push(
        `<path d="${data}" fill="none" stroke="${theme.background}" stroke-width="${f(piece.casingWidth + 2 * ic.params.bridgeGap)}" stroke-linecap="butt"/>`,
      );
    }
    for (const lane of piece.lanes) {
      parts.push(
        `<path d="${lane}" fill="none" stroke="${theme.casing}" stroke-width="${f(width + 2 * ic.params.casing)}" stroke-linecap="round"/>`,
        `<path d="${lane}" fill="none" stroke="${piece.color}" stroke-width="${f(width)}" stroke-linecap="round"/>`,
      );
    }
  }

  if (labels) {
    for (const road of ic.roads) {
      const raw = add(add(road.anchor, mul(road.dir, 22)), mul(rightOf(road.dir), 32));
      const p = {
        x: Math.min(w - 16, Math.max(16, raw.x)),
        y: Math.min(h - 16, Math.max(16, raw.y)),
      };
      parts.push(
        `<circle cx="${f(p.x)}" cy="${f(p.y)}" r="11" fill="#1c2432" stroke="#38445a" stroke-width="1"/>`,
        `<text x="${f(p.x)}" y="${f(p.y)}" fill="${theme.labelColor}" font-size="13" font-weight="600" ` +
          `font-family="system-ui" text-anchor="middle" dominant-baseline="central">${road.label}</text>`,
      );
    }
  }

  if (options.debug) {
    for (const node of ic.tree.nodes) {
      if (node.kind !== "hub") continue;
      parts.push(
        `<circle cx="${f(node.pos.x)}" cy="${f(node.pos.y)}" r="4" fill="none" stroke="#5a708c" stroke-width="1"/>`,
      );
    }
    for (const c of crossings) {
      const shallow = c.angle < ic.params.minCrossingAngle;
      parts.push(
        `<circle cx="${f(c.point.x)}" cy="${f(c.point.y)}" r="2.4" fill="none" ` +
          `stroke="${shallow ? "#ff5566" : "#4dd08c"}" stroke-width="0.8"/>`,
      );
    }
  }

  parts.push("</svg>");
  return parts.join("\n");
}

/** Two pieces sharing a road, grazing inside that road's small local comb region:
 *  sibling ramps meeting a shared spine, not a bridge-worthy crossing. */
function isSameRoadFanArtifact(
  c: Crossing,
  pieces: Piece[],
  roadAnchors: { x: number; y: number }[],
  fanRadius: number,
): boolean {
  const a = pieces[c.upper]!;
  const b = pieces[c.lower]!;
  for (const road of a.roads) {
    if (!b.roads.includes(road)) continue;
    if (dist(c.point, roadAnchors[road]!) < fanRadius) return true;
  }
  return false;
}
