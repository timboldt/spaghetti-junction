import { findCrossings, mergeWindows, slicePolyline, type Drawable } from "../geom/crossings";
import { f } from "../geom/path";
import type { Routed, RoadUnit } from "../geom/routing";
import { add, mul, rightOf } from "../geom/vec";
import { darkTheme, type Theme } from "./theme";

export type ColorMode = "origin" | "destination" | "mono";

export interface RenderOptions {
  theme?: Theme;
  labels?: boolean;
  colorMode?: ColorMode;
  /** Overlay corridor circles and crossing markers for tuning. */
  debug?: boolean;
}

/**
 * Render routed geometry to an SVG string with over/under bridges.
 *
 * Each road unit (two-way trunk or corridor) is one drawable: a casing stroke along
 * its centerline wide enough for both lanes, then the lane fills. Units are drawn in
 * ascending z; before an upper unit is drawn, background-colored "halo windows" are
 * stroked along its centerline at each crossing, severing the whole lower road —
 * both directions bridge together, like a real two-way overpass.
 */
export function renderSvg(routed: Routed, options: RenderOptions = {}): string {
  const theme = options.theme ?? darkTheme;
  const labels = options.labels ?? true;
  const colorMode = options.colorMode ?? "origin";
  const { ic } = routed;
  const { w, h } = ic.params.page;
  const laneWidth = ic.params.roadWidth;

  const unitWidth = (u: RoadUnit): number =>
    u.kind === "uturn"
      ? laneWidth + 2 * ic.params.casing
      : 2 * ic.params.laneOffset + laneWidth + 2 * ic.params.casing;

  const drawables: Drawable[] = routed.units.map((u) => ({
    id: u.id,
    z: u.z,
    poly: u.centerline.flatten(),
    joints: u.joints,
  }));
  const crossings = findCrossings(drawables, {
    jointEpsilon: 5 * laneWidth,
    grazeAngle: 0.16,
    grazeEpsilon: 9 * laneWidth,
  });

  // Halo windows per upper unit; length adapts to the crossing angle and to the
  // lower unit's width so shallow crossings still fully sever the road below.
  const byId = new Map(routed.units.map((u) => [u.id, u]));
  const windows = new Map<number, [number, number][]>();
  for (const c of crossings) {
    const upperHalo = unitWidth(byId.get(c.upper)!) + 2 * ic.params.bridgeGap;
    const lowerCasing = unitWidth(byId.get(c.lower)!);
    const sin = Math.max(Math.sin(c.angle), 0.12);
    const tan = Math.max(Math.tan(c.angle), 0.12);
    const halfLen = Math.min(
      upperHalo / 2 / tan + lowerCasing / 2 / sin + 2.5,
      4 * upperHalo,
    );
    let list = windows.get(c.upper);
    if (!list) windows.set(c.upper, (list = []));
    list.push([c.sUpper - halfLen, c.sUpper + halfLen]);
  }

  const laneColor = (unit: RoadUnit, laneIdx: number): string => {
    if (colorMode === "mono") return theme.monoFill;
    const lane = unit.lanes[laneIdx]!;
    const road = colorMode === "origin" ? lane.originRoad : lane.destRoad;
    return theme.roadColor(road, ic.roads.length);
  };

  const parts: string[] = [
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" width="${w}" height="${h}">`,
    `<rect width="${w}" height="${h}" fill="${theme.background}"/>`,
  ];

  const ordered = [...routed.units].sort((a, b) => a.z - b.z || a.id - b.id);
  const polyById = new Map(drawables.map((d) => [d.id, d.poly]));
  for (const u of ordered) {
    const width = unitWidth(u);
    for (const [s0, s1] of mergeWindows(windows.get(u.id) ?? [])) {
      const pts = slicePolyline(polyById.get(u.id)!, s0, s1);
      if (pts.length < 2) continue;
      const data = `M ${pts.map((p) => `${f(p.x)} ${f(p.y)}`).join(" L ")}`;
      parts.push(
        `<path d="${data}" fill="none" stroke="${theme.background}" stroke-width="${f(width + 2 * ic.params.bridgeGap)}" stroke-linecap="butt"/>`,
      );
    }
    parts.push(
      `<path d="${u.centerline.svgPathData()}" fill="none" stroke="${theme.casing}" stroke-width="${f(width)}" stroke-linecap="round"/>`,
    );
    u.lanes.forEach((lane, idx) => {
      const movementAttr =
        lane.movement !== null
          ? ` data-movement="${ic.movements[lane.movement]!.from}→${ic.movements[lane.movement]!.to}"`
          : "";
      parts.push(
        `<path d="${lane.path.svgPathData()}" fill="none" stroke="${laneColor(u, idx)}" stroke-width="${f(laneWidth)}" stroke-linecap="round"${movementAttr}/>`,
      );
    });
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
    for (const c of ic.corridors) {
      parts.push(
        `<circle cx="${f(ic.params.center.x)}" cy="${f(ic.params.center.y)}" r="${f(c.radius)}" ` +
          `fill="none" stroke="#3a4a62" stroke-width="0.4" stroke-dasharray="3 5"/>`,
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
